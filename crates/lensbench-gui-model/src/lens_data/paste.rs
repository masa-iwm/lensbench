//! 表のコピー・貼り付け（タブ区切りの字と CSV）。値の列は数値のまま、表全体を写すときはソルブ・ピックアップのある列の分だけ
//! 「厚みのソルブ」のような列を右に足す（字は [`lensbench_gui_base::links`]）。一部の行のコピーは数値だけで、同じアプリの中で
//! 同じ字を貼るときに、呼ぶ側が覚えておいたソルブ・ピックアップ（`links::Clip`）も付ける

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::links::{self, Clip, ClipCell, Swap};
use lensbench_gui_base::sheet::skipped;
use lensbench_gui_base::table_io::{self, Sep};
use serde_json::{json, Map, Value};

use super::{batch, is_biconic, par_value, write_act, Act, Col, Row};

/// 列 col のソルブ・ピックアップの列の名前
pub fn link_name(col: Col) -> String {
    trf("{} solve", &[&col.header(None)])
}

/// 選んだ行を表の文字に（タブ区切り、1 行に 1 面、数は全桁。Excel に貼れる。たたんだブロックの行は除く）。
/// headers なら 1 行目に列の名前（パラメータは番号の名前。貼り戻すと列を名前で合わせる）を置き、ソルブ・ピックアップの
/// 列を足す。headers でなければ字は数値だけで、ソルブ・ピックアップは 2 つ目の返り値に（同じ字を貼るときに
/// [`Paste::clip`] で渡す）
pub fn copy_text(
    rows: &[Row],
    sel: &[usize],
    cols: &[Col],
    headers: bool,
) -> (String, Option<Clip>) {
    let mut lines = text_rows(rows, sel, cols, headers);
    // 平面のセル 1 つ: 空の字は貼れないので、無限大と書く
    if let (false, [j], [c]) = (headers, sel, cols) {
        let flat = |r: &Row| match c {
            Col::R => r.r.is_infinite(),
            Col::Par(i) => par_value(r, *i).is_some_and(f64::is_infinite),
            _ => false,
        };
        if rows.get(*j).is_some_and(flat) {
            lines = vec![vec!["Infinity".into()]];
        }
    }
    let text = table_io::write(&lines, Sep::Tab);
    let mut cells = Vec::new();
    if !headers {
        for (row, r) in sel.iter().filter_map(|&j| rows.get(j)).enumerate() {
            for (col, c) in cols.iter().enumerate() {
                let link = r.link(*c).to_string();
                if let (Some(what), false) = (c.pick_what(&r.typ), link.is_empty()) {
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
    let clip = Clip::new(&text, cells);
    (text, clip)
}

/// 表の全部の面を CSV のファイルの中身に（見出しつき。表計算が UTF-8 と読むよう頭に BOM を置く）
pub fn csv_text(rows: &[Row], cols: &[Col]) -> String {
    let all: Vec<usize> = (0..rows.len()).collect();
    let mut lines = text_rows(rows, &all, cols, true);
    // 面の番号（読み戻すときは、列の名前に無いので使わない）
    for (k, line) in lines.iter_mut().enumerate() {
        let no = match k {
            0 => tr("Surface").to_string(),
            k => (k - 1).to_string(),
        };
        line.insert(0, no);
    }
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
pub struct Paste<'a> {
    pub rows: &'a [Row],
    /// 見出しなしの字を上から当てる行（表に見えている行の順。たたんだブロックの行も入れる）
    pub targets: &'a [usize],
    /// 行の範囲を選んで貼るか（1 つの値を targets の全部に書く。でなければ最初の行だけ）
    pub ranged: bool,
    /// たたんだブロックの行か（値を書けるのは後の厚みだけ）
    pub folded: &'a dyn Fn(usize) -> bool,
    /// 出している列
    pub cols: &'a [Col],
    /// 全部の列（隠した列も）
    pub all_cols: &'a [Col],
    /// 今のセルの列（cols の番号）
    pub ci: usize,
    /// 最後にコピーしたソルブ・ピックアップ（[`copy_text`]。同じ字を貼るときだけ付ける）
    pub clip: Option<&'a Clip>,
    /// 変えられない理由（ソルブ・ピックアップと、たたんだ行のほか）
    pub ro: &'a dyn Fn(usize, Col) -> Option<String>,
    /// 作られたソルブ・ピックアップか（[`super::Faces::derived`]）
    pub derived: &'a dyn Fn(usize, Col, &str) -> bool,
    /// ソルブ・ピックアップを置けない面か（[`super::Faces::bare`]）
    pub bare: &'a dyn Fn(usize) -> bool,
}

/// 貼り付けの段取り
#[derive(Default)]
struct Plan {
    /// 2 つ以上のセルの表か（表計算が桁を丸めた値は、今の値と同じと見る）
    table: bool,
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
    /// 見出しの無い字でも、列の数が出している列と同じなら行の全部と見て、最初の列から当てる。
    /// 見出しつきの字は表の全部の面と見て、たたんだブロックの中の面も自分の面に当てる。行の数が面の数と違う字と、
    /// たたんだ行にかかる行の並びは、どの面の値か決められないので何も書かずに断る。
    ///
    /// ソルブの列があれば、その字に合わせて外す・置く（同じ字ならそのまま。外したセルには値を書く）。
    /// 操作（文書を変えるもの 1 つにまとめる）と、当てられない字の一覧を返す
    pub fn acts(&self, text: &str) -> Vec<Act> {
        let mut lines = table_io::read(text, Sep::Tab);
        if lines.is_empty() {
            return Vec::new();
        }
        // 1 行目が列の名前なら見出しつき（全部の面を写した字）: 列を名前で合わせ（隠した列も）、行は今のセルに依らず
        // 最初の面から
        // （ソルブの列は、表のどれかの面の種類で置ける列の分。項の列に置けるかは種類で変わる）
        let linked = (self.all_cols.iter()).filter(|c| {
            c.pick_what("")
                .or_else(|| self.rows.iter().find_map(|r| c.pick_what(&r.typ)))
                .is_some()
        });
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
        let n = self.rows.len();
        let head = table_io::header_columns(&names, &lines[0]);
        if let Some(m) = head.or_else(|| table_io::one_column(&names, text, &mut lines, n)) {
            lines.remove(0);
            while lines.len() > n && lines[lines.len() - 1].iter().all(|t| t.trim().is_empty()) {
                lines.pop();
            }
            if lines.len() != n {
                return vec![Act::Refused(trf(
                    "The pasted table has {} rows but the system has {} surfaces, so nothing was pasted",
                    &[&lines.len(), &n],
                ))];
            }
            p.table = true;
            let map: Vec<Option<Dst>> = m.into_iter().map(|c| c.map(|c| all[c])).collect();
            for (j, cells) in lines.iter().enumerate() {
                self.row(&mut p, j, &map, cells, &[]);
            }
        } else {
            let w = lines.iter().map(Vec::len).max().unwrap_or(0);
            // 列の数が表と同じなら行の全部の写しなので、今のセルに依らず最初の列から（ずれた列に入れない）
            let ci = if w > 1 && w == self.cols.len() {
                0
            } else {
                self.ci
            };
            let map: Vec<Option<Dst>> = (0..w)
                .map(|k| self.cols.get(ci + k).map(|c| Dst::Value(*c)))
                .collect();
            let clip = self.clip.map_or(&[][..], |c| c.cells(text));
            let one = lines.len() == 1 && lines[0].len() == 1;
            let fill = self.ranged && one;
            p.table = !one;
            if !one && (self.targets.iter().take(lines.len())).any(|&j| (self.folded)(j)) {
                return vec![Act::Refused(
                    tr("Open the block to change its surfaces").into(),
                )];
            }
            for (n, &j) in self.targets.iter().enumerate() {
                let n = if fill { 0 } else { n };
                let Some(cells) = lines.get(n) else { break };
                if self.cols.get(self.ci).is_some_and(|&c| self.shut(j, c)) {
                    p.skipped += 1;
                    continue;
                }
                let clip: Vec<&ClipCell> = clip.iter().filter(|c| c.row == n).collect();
                self.row(&mut p, j, &map, cells, &clip);
            }
        }
        p.finish()
    }

    /// たたんだブロックの行で、変えられない列か（見えていない最後の面の値になる）
    fn shut(&self, j: usize, col: Col) -> bool {
        col != Col::T && (self.folded)(j)
    }

    /// 行 j の列 col を変えられない理由（ソルブ・ピックアップのほか）
    fn why(&self, j: usize, col: Col) -> Option<String> {
        let shut = self.shut(j, col);
        let open = || tr("Open the block to change its surfaces").into();
        shut.then(open).or_else(|| (self.ro)(j, col))
    }

    /// 1 つの値を、選んだ行（targets）の今の列に書く。受けない値の行・変えられないセルは飛ばして、その数と最初の理由を
    /// 知らせる
    pub fn fill(&self, text: &str) -> Vec<Act> {
        let Some(col) = self.cols.get(self.ci) else {
            return Vec::new();
        };
        let (map, cells) = ([Some(Dst::Value(*col))], [text.to_string()]);
        let mut p = Plan::default();
        let mut why = None;
        for &j in self.targets {
            let was = p.skipped;
            if self.shut(j, *col) {
                p.skipped += 1;
            } else {
                self.row(&mut p, j, &map, &cells, &[]);
            }
            if p.skipped > was && why.is_none() {
                let solved = || col.solved(&self.rows[j]).map_or(String::new(), |s| s.1);
                why = Some(self.why(j, *col).unwrap_or_else(solved));
            }
        }
        let bad = std::mem::take(&mut p.problems);
        let n = p.skipped + bad.len();
        p.skipped = 0;
        let mut out = p.finish();
        let first = bad.into_iter().next().or(why).unwrap_or_default();
        out.extend(skipped(n, &first).map(Act::Refused));
        out
    }

    /// 面 j のセルの欄で決めた、ソルブ・ピックアップを置く・外す操作 ops を、選んだ行（targets）の今の列にも広げて 1 つの
    /// 操作に。ほかの行は、置くなら今のものを外してから、外すなら同じ種類のものだけ。置けない行は [`Paste::fill`] と同じに数える
    pub fn fill_ops(&self, j: usize, ops: Vec<Value>) -> Vec<Act> {
        let linked = (self.rows.get(j).zip(self.cols.get(self.ci)))
            .and_then(|(r, &c)| Some((c, c.pick_what(&r.typ)?)));
        let Some((col, what)) = linked else {
            return vec![Act::Ops(ops)];
        };
        let is = |o: &Value, k: &str| o["op"].as_str().is_some_and(|x| x.starts_with(k));
        let put = ops.iter().any(|o| is(o, "add_"));
        let pickup = ops.iter().any(|o| o["op"] == "remove_pickup");
        let n = self.rows.len();
        // 行 k の操作（外す物・置く物。何もしない行は空）か、置けない理由
        let of = |k: usize| -> Result<[Vec<Value>; 2], String> {
            let Some(r) = self.rows.get(k) else {
                return Ok(Default::default());
            };
            let old = r.link(col);
            if !put && (old.is_empty() || old.starts_with("pickup ") != pickup) {
                return Ok(Default::default());
            }
            if let Some(why) = self.why(k, col) {
                return Err(why);
            }
            if (self.derived)(k, col, old) {
                return Err(col.solved(r).map_or(String::new(), |s| s.1));
            }
            if col == Col::T && k + 1 == n || col.pick_what(&r.typ).as_ref() != Some(&what) {
                return Err(tr("This cell cannot be changed").into());
            }
            let mut swap = Swap::default();
            swap.add((k, n), &what, old, "")?;
            let mut new = Vec::new();
            for o in ops.iter().filter(|o| is(o, "add_")) {
                let mut o = o.clone();
                let (at, from) = match is(&o, "add_pickup") {
                    true => ("dst", "src"),
                    false => ("surface", "other"),
                };
                if o[from].as_u64() == Some(k as u64) {
                    return Err(trf("{} is not another surface", &[&k]));
                }
                o[at] = json!(k);
                new.push(o);
            }
            Ok([swap.remove, new])
        };
        let (mut off, mut on) = (Vec::new(), Vec::new());
        let (mut n_bad, mut first) = (0, String::new());
        for &k in self.targets.iter().filter(|&&k| k != j) {
            match of(k) {
                Ok([a, b]) => {
                    off.extend(a);
                    on.extend(b);
                }
                Err(why) => {
                    n_bad += 1;
                    if first.is_empty() {
                        first = why;
                    }
                }
            }
        }
        off.extend(ops);
        off.extend(on);
        let mut out = vec![Act::Ops(off)];
        out.extend(skipped(n_bad, &first).map(Act::Refused));
        out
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
                    // 置けない面（物体面など）には値だけ
                    let hit = hit.filter(|_| !(self.bare)(j));
                    match hit.filter(|x| Some(&x.what) == c.pick_what(&r0.typ).as_ref()) {
                        Some(x) => (*c, x.link.as_str()),
                        None => continue,
                    }
                }
                None => continue,
            };
            let Some(what) = col.pick_what(&r0.typ) else {
                // この種類の面には置けない列
                if !new.trim().is_empty() {
                    let why = tr("Solves and pickups cannot be placed on this surface");
                    bad(p, link_name(col), new, why.into());
                }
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
            } else if (self.bare)(j) {
                Err(tr("Solves and pickups cannot be placed on this surface").into())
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
        let flat = |c: Col| {
            c == Col::R
                || c == Col::Par(1)
                    && (r0.typ.eq_ignore_ascii_case("TOROIDAL") || is_biconic(&r0.typ))
        };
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

        let same = |p: &Plan, col: Col, t: &str| match p.table && col.numeric() {
            true => table_io::unchanged(&col.edit_text(r0), t),
            false => t.trim() == col.edit_text(r0),
        };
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
                        p.skipped += usize::from(!same(p, col, t));
                        continue;
                    }
                    None => {}
                }
            }
            if (self.ro)(j, col).is_some() {
                p.skipped += usize::from(!same(p, col, t));
                continue;
            }
            // 今の値のままか（種類を変えた行では、パラメータの意味が変わる）
            let kept = r.typ == r0.typ && col != Col::Type && same(p, col, t);
            if kept && !force {
                continue;
            }
            // ソルブを外したセルには、表計算が丸めた値でなく今の値を
            let now = (kept && col.numeric()).then(|| col.edit_text(r0));
            let t = now.as_deref().unwrap_or(t);
            match write_act(&r, j, col, t, force) {
                Some(Act::Edit {
                    col: Col::Type,
                    value,
                    ..
                }) => {
                    r.set("type", &value);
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
                        r.set(&key, &v);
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
