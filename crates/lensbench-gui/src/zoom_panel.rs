//! ズーム軌跡のパネル（CLI の `zoom`、serve の `zoom`）: 状態ごとに群の移動・間隔を解き、焦点距離（か近軸倍率）の
//! 目標に合わせる。状態の並びは読み込んだ系の状態（.zmx は構成）から選び、結果は軌跡の表と図にする。

use egui::{RichText, Ui};
use egui_plot::{Legend, Line, Plot, Points};
use serde_json::Value;

use crate::json_view::fmt_num;
use crate::optim_panel::section;
use lensbench_engine::session::views::{ZoomPoint, ZoomView};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_kit::widgets::{fields::row, Num};
use lensbench_gui_model::run_set::names::{self, Set};
use lensbench_gui_model::run_set::zoom::sheets::{StateSheet, VarSheet};
use lensbench_gui_model::run_set::zoom::Cand;
use lensbench_project::ZoomSaved;

use lensbench_project::ZoomVarRow as VarRow;

/// 状態・変数の表の選択と書き換え中の文字（設定とは別に持つ。設定を写しても残る）
#[derive(Default)]
pub(crate) struct ZoomSheets {
    pub states: SheetState,
    pub vars: SheetState,
}

/// 動かす物の表: 解く状態と目標、解くパラメータ。sys は名前の欄の補完の候補（群の名前は移動の候補にも）
pub(crate) fn tables(
    ui: &mut Ui,
    p: &mut ZoomSaved,
    st: &mut ZoomSheets,
    cands: &[Cand],
    sys: &names::Sys,
) {
    let weak = theme::weak_text(ui.visuals());
    section(ui, "zoom_states_sec", tr("States and targets"), |ui| {
        states_ui(ui, p, &mut st.states, cands, weak)
    });
    section(ui, "zoom_vars_sec", tr("Parameters to solve"), |ui| {
        vars_ui(ui, p, &mut st.vars, sys, weak)
    });
}

/// 右の設定の欄
pub(crate) fn settings(ui: &mut Ui, p: &mut ZoomSaved) {
    let weak = theme::weak_text(ui.visuals());
    section(ui, "zoom_run_sec", tr("Settings"), |ui| run_ui(ui, p, weak));
}

fn states_ui(
    ui: &mut Ui,
    p: &mut ZoomSaved,
    st: &mut SheetState,
    cands: &[Cand],
    weak: egui::Color32,
) {
    if cands.is_empty() {
        ui.label(
            RichText::new(tr(
                "Open a system with states (project states or .zmx configurations) to solve each state.",
            ))
            .small()
            .color(weak),
        );
        return;
    }
    ui.horizontal(|ui| {
        ui.label(tr("Target"));
        ui.selectable_value(&mut p.pmag, false, tr("Focal length [mm]"));
        ui.selectable_value(&mut p.pmag, true, tr("Paraxial magnification"));
    });
    let mut ss = StateSheet {
        states: &mut p.states,
        cands,
    };
    sheet::show(ui, "zoom_states", st, &mut ss);
    ui.label(
        RichText::new(tr(
            "The selected states are solved in order. A state with an empty target is solved for the image only.",
        ))
        .small()
        .color(weak),
    );
}

fn vars_ui(
    ui: &mut Ui,
    p: &mut ZoomSaved,
    st: &mut SheetState,
    sys: &names::Sys,
    weak: egui::Color32,
) {
    let units = &sys.units;
    if !p.vars.is_empty() {
        let mut vs = VarSheet {
            vars: &mut p.vars,
            names: names::names(sys, Set::Var { combo: false }),
        };
        sheet::show(ui, "zoom_vars", st, &mut vs);
    }
    ui.horizontal(|ui| {
        if ui.button(tr("Add parameter")).clicked() {
            p.vars.push(VarRow::default());
        }
        if !units.is_empty() {
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add group shift"), |ui| {
                for u in units {
                    if ui.button(format!("{u}.shift")).clicked() {
                        p.vars.push(VarRow {
                            name: format!("{u}.shift"),
                            ..Default::default()
                        });
                        ui.close();
                    }
                }
            });
        }
    });
    ui.label(
        RichText::new(tr(
            "Group shifts (G2.shift), spaces after surfaces (7.t), etc. Each state is solved by damped least squares.",
        ))
        .small()
        .color(weak),
    );
}

fn run_ui(ui: &mut Ui, p: &mut ZoomSaved, weak: egui::Color32) {
    row(ui, tr("Points between states"), |ui, id| {
        ui.add(Num::new(&mut p.steps).range(0..=100))
            .labelled_by(id);
    });
    row(ui, tr("Max iterations"), |ui, id| {
        ui.add(Num::new(&mut p.iters).range(1..=1000))
            .labelled_by(id);
    });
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
    row(ui, tr("Target tolerance (relative)"), |ui, id| {
        ui.add(
            Num::new(&mut p.tol)
                .range(1e-14..=1e-2)
                .custom_formatter(|x, _| format!("{x:.0e}"))
                .custom_parser(|s| s.trim().parse().ok()),
        )
        .labelled_by(id);
    });
    ui.label(
        RichText::new(tr(
            "Points between adjacent states are traced by continuation (targets change geometrically).",
        ))
        .small()
        .color(weak),
    );
}

/// 結果を描く
pub(crate) fn result_ui(ui: &mut Ui, r: &ZoomView) {
    let weak = theme::weak_text(ui.visuals());
    let q = r.quantity.as_str();
    let f = |v: Option<f64>| v.filter(|x| x.is_finite()).map_or("—".into(), fmt_num);
    let key = |pt: &ZoomPoint, k: &str| pt.extra.get(k).and_then(Value::as_f64);
    egui::ScrollArea::horizontal()
        .id_salt("zoom_table")
        .show(ui, |ui| {
            egui::Grid::new("zoom_path")
                .striped(true)
                .num_columns(4 + r.vars.len())
                .show(ui, |ui| {
                    ui.strong(tr("Position"));
                    ui.strong(tr("State"));
                    ui.strong(tr("Target"));
                    ui.strong(if q == "pmag" {
                        tr("Paraxial magnification")
                    } else {
                        tr("Focal length")
                    });
                    for v in &r.vars {
                        ui.strong(v);
                    }
                    ui.strong(tr("Image merit"));
                    ui.end_row();
                    for pt in &r.path {
                        ui.label(f(Some(pt.pos)));
                        ui.label(pt.state.as_deref().unwrap_or(""));
                        ui.label(f(pt.target));
                        ui.label(f(key(pt, q)));
                        for v in &r.vars {
                            ui.label(f(key(pt, v)));
                        }
                        ui.label(f(Some(pt.merit)));
                        ui.end_row();
                    }
                });
            lensbench_gui_kit::widgets::scroll_gap(ui);
        });
    // 変数の軌跡（横軸は位置: 状態 k は k）
    let plot = Plot::new("zoom_plot")
        .height(180.0)
        .legend(Legend::default())
        .x_axis_label(tr("Position (state index, from 0)"));
    lensbench_gui_kit::plot_tools::nav(ui, plot, true, |pu| {
        for (i, v) in r.vars.iter().enumerate() {
            let pts: Vec<[f64; 2]> = r
                .path
                .iter()
                .filter_map(|pt| Some([pt.pos, key(pt, v)?]))
                .collect();
            let c = theme::series(i);
            pu.line(Line::new(v, pts.clone()).color(c));
            pu.points(Points::new("", pts).radius(3.0_f32).color(c));
        }
    });
    for w in r.warnings.iter().chain(&r.notes) {
        ui.label(
            RichText::new(lensbench_core::i18n::tr(w))
                .small()
                .color(weak),
        );
    }
}
