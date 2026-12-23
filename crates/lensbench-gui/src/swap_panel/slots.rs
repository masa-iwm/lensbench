//! 差し替える所の表（[`super`]）: 玉か理想レンズの所、候補の絞り込み、2 枚組の設定

use egui::{RichText, Ui};

use super::{Cands, SlotRow, SwapSet};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::widgets::sheet;
use lensbench_gui_model::run_set::swap::sheets::SlotSheet;

pub(super) fn slots_ui(
    ui: &mut Ui,
    p: &mut SwapSet,
    st: &mut sheet::SheetState,
    c: &Cands,
    weak: egui::Color32,
) {
    if c.blocks.is_empty() {
        ui.label(
            RichText::new(tr(
                "No lens can be swapped (add catalog lenses or ideal lenses to the system, or open a project with lens blocks or ideal lenses that have ids).",
            ))
            .small()
            .color(weak),
        );
    }
    if !p.slots.is_empty() {
        let mut ss = SlotSheet {
            slots: &mut p.slots,
            blocks: &c.blocks,
        };
        sheet::show(ui, "swap_slots", st, &mut ss);
    }
    let free: Vec<&(String, String)> = c
        .blocks
        .iter()
        .filter(|b| !p.slots.iter().any(|s| s.block == b.0))
        .collect();
    if ui
        .add_enabled(!free.is_empty(), egui::Button::new(tr("Add lens")))
        .clicked()
    {
        p.slots.push(SlotRow {
            block: free[0].0.clone(),
            ..Default::default()
        });
    }
    ui.label(
        RichText::new(tr(
            "Candidates are catalog lenses filtered by focal length, diameter and vendor (empty fields do not filter; focal length may be negative).",
        ))
        .small()
        .color(weak),
    );
}
