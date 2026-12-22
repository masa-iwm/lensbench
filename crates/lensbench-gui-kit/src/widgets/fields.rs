//! プロパティの欄の型: 名前を左・値を右の 2 列の行（[`row`]・[`row_marked`]・[`check`]）と、たためる節（[`section`]）。
//! 名前の列の幅は欄の幅から決め、どの節でもそろう。値が入りきらなければ値の列の中で折り返す

use egui::{RichText, Ui};

use crate::theme;

/// 名前の列の幅（欄の幅の 4 割。細すぎ・広すぎにしない）。横に送る欄の中では、幅の広い値があると後ろの行の
/// 使える幅が広がるので、見えている幅までで決める（行ごとに列がずれないように）
fn name_width(ui: &Ui) -> f32 {
    let w = ui.available_width().min(ui.clip_rect().width());
    (w * 0.4).clamp(72.0, 150.0)
}

/// 欄 1 行: 名前を左の列に、値を右の列に描く。add には名前の id を渡す（値の欄の `labelled_by` に）
pub fn row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
    row_marked(ui, name, "", |_| (), add)
}

/// [`row`] に、名前の説明 hint（空なら無し）と、名前のすぐ後ろに置く印 mark を付ける
pub fn row_marked<R>(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    mark: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui, egui::Id) -> R,
) -> R {
    let w = name_width(ui);
    ui.horizontal_top(|ui| {
        let size = egui::vec2(w, ui.spacing().interact_size.y);
        let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        let id = ui
            .allocate_ui_with_layout(size, layout, |ui| {
                ui.set_min_size(size);
                ui.set_max_width(w);
                ui.spacing_mut().item_spacing.x = 4.0;
                let text = RichText::new(name).color(theme::weak_text(ui.visuals()));
                let mut r = ui.label(text);
                if !hint.is_empty() {
                    r = r.on_hover_text(hint);
                }
                mark(ui);
                r.id
            })
            .inner;
        ui.vertical(|ui| ui.horizontal_wrapped(|ui| add(ui, id)).inner)
            .inner
    })
    .inner
}

/// チェックの行: 名前はチェックの横に書き、値の列にそろえる
pub fn check(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    row(ui, "", |ui, _| ui.checkbox(on, name))
}

/// たためる節。開け閉めは節の種類 key ごとに覚える（物を選び直しても同じ。初めは open）
pub fn section<R>(
    ui: &mut Ui,
    key: &str,
    title: &str,
    open: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    // 開け閉めは置く所によらない id で持ち、別の種類の物を選んでも同じ節の開け閉めを使う
    let id = egui::Id::unique(("fields-section", key));
    let on = ui.data_mut(|d| *d.get_persisted_mut_or(id, open));
    let out = egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(("section", key))
        .default_open(on)
        .open(Some(on))
        .show_unindented(ui, add);
    if out.header_response.clicked() {
        ui.data_mut(|d| d.insert_persisted(id, !on));
    }
    ui.add_space(4.0);
    out.body_returned
}
