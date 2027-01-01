//! 熱の構成の結果: 構成ごとの近軸量の表と、マルチコンフィグの表（どちらも見るだけで、写せる）

use lensbench_core::text::fmt_num;
use lensbench_design::views::{ThermalPoint, ThermalView};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};

use super::{Look, Part};

/// 見るだけのセル（写せる）
fn show_num(x: f64) -> Cell {
    let t = if x.is_finite() {
        fmt_num(x)
    } else {
        "—".into()
    };
    Cell::text(t).ro(Some(String::new()))
}

/// 構成ごとの近軸量の表
pub struct Configs<'a>(pub &'a [ThermalPoint]);

impl Sheet for Configs<'_> {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        7
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [
            tr("State"),
            tr("Temperature [°C]"),
            tr("Pressure [atm]"),
            tr("Focal length [mm]"),
            tr("Working F/#"),
            tr("Paraxial focus [mm]"),
            tr("Focus shift [mm]"),
        ][col]
            .into()
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            5 => tr("Paraxial image position from the image surface of that state").into(),
            6 => tr("Change of the paraxial focus from state 1").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [46.0, 96.0, 90.0, 110.0, 80.0, 124.0, 110.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let p = &self.0[row];
        show_num(match col {
            0 => (row + 1) as f64,
            1 => p.temperature,
            2 => p.pressure,
            3 => p.efl,
            4 => p.wfno,
            5 => p.focus,
            _ => p.focus - self.0[0].focus,
        })
    }
    fn set(&mut self, _row: usize, _col: usize, _text: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn can_insert(&self) -> bool {
        false
    }
}

/// マルチコンフィグの表（行がパラメータ、列が構成）
pub struct Rows<'a>(pub &'a ThermalView);

impl Rows<'_> {
    /// 表を畳む節の題
    pub fn title(&self) -> String {
        trf("Values of the states ({})", &[&self.0.rows.len()])
    }
}

impl Sheet for Rows<'_> {
    fn rows(&self) -> usize {
        self.0.rows.len()
    }
    fn cols(&self) -> usize {
        1 + self.0.configs.len()
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Parameter").into(),
            k => trf("State {}", &[&k]),
        }
    }
    fn width(&self, _col: usize) -> f32 {
        100.0
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let r = &self.0.rows[row];
        match col {
            0 => Cell::text(r.param.clone()).ro(Some(String::new())),
            k => show_num(r.values.get(k - 1).copied().unwrap_or(f64::NAN)),
        }
    }
    fn set(&mut self, _row: usize, _col: usize, _text: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn can_insert(&self) -> bool {
        false
    }
}

/// 表の下の注意
pub fn warnings(r: &ThermalView) -> Vec<Part> {
    let line = |w: &String| format!("⚠ {}", lensbench_core::i18n::tr(w));
    (r.warnings.iter())
        .map(|w| Part::line(line(w), Look::SmallWarn))
        .collect()
}

/// 表の上の行: 使った鏡筒の線膨張係数
pub fn housing(r: &ThermalView) -> Vec<Part> {
    let t = match r.housing_tce {
        Some(a) => trf("Housing expansion: {} ×1e-6/°C", &[&fmt_num(a)]),
        None => tr("Housing expansion: none (the air spaces keep their length)").into(),
    };
    vec![Part::line(t, Look::Small)]
}
