//! 系の設定の視野・波長の表（[`lensbench_gui_base::sheet`] の中身）。行の挿入・複製・移動・貼り付け・最後の空の行で足すのは
//! 表の部品のとおり。少なくとも 1 行は残す

use std::ops::RangeInclusive;

use lensbench_docedit::sysset::{FieldPt, Wave};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::num::{max_of, num_in, MAX_ANGLE, MAX_LEN};
use lensbench_gui_base::sheet::{keep_range, Cell, Sheet};

use super::SysForm;

/// 行の出どころ from（[`lensbench_docedit::sys_parts::RowFrom`]）が n 行の表の物なら、f で行と同じに動かす
fn moved(from: &mut Vec<Option<usize>>, n: usize, f: impl FnOnce(&mut Vec<Option<usize>>)) {
    if from.len() == n {
        f(from);
    }
}

/// ケラレ係数の列の名前
pub const VIG: [&str; 5] = ["VDX", "VDY", "VCX", "VCY", "VAN"];

/// 視野の表（x・y・ウェイト、vig ならケラレ係数）
pub struct FieldSheet<'a> {
    pub fields: &'a mut Vec<FieldPt>,
    /// 行の出どころ（[`SysForm::from`]）
    pub from: &'a mut Vec<Option<usize>>,
    pub vig: bool,
    /// x・y の単位（「°」「 mm」、無ければ空）
    pub unit: &'static str,
}

impl FieldSheet<'_> {
    fn name(&self, col: usize) -> String {
        let u = self.unit.trim();
        match col {
            0 | 1 if !u.is_empty() => format!("{} [{u}]", ["x", "y"][col]),
            0 | 1 => ["x", "y"][col].to_string(),
            2 => tr("Weight").to_string(),
            c => VIG[(c - 3).min(4)].to_string(),
        }
    }
}

impl Sheet for FieldSheet<'_> {
    fn rows(&self) -> usize {
        self.fields.len()
    }
    fn cols(&self) -> usize {
        if self.vig {
            8
        } else {
            3
        }
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        self.name(col)
    }
    fn stretch(&self) -> bool {
        true
    }
    fn width(&self, col: usize) -> f32 {
        // 初めの幅のプロパティのエリアに x・y・ウェイトが入る幅
        if col < 2 {
            52.0
        } else {
            44.0
        }
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let p = &self.fields[row];
        let v = match col {
            0 => p.x,
            1 => p.y,
            2 => p.w,
            c => p.vig[(c - 3).min(4)],
        };
        Cell::value(v)
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let what = self.name(col);
        // 視野角は ±180° まで、物高・像高は長さの範囲
        let most = max_of(self.unit).min(if self.unit.trim() == "°" {
            180.0
        } else {
            MAX_LEN
        });
        let p = &mut self.fields[row];
        match col {
            0 => p.x = num_in(text, &what, 0.0, -most, most)?,
            1 => p.y = num_in(text, &what, 0.0, -most, most)?,
            2 => p.w = num_in(text, &what, 1.0, 0.0, 1e6)?,
            // 瞳の中の割合と角度。瞳を裏返すより大きい割合は無いので、角度の範囲で足りる
            c => p.vig[(c - 3).min(4)] = num_in(text, &what, 0.0, -MAX_ANGLE, MAX_ANGLE)?,
        }
        Ok(())
    }
    /// 前の行から y を 1 進めた点
    fn insert(&mut self, at: usize) -> bool {
        let p = at
            .checked_sub(1)
            .and_then(|i| self.fields.get(i))
            .map_or(FieldPt::y(0.0), |p| FieldPt::xyw(p.x, p.y + 1.0, p.w));
        moved(self.from, self.fields.len(), |v| v.insert(at, None));
        self.fields.insert(at, p);
        true
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        // 全部の行なら最初の行だけ残す
        let (lo, hi) = keep_range(self.fields.len(), rows)?;
        moved(self.from, self.fields.len(), |v| drop(v.drain(lo..=hi)));
        self.fields.drain(lo..=hi);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        moved(self.from, self.fields.len(), |v| v.swap(a, a + 1));
        self.fields.swap(a, a + 1);
        true
    }
    fn new_row(&self, _full: bool) -> Option<Cell> {
        Some(Cell::num(""))
    }
}

/// 波長の表（波長・ウェイト・主波長）
pub struct WaveSheet<'a> {
    pub f: &'a mut SysForm,
}

impl Sheet for WaveSheet<'_> {
    fn rows(&self) -> usize {
        self.f.waves.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Wavelengths [µm]"), tr("Weight"), tr("Primary")][col].into()
    }
    fn stretch(&self) -> bool {
        true
    }
    fn width(&self, col: usize) -> f32 {
        // 広いと、右端の行を消すボタンが初めの幅の区画の外に出る。狭いと、6 桁の波長が折れる
        [74.0, 42.0, 42.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let w = &self.f.waves[row];
        match col {
            0 => Cell::value(w.um),
            1 => Cell::value(w.weight),
            _ => Cell::boolean(self.f.primary == row + 1),
        }
    }
    /// 主波長は 1 つ
    fn single(&self, col: usize) -> bool {
        col == 2
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        match col {
            0 => {
                let what = tr("Wavelengths [µm]");
                let t = text.trim();
                if t.is_empty() {
                    return Err(trf("Enter a value for {}", &[&what]));
                }
                self.f.waves[row].um = num_in(t, what, 0.0, 0.1, 30.0)?;
            }
            1 => self.f.waves[row].weight = num_in(text, tr("Weight"), 1.0, 0.0, 1e6)?,
            // 主波長は 1 つ（外すのは別の行を選んで）
            _ => {
                if text.trim() == "true" {
                    self.f.primary = row + 1;
                }
            }
        }
        Ok(())
    }
    /// 前の行から 0.05 µm 長い波長
    fn insert(&mut self, at: usize) -> bool {
        let um = at
            .checked_sub(1)
            .and_then(|i| self.f.waves.get(i))
            .map_or(0.5875618, |w| w.um + 0.05);
        let n = self.f.waves.len();
        moved(&mut self.f.from.waves, n, |v| v.insert(at, None));
        self.f.waves.insert(at, Wave::um(um));
        if self.f.primary > at {
            self.f.primary += 1;
        }
        true
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        let n = self.f.waves.len();
        let (lo, hi) = keep_range(n, rows)?;
        moved(&mut self.f.from.waves, n, |v| drop(v.drain(lo..=hi)));
        self.f.waves.drain(lo..=hi);
        // 主波長が消えた行なら消した所の行、後ろなら消した数だけ前へ
        let p = self.f.primary.saturating_sub(1);
        let p = if p < lo {
            p
        } else if p <= hi {
            lo
        } else {
            p - (hi - lo + 1)
        };
        self.f.primary = p.min(self.f.waves.len() - 1) + 1;
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        let n = self.f.waves.len();
        moved(&mut self.f.from.waves, n, |v| v.swap(a, a + 1));
        self.f.waves.swap(a, a + 1);
        if self.f.primary == a + 1 {
            self.f.primary = a + 2;
        } else if self.f.primary == a + 2 {
            self.f.primary = a + 1;
        }
        true
    }
    fn new_row(&self, _full: bool) -> Option<Cell> {
        Some(Cell::num(""))
    }
}
