//! 差し替え探索の「出発点と状態」: 出発点の表（行 = 出発点、列 = 変数。空のセルはプロジェクトの値）、
//! 同時に評価する状態、状態ごとに解く変数の表（名前は補完つき）。系に無い名前・変数でない名前は、
//! 走らせる前に表の下に出す

use super::{Cands, SwapSet, SwapSheets, VarRow};
use crate::param_pick as pp;
use egui::{RichText, Ui};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::widgets::sheet;
use lensbench_gui_model::run_set::names::{self, Set};
use lensbench_gui_model::run_set::swap::edit;
use lensbench_gui_model::run_set::swap::sheets::{columns, StartSheet, VarSheet};
use lensbench_gui_model::run_set::swap::Start;

fn warn(ui: &mut Ui, t: String) {
    let c = ui.visuals().warn_fg_color;
    ui.label(RichText::new(t).small().color(c));
}

/// 変数の表で、系の名前の候補に無い名前を表の下に出す
pub(super) fn unknown_note(ui: &mut Ui, rows: &[VarRow], names: &[(String, String)]) {
    if let Some(t) = edit::unknown_note(rows, names) {
        warn(ui, t);
    }
}

pub(super) fn ui(
    ui: &mut Ui,
    p: &mut SwapSet,
    st: &mut SwapSheets,
    c: &Cands,
    weak: egui::Color32,
) {
    ui.label(tr("Starting points"));
    let cols = columns(p);
    if cols.is_empty() {
        ui.label(
            RichText::new(tr("Add variables to set starting points."))
                .small()
                .color(weak),
        );
    } else {
        let mut sh = StartSheet {
            rows: &mut p.starts,
            cols,
            base: &c.base,
        };
        sheet::show(ui, "swap_starts", &mut st.starts, &mut sh);
        let bad = p.stray_note();
        let stray = bad.is_some();
        if let Some(t) = bad {
            warn(ui, t);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Add start")).clicked() {
                p.starts.push(Start::new());
            }
            if ui
                .button(tr("Add project values"))
                .on_hover_text(tr(
                    "Add a start filled with the project values of the variables",
                ))
                .clicked()
            {
                p.add_project_start(c);
            }
            if stray
                && ui
                    .button(tr("Clear the columns that are not variables"))
                    .clicked()
            {
                p.clear_strays();
            }
        });
    }
    ui.label(
        RichText::new(tr(
            "Each combination is optimized from every starting point and the best solution is kept (empty cells use the project values; no rows means one run).",
        ))
        .small()
        .color(weak),
    );
    ui.separator();
    if p.state_cands(c).is_empty() {
        ui.label(
            RichText::new(tr(
                "In a project with states, several states can be evaluated together.",
            ))
            .small()
            .color(weak),
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("States evaluated together"));
        for s in p.state_cands(c) {
            let mut on = p.states.contains(&s);
            if ui.checkbox(&mut on, &s).changed() {
                p.set_state(c, &s, on);
            }
        }
    });
    ui.add_enabled_ui(!p.states.is_empty(), |ui| {
        state_vars_ui(ui, p, &mut st.state_vars, c)
    });
    ui.label(
        RichText::new(tr(
            "With states selected, each combination is optimized over all of them together (the merit is the image terms of every state; the State column of the terms names one of them). Space variables are shared; per-state variables get a value for each state.",
        ))
        .small()
        .color(weak),
    );
}

/// 状態ごとに解く変数の表と、名前の補完つきの欄
fn state_vars_ui(ui: &mut Ui, p: &mut SwapSet, st: &mut sheet::SheetState, c: &Cands) {
    ui.label(tr("Per-state variables"));
    let set = Set::Swap { gaps: &c.gaps };
    let all = names::names(&c.sys, set);
    if !p.state_vars.is_empty() {
        let names = p.state_names(&all);
        let mut vs = VarSheet {
            vars: &mut p.state_vars,
            sys: &c.sys,
            names,
            lo0: "",
        };
        sheet::show(ui, "swap_state_vars", st, &mut vs);
        unknown_note(ui, &p.state_vars, &all);
        if let Some(t) = p.both_note() {
            warn(ui, t);
        }
    }
    ui.horizontal_wrapped(|ui| {
        let (_, enter) = pp::edit_pick(ui, &mut p.new_state_var, 90.0, "G2.shift", || &*c.sys, set);
        let name = p.new_state_var.trim();
        if (ui.button(tr("Add per-state variable")).clicked() || enter) && !name.is_empty() {
            p.state_vars.push(VarRow {
                name: name.into(),
                ..Default::default()
            });
            p.new_state_var.clear();
        }
    });
}
