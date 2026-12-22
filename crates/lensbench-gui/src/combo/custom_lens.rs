//! 自作の玉・平板の半径の欄（値は lensbench-docedit の CustomLens）

use egui::RichText;

use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;

/// 自作の玉・平板の半径の欄と自動の切り替え。0 は径を書かない（開口なし。.zmx には自動の半直径で書く）ので、0 まで下げられる
pub(super) fn semi_edit(ui: &mut egui::Ui, semi: &mut f64, auto: &mut bool) {
    ui.add_enabled_ui(!*auto, |ui| {
        let weak = theme::weak_text(ui.visuals());
        let lbl = ui.label(RichText::new(tr("Semi-diameter")).color(weak));
        ui.add(
            lensbench_gui_kit::widgets::Num::new(semi)
                .max_decimals(4)
                .range(0.0..=f64::INFINITY)
                .suffix(" mm"),
        )
        .on_hover_text(tr(
            "0 leaves the semi-diameter unwritten (no aperture on the surfaces)",
        ))
        .labelled_by(lbl.id);
    });
    ui.checkbox(auto, tr("Auto")).on_hover_text(tr(
        "Compute the semi-diameter from rays of all fields and wavelengths",
    ));
}
