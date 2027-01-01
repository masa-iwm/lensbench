//! 解析の結果（JSON）を表にして、テキスト（タブ区切り）・CSV で写す・保存する。
//!
//! 表の作り方（どの解析にも同じ規則）:
//! - オブジェクトの数・文字列などの値 → その階層の「項目・値」の表
//! - 同じ長さの数の並びが 2 つ以上あるオブジェクト（MTF の freqs・tangential・sagittal など）→ 並びの番号ごとに 1 行。
//!   同じオブジェクトの数・文字列の値は各行に繰り返す
//! - オブジェクトの並び（視野ごとのスポットなど）→ 1 つの表に（各オブジェクトを上の規則で行にして縦に積む。数の少ない
//!   中のオブジェクト（`front_center.position`）と、どの行も同じ形の小さい行列（回転・複素数の組）は列に広げる）
//! - 同じ鍵の小さいオブジェクトが並ぶ所（基点の焦点・主点・節点など）→ 1 つの表に（1 つを 1 行、最初の列が名前）
//! - 数の格子（長さのそろった並びの並び）→ 1 つの表に
//! - さらに中の並び・オブジェクトは、名前をつないだ別の表

use crate::notices::RESULT_NOTES;
use serde_json::{Map, Value};

/// 表 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// 結果の中の場所（例 `mtf`、`spot`、空は一番上）
    pub name: String,
    pub cols: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// 行の意味
    pub kind: Kind,
}

/// 表の行の意味（画面での見せ方に使う）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 1 行が 1 つの項目（列は key・value）
    Pairs,
    /// 1 つのオブジェクトの値（1 行だけ）
    One,
    /// 並びの要素ごと・番号ごとの行
    Rows,
    /// 同じ鍵のオブジェクトを 1 行ずつ（最初の列が鍵の名前）
    Named,
    /// 数の格子
    Grid,
}

/// 表の 1 つの欄。数だった値と、数に読める文字（品番 `0123` など）を分けて持つ（画面で丸めるのは数だけ）
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Cell {
    /// 値が無い
    #[default]
    Empty,
    Flag(bool),
    /// 数（丸めない文字）
    Num(String),
    Text(String),
}

impl Cell {
    /// 写す・保存する文字
    pub fn as_str(&self) -> &str {
        match self {
            Cell::Empty => "",
            Cell::Flag(true) => "true",
            Cell::Flag(false) => "false",
            Cell::Num(t) | Cell::Text(t) => t,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }
}

impl PartialEq<&str> for Cell {
    fn eq(&self, o: &&str) -> bool {
        self.as_str() == *o
    }
}

/// 値を 1 つの欄に（数は丸めない）
fn cell(v: &Value) -> Option<Cell> {
    match v {
        Value::Null => Some(Cell::Empty),
        Value::Bool(b) => Some(Cell::Flag(*b)),
        Value::Number(n) => Some(Cell::Num(n.to_string())),
        Value::String(s) => Some(Cell::Text(s.clone())),
        _ => None,
    }
}

fn is_nums(v: &Value) -> Option<usize> {
    let a = v.as_array()?;
    (!a.is_empty() && a.iter().all(|x| x.is_number() || x.is_null())).then_some(a.len())
}

/// 文字などの並び（要素のガラス、状態の名前など）は 1 つの欄に並べる
fn joined(v: &Value) -> Option<Cell> {
    let a = v.as_array().filter(|a| !a.is_empty())?;
    let parts = a.iter().map(cell).collect::<Option<Vec<Cell>>>()?;
    let t: Vec<&str> = parts.iter().map(Cell::as_str).collect();
    Some(Cell::Text(t.join(", ")))
}

/// 短い数の並び（座標など）は列に広げる長さの上限
const SHORT: usize = 4;

/// 向き・位置のベクトル（x, y, z）の鍵。長さがそろっていても、番号ごとの行にせず列に広げる
const VECTORS: [&str; 11] = [
    "rotation", "vertex", "tilt", "center", "axis", "xyz", "k_in", "k_out", "normal", "s_out",
    "p_out",
];

/// 点の並びの鍵（光線・断面）。点の数が少なくても列に広げない
const POINTS: [&str; 2] = ["pts", "points"];

/// 列に広げる小さい行列の要素の数の上限（3×3 の回転）
const SMALL: usize = 9;

/// 列に広げる、中のオブジェクトの鍵の数の上限
const FEW: usize = 4;

/// 長さのそろった数の並びの並びなら、その（行, 列）
fn matrix(v: &Value) -> Option<(usize, usize)> {
    let a = v.as_array()?;
    let m = is_nums(a.first()?)?;
    a.iter()
        .all(|r| is_nums(r) == Some(m))
        .then_some((a.len(), m))
}

/// どの値も 1 つの欄に入る、鍵の少ないオブジェクト
fn small_object(v: &Value) -> Option<&Map<String, Value>> {
    v.as_object()
        .filter(|o| !o.is_empty() && o.len() <= FEW && o.values().all(|x| cell(x).is_some()))
}

/// 並び a のどの要素でも同じ形の、列に広げる小さい行列の鍵
fn spread_keys(a: &[Value]) -> Vec<&str> {
    let Some(first) = a.first().and_then(Value::as_object) else {
        return Vec::new();
    };
    first
        .iter()
        .filter(|(k, _)| !POINTS.contains(&k.as_str()))
        .filter_map(|(k, v)| Some((k.as_str(), matrix(v)?)))
        .filter(|&(k, m)| m.0 * m.1 <= SMALL && a.iter().all(|x| matrix(&x[k]) == Some(m)))
        .map(|x| x.0)
        .collect()
}

/// 点の並び: どれも同じ長さ（SHORT 以下）の数の並びなら、その長さ
fn points(a: &[Value]) -> Option<usize> {
    let m = is_nums(a.first()?)?;
    (m <= SHORT && a.iter().all(|p| is_nums(p) == Some(m))).then_some(m)
}

/// オブジェクトを行に。返すのは（列、行、並びの番号ごとの行か、表にしなかった中身）。
/// - 数・文字列の値 → 列
/// - 長さ n > SHORT の数の並び（か、n > 2 で同じ長さが 3 つ以上: MTF の freqs・T・S）→ 番号ごとの行（一番数の多い長さ）
/// - ほかの短い数の並び（座標など）→ `名前[1]`・`名前[2]` … の列
/// - 文字の並び → 1 つの欄。ただし番号ごとの行に繰り返すことになるものと注意の文（[`RESULT_NOTES`]）は別の表に残す
/// - 並びの要素（spread が Some）なら、数の少ない中のオブジェクトと spread の行列も列に
#[allow(clippy::type_complexity)]
fn object_rows(
    o: &Map<String, Value>,
    spread: Option<&[&str]>,
) -> (Vec<String>, Vec<Vec<Cell>>, bool, Vec<(String, Value)>) {
    let mut lens: Vec<(usize, usize)> = Vec::new(); // (長さ, 数)
    let series = o.iter().filter(|(k, _)| !VECTORS.contains(&k.as_str()));
    for (_, v) in series {
        if let Some(n) = is_nums(v) {
            match lens.iter_mut().find(|x| x.0 == n) {
                Some(x) => x.1 += 1,
                None => lens.push((n, 1)),
            }
        }
    }
    let n = lens
        .iter()
        .filter(|x| x.0 > SHORT || (x.0 > 2 && x.1 >= 3))
        .max_by_key(|x| (x.1, x.0))
        .map(|x| x.0);
    let apart = |k: &str| spread.is_none() && (n.is_some() || RESULT_NOTES.contains(&k));
    let mut cols = Vec::new();
    let mut base = Vec::new();
    // 番号ごとの行に繰り返す、中のオブジェクトの値（MTF のカットオフ）は並びの後ろに（前に置くと、どの行も同じ値が先頭に並ぶ）
    let (mut tail, mut tail_vals) = (Vec::new(), Vec::new());
    let mut arrs: Vec<(&String, &Vec<Value>)> = Vec::new();
    let mut rest = Vec::new();
    for (k, v) in o {
        if let Some(c) = cell(v) {
            cols.push(k.clone());
            base.push(c);
        } else if n.is_some() && is_nums(v) == n && !VECTORS.contains(&k.as_str()) {
            arrs.extend(v.as_array().map(|a| (k, a)));
        } else if is_nums(v)
            .is_some_and(|m| m <= SHORT || m <= SMALL && VECTORS.contains(&k.as_str()))
        {
            let a = v.as_array().map_or(&[][..], Vec::as_slice);
            for (i, x) in a.iter().enumerate() {
                // 9 個の並びは 3×3 の回転（行ごと）
                cols.push(match a.len() {
                    SMALL => format!("{k}[{}][{}]", i / 3 + 1, i % 3 + 1),
                    _ => format!("{k}[{}]", i + 1),
                });
                base.push(cell(x).unwrap_or_default());
            }
        } else if let (Some(_), Some(m)) = (spread, small_object(v)) {
            let (to, vals) = match n {
                Some(_) => (&mut tail, &mut tail_vals),
                None => (&mut cols, &mut base),
            };
            for (kk, x) in m {
                to.push(format!("{k}.{kk}"));
                vals.push(cell(x).unwrap_or_default());
            }
        } else if spread.is_some_and(|s| s.contains(&k.as_str())) {
            for (i, r) in v.as_array().into_iter().flatten().enumerate() {
                for (j, x) in r.as_array().into_iter().flatten().enumerate() {
                    cols.push(format!("{k}[{}][{}]", i + 1, j + 1));
                    base.push(cell(x).unwrap_or_default());
                }
            }
        } else if let (None, Some(c), false) = (is_nums(v), joined(v), apart(k)) {
            cols.push(k.clone());
            base.push(c);
        } else {
            rest.push((k.clone(), v.clone()));
        }
    }
    cols.extend(arrs.iter().map(|x| x.0.clone()));
    cols.append(&mut tail);
    let rows = match n {
        Some(n) => (0..n)
            .map(|i| {
                let mut r = base.clone();
                r.extend(arrs.iter().map(|(_, a)| cell(&a[i]).unwrap_or_default()));
                r.extend(tail_vals.iter().cloned());
                r
            })
            .collect(),
        None if !base.is_empty() => vec![base],
        None => Vec::new(),
    };
    (cols, rows, n.is_some(), rest)
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else {
        format!("{a}.{b}")
    }
}

fn walk(name: &str, v: &Value, top: bool, out: &mut Vec<Table>) {
    match v {
        Value::Object(o) => {
            let (cols, rows, series, rest) = object_rows(o, None);
            if !rows.is_empty() {
                if series || !top {
                    out.push(Table {
                        name: name.to_string(),
                        cols,
                        rows,
                        kind: if series { Kind::Rows } else { Kind::One },
                    });
                } else {
                    // 一番上の値は「項目・値」の表に
                    out.push(Table {
                        name: name.to_string(),
                        cols: vec!["key".into(), "value".into()],
                        rows: cols
                            .into_iter()
                            .zip(rows.into_iter().next().unwrap_or_default())
                            .map(|(k, v)| vec![Cell::Text(k), v])
                            .collect(),
                        kind: Kind::Pairs,
                    });
                }
            }
            let mut rest = &rest[..];
            while let Some((k, x)) = rest.first() {
                let n = same_objects(rest);
                if n >= 2 {
                    out.push(named(name, &rest[..n]));
                    rest = &rest[n..];
                } else {
                    walk(&join(name, k), x, false, out);
                    rest = &rest[1..];
                }
            }
        }
        Value::Array(a) if a.iter().all(|x| x.is_object()) && !a.is_empty() => {
            let mut cols: Vec<String> = Vec::new();
            let mut parts = Vec::new();
            let mut rests = Vec::new();
            let spread = spread_keys(a);
            for x in a.iter().filter_map(Value::as_object) {
                let (c, r, _, rest) = object_rows(x, Some(&spread));
                for k in &c {
                    if !cols.contains(k) {
                        cols.push(k.clone());
                    }
                }
                parts.push((c, r));
                rests.push(rest);
            }
            let mut rows = Vec::new();
            for (c, r) in parts {
                for row in r {
                    rows.push(
                        cols.iter()
                            .map(|k| {
                                c.iter()
                                    .position(|x| x == k)
                                    .map(|i| row[i].clone())
                                    .unwrap_or_default()
                            })
                            .collect(),
                    );
                }
            }
            if !rows.is_empty() {
                out.push(Table {
                    name: name.to_string(),
                    cols,
                    rows,
                    kind: Kind::Rows,
                });
            }
            for (i, rest) in rests.into_iter().enumerate() {
                for (k, x) in rest {
                    walk(&join(&format!("{name}[{}]", i + 1), &k), &x, false, out);
                }
            }
        }
        Value::Array(a) => {
            if joined(v).is_some() {
                out.push(Table {
                    name: name.to_string(),
                    cols: vec![name.rsplit('.').next().unwrap_or(name).to_string()],
                    rows: a
                        .iter()
                        .map(|x| vec![cell(x).unwrap_or_default()])
                        .collect(),
                    kind: Kind::Rows,
                });
            } else if let Some((_, m)) = matrix(v) {
                // 点の並び（[x, y] など）と数の格子（波面・感度の行列など）は 1 つの表に、1 つ目の番号ごとに 1 行
                let last = name.rsplit('.').next().unwrap_or(name);
                out.push(Table {
                    name: name.to_string(),
                    cols: (1..=m).map(|i| format!("{last}[{i}]")).collect(),
                    rows: a
                        .iter()
                        .map(|p| {
                            p.as_array()
                                .into_iter()
                                .flatten()
                                .map(|x| cell(x).unwrap_or_default())
                                .collect()
                        })
                        .collect(),
                    kind: if points(a).is_some() {
                        Kind::Rows
                    } else {
                        Kind::Grid
                    },
                });
            } else {
                for (i, x) in a.iter().enumerate() {
                    walk(&format!("{name}[{}]", i + 1), x, false, out);
                }
            }
        }
        // ほかの並びと混ざった値 1 つ
        _ => {
            if let Some(c) = cell(v).filter(|c| !c.is_empty()) {
                out.push(Table {
                    name: name.to_string(),
                    cols: vec![name.rsplit('.').next().unwrap_or(name).to_string()],
                    rows: vec![vec![c]],
                    kind: Kind::Rows,
                });
            }
        }
    }
}

/// rest の頭から、同じ鍵の小さいオブジェクトが続く数
fn same_objects(rest: &[(String, Value)]) -> usize {
    let Some(first) = rest.first().and_then(|x| small_object(&x.1)) else {
        return 0;
    };
    rest.iter()
        .take_while(|x| small_object(&x.1).is_some_and(|o| o.keys().eq(first.keys())))
        .count()
}

/// 同じ鍵の小さいオブジェクトの並び x を、1 つを 1 行にした表に（最初の列が鍵の名前）
fn named(name: &str, x: &[(String, Value)]) -> Table {
    let keys = x.first().and_then(|x| x.1.as_object());
    let row = |(k, v): &(String, Value)| {
        let vals = v.as_object().into_iter().flat_map(|o| o.values());
        std::iter::once(Cell::Text(k.clone()))
            .chain(vals.map(|v| cell(v).unwrap_or_default()))
            .collect()
    };
    Table {
        name: name.to_string(),
        cols: std::iter::once("key".to_string())
            .chain(keys.into_iter().flat_map(|o| o.keys().cloned()))
            .collect(),
        rows: x.iter().map(row).collect(),
        kind: Kind::Named,
    }
}

/// 結果を表に
pub fn tables(v: &Value) -> Vec<Table> {
    let mut out = Vec::new();
    walk("", v, true, &mut out);
    out
}

/// 表を区切りの文字 sep で（CSV は ','、テキストは '\t'）。表が 2 つ以上なら、表ごとに `# 名前` の行と空行
pub fn delimited(ts: &[Table], sep: char) -> String {
    let q = |s: &str| -> String {
        if s.contains(sep) || s.contains('"') || s.contains('\n') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = String::new();
    let many = ts.len() > 1;
    for (i, t) in ts.iter().enumerate() {
        if many {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format!(
                "# {}\n",
                if t.name.is_empty() { "-" } else { &t.name }
            ));
        }
        let line = |r: Vec<&str>| {
            let r: Vec<String> = r.into_iter().map(q).collect();
            r.join(&sep.to_string())
        };
        out.push_str(&line(t.cols.iter().map(String::as_str).collect()));
        out.push('\n');
        for r in &t.rows {
            out.push_str(&line(r.iter().map(Cell::as_str).collect()));
            out.push('\n');
        }
    }
    out
}
