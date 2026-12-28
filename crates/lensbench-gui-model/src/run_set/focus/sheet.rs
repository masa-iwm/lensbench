//! フォーカスカーブの、動かす量の表

use crate::run_set::names as pp;
use crate::run_set::refs::At;
use crate::run_set::zoom::zero_is_max;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_base::sheet::{Cell, Sheet};
use lensbench_project::{FocusVarRow as Row, Project};

/// 動かす量の表（名前・範囲・比）
pub struct VarSheet<'a> {
    pub vars: &'a mut Vec<Row>,
    pub sys: &'a pp::Sys,
    /// 空の範囲の意味を引く文書
    pub doc: Option<&'a Project>,
    pub names: Vec<(String, String)>,
}

impl Sheet for VarSheet<'_> {
    /// 量の名前で行を合わせる（表計算から貼り戻すとき）
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn rows(&self) -> usize {
        self.vars.len()
    }
    fn cols(&self) -> usize {
        4
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Name"), tr("Min"), tr("Max"), tr("Ratio")][col].into()
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            3 => tr("Moves by this multiple of the movement of the first value. Empty: solved separately").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [110.0, 64.0, 64.0, 64.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let v = &self.vars[row];
        let tied = !v.ratio.trim().is_empty();
        match col {
            0 => {
                let c = Cell::list(v.name.clone(), self.names.clone(), true)
                    .hint(tr("Choose a value"))
                    .tip(pp::param_desc(&v.name));
                pp::flagged(c, self.sys, At::Param, &v.name)
            }
            3 => Cell::num(v.ratio.clone()).hint(tr("Solved")),
            _ => {
                let (t, open) = match col {
                    1 => (&v.lo, "−∞"),
                    _ => (&v.hi, "∞"),
                };
                let zero = (self.doc).and_then(|d| zero_is_max(d, self.sys, &v.name));
                let why = tied.then(|| tr("Moves with the first value").to_string());
                (Cell::num(t.clone()).hint(if zero == Some(col == 2) { "0" } else { open })).ro(why)
            }
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        let v = &mut self.vars[row];
        if col > 0 {
            lensbench_gui_base::num::parse_num(t, &v.name)?;
        }
        *[&mut v.name, &mut v.lo, &mut v.hi, &mut v.ratio][col] = t.into();
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full { self.names.clone() } else { Vec::new() },
            true,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        self.vars.insert(at, Row::default());
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.vars.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.vars.swap(a, a + 1);
        true
    }
}
