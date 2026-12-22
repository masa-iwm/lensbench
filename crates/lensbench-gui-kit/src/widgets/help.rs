//! 説明の「?」の印: パネルに説明の文をいつも出しておかず、ポインタを当てるか押したときだけ出す

use egui::{Popup, PopupCloseBehavior, Response, Ui};

/// 「?」の印を置く。ポインタを当てると吹き出しに、押すと外を押すまで残る欄に `text` を出す。`name` は読み上げの名前
pub fn mark(ui: &mut Ui, name: &str, text: &str) -> Response {
    let r = ui.small_button("?");
    let r = if Popup::is_id_open(ui.ctx(), Popup::default_response_id(&r)) {
        r
    } else {
        r.on_hover_text(text)
    };
    let r = r.accessible_name(name);
    Popup::from_toggle_button_response(&r)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_max_width(420.0);
            super::menu::scroll(ui, |ui| ui.label(text));
        });
    r
}
