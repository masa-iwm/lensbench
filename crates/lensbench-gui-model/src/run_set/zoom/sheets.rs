//! ズーム軌跡の表: 解く状態と目標、解く変数

use std::collections::BTreeMap;

use super::Cand;
use crate::run_set::names as pp;
use crate::run_set::refs::At;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};
use lensbench_project::{ZoomStateRow as StateRow, ZoomVarRow as VarRow};

/// 解く状態の表（使う・状態・目標）。行は選べる状態で決まる（足す・消すはしない）
pub struct StateSheet<'a> {
    pub states: &'a mut BTreeMap<String, StateRow>,
    pub cands: &'a [Cand],
}

impl Sheet for StateSheet<'_> {
    fn rows(&self) -> usize {
        self.cands.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Use"), tr("State"), tr("Target")][col].into()
    }
    fn width(&self, col: usize) -> f32 {
        [40.0, 110.0, 90.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let (is_cfg, name) = &self.cands[row];
        let st = self.states.get(name).cloned().unwrap_or_default();
        match col {
            0 => Cell::boolean(st.on),
            1 => Cell::text(if *is_cfg {
                trf("State {}", &[name])
            } else {
                name.clone()
            })
            .ro(Some(String::new())),
            _ => Cell::num(st.target)
                .hint(tr("No target"))
                .ro((!st.on).then(|| tr("This state is not used").to_string())),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let name = &self.cands[row].1;
        let t = text.trim();
        if col == 2 {
            lensbench_gui_base::num::parse_num(t, tr("Target"))?;
        }
        let st = self.states.entry(name.clone()).or_default();
        match col {
            0 => st.on = t == "true",
            2 => st.target = t.into(),
            _ => return Err(String::new()),
        }
        Ok(())
    }
    fn can_insert(&self) -> bool {
        false
    }
}

/// 解く変数の表
pub struct VarSheet<'a> {
    pub vars: &'a mut Vec<VarRow>,
    pub sys: &'a pp::Sys,
    /// 解き始めの値を引く文書
    pub doc: Option<&'a lensbench_project::Project>,
    pub names: Vec<(String, String)>,
}

impl Sheet for VarSheet<'_> {
    /// 変数の名前で行を合わせる（表計算から貼り戻すとき）
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn rows(&self) -> usize {
        self.vars.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Name"), tr("Min"), tr("Max")][col].into()
    }
    fn width(&self, col: usize) -> f32 {
        [110.0, 64.0, 64.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let v = &self.vars[row];
        match col {
            0 => {
                let c = Cell::list(v.name.clone(), self.names.clone(), true)
                    .hint(tr("Choose a value"))
                    .tip(match self.doc.and_then(|d| super::starts(d, &v.name)) {
                        Some(s) => format!("{}\n{s}", pp::param_desc(&v.name)),
                        None => pp::param_desc(&v.name),
                    });
                pp::flagged(c, self.sys, At::Param, &v.name)
            }
            _ => {
                let (t, open) = if col == 1 {
                    (&v.lo, "−∞")
                } else {
                    (&v.hi, "∞")
                };
                let zero = (self.doc).and_then(|d| super::zero_is_max(d, self.sys, &v.name));
                Cell::num(t.clone()).hint(if zero == Some(col == 2) { "0" } else { open })
            }
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        let v = &mut self.vars[row];
        match col {
            0 => v.name = t.into(),
            _ => {
                lensbench_gui_base::num::parse_num(t, &v.name)?;
                if col == 1 {
                    v.lo = t.into();
                } else {
                    v.hi = t.into();
                }
            }
        }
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
        self.vars.insert(at, VarRow::default());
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
