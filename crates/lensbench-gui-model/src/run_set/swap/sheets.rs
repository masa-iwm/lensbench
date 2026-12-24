//! 差し替え探索の表: 差し替える玉、変数、出発点

use std::ops::RangeInclusive;

use serde_json::json;

use super::{num_text, parts_json, SlotRow, Start, SwapSet, VarRow};
use crate::run_set::names as pp;
use crate::run_set::refs::At;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};

/// 組ごとに最適化する変数の表
pub struct VarSheet<'a> {
    pub vars: &'a mut Vec<VarRow>,
    pub sys: &'a pp::Sys,
    pub names: Vec<(String, String)>,
    /// 足した行の下限（間隔は 0、群の移動などは空）
    pub lo0: &'static str,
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
                let d = self
                    .names
                    .iter()
                    .find(|n| n.0 == v.name)
                    .map(|n| n.1.clone())
                    .unwrap_or_default();
                let c = Cell::list(v.name.clone(), self.names.clone(), true)
                    .hint("L1_air.t")
                    .tip(d);
                pp::flagged(c, self.sys, At::Param, &v.name)
            }
            1 => Cell::num(v.lo.clone()).hint("−∞"),
            _ => Cell::num(v.hi.clone()).hint("∞"),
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
        self.vars.insert(
            at,
            VarRow {
                lo: self.lo0.into(),
                ..Default::default()
            },
        );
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

/// 差し替える所の表（レンズ・メーカー・焦点距離と径の範囲・反転も）
pub struct SlotSheet<'a> {
    pub slots: &'a mut Vec<SlotRow>,
    pub blocks: &'a [(String, String)],
}

impl Sheet for SlotSheet<'_> {
    fn rows(&self) -> usize {
        self.slots.len()
    }
    fn cols(&self) -> usize {
        12
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Lens").into(),
            1 => tr("Vendor").into(),
            2 => trf("{} min", &[&tr("Focal length [mm]")]),
            3 => trf("{} max", &[&tr("Focal length [mm]")]),
            4 => trf("{} min", &[&tr("Diameter [mm]")]),
            5 => trf("{} max", &[&tr("Diameter [mm]")]),
            6 => tr("Flip too").into(),
            7 => tr("Candidate parts").into(),
            8 => tr("Pair").into(),
            9 => tr("Mix parts").into(),
            10 => tr("Gap [mm]").into(),
            11 => tr("Gap range [mm]").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [
            140.0, 70.0, 64.0, 64.0, 56.0, 56.0, 56.0, 160.0, 44.0, 52.0, 56.0, 80.0,
        ][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let s = &self.slots[row];
        match col {
            0 => Cell::list(s.block.clone(), self.blocks.to_vec(), false).tip(
                self.blocks
                    .iter()
                    .find(|b| b.0 == s.block)
                    .map(|b| b.1.clone())
                    .unwrap_or_default(),
            ),
            1 => Cell::text(s.vendor.clone()).hint(tr("All")),
            2 => Cell::num(s.efl[0].clone()).hint("−∞"),
            3 => Cell::num(s.efl[1].clone()).hint("∞"),
            4 => Cell::num(s.dia[0].clone()).hint("0"),
            5 => Cell::num(s.dia[1].clone()).hint("∞"),
            6 => {
                Cell::boolean(s.flip).tip(tr("Try both orientations (doubles the number of sets)"))
            }
            7 => Cell::text(s.parts.clone()).hint(tr("Filtered")).tip(tr(
                "Candidate part numbers as Vendor:Part separated by commas (empty uses the filter)",
            )),
            8 => Cell::boolean(s.pair).tip(tr(
                "Put two lenses with an air gap between them (the focal length filter is for the pair)",
            )),
            9 => Cell::boolean(s.mixed).tip(tr(
                "Pair different parts too (otherwise two of the same part)",
            )),
            10 => Cell::num(s.gap.clone()).hint("1").tip(tr(
                "Initial air gap between the two lenses (vertex to vertex), optimized per set",
            )),
            _ => Cell::text(gap_range_text(&s.gap_range))
                .hint("0:10")
                .tip(tr("Range of the gap between the two lenses as min:max")),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        if col == 0 && !self.blocks.iter().any(|b| b.0 == t) {
            return Err(trf("No lens {}", &[&t]));
        }
        if (2..=5).contains(&col) {
            lensbench_gui_base::num::parse_num(t, &self.header(col, None))?;
        }
        if col == 7 {
            parts_json(t, &self.slots[row].block)?;
        }
        if col == 10 {
            lensbench_gui_base::num::parse_num(t, &self.header(col, None))?;
        }
        let range = if col == 11 {
            gap_range_of(t, &self.header(col, None))?
        } else {
            Default::default()
        };
        let s = &mut self.slots[row];
        match col {
            0 => s.block = t.into(),
            1 => s.vendor = t.into(),
            2 | 3 => s.efl[col - 2] = t.into(),
            4 | 5 => s.dia[col - 4] = t.into(),
            6 => s.flip = t == "true",
            7 => s.parts = t.into(),
            8 => s.pair = t == "true",
            9 => s.mixed = t == "true",
            10 => s.gap = t.into(),
            _ => s.gap_range = range,
        }
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full {
                self.blocks.to_vec()
            } else {
                Vec::new()
            },
            false,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        // まだ表に無い玉
        let Some(b) = self
            .blocks
            .iter()
            .find(|b| !self.slots.iter().any(|s| s.block == b.0))
        else {
            return false;
        };
        self.slots.insert(
            at,
            SlotRow {
                block: b.0.clone(),
                ..Default::default()
            },
        );
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.slots.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.slots.swap(a, a + 1);
        true
    }
}

/// 間の空気の範囲の欄の文字（「下限:上限」、両方空なら空）
fn gap_range_text(r: &[String; 2]) -> String {
    if r[0].is_empty() && r[1].is_empty() {
        String::new()
    } else {
        format!("{}:{}", r[0], r[1])
    }
}

/// 「下限:上限」の欄を読む（空は既定）
fn gap_range_of(t: &str, what: &str) -> Result<[String; 2], String> {
    if t.is_empty() {
        return Ok(Default::default());
    }
    let (lo, hi) = t
        .split_once(':')
        .ok_or_else(|| trf("{}: write the range as min:max", &[&what]))?;
    let (lo, hi) = (lo.trim(), hi.trim());
    lensbench_gui_base::num::parse_num(lo, what)?;
    lensbench_gui_base::num::parse_num(hi, what)?;
    Ok([lo.into(), hi.into()])
}

/// 出発点の表の列: 変数、状態ごとの変数（状態を選んだとき）、そのどちらでもないのに出発点に値がある名前。
/// 最後のものは false（そのまま走らせると誤り）
pub fn columns(p: &SwapSet) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let per_state: &[VarRow] = if p.states.is_empty() {
        &[]
    } else {
        &p.state_vars
    };
    for v in p.vars.iter().chain(per_state) {
        let n = v.name.trim();
        if !n.is_empty() && !out.iter().any(|c| c.0 == n) {
            out.push((n.to_string(), true));
        }
    }
    for st in &p.starts {
        for k in st.keys() {
            if !out.iter().any(|c| &c.0 == k) {
                out.push((k.clone(), false));
            }
        }
    }
    out
}

/// 出発点の表
pub struct StartSheet<'a> {
    pub rows: &'a mut Vec<Start>,
    pub cols: Vec<(String, bool)>,
    pub base: &'a [(String, f64)],
}

impl StartSheet<'_> {
    fn base(&self, name: &str) -> Option<f64> {
        self.base.iter().find(|b| b.0 == name).map(|b| b.1)
    }
}

impl Sheet for StartSheet<'_> {
    fn rows(&self) -> usize {
        self.rows.len()
    }
    fn cols(&self) -> usize {
        self.cols.len()
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        let (n, ok) = &self.cols[col];
        if *ok {
            n.clone()
        } else {
            format!("⚠ {n}")
        }
    }
    fn col_name(&self, col: usize) -> String {
        self.cols[col].0.clone()
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        let (n, ok) = &self.cols[col];
        if *ok {
            pp::param_desc(n)
        } else {
            tr("Not a variable of the search (running fails). Add it to the variables or clear the column.").into()
        }
    }
    fn width(&self, _col: usize) -> f32 {
        64.0
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let n = &self.cols[col].0;
        let t = self.rows[row]
            .get(n)
            .map(|x| num_text(&json!(x)))
            .unwrap_or_default();
        // 空のセルはプロジェクトの値から（分かれば薄く出す）
        let hint = match self.base(n) {
            Some(x) => num_text(&json!(x)),
            None => tr("project").into(),
        };
        Cell::num(t).hint(hint)
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let n = self.cols[col].0.clone();
        match lensbench_gui_base::num::parse_num(text, &n)? {
            Some(x) => {
                self.rows[row].insert(n, x);
            }
            None => {
                self.rows[row].remove(&n);
            }
        }
        Ok(())
    }
    /// 最後の空の行（左端に数を書くと出発点を足す）
    fn new_row(&self, _full: bool) -> Option<Cell> {
        Some(Cell::num(""))
    }
    fn insert(&mut self, at: usize) -> bool {
        self.rows.insert(at, Start::new());
        true
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        self.rows.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.rows.swap(a, a + 1);
        true
    }
}
