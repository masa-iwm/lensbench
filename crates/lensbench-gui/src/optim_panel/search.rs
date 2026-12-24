//! 最適化のパネルの大域の探索とガラスの置き換え: 設定の欄、反映のしかた

use egui::Ui;

use super::{fields_ui, OptSet};
use lensbench_design::views::OptimizeView;
use lensbench_gui_base::i18n::tr;

pub(super) fn search_ui(ui: &mut Ui, p: &mut OptSet) {
    for (inner, names) in p.search_fields() {
        match inner {
            true => {
                ui.indent(names[0], |ui| fields_ui(ui, p, names[0], names));
            }
            false => {
                fields_ui(ui, p, names[0], names);
            }
        }
    }
}

/// 反映のしかた: ガラスを置き換えたときだけ（状態の無い組合せでは効かない）
pub(super) fn glass_apply_ui(ui: &mut Ui, p: &mut OptSet, r: &OptimizeView) {
    if r.glass.as_ref().is_some_and(|g| !g.changes.is_empty()) {
        ui.checkbox(&mut p.glass_states_only, tr("Glass only in the states"))
            .on_hover_text(tr("Writes the substituted glass only as overrides of the states, leaving the base system (no state open) as it is. Unchecked, the base system takes the new glass of the state for the base configuration"));
    }
}
