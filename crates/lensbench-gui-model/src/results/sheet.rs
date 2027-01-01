//! 解析の結果を画面で見せる表: 表の分け方は写し・CSV と同じ [`super::tables`]、名前と単位は [`super::labels`]。数を丸め、
//! 空の列と注意の文を省き、並べ替えの順を決める（描くのは使う側）

use super::labels::Units;
use super::tables::{delimited, tables, Cell, Kind, Table};
use crate::notices::{result_notes, RESULT_NOTES};
use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::table_io::{write, Sep};
use serde_json::Value;

/// 一度に出す表の数の上限（超えた分は数だけ示す）
pub const MAX_TABLES: usize = 40;
/// 表の列の数の上限（超えた分は数だけ示す。コピー・保存には全部入る）
const MAX_COLS: usize = 60;
/// 画面に出す JSON の字の数（バイト）の上限（全文は写し・保存で）
const MAX_JSON: usize = 200_000;

/// 見せる表 1 つ
pub struct Sheet {
    pub title: String,
    pub cols: Vec<Col>,
    /// 行（項目と値の表は、名前・値・元の鍵）
    pub rows: Vec<Vec<Cell>>,
    /// 行ごとの倍率（行ごとに名前と単位が違う表。空なら列の倍率だけ）
    scale: Vec<f64>,
    /// 項目と値の 2 列（見出しを出さない）
    pub pairs: bool,
    /// 上限を超えて出さない列の数
    pub cut: usize,
}

/// 表の列
pub struct Col {
    /// 見出し（単位つき）
    pub name: String,
    /// 値の倍率
    k: f64,
    /// 元の鍵
    pub key: String,
}

/// 列 key の値を画面の言葉に（部品表の種類と出所。ほかはそのまま）
fn worded(cmd: &str, key: &str, x: Cell) -> Cell {
    use lensbench_core::i18n::tr;
    use lensbench_project::bom::{kind_label, Origin};
    let t = match (cmd, key, &x) {
        ("bom", "kind", Cell::Text(t)) => tr(kind_label(t)),
        ("bom", "origin", Cell::Text(t)) => match t.as_str() {
            "catalog" => tr(Origin::Catalog.label()),
            _ => tr(Origin::Custom.label()),
        },
        _ => return x,
    };
    Cell::Text(t.to_string())
}

/// 並べ替え: 列の番号と、逆順か
pub type Sort = Option<(usize, bool)>;

/// 値の文字（数だった値だけを丸めて倍率を掛け、計算の丸めの残り（単位を持つ値の 1e-12 より小さいもの）は 0 に。
/// 数に読める文字（品番など）はそのまま）
pub fn shown(cell: &Cell, k: f64) -> String {
    match cell {
        Cell::Empty => "—".into(),
        Cell::Flag(true) => tr("yes").into(),
        Cell::Flag(false) => tr("no").into(),
        Cell::Text(t) if t.is_empty() => "—".into(),
        Cell::Text(t) => t.clone(),
        Cell::Num(t) => match t.parse::<f64>() {
            Ok(x) if k != 1.0 && x.abs() < 1e-12 => fmt_num(0.0),
            Ok(x) => fmt_num(x * k),
            Err(_) => t.clone(),
        },
    }
}

/// 並べ替えの順: 数（大きさの順）→ 文字（字の順）→ 空。種類を先に分けるので、混ざった列でも順序が矛盾しない
pub fn order((a, ka): (&Cell, f64), (b, kb): (&Cell, f64)) -> std::cmp::Ordering {
    let num = |c: &Cell, k: f64| match c {
        Cell::Num(t) => t.parse::<f64>().ok().map(|x| x * k),
        _ => None,
    };
    match (num(a, ka), num(b, kb)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => (a.is_empty(), a.as_str()).cmp(&(b.is_empty(), b.as_str())),
    }
}

impl Sheet {
    /// 表 t を、名前と単位 u で
    fn new(t: Table, u: &Units, max_cols: usize) -> Sheet {
        let title = u.title(&t.name);
        match t.kind {
            Kind::Pairs | Kind::One => {
                let items: Vec<(String, Cell)> = match t.kind {
                    Kind::Pairs => (t.rows.into_iter())
                        .filter_map(|r| <[Cell; 2]>::try_from(r).ok())
                        .map(|[k, v]| (k.as_str().to_string(), v))
                        .collect(),
                    _ => t
                        .cols
                        .into_iter()
                        .zip(t.rows.into_iter().flatten())
                        .collect(),
                };
                // 単位は名前に添えて出す
                let (rows, scale) = (items.into_iter().filter(|x| x.0 != "unit"))
                    .map(|(key, v)| {
                        let (name, k) = u.column(&key);
                        (vec![Cell::Text(name), v, Cell::Text(key)], k)
                    })
                    .unzip();
                Sheet {
                    title,
                    cols: Vec::new(),
                    rows,
                    scale,
                    pairs: true,
                    cut: 0,
                }
            }
            Kind::Named => {
                let (rows, scale) = (t.rows.into_iter())
                    .map(|mut r| {
                        let (name, k) = u.column(r[0].as_str());
                        r[0] = Cell::Text(name);
                        (r, k)
                    })
                    .unzip();
                Sheet {
                    title,
                    rows,
                    scale,
                    cols: (t.cols.into_iter().enumerate())
                        .map(|(i, key)| Col {
                            name: match i {
                                0 => String::new(),
                                _ => u.column(&key).0,
                            },
                            k: 1.0,
                            key,
                        })
                        .collect(),
                    pairs: false,
                    cut: 0,
                }
            }
            Kind::Rows | Kind::Grid => {
                // どの行でも空の列（書いていない価格・メモなど）は出さない
                let used: Vec<usize> = (0..t.cols.len())
                    .filter(|&c| t.cols[c] != "unit" && t.rows.iter().any(|r| !r[c].is_empty()))
                    .collect();
                let keep = &used[..used.len().min(max_cols)];
                Sheet {
                    title,
                    cols: (keep.iter())
                        .map(|&c| {
                            let key = t.cols[c].clone();
                            let (name, k) = u.column(&key);
                            Col { name, k, key }
                        })
                        .collect(),
                    rows: (t.rows.into_iter())
                        .map(|mut r| {
                            let take =
                                |&c: &usize| worded(u.cmd, &t.cols[c], std::mem::take(&mut r[c]));
                            keep.iter().map(take).collect()
                        })
                        .collect(),
                    scale: Vec::new(),
                    pairs: false,
                    cut: used.len() - keep.len(),
                }
            }
        }
    }
}

impl Sheet {
    /// 行 r・列 c の倍率
    fn k(&self, r: usize, c: usize) -> f64 {
        self.scale
            .get(r)
            .or(self.cols.get(c).map(|x| &x.k))
            .copied()
            .unwrap_or(1.0)
    }

    /// 行 r・列 c の画面の文字
    pub fn text(&self, r: usize, c: usize) -> String {
        shown(&self.rows[r][c], self.k(r, c))
    }

    /// 並べ替え sort で上から出す行の番号
    pub fn order(&self, sort: Sort) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.rows.len()).collect();
        if let Some((c, desc)) = sort.filter(|x| x.0 < self.cols.len()) {
            v.sort_by(|&a, &b| {
                let at = |r: usize| (&self.rows[r][c], self.k(r, c));
                let o = order(at(a), at(b));
                if desc {
                    o.reverse()
                } else {
                    o
                }
            });
        }
        v
    }

    /// 上限を超えて出さない列があれば、その断り
    pub fn cut_note(&self) -> Option<String> {
        (self.cut > 0).then(|| trf("{} more columns (Copy and Save have all)", &[&self.cut]))
    }
}

/// 列 c の見出しを押した後の並べ替え（小さい順 → 大きい順 → 元の順）
pub fn next_sort(now: Sort, c: usize) -> Sort {
    match now {
        Some((x, false)) if x == c => Some((c, true)),
        Some((x, true)) if x == c => None,
        _ => Some((c, false)),
    }
}

/// 列 c の見出しに添える、並べ替えの向きの印
pub fn sort_mark(now: Sort, c: usize) -> &'static str {
    match now {
        Some((x, false)) if x == c => " ▲",
        Some((x, true)) if x == c => " ▼",
        _ => "",
    }
}

/// 結果を見せる表の並び
pub struct Sheets {
    pub sheets: Vec<Sheet>,
    /// 上限で切る前の表の数
    pub total: usize,
}

impl Sheets {
    /// 解析 cmd の結果 v を見せる表に
    pub fn new(cmd: &str, v: &Value) -> Sheets {
        Sheets::up_to(cmd, v, (MAX_TABLES, MAX_COLS))
    }

    /// 上限で切らずに全部を（印刷）
    pub fn all(cmd: &str, v: &Value) -> Sheets {
        Sheets::up_to(cmd, v, (usize::MAX, usize::MAX))
    }

    fn up_to(cmd: &str, v: &Value, (tables_max, cols_max): (usize, usize)) -> Sheets {
        let u = Units {
            cmd,
            unit: v["unit"].as_str(),
            with: v["compare"]["with"].as_str(),
        };
        let mut t = tables(v);
        // 注意の文は表に出さない（使う側が印や注意の行で見せる）
        t.retain(|t| t.name != "compare" && !RESULT_NOTES.contains(&t.name.as_str()));
        let total = t.len();
        t.truncate(tables_max);
        let s = t.into_iter().map(|t| Sheet::new(t, &u, cols_max));
        Sheets {
            sheets: s.filter(|s| !s.rows.is_empty()).collect(),
            total,
        }
    }

    /// 上限を超えて出さない表があれば、その断り
    pub fn cut_note(&self) -> Option<String> {
        (self.total > MAX_TABLES).then(|| {
            trf(
                "The first {} of {} tables (Copy and Save have all)",
                &[&MAX_TABLES, &self.total],
            )
        })
    }
}

/// 解析 cmd の結果 v を、区切りの文字 sep の字で（CSV とタブ区切り）。部品表は人に渡す表なので、画面と同じ見出しと値の表
/// 1 つに、合計と注意（合計に入れていない品など）を続ける。ほかは [`delimited`]（鍵の名前と丸めない数）
pub fn spreadsheet(cmd: &str, v: &Value, sep: Sep) -> String {
    if cmd != "bom" || v["compare"].is_object() {
        return delimited(&tables(v), sep.ch());
    }
    let u = Units {
        cmd,
        unit: None,
        with: None,
    };
    let text = |s: &Sheet, r: usize, c: usize| match &s.rows[r][c] {
        x if x.is_empty() => String::new(),
        _ => s.text(r, c),
    };
    let mut parts = Vec::new();
    let mut totals = Vec::new();
    for t in tables(v) {
        match t.name.as_str() {
            "rows" => {
                let s = Sheet::new(t, &u, usize::MAX);
                parts.push(s.cols.iter().map(|c| c.name.clone()).collect());
                let line = |r| (0..s.cols.len()).map(|c| text(&s, r, c)).collect();
                parts.extend((0..s.rows.len()).map(line));
            }
            "" => {
                let s = Sheet::new(t, &u, usize::MAX);
                let keep = (0..s.rows.len()).filter(|&r| s.rows[r][2].as_str() != "by");
                // 状態を分けない表の「状態」のように、値の無い行は出さない
                let rows = keep.map(|r| vec![text(&s, r, 0), text(&s, r, 1)]);
                totals.extend(rows.filter(|r| !r[1].is_empty()));
            }
            _ => {}
        }
    }
    for p in v["total_price"].as_array().into_iter().flatten() {
        let amount = p["amount"].as_f64().map(fmt_num).unwrap_or_default();
        let currency = p["currency"].as_str().unwrap_or_default().to_string();
        totals.push(vec![u.title("total_price"), amount, currency]);
    }
    if !totals.is_empty() {
        parts.push(vec![String::new()]);
        parts.append(&mut totals);
    }
    let notes = result_notes(v, &[]);
    if !notes.is_empty() {
        parts.push(vec![String::new()]);
        parts.extend((notes.into_iter()).map(|n| vec![lensbench_core::i18n::tr(n)]));
    }
    write(&parts, sep) + "\n"
}

/// [`spreadsheet`] の、ファイルに保存する CSV（部品表は、表計算が UTF-8 と読むよう頭に BOM を置く）
pub fn csv_file(cmd: &str, v: &Value) -> String {
    let t = spreadsheet(cmd, v, Sep::Comma);
    match cmd {
        "bom" => format!("\u{feff}{t}"),
        _ => t,
    }
}

/// 画面に出す JSON の字（大きい結果は頭だけ。全文は写し・保存で）
pub fn json_text(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).unwrap_or_default();
    if s.len() > MAX_JSON {
        s.truncate(s.floor_char_boundary(MAX_JSON));
        s.push('\n');
        s.push_str(&trf(
            "… (truncated at {} characters; use Copy or Save for the full text)",
            &[&MAX_JSON],
        ));
    }
    s
}
