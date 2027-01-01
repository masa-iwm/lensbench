//! 熱の構成（OpticStudio の Make Thermal、serve の `thermal`）の設定の欄と結果。構成 1 が今の系、ほかが与えた温度の系で、
//! 読み込んだ系は変えない。.zmx への書き出しは [`crate::app`] の実行の操作（`write` の `thermal`）

use egui::{RichText, Ui};
use lensbench_design::views::ThermalView;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields::row;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};

use crate::optim_panel::section;
use crate::run_out_ui;
use lensbench_gui_model::run_out::thermal::{housing, warnings, Configs, Rows};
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
                lensbench_gui_kit::widgets::word(ui, text, |t| {
                    t.hint_text(hint).desired_width(130.0)
                })
                .labelled_by(id);
            });
        };
        field(ui, tr("Temperatures [°C]"), &mut p.temps, "-20, 60");
        let hint = tr("(current pressure)");
        field(ui, tr("Pressures [atm]"), &mut p.pressures, hint);
        let hint = tr("(none)");
        field(
            ui,
            tr("Housing expansion [1e-6/°C]"),
            &mut p.housing_tce,
            hint,
        );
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

/// 結果を描く
pub(crate) fn result_ui(ui: &mut Ui, st: &mut ThermalSheets, r: &ThermalView) {
    run_out_ui::show(ui, &housing(r));
    let mut rows = Rows(r);
    sheet::show(
        ui,
        "thermal_configs",
        &mut st.configs,
        &mut Configs(&r.configs),
    );
    egui::CollapsingHeader::new(rows.title())
        .id_salt("thermal_rows_sec")
        .show(ui, |ui| {
            sheet::show(ui, "thermal_rows", &mut st.rows, &mut rows);
        });
    run_out_ui::show(ui, &warnings(r));
}
