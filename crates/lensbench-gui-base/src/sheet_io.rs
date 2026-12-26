//! 表（[`super::Sheet`]）のコピーと貼り付け。字の読み書きと貼る段取りは [`crate::table_io`]、ここは表をその形に見せる所と、
//! 何を写すか・いつ書くかの決まり

use std::ops::RangeInclusive;

use super::{Cell, Kind, Sheet};
use crate::i18n::{tr, trf};
use crate::table_io::{self, Grid, Plan, Sep};

/// 選んだ四角の範囲（行, 列）
pub type Range = (RangeInclusive<usize>, RangeInclusive<usize>);

/// 表の部品を行き来の形に
struct G<'a>(&'a dyn Sheet);

impl Grid for G<'_> {
    fn rows(&self) -> usize {
        self.0.rows()
    }
    fn cols(&self) -> usize {
        self.0.cols()
    }
    fn col_name(&self, c: usize) -> String {
        self.0.col_name(c)
    }
    fn text(&self, r: usize, c: usize) -> String {
        self.0.cell(r, c).text
    }
    fn check(&self, r: usize, c: usize, text: &str) -> Result<String, String> {
        if let Some(why) = self.0.cell(r, c).ro {
            return Err(if why.is_empty() {
                tr("This cell cannot be changed").into()
            } else {
                why
            });
        }
        self.0.check(r, c, text)
    }
    fn key_col(&self) -> Option<usize> {
        self.0.key_col()
    }
    fn can_add(&self) -> bool {
        self.0.can_insert()
    }
    fn locked(&self, r: usize, c: usize) -> bool {
        self.0.cell(r, c).ro.is_some()
    }
}

/// セルの種類で見た値の確かめ（[`Sheet::check`] の既定）。書く字（真偽は `true`・`false` に）か理由
pub fn kind_check(cell: &Cell, text: &str) -> Result<String, String> {
    let t = text.trim();
    match &cell.kind {
        Kind::Num { .. } if t.is_empty() => Ok(t.into()),
        Kind::Num { int } => match t.parse::<f64>() {
            Ok(x) if *int && (x < 0.0 || x.fract() != 0.0) => {
                Err(trf("{} must be a whole number 0 or more", &[&t]))
            }
            Ok(_) => Ok(t.into()),
            Err(_) => Err(trf("{} is not a number", &[&t])),
        },
        Kind::Bool => match t.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok("true".into()),
            "false" | "0" => Ok("false".into()),
            _ => Err(trf("{} is not one of {}", &[&t, &"true, false"])),
        },
        Kind::List { items, free: false } if !t.is_empty() => items
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(t))
            .map(|(k, _)| k.clone())
            .ok_or_else(|| tr("Not one of the choices").to_string()),
        _ => Ok(t.into()),
    }
}

/// 選んだ範囲を写す字（タブ区切り）。2 つ以上のセルで表まるごとなら [`copy_all`] と同じ。表の外の行なら None
pub fn copy(sh: &dyn Sheet, (rows, cols): Range) -> Option<String> {
    if *rows.end() >= sh.rows() {
        return None;
    }
    let one = rows.start() == rows.end() && cols.start() == cols.end();
    let whole = *rows.start() == 0
        && *rows.end() + 1 == sh.rows()
        && *cols.start() == 0
        && *cols.end() + 1 >= sh.cols();
    if whole && !one {
        return Some(copy_all(sh));
    }
    Some(table_io::copy(&G(sh), rows, cols, false, Sep::Tab))
}

/// 表まるごとを見出しつきで写す字（タブ区切り。行か列の無い表は空）。表計算で直して貼り戻すと、行と列を名前で合わせる
pub fn copy_all(sh: &dyn Sheet) -> String {
    let (n, m) = (sh.rows(), sh.cols());
    if n == 0 || m == 0 {
        return String::new();
    }
    table_io::copy(&G(sh), 0..=n - 1, 0..=m - 1, true, Sep::Tab)
}

/// 表まるごとを CSV のファイルの中身に
pub fn csv_file(sh: &dyn Sheet) -> String {
    table_io::csv_file(&G(sh))
}

/// text をセル at（2 つ以上のセルを選んでいれば、その範囲 sel）に貼るときの段取り
pub fn paste_plan(sh: &dyn Sheet, text: &str, at: (usize, usize), sel: Option<Range>) -> Plan {
    table_io::plan(&G(sh), text, at, sel)
}

/// 貼り付けの答え
#[derive(Debug, Clone)]
pub enum Pasted {
    /// 書くセル（行, 列, 字）。[`super::write_cells`] で書く
    Write(Vec<(usize, usize, String)>),
    /// 書けない値がある: 一覧を見せて、残りを書くかを聞く
    Ask(Pending),
    /// どの行の値か決められないので、何も書かない（理由）
    Refused(String),
}

/// 確かめを待っている貼り付け
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    text: String,
    at: (usize, usize),
    sel: Option<Range>,
    pub plan: Plan,
}

/// 貼り付け: 段取りを作り、書けない値が無ければそのまま書く
pub fn paste(sh: &dyn Sheet, text: String, at: (usize, usize), sel: Option<Range>) -> Pasted {
    let mut plan = paste_plan(sh, &text, at, sel.clone());
    if let Some(why) = plan.refused.take() {
        return Pasted::Refused(why);
    }
    if plan.problems.is_empty() {
        return Pasted::Write(plan.writes);
    }
    Pasted::Ask(Pending {
        text,
        at,
        sel,
        plan,
    })
}

impl Pending {
    /// 一覧を出している間のキーの答え: Esc は何も書かない（Some(false)）、Enter は残りを書く（Some(true)。書ける値が無ければ
    /// 答えない）
    pub fn answer(&self, enter: bool, esc: bool) -> Option<bool> {
        if esc {
            return Some(false);
        }
        (enter && !self.plan.writes.is_empty()).then_some(true)
    }

    /// 残りを書くと決めた: 今の表で段取りを作り直す（待つ間に元に戻す・ほかの編集で行が変わっても、違う行に
    /// 書かない）。書けない値が変わったら、もう一度聞く
    pub fn accept(mut self, sh: &dyn Sheet) -> Pasted {
        let mut plan = paste_plan(sh, &self.text, self.at, self.sel.clone());
        if let Some(why) = plan.refused.take() {
            return Pasted::Refused(why);
        }
        if plan.problems == self.plan.problems {
            return Pasted::Write(plan.writes);
        }
        self.plan = plan;
        Pasted::Ask(self)
    }
}

/// 表ごとの試験の確かめ: 表まるごとを見出しつきで写すと見出しつきと見え、貼り戻すと書くもの・一覧が 0 で、
/// 変えられるセルの写した字はどれもそのセルに書ける（[`Sheet::check`] が受ける）こと。違えば何が違うかの文
pub fn round_trip_check(sh: &dyn Sheet) -> Result<(), String> {
    let t = copy_all(sh);
    let p = paste_plan(sh, &t, (0, 0), None);
    if !p.by_name {
        return Err(format!("headings not recognised:\n{t}"));
    }
    if !p.writes.is_empty() || !p.problems.is_empty() || p.refused.is_some() {
        return Err(format!("{t}\n{p:?}"));
    }
    for r in 0..sh.rows() {
        for c in 0..sh.cols() {
            let cell = sh.cell(r, c);
            if cell.ro.is_none() && !cell.text.is_empty() {
                sh.check(r, c, &cell.text)
                    .map_err(|e| format!("({r}, {c}) {:?}: {e}", cell.text))?;
            }
        }
    }
    Ok(())
}
