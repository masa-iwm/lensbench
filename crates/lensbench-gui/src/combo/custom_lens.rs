//! 自作の玉・平板の半径の欄（値は lensbench-docedit の CustomLens）

use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::widgets::fields;

/// 自作の玉・平板の半径の欄と自動の切り替え。0 は径を書かない（開口なし。.zmx には自動の半直径で書く）ので、0 まで下げられる
pub(super) fn semi_edit(ui: &mut egui::Ui, semi: &mut f64, auto: &mut bool) {
    fields::row(ui, tr("Semi-diameter"), |ui, lbl| {
        ui.add_enabled(
            !*auto,
            lensbench_gui_kit::widgets::Num::new(semi)
                .max_decimals(4)
                .range(0.0..=f64::INFINITY)
                .suffix(" mm"),
        )
        .on_hover_text(tr(
            "0 leaves the semi-diameter unwritten (no aperture on the surfaces)",
        ))
        .labelled_by(lbl);
        ui.checkbox(auto, tr("Auto")).on_hover_text(tr(
            "Compute the semi-diameter from rays of all fields and wavelengths",
        ));
    });
}
