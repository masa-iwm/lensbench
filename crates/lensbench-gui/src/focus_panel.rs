//! フォーカスカーブのパネル（CLI の `focus-curve`、serve の `focus_curve`）: 動かす量と物体距離の範囲を選び、物体距離ごとの
//! ピントの合う位置を解く。結果は表と図で、文書に入れるとフォーカスの動き（`motions`）になる。

use egui::{RichText, Ui};

use crate::optim_panel::section;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_kit::widgets::{fields::row, menu::menu_button, word, Num};
use lensbench_gui_model::run_set::focus::{self as fs, sheet::VarSheet};
use lensbench_gui_model::run_set::gap;
use lensbench_gui_model::run_set::names::Sys;
use lensbench_project::{FocusSaved, FocusVarRow, Project};

/// 動かす量の表。sys は名前の欄の補完の候補、doc は範囲の欄の空の意味を引く文書
pub(crate) fn table(
    ui: &mut Ui,
    p: &mut FocusSaved,
    st: &mut SheetState,
    sys: &Sys,
    doc: &Project,
) {
    section(ui, "focus_vars_sec", tr("Moving values"), |ui| {
        if !p.vars.is_empty() {
            let mut vs = VarSheet {
                vars: &mut p.vars,
                sys,
                doc: Some(doc),
                names: fs::var_names(sys),
            };
            sheet::show(ui, "focus_vars", st, &mut vs);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Add parameter")).clicked() {
                p.vars.push(FocusVarRow::default());
            }
            if !sys.units.is_empty() {
                menu_button(ui, tr("Add group shift"), |ui| {
                    for u in sys.shift_units() {
                        let name = format!("{u}.shift");
                        if ui.button(&name).clicked() {
                            p.vars.push(FocusVarRow {
                                name,
                                ..Default::default()
                            });
                            ui.close();
                        }
                    }
                });
            }
        });
        note(ui, fs::vars_note());
    });
}

fn note(ui: &mut Ui, t: &str) {
    let weak = theme::weak_text(ui.visuals());
    ui.label(RichText::new(t).small().color(weak));
}

/// 右の設定の欄
pub(crate) fn settings(ui: &mut Ui, p: &mut FocusSaved, doc: &Project) {
    section(ui, "focus_at_sec", tr("Object distances"), |ui| {
        // 並びを書いたら、範囲と数は使わない
        ui.add_enabled_ui(p.distances.trim().is_empty(), |ui| {
            text(ui, fs::near_label(), "300", &mut p.near);
            text(ui, fs::far_label(), "∞", &mut p.far);
            row(ui, tr("Number of distances"), |ui, id| {
                ui.add(Num::new(&mut p.points).range(2..=101))
                    .labelled_by(id);
            });
        });
        text(ui, fs::distances_label(), "inf, 500", &mut p.distances)
            .on_hover_text(fs::distances_tip());
    });
    section(ui, "focus_run_sec", tr("Settings"), |ui| {
        if let Some(t) = fs::zoom_text(doc) {
            note(ui, &t);
            text(ui, fs::zoom_label(), tr("All"), &mut p.zoom);
        }
        row(ui, tr("State"), |ui, _| {
            let shown = |s: &str| match s {
                "" => tr("Base").to_string(),
                s => s.to_string(),
            };
            egui::ComboBox::from_id_salt("focus_state")
                .selected_text(shown(&p.state))
                .show_ui(ui, |ui| {
                    let names = doc.states.iter().map(|s| s.name.as_str());
                    for n in std::iter::once("").chain(names) {
                        ui.selectable_value(&mut p.state, n.to_string(), shown(n));
                    }
                });
        });
        row(ui, tr("Focus by"), |ui, _| {
            ui.selectable_value(&mut p.focus, "image".into(), tr("Sharpest image"));
            ui.selectable_value(&mut p.focus, "paraxial".into(), tr("Paraxial image"));
        });
        gap_row(ui, &mut p.min_gap);
        if let Some(t) = fs::gap_note(p) {
            note(ui, t);
        }
        row(ui, tr("Image merit"), |ui, _| {
            ui.selectable_value(&mut p.merit, "spot".into(), tr("Spot"));
            ui.selectable_value(&mut p.merit, "wavefront".into(), tr("Wavefront"));
        });
        row(ui, tr("Reference"), |ui, _| {
            ui.selectable_value(&mut p.reference, "centroid".into(), tr("Centroid"));
            ui.selectable_value(&mut p.reference, "chief".into(), tr("Chief ray"));
        });
        row(ui, tr("Pupil rings"), |ui, id| {
            ui.add(Num::new(&mut p.rings).range(1..=20)).labelled_by(id);
        });
    });
}

/// 間隔の下限の欄
pub(crate) fn gap_row(ui: &mut Ui, x: &mut f64) {
    row(ui, gap::label(), |ui, id| {
        let num = ui.add(Num::new(x).range(gap::RANGE));
        num.labelled_by(id).on_hover_text(gap::tip());
    });
}

/// 字の欄。hint は空のときに薄く出す字
fn text(ui: &mut Ui, label: &str, hint: &str, s: &mut String) -> egui::Response {
    row(ui, label, |ui, id| {
        word(ui, s, |t| t.hint_text(hint).desired_width(110.0)).labelled_by(id)
    })
}
