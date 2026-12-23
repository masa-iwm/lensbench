//! 面ごとの公差をまとめて足すメニュー

use egui::Ui;

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::widgets::sheet::SheetState;
use lensbench_gui_model::run_set::opt::sheets::Cands;
use lensbench_gui_model::run_set::tol::surfaces::{add, targets, WHATS};
use lensbench_gui_model::run_set::tol::TolSet;

/// 種類を選ぶメニュー。足した行の ± の列を選んだ状態にする（打って Ctrl+Enter で全部に同じ値）
pub(super) fn menu(ui: &mut Ui, p: &mut TolSet, st: &mut SheetState, c: &Cands) {
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add for all surfaces"), |ui| {
        for w in &WHATS {
            let names = targets(w, &p.tols, c);
            let label = trf("{} ({} tolerances)", &[&tr(w.label), &names.len()]);
            let b = ui
                .add_enabled(!names.is_empty(), egui::Button::new(label))
                .on_hover_text(tr("Adds one row per surface, on top of the lens tolerances above. The ± cells stay selected: type a value and press Ctrl+Enter to change them all"));
            if b.clicked() {
                if let Some((lo, hi)) = add(p, w, names) {
                    st.go_to_range(lo..=hi, 1);
                }
                ui.close();
            }
        }
    });
}
