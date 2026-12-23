//! 表のコピー・貼り付け（タブ区切りの字と CSV）。値の列は数値のまま、表全体を写すときはソルブ・ピックアップのある列の分だけ
//! 「厚みのソルブ」のような列を右に足す（字は [`lensbench_gui_base::links`]）。一部の行のコピーは数値だけで、同じアプリの中で
//! 同じ字を貼るときに、覚えておいたソルブ・ピックアップも付ける

use std::cell::RefCell;

use lensbench_gui_base::links::{self, Clip, ClipCell, Swap};
use lensbench_gui_base::table_io::{self, Sep};

use super::*;

thread_local! {
    /// 最後にコピーした行のソルブ・ピックアップ
    static CLIP: RefCell<Option<Clip>> = const { RefCell::new(None) };
}

/// 列 col のソルブ・ピックアップの列の名前
fn link_name(col: Col) -> String {
    trf("{} solve", &[&col.header(None)])
}

/// 選んだ行を表の文字に（タブ区切り、1 行に 1 面、数は全桁。Excel に貼れる。たたんだブロックの行は除く）。
/// headers なら 1 行目に列の名前（パラメータは番号の名前。貼り戻すと列を名前で合わせる）を置き、ソルブ・ピックアップの
/// 列を足す。headers でなければ、ソルブ・ピックアップは覚えておくだけ
pub(crate) fn copy_text(rows: &[Row], sel: &[usize], cols: &[Col], headers: bool) -> String {
    let lines = text_rows(rows, sel, cols, headers);
    let text = table_io::write(&lines, Sep::Tab);
    let mut cells = Vec::new();
    if !headers {
        for (row, r) in sel.iter().filter_map(|&j| rows.get(j)).enumerate() {
            for (col, c) in cols.iter().enumerate() {
                let link = r.link(*c).to_string();
                if let (Some(what), false) = (c.pick_what(), link.is_empty()) {
                    cells.push(ClipCell {
                        row,
                        col,
                        what,
                        link,
                    });
                }
            }
        }
    }
    CLIP.with(|c| *c.borrow_mut() = Clip::new(&text, cells));
    text
}

/// 表の全部の面を CSV のファイルの中身に（見出しつき。表計算が UTF-8 と読むよう頭に BOM を置く）
pub(super) fn csv_text(rows: &[Row], cols: &[Col]) -> String {
    let all: Vec<usize> = (0..rows.len()).collect();
    let lines = text_rows(rows, &all, cols, true);
    format!("\u{feff}{}\n", table_io::write(&lines, Sep::Comma))
}

fn text_rows(rows: &[Row], sel: &[usize], cols: &[Col], headers: bool) -> Vec<Vec<String>> {
    let sel: Vec<&Row> = sel.iter().filter_map(|&j| rows.get(j)).collect();
    let mut linked = Vec::new();
    let mut lines: Vec<Vec<String>> = Vec::new();
    if headers {
        let used = |c: &&Col| sel.iter().any(|r| !r.link(**c).is_empty());
        linked = cols.iter().filter(used).copied().collect();
        let names = cols.iter().map(|c| c.header(None));
        lines.push(names.chain(linked.iter().map(|c| link_name(*c))).collect());
    }
    lines.extend(sel.iter().map(|r| {
        let vals = cols.iter().map(|c| c.edit_text(r));
        vals.chain(linked.iter().map(|c| r.link(*c).to_string()))
            .collect()
    }));
    lines
}

/// 貼る字の列の当て先
#[derive(Debug, Clone, Copy, PartialEq)]
enum Dst {
    Value(Col),
    Link(Col),
}

/// 貼る先
pub(crate) struct Paste<'a> {
    pub rows: &'a [Row],
    /// 見出しなしの字を上から当てる行
    pub targets: &'a [usize],
    /// 見出しつきの字を上から当てる行（全部の面）
    pub all: &'a [usize],
    /// 出している列
    pub cols: &'a [Col],
    /// 全部の列（隠した列も）
    pub all_cols: &'a [Col],
    /// 今のセルの列（cols の番号）
    pub ci: usize,
    /// 変えられない理由（ソルブ・ピックアップのほか）
    pub ro: &'a dyn Fn(usize, Col) -> Option<String>,
    /// 作られたソルブ・ピックアップか（[`Ctx::derived`]）
    pub derived: &'a dyn Fn(usize, Col, &str) -> bool,
}

/// 貼り付けの段取り
#[derive(Default)]
struct Plan {
    swap: Swap,
    acts: Vec<Act>,
    /// 変えられないので飛ばしたセルの数（今と同じ字は数えない）
    skipped: usize,
    /// 当てられない字（一覧に出す）
    problems: Vec<String>,
}

impl Paste<'_> {
    /// 貼り付け: タブ区切りの文字を、今のセル（行 at、列 ci）から右下へ当てる。1 つの値で範囲を選んでいれば、範囲の行の
    /// 今の列に。変えられないセル・ソルブ・ピックアップで決まるセル・同じ値は飛ばす。種類は先に変える（パラメータの意味が
    /// 種類で変わる）。
    ///
    /// ソルブの列があれば、その字に合わせて外す・置く（同じ字ならそのまま。外したセルには値を書く）。
    /// 操作（文書を変えるもの 1 つにまとめる）と、当てられない字の一覧を返す
    pub(crate) fn acts(&self, text: &str) -> Vec<Act> {
        let mut lines = table_io::read(text, Sep::Tab);
        if lines.is_empty() {
            return Vec::new();
        }
        // 1 行目が列の名前なら見出しつき（全部の面を写した字）: 列を名前で合わせ（隠した列も）、行は今のセルに依らず
        // 最初の面から
        let linked = self.all_cols.iter().filter(|c| c.pick_what().is_some());
        let all: Vec<Dst> = (self.all_cols.iter().map(|c| Dst::Value(*c)))
            .chain(linked.map(|c| Dst::Link(*c)))
            .collect();
        let names: Vec<String> = all
            .iter()
            .map(|d| match d {
                Dst::Value(c) => c.header(None),
                Dst::Link(c) => link_name(*c),
            })
            .collect();
        let mut p = Plan::default();
        if let Some(m) = table_io::header_columns(&names, &lines[0]) {
            lines.remove(0);
            let map: Vec<Option<Dst>> = m.into_iter().map(|c| c.map(|c| all[c])).collect();
            for (cells, &j) in lines.iter().zip(self.all) {
                self.row(&mut p, j, &map, cells, &[]);
            }
        } else {
            let w = lines.iter().map(Vec::len).max().unwrap_or(0);
            let map: Vec<Option<Dst>> = (0..w)
                .map(|k| self.cols.get(self.ci + k).map(|c| Dst::Value(*c)))
                .collect();
            let clip = CLIP.with(|c| {
                let c = c.borrow();
                c.as_ref().map_or(Vec::new(), |c| c.cells(text).to_vec())
            });
            let single = lines.len() == 1 && lines[0].len() == 1;
            for (n, &j) in self.targets.iter().enumerate() {
                let n = if single { 0 } else { n };
                let Some(cells) = lines.get(n) else { break };
                let clip: Vec<&ClipCell> = clip.iter().filter(|c| c.row == n).collect();
                self.row(&mut p, j, &map, cells, &clip);
            }
        }
        p.finish()
    }

    /// 面 j に 1 行を当てる
    fn row(
        &self,
        p: &mut Plan,
        j: usize,
        map: &[Option<Dst>],
        cells: &[String],
        clip: &[&ClipCell],
    ) {
        let Some(r0) = self.rows.get(j) else { return };
        let bad = |p: &mut Plan, name: String, t: &str, why: String| {
            p.problems.push(format!(
                "{} “{}”: {why}",
                trf("Surface {} {}", &[&j, &name]),
                t.trim()
            ));
        };
        // ソルブの列（と、覚えておいたソルブ）から、列ごとの後の姿（None は読めない・変えられない: 値もそのまま）
        let mut after: Vec<(Col, Option<String>)> = Vec::new();
        // 元の行・要素に任せる列
        let mut follow: Vec<Col> = Vec::new();
        for (k, d) in map.iter().enumerate() {
            let (col, new) = match d {
                Some(Dst::Link(c)) => match cells.get(k) {
                    Some(t) => (*c, t.as_str()),
                    None => (*c, r0.link(*c)),
                },
                Some(Dst::Value(c)) => {
                    let hit = clip.iter().find(|x| x.col == k);
                    match hit.filter(|x| Some(&x.what) == c.pick_what().as_ref()) {
                        Some(x) => (*c, x.link.as_str()),
                        None => continue,
                    }
                }
                None => continue,
            };
            let Some(what) = col.pick_what() else {
                continue;
            };
            let (at, old) = ((j, self.rows.len()), r0.link(col));
            // 作られたソルブ・ピックアップは、値と一緒に元の行・要素に任せる
            if (self.derived)(j, col, old) && (self.derived)(j, col, new.trim()) {
                p.skipped += usize::from(new.trim() != old);
                follow.push(col);
                continue;
            }
            // 今と同じ字は読み直さない（表で作れない形でも、写して貼り戻せる）
            let done = if new.trim() == old {
                Ok(old.to_string())
            } else {
                links::check(new, &what, at.0, at.1).and_then(|t| match (self.ro)(j, col) {
                    _ if t == old => Ok(t),
                    Some(why) => Err(why),
                    None => p.swap.add(at, &what, old, &t).map(|()| t),
                })
            };
            after.push((
                col,
                done.map_err(|why| bad(p, link_name(col), new, why)).ok(),
            ));
        }
        // 種類の列を先に
        let mut vals: Vec<(Col, &str)> = (map.iter().zip(cells))
            .filter_map(|(d, t)| match d {
                Some(Dst::Value(c)) => Some((*c, t.as_str())),
                _ => None,
            })
            .collect();
        vals.retain(|(c, _)| !follow.contains(c));
        vals.sort_by_key(|(c, _)| *c != Col::Type);
        // 外したセルに値が無ければ、今の値のままにする（空が平面・円筒の無限大を表す列は、その値にする）
        let freed = |c: Col| {
            !r0.link(c).is_empty() && after.iter().any(|a| a.0 == c && a.1.as_deref() == Some(""))
        };
        let flat =
            |c: Col| c == Col::R || c == Col::Par(1) && r0.typ.eq_ignore_ascii_case("TOROIDAL");
        for v in &mut vals {
            if flat(v.0) && freed(v.0) && v.1.trim().is_empty() {
                v.1 = "inf";
            }
        }
        let keep: Vec<(Col, String)> = (after.iter().map(|a| a.0))
            .filter(|&c| {
                let empty = |t: &str| t.trim().is_empty() && c.numeric();
                freed(c) && vals.iter().all(|v| v.0 != c || empty(v.1) && !flat(c))
            })
            .map(|c| (c, c.edit_text(r0)))
            .collect();
        vals.retain(|v| keep.iter().all(|k| k.0 != v.0));
        vals.extend(keep.iter().map(|k| (k.0, k.1.as_str())));

        let mut r = r0.clone();
        let mut fields = Map::new();
        for (col, t) in vals {
            let force = freed(col);
            if !force {
                match after.iter().find(|a| a.0 == col) {
                    // 後の姿がソルブ・読めない字
                    Some((_, None)) => continue,
                    Some((_, Some(l))) if !l.is_empty() => continue,
                    Some(_) => {}
                    None if !r0.link(col).is_empty() => {
                        p.skipped += usize::from(t.trim() != col.edit_text(r0));
                        continue;
                    }
                    None => {}
                }
            }
            if (self.ro)(j, col).is_some() {
                p.skipped += usize::from(t.trim() != col.edit_text(r0));
                continue;
            }
            match write_act(&r, j, col, t, force) {
                Some(Act::Edit {
                    col: Col::Type,
                    value,
                    ..
                }) => {
                    r.typ = value.as_str().unwrap_or_default().to_string();
                    p.acts.push(Act::Edit {
                        j,
                        col: Col::Type,
                        value,
                    });
                }
                Some(Act::Edit { col, value, .. }) => {
                    fields.insert(col.field().into(), value);
                }
                Some(Act::Fields { fields: f, .. }) => {
                    // 同じ並び（asph など）を続けて変えるので、今の値にも入れておく
                    for (key, v) in f {
                        let nums = || -> Vec<f64> {
                            v.as_array()
                                .map(|a| a.iter().filter_map(Value::as_f64).collect())
                                .unwrap_or_default()
                        };
                        let x = v.as_f64().unwrap_or(0.0);
                        match key.as_str() {
                            "asph" => r.asph = nums(),
                            "cb" => r.cb = nums(),
                            "jones" => r.jones = nums(),
                            "cx" => r.cx = x,
                            "focal" => r.focal = x,
                            "cb_order" => r.cb_order = x,
                            _ => {}
                        }
                        fields.insert(key, v);
                    }
                }
                Some(Act::Refused(why)) => bad(p, col.header(None), t, why),
                _ => {}
            }
        }
        if !fields.is_empty() {
            p.acts.push(Act::Fields { j, fields });
        }
    }
}

impl Plan {
    fn finish(self) -> Vec<Act> {
        let mut ops = self.swap.remove;
        ops.extend(self.swap.put);
        let mut out = if ops.is_empty() {
            batch(self.acts)
        } else {
            vec![Act::Paste {
                ops,
                then: self.acts,
            }]
        };
        const SHOW: usize = 8;
        let n = self.problems.len();
        if n > 0 {
            let mut t = vec![trf("{} values cannot be pasted:", &[&n])];
            t.extend(self.problems.into_iter().take(SHOW));
            if n > SHOW {
                t.push(trf("… and {} more", &[&(n - SHOW)]));
            }
            out.push(Act::Refused(t.join("\n")));
        } else if self.skipped > 0 && out.is_empty() {
            out.push(Act::Refused(
                tr("The paste target cells cannot be changed").into(),
            ));
        }
        out
    }
}

#[cfg(test)]
#[path = "paste_tests.rs"]
mod tests;
