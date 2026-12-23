//! 差し替え探索の「出発点と状態」: 出発点の表（行 = 出発点、列 = 変数。空のセルはプロジェクトの値）、
//! 同時に評価する状態、状態ごとに解く変数の表（名前は補完つき）。系に無い名前・変数でない名前は、
//! 走らせる前に表の下に出す

use super::{Cands, SwapSet, SwapSheets, VarRow};
use crate::param_pick as pp;
use egui::{RichText, Ui};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::widgets::sheet;
use lensbench_gui_model::run_set::names::{self, Set};
use lensbench_gui_model::run_set::swap::sheets::{columns, StartSheet, VarSheet};
use lensbench_gui_model::run_set::swap::Start;

fn warn(ui: &mut Ui, t: String) {
    let c = ui.visuals().warn_fg_color;
    ui.label(RichText::new(t).small().color(c));
}

/// 変数の表で、系の名前の候補に無い名前（打ち間違いなど）を表の下に出す
pub(super) fn unknown_note(ui: &mut Ui, rows: &[VarRow], names: &[(String, String)]) {
    if names.is_empty() {
        return;
    }
    let bad: Vec<&str> = rows
        .iter()
        .map(|v| v.name.trim())
        .filter(|n| !n.is_empty() && !names.iter().any(|c| c.0 == *n))
        .collect();
    if !bad.is_empty() {
        warn(
            ui,
            trf("Not among the names of this system: {}", &[&bad.join(", ")]),
        );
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
            cols: cols.clone(),
            base: &c.base,
        };
        sheet::show(ui, "swap_starts", &mut st.starts, &mut sh);
        let bad: Vec<&str> = cols.iter().filter(|c| !c.1).map(|c| c.0.as_str()).collect();
        if !bad.is_empty() {
            warn(
                ui,
                trf(
                    "Starting points have values for names that are not variables: {}",
                    &[&bad.join(", ")],
                ),
            );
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
                let row = cols
                    .iter()
                    .filter(|x| x.1)
                    .filter_map(|(n, _)| c.base.iter().find(|b| &b.0 == n).cloned())
                    .collect();
                p.starts.push(row);
            }
            if !bad.is_empty()
                && ui
                    .button(tr("Clear the columns that are not variables"))
                    .clicked()
            {
                for st in &mut p.starts {
                    st.retain(|k, _| !bad.contains(&k.as_str()));
                }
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
    if c.states.is_empty() {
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
        for s in &c.states {
            let mut on = p.states.contains(s);
            if ui.checkbox(&mut on, s).changed() {
                if on {
                    p.states.push(s.clone());
                    // 状態の並びの順にそろえる
                    p.states
                        .sort_by_key(|x| c.states.iter().position(|y| y == x));
                } else {
                    p.states.retain(|x| x != s);
                }
            }
        }
    });
    ui.add_enabled_ui(!p.states.is_empty(), |ui| {
        state_vars_ui(ui, p, &mut st.state_vars, c)
    });
    ui.label(
        RichText::new(tr(
            "With states selected, each combination is optimized over all of them together (the merit is the image terms of every state; term configs are indices in this list). Space variables are shared; per-state variables get a value for each state.",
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
        // 候補は共通の変数に選んでいない名前
        let names = all
            .iter()
            .filter(|n| !p.vars.iter().any(|v| v.name.trim() == n.0))
            .cloned()
            .collect();
        let mut vs = VarSheet {
            vars: &mut p.state_vars,
            names,
            lo0: "",
        };
        sheet::show(ui, "swap_state_vars", st, &mut vs);
        unknown_note(ui, &p.state_vars, &all);
        let both: Vec<&str> = p
            .state_vars
            .iter()
            .map(|v| v.name.trim())
            .filter(|n| !n.is_empty() && p.vars.iter().any(|v| v.name.trim() == *n))
            .collect();
        if !both.is_empty() {
            warn(
                ui,
                trf(
                    "Both a shared and a per-state variable: {}",
                    &[&both.join(", ")],
                ),
            );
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
