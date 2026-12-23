//! 並びに足す物（[`lensbench_gui_model::add`]）の一覧の描き（構造の木の「＋」。木の無い狭い画面ではカタログのパネルの上）

use egui::Ui;
pub(crate) use lensbench_gui_model::add::Add;

/// 一覧。選んだら欄を閉じて返す
pub(crate) fn menu(ui: &mut Ui) -> Option<Add> {
    let mut out = None;
    for (a, group) in Add::ALL {
        if group {
            ui.separator();
        }
        let b = ui.button(a.label());
        let b = match a.tip() {
            "" => b,
            t => b.on_hover_text(t),
        };
        if b.clicked() {
            out = Some(a);
        }
    }
    if out.is_some() {
        ui.close();
    }
    out
}
