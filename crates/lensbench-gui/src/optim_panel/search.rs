//! 最適化のパネルの大域の探索とガラスの置き換え: 設定の欄、反映のしかた

use egui::Ui;

use super::{fields_ui, OptSet};
use lensbench_design::views::OptimizeView;
use lensbench_gui_base::i18n::tr;

pub(super) fn search_ui(ui: &mut Ui, p: &mut OptSet) {
    fields_ui(ui, p, "starts", &["starts"]);
    if p.starts() >= 2 || p.on("hammer") {
        fields_ui(ui, p, "global", &["seed", "keep", "spread"]);
    }
    fields_ui(ui, p, "hammer", &["hammer"]);
    if p.on("hammer") {
        ui.indent("opt_hammer", |ui| {
            fields_ui(
                ui,
                p,
                "hammer.",
                &["hammer.rounds", "hammer.seconds", "hammer.batch"],
            );
        });
    }
    fields_ui(ui, p, "asph", &["best_asphere"]);
    if p.on("best_asphere") {
        ui.indent("opt_asph", |ui| {
            fields_ui(
                ui,
                p,
                "asph.",
                &[
                    "best_asphere.surfaces",
                    "best_asphere.terms",
                    "best_asphere.conic",
                ],
            );
        });
    }
    fields_ui(ui, p, "glass", &["glass"]);
    if p.on("glass") {
        ui.indent("opt_glass", |ui| {
            fields_ui(
                ui,
                p,
                "glass.",
                &[
                    "glass.surfaces",
                    "glass.catalogs",
                    "glass.candidates",
                    "glass.passes",
                    "glass.max_cost",
                    "glass.max_cr",
                    "glass.max_fr",
                    "glass.max_sr",
                    "glass.max_ar",
                    "glass.max_pr",
                    "glass.exclude_incomplete",
                    "glass.status",
                    "glass.exclude",
                    "glass.nd_step",
                    "glass.vd_step",
                    "glass.dpgf_step",
                ],
            );
        });
    }
}

/// 反映のしかた: ガラスを置き換えたときだけ（状態の無い組合せでは効かない）
pub(super) fn glass_apply_ui(ui: &mut Ui, p: &mut OptSet, r: &OptimizeView) {
    if r.glass.as_ref().is_some_and(|g| !g.changes.is_empty()) {
        ui.checkbox(&mut p.glass_states_only, tr("Glass only in the states"))
            .on_hover_text(tr("Writes the substituted glass only as overrides of the states, leaving the base system (no state open) as it is. Unchecked, the base system takes the new glass of the state for the base configuration"));
    }
}
