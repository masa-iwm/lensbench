//! 表と Excel などの表計算との行き来（クリップボードのタブ区切りと CSV）。GUI のツールキットに依らない
//! （egui を使わない）ので、表の部品の作りが替わってもこのまま使える。
//!
//! - [`write`]・[`read`]: 表計算と同じ書き方（区切り・改行・`"` を含む欄は `"` で囲み、中の `"` は 2 つ重ねる）
//! - [`plan`]: 貼る文字を表のどのセルに書くかを決め、書けない値を貼る前に一覧にする。1 行目が表の列の名前なら
//!   見出しつきとして列を名前で合わせ、名前の列（[`Grid::key_col`]）があれば行も名前で合わせる。見出しが無ければ
//!   選んだ範囲の左上から右下へ当てる。行を名前で合わせられない見出しつきの字は上の行から順に当てるので、行の数が
//!   足りない（行を足せない表では、違う）ときは、どの行の値か決められず何も書かない
//! - 今の値と同じ値は書かない（表まるごとをコピーして貼り戻しても文書が変わらない。変えられないセルも、値が同じなら
//!   誤りにしない）。表計算は桁の長い数を丸めて渡すので、2 つ以上のセルを貼るときは、今の値を表計算が見せる字も同じ値と
//!   見る（[`unchanged`]）

use std::ops::RangeInclusive;

use crate::i18n::{tr, trf};

/// 区切り
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sep {
    /// タブ（クリップボード）
    Tab,
    /// カンマ（CSV）
    Comma,
}

impl Sep {
    pub fn ch(self) -> char {
        match self {
            Sep::Tab => '\t',
            Sep::Comma => ',',
        }
    }
}

/// 数を全桁で（読み戻すと同じ値になる最短の字）
pub fn full(x: f64) -> String {
    format!("{x}")
}

/// 行の並びを表計算の文字に（行の区切りは改行）。最後の行が空の欄 1 つなら、表計算と同じく終わりにも改行を置く
/// （無いと、最後の空の行があったかが分からない）
pub fn write(rows: &[Vec<String>], sep: Sep) -> String {
    let d = sep.ch();
    let end = match rows {
        [_, .., last] if last.len() == 1 && last[0].is_empty() => "\n",
        _ => "",
    };
    rows.iter()
        .map(|r| {
            r.iter()
                .map(|f| quote(f, d))
                .collect::<Vec<_>>()
                .join(&d.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
        + end
}

fn quote(f: &str, d: char) -> String {
    if f.contains([d, '"', '\n', '\r']) {
        format!("\"{}\"", f.replace('"', "\"\""))
    } else {
        f.to_string()
    }
}

/// 表計算の文字を行の並びに。最後の改行と BOM は除く。`"` で始まる欄は次の `"` までを 1 つの欄に（中の改行・区切りも）
pub fn read(text: &str, sep: Sep) -> Vec<Vec<String>> {
    let d = sep.ch();
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let t = t.trim_end_matches(['\n', '\r']);
    let mut rows = Vec::new();
    if t.is_empty() {
        return rows;
    }
    let mut row = Vec::new();
    let mut f = String::new();
    let mut cs = t.chars().peekable();
    let mut start = true;
    while let Some(c) = cs.next() {
        if start && c == '"' {
            // 囲んだ欄: 閉じの `"` まで（`""` は `"` 1 つ）。閉じた後の字は欄に足す
            start = false;
            while let Some(c) = cs.next() {
                if c == '"' {
                    if cs.peek() == Some(&'"') {
                        cs.next();
                        f.push('"');
                    } else {
                        break;
                    }
                } else {
                    f.push(c);
                }
            }
            continue;
        }
        start = false;
        if c == d {
            row.push(std::mem::take(&mut f));
            start = true;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && cs.peek() == Some(&'\n') {
                cs.next();
            }
            row.push(std::mem::take(&mut f));
            rows.push(std::mem::take(&mut row));
            start = true;
        } else {
            f.push(c);
        }
    }
    row.push(f);
    rows.push(row);
    rows
}

/// 行き来する表（表の部品がこの形で見せる）
pub trait Grid {
    fn rows(&self) -> usize;
    fn cols(&self) -> usize;
    /// 列の名前（見出しつきで写す・貼るときに合わせる。印などの飾りは除く）
    fn col_name(&self, c: usize) -> String;
    /// セルの値（全桁）
    fn text(&self, r: usize, c: usize) -> String;
    /// 書けるか。書けるなら書く字（表計算の `TRUE` を `true` にするなど）、書けなければ理由
    fn check(&self, r: usize, c: usize, text: &str) -> Result<String, String>;
    /// 行の名前の列（見出しつきで貼るとき、行をこの列の値で合わせる）
    fn key_col(&self) -> Option<usize> {
        None
    }
    /// 行を足せるか
    fn can_add(&self) -> bool {
        false
    }
    /// 変えられないセルか（1 つの値で範囲を埋めるとき、黙って飛ばす）
    fn locked(&self, _r: usize, _c: usize) -> bool {
        false
    }
}

/// 範囲を写す（sep で区切る）。headers なら 1 行目に列の名前を置き、名前の列が範囲の外なら左に足す
pub fn copy(
    g: &dyn Grid,
    rows: RangeInclusive<usize>,
    cols: RangeInclusive<usize>,
    headers: bool,
    sep: Sep,
) -> String {
    let mut cs: Vec<usize> = cols.collect();
    if headers {
        if let Some(k) = g.key_col().filter(|k| !cs.contains(k)) {
            cs.insert(0, k);
        }
    }
    let mut out = Vec::new();
    if headers {
        out.push(cs.iter().map(|&c| g.col_name(c)).collect());
    }
    for r in rows.filter(|&r| r < g.rows()) {
        out.push(cs.iter().map(|&c| g.text(r, c)).collect());
    }
    write(&out, sep)
}

/// 表まるごとを CSV のファイルの中身に（見出しつき。表計算が UTF-8 と読むよう頭に BOM を置く）
pub fn csv_file(g: &dyn Grid) -> String {
    if g.rows() == 0 || g.cols() == 0 {
        return String::new();
    }
    format!(
        "\u{feff}{}\n",
        copy(g, 0..=g.rows() - 1, 0..=g.cols() - 1, true, Sep::Comma)
    )
}

/// 開いた CSV のファイルの中身を字に。UTF-8 として読めれば UTF-8、読めなければ Shift_JIS（CP932。日本語の表計算の既定の
/// CSV）。両方に読める並び（`C2 B5` は UTF-8 の「µ」で Shift_JIS の「ﾂｵ」など）は UTF-8 と見る。頭に UTF-8 の BOM が
/// あれば Shift_JIS では読み直さない。どちらでも読めなければ誤り
pub fn decode_csv(bytes: Vec<u8>) -> Result<String, String> {
    let bytes = match String::from_utf8(bytes) {
        Ok(t) => return Ok(t),
        Err(e) => e.into_bytes(),
    };
    (!bytes.starts_with("\u{feff}".as_bytes()))
        .then(|| encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&bytes))
        .flatten()
        .map(|t| t.into_owned())
        .ok_or_else(|| tr("the CSV is neither UTF-8 nor Shift_JIS").to_string())
}

/// CSV の中身を貼り付けの字（タブ区切り）に。終わりの改行も残す（1 列の表の終わりの空の行。[`one_column`]）
pub fn csv_to_tsv(text: &str) -> String {
    write(&read(text, Sep::Comma), Sep::Tab) + &"\n".repeat(ends(text))
}

/// 終わりの改行の数
fn ends(text: &str) -> usize {
    let tail = &text[text.trim_end_matches(['\n', '\r']).len()..];
    tail.replace("\r\n", "\n").len()
}

/// 書けない値 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// 貼った文字の行（1 始まり、見出しの行も数える）
    pub line: usize,
    /// 列の名前（行の誤りなら空）
    pub col: String,
    pub value: String,
    pub why: String,
}

/// 貼り付けの段取り
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// 書くセル（行, 列, 字）。行が表の行の数以上なら、足した行（足す順）
    pub writes: Vec<(usize, usize, String)>,
    pub problems: Vec<Problem>,
    /// 見出しつきで列（と行）を名前で合わせた
    pub by_name: bool,
    /// どの行の値か決められないので、何も書かない理由
    pub refused: Option<String>,
}

/// 文書が変わらないか（字が同じか、どちらも数で同じ値）
fn same(old: &str, new: &str) -> bool {
    let (a, b) = (old.trim(), new.trim());
    a == b
        || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
        || (a.eq_ignore_ascii_case(b)
            && matches!(a.to_ascii_lowercase().as_str(), "true" | "false"))
}

/// 表を貼るとき、文書が変わらないか: [`same`] か、今の値を表計算が見せる桁に丸めただけの数。1 つの値だけを貼るときは、
/// 丸めた値に替えたいこともあるので [`same`] で比べる
pub fn unchanged(old: &str, new: &str) -> bool {
    same(old, new)
        || matches!((old.trim().parse(), new.trim().parse()), (Ok(x), Ok(y)) if shown_as(x, y))
}

/// 数 `x` を、Excel が書式の無いセル（標準）で見せる字の値が `y` か。小数点を入れて 11 字までの桁に丸め、1e-4 より小さい数と
/// 1e11 以上の数は 1.23457E-05 の形になる。ちょうど半分の値は 2 進では上にも下にもずれるので、どちらへ丸めた値も受ける
fn shown_as(x: f64, y: f64) -> bool {
    let a = x.abs();
    if a == 0.0 || !a.is_finite() || !y.is_finite() {
        return false;
    }
    // y をその桁で書いた字と、その桁の 1
    let (t, unit) = if (1e-4..1e11).contains(&a) {
        // 整数部の桁（1 より小さい数の 0 も 1 桁）
        let whole = format!("{}", a.trunc()).len();
        let places = 10usize.saturating_sub(whole);
        (format!("{y:.places$}"), 10f64.powi(-(places as i32)))
    } else {
        let exp = a.log10().floor() as i32;
        (format!("{y:.5e}"), 10f64.powi(exp - 5))
    };
    t.parse() == Ok(y) && (y - x).abs() <= 0.5 * unit * (1.0 + 1e-6)
}

/// 名前を比べる形に。Shift_JIS に無い「µ」（U+00B5）は表計算が「μ」（U+03BC）にして保存するので、同じ字と見る
fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('\u{b5}', "\u{3bc}")
}

/// 1 行目が見出しか: 列の名前 names に合う欄が 2 つ以上（1 列の表は 1 つ）で、空でない欄の半分以上。
/// 見出しなら欄ごとの列の番号（合わない欄は None）
pub fn header_columns(names: &[String], first: &[String]) -> Option<Vec<Option<usize>>> {
    let names: Vec<String> = names.iter().map(|n| norm(n)).collect();
    let mut used = vec![false; names.len()];
    let map: Vec<Option<usize>> = first
        .iter()
        .map(|f| {
            let f = norm(f);
            let c = (!f.is_empty())
                .then(|| (0..names.len()).find(|&c| !used[c] && names[c] == f))
                .flatten();
            if let Some(c) = c {
                used[c] = true;
            }
            c
        })
        .collect();
    let hit = map.iter().flatten().count();
    let filled = first.iter().filter(|f| !f.trim().is_empty()).count();
    // 合った欄がどれも数なら値の行と見る（状態の名前が 1・2 などのとき、数を並べた行を見出しと取らない）
    let all_nums = first
        .iter()
        .zip(&map)
        .filter(|(_, c)| c.is_some())
        .all(|(f, _)| f.trim().parse::<f64>().is_ok());
    (hit >= names.len().min(2) && hit > 0 && 2 * hit >= filled && !all_nums).then_some(map)
}

/// 1 列だけの見出しつきの字（1 行目が列の名前 names の 1 つ）なら、その列。1 列の字は終わりの空の行を読むときに落とすので、
/// 終わりの改行（最後の 1 つは行の終わり）の数だけ、表の行の数 `n` の分まで lines に戻す。1 行だけの字は、空の行が続くとき
/// のほかは値と見る
pub fn one_column(
    names: &[String],
    text: &str,
    lines: &mut Vec<Vec<String>>,
    n: usize,
) -> Option<Vec<Option<usize>>> {
    let blank = ends(text).saturating_sub(1);
    if lines.iter().any(|l| l.len() != 1) || lines.len() + blank < 2 {
        return None;
    }
    let is = |name: &String| header_columns(std::slice::from_ref(name), &lines[0]);
    let c = names.iter().position(|name| is(name).is_some())?;
    let full = (n + 1).min(lines.len() + blank).max(lines.len());
    lines.resize(full, vec![String::new()]);
    Some(vec![Some(c)])
}

/// 貼る文字 text を、今のセル at（選んだ範囲 sel）を元に当てる段取り
pub fn plan(
    g: &dyn Grid,
    text: &str,
    at: (usize, usize),
    sel: Option<(RangeInclusive<usize>, RangeInclusive<usize>)>,
) -> Plan {
    let mut lines = read(text, Sep::Tab);
    let mut p = Plan::default();
    if lines.is_empty() {
        return p;
    }
    let n = g.rows();
    let names: Vec<String> = (0..g.cols()).map(|c| g.col_name(c)).collect();
    let head = if lines.iter().all(|l| l.len() == 1) {
        one_column(&names, text, &mut lines, n)
    } else {
        header_columns(&names, &lines[0])
    };
    // 1 つの値を 2 つ以上のセルの範囲に: 範囲を埋める（変えられないセルは黙って飛ばし、読めない値は一覧に）
    if let (Some((rs, cs)), [one]) = (&sel, lines.as_slice()) {
        let multi = rs.start() != rs.end() || cs.start() != cs.end();
        if multi && one.len() == 1 {
            let v = one[0].trim();
            for r in rs.clone().filter(|&r| r < n) {
                for c in cs.clone().filter(|&c| c < g.cols()) {
                    if g.locked(r, c) || same(&g.text(r, c), v) {
                        continue;
                    }
                    match g.check(r, c, v) {
                        Ok(t) => p.writes.push((r, c, t)),
                        Err(why) => p.problems.push(Problem {
                            line: 1,
                            col: g.col_name(c),
                            value: v.to_string(),
                            why,
                        }),
                    }
                }
            }
            return p;
        }
    }
    let one = head.is_none() && lines.len() == 1 && lines[0].len() == 1;
    let kept = if one { same } else { unchanged };
    let put = |p: &mut Plan, line: usize, r: usize, c: usize, v: &str| {
        let v = v.trim();
        if r < n && kept(&g.text(r, c), v) {
            return;
        }
        if r >= n {
            p.writes.push((r, c, v.to_string()));
            return;
        }
        match g.check(r, c, v) {
            Ok(t) => p.writes.push((r, c, t)),
            Err(why) => p.problems.push(Problem {
                line,
                col: g.col_name(c),
                value: v.to_string(),
                why,
            }),
        }
    };
    let no_row = |line: usize, value: &str, why: &str| Problem {
        line,
        col: String::new(),
        value: value.to_string(),
        why: why.to_string(),
    };
    if let Some(map) = head {
        p.by_name = true;
        for (j, f) in lines[0].iter().enumerate() {
            if map[j].is_none() && !f.trim().is_empty() {
                p.problems
                    .push(no_row(1, f.trim(), tr("No column of this name")));
            }
        }
        let key = g
            .key_col()
            .and_then(|k| map.iter().position(|&c| c == Some(k)).map(|j| (k, j)));
        let blank = |cells: &[String]| cells.iter().all(|f| f.trim().is_empty());
        if key.is_none() {
            while lines.len() > n + 1 && lines.last().is_some_and(|l| blank(l)) {
                lines.pop();
            }
            let m = lines.len() - 1;
            if m < n || m > n && !g.can_add() {
                p.problems.clear();
                p.refused = Some(trf(
                    "The pasted table has {} rows but this table has {}, so nothing was pasted. To paste from the selected cell down, leave out the headings",
                    &[&m, &n],
                ));
                return p;
            }
        }
        let mut added = 0;
        let mut seen = Vec::new();
        for (i, cells) in lines.iter().enumerate().skip(1) {
            let line = i + 1;
            // 空の行は飛ばす（1 列だけの字では、表にある行の空の値）
            if blank(cells) && (key.is_some() || cells.len() > 1 || i > n) {
                continue;
            }
            let r = match key {
                Some((k, j)) => {
                    let name = cells.get(j).map_or("", |s| s.trim());
                    let hits: Vec<usize> =
                        (0..n).filter(|&r| g.text(r, k).trim() == name).collect();
                    match hits.as_slice() {
                        _ if name.is_empty() => {
                            p.problems.push(no_row(line, "", tr("The row has no name")));
                            continue;
                        }
                        [r] if seen.contains(r) => {
                            p.problems.push(no_row(
                                line,
                                name,
                                tr("This row appears more than once"),
                            ));
                            continue;
                        }
                        [r] => {
                            seen.push(*r);
                            *r
                        }
                        [] if g.can_add() => {
                            added += 1;
                            let r = n + added - 1;
                            p.writes.push((r, k, name.to_string()));
                            r
                        }
                        [] => {
                            p.problems
                                .push(no_row(line, name, tr("No row of this name")));
                            continue;
                        }
                        _ => {
                            p.problems.push(no_row(
                                line,
                                name,
                                tr("Two or more rows have this name"),
                            ));
                            continue;
                        }
                    }
                }
                None if i > n => {
                    added += 1;
                    n + added - 1
                }
                None => i - 1,
            };
            for (j, f) in cells.iter().enumerate() {
                let Some(c) = map.get(j).copied().flatten() else {
                    continue;
                };
                if key.is_some_and(|(k, _)| k == c) {
                    continue;
                }
                put(&mut p, line, r, c, f);
            }
        }
        return p;
    }
    // 見出しなし: 選んだ範囲の左上から右下へ
    let (r0, c0) = sel
        .as_ref()
        .map_or(at, |(rs, cs)| (*rs.start(), *cs.start()));
    for (i, cells) in lines.iter().enumerate() {
        let r = r0 + i;
        if r >= n && !g.can_add() {
            p.problems
                .push(no_row(i + 1, "", tr("Rows cannot be added to this table")));
            continue;
        }
        for (j, f) in cells.iter().enumerate() {
            let c = c0 + j;
            if c >= g.cols() {
                break;
            }
            put(&mut p, i + 1, r, c, f);
        }
    }
    p
}

#[cfg(test)]
#[path = "table_io_tests.rs"]
mod tests;
