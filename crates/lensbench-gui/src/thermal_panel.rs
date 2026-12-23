//! 熱の構成（OpticStudio の Make Thermal、serve の `thermal`）の設定の欄と結果。構成 1 が今の系、ほかが与えた温度の系で、
//! 読み込んだ系は変えない。.zmx への書き出しは [`crate::app`] の実行の操作（`write` の `thermal`）

use egui::{RichText, Ui};
use lensbench_engine::session::views::{ThermalPoint, ThermalView};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields::row;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};

use crate::json_view::fmt_num;
use crate::optim_panel::section;
use lensbench_gui_model::run_set::thermal::ThermalSet;

/// 結果の 2 つの表の選択
#[derive(Default)]
pub(crate) struct ThermalSheets {
    pub configs: SheetState,
    pub rows: SheetState,
}

/// 設定の欄を描く
pub(crate) fn settings(ui: &mut Ui, p: &mut ThermalSet) {
    section(ui, "thermal_sec", tr("Settings"), |ui| {
        let field = |ui: &mut Ui, name: &str, text: &mut String, hint: &str| {
            row(ui, name, |ui, id| {
                let edit = egui::TextEdit::singleline(text).hint_text(hint);
                ui.add(edit.desired_width(130.0)).labelled_by(id);
            });
        };
        field(ui, tr("Temperatures [°C]"), &mut p.temps, "-20, 60");
        let hint = tr("(current pressure)");
        field(ui, tr("Pressures [atm]"), &mut p.pressures, hint);
        let weak = theme::weak_text(ui.visuals());
        ui.label(
            RichText::new(tr(
                "State 1 is the current system and the others are the system at the given temperatures (curvatures, thicknesses, aspheric terms and sizes scaled with the thermal expansion, indices from the temperature). The opened system is not changed",
            ))
            .small()
            .color(weak),
        );
    });
}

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
struct Configs<'a>(&'a [ThermalPoint]);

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
struct Rows<'a>(&'a ThermalView);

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

/// 結果を描く
pub(crate) fn result_ui(ui: &mut Ui, st: &mut ThermalSheets, r: &ThermalView) {
    sheet::show(
        ui,
        "thermal_configs",
        &mut st.configs,
        &mut Configs(&r.configs),
    );
    egui::CollapsingHeader::new(trf("Values of the states ({})", &[&r.rows.len()]))
        .id_salt("thermal_rows_sec")
        .show(ui, |ui| {
            sheet::show(ui, "thermal_rows", &mut st.rows, &mut Rows(r));
        });
    let warn = theme::warn(ui.visuals());
    for w in &r.warnings {
        ui.label(
            RichText::new(format!("⚠ {}", lensbench_core::i18n::tr(w)))
                .small()
                .color(warn),
        );
    }
}
