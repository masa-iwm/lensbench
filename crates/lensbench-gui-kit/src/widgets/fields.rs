//! プロパティの欄の型: 名前を左・値を右の 2 列の行（[`row`]・[`row_marked`]・[`check`]）と、たためる節（[`section`]）。
//! 名前の列の幅は欄の幅から決め、どの節でもそろう。名前も値も行の途中で折らない: 名前が列に入らなければ列を広げ、それでも
//! 値と並ばなければ値を次の行に置く（[`place`]）。次の行にも入りきらない値だけ、その中で折り返す

use egui::{RichText, Ui};

use crate::theme;

/// 名前の列と値の間
const GAP: f32 = 8.0;
/// 名前の後ろに置く印の幅（間を含む）
const MARK: f32 = 20.0;

/// 使える幅。横に送る欄の中では、幅の広い値があると後ろの行の使える幅が広がるので、送る前に見えている右端まで（行ごとに
/// 列がずれないように。どれだけ送っていても同じ幅）
pub fn room(ui: &Ui) -> f32 {
    let scroll = (ui.stack().iter()).find(|s| s.kind() == Some(egui::UiKind::ScrollArea));
    let w = ui.available_width();
    scroll.map_or(w, |s| w.min(s.max_rect.right() - ui.cursor().left()))
}

/// 名前の列の幅（欄の幅の 4 割。細すぎ・広すぎにしない）
fn name_width(ui: &Ui) -> f32 {
    (room(ui) * 0.4).clamp(72.0, 150.0)
}

/// 欄の下の小さい断り書き。見えている幅で折り返す
pub fn note(ui: &mut Ui, text: &str) -> egui::Response {
    let room = room(ui);
    ui.scope(|ui| {
        ui.set_max_width(room);
        let color = theme::weak_text(ui.visuals());
        ui.label(RichText::new(text).small().color(color))
    })
    .inner
}

/// 字を 1 行で書く幅
pub fn text_width(ui: &Ui, text: impl Into<egui::WidgetText>, style: egui::TextStyle) -> f32 {
    let wrap = Some(egui::TextWrapMode::Extend);
    let g = text.into().into_galley(ui, wrap, f32::INFINITY, style);
    g.size().x
}

/// 選びの欄（矢印と余白つき）に shown を折らずに出す幅
pub fn combo_width(ui: &Ui, shown: &str) -> f32 {
    let s = ui.spacing();
    let pad = 2.0 * s.button_padding.x;
    let w = text_width(ui, shown, egui::TextStyle::Button) + s.icon_spacing + s.icon_width;
    w.max(s.combo_width) + pad
}

/// 1 行の幅: 名前の列、この行の名前、値（単位・戻す印なども含む）
#[derive(Debug, Clone, Copy)]
pub struct Widths {
    pub col: f32,
    pub name: f32,
    pub value: f32,
}

/// 名前と値を置く: 名前の列に入ればそろえ、列に入らない名前でも値と並ぶならそのまま並べ、並ばなければ値を次の行に置く
pub fn place<R>(
    ui: &mut Ui,
    w: Widths,
    name: impl FnOnce(&mut Ui),
    value: impl FnOnce(&mut Ui) -> R,
) -> R {
    let room = room(ui);
    // 名前の後ろに値を並べるなら、その左の幅
    let left = [w.col, w.name]
        .into_iter()
        .find(|x| w.name <= *x && x + GAP + w.value <= room);
    let named = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        name(ui);
    };
    // 書いている間に幅が変わって置き方が替わっても、値の欄の id（フォーカス）を保つ
    let id = ui.next_auto_id().with("fields-value");
    // 値の幅は見えている右端まで（横に送る欄では、使える幅がそれより広い）
    let value = |ui: &mut Ui, width: f32| {
        let at = egui::UiBuilder::new().scope_id(id);
        ui.scope_builder(at, |ui| {
            ui.set_max_width(width);
            value(ui)
        })
        .inner
    };
    let Some(left) = left else {
        return ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(room);
                    named(ui);
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(2.0 * GAP);
                    value(ui, room - 2.0 * GAP)
                })
                .inner
            })
            .inner;
    };
    ui.horizontal_top(|ui| {
        let size = egui::vec2(left, ui.spacing().interact_size.y);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let gap = GAP - ui.spacing().item_spacing.x;
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_size(size);
            named(ui);
        });
        ui.add_space(gap);
        value(ui, room - left - GAP)
    })
    .inner
}

/// 欄 1 行: 名前を左の列に、値を右の列に描く。add には名前の id を渡す（値の欄の `labelled_by` に）
pub fn row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
    row_with(ui, name, "", None::<fn(&mut Ui)>, add)
}

/// [`row`] に、名前の説明 hint（空なら無し）と、名前のすぐ後ろに置く印 mark を付ける
pub fn row_marked<R>(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    mark: impl FnOnce(&mut Ui),
    add: impl FnOnce(&mut Ui, egui::Id) -> R,
) -> R {
    row_with(ui, name, hint, Some(mark), add)
}

fn row_with<R>(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    mark: Option<impl FnOnce(&mut Ui)>,
    add: impl FnOnce(&mut Ui, egui::Id) -> R,
) -> R {
    // 値の幅は描くまで分からないので、前のフレームの幅で決める（初めてのときは数の欄の幅とみなす）
    let key = ui.next_auto_id().with(("fields-row", name));
    let line = ui.spacing().interact_size.y * 1.5;
    let mut w = Widths {
        col: name_width(ui),
        name: text_width(ui, name, egui::TextStyle::Body),
        value: ui.data(|d| d.get_temp(key)).unwrap_or(80.0),
    };
    if mark.is_some() {
        w.name += MARK;
    }
    let id = std::cell::Cell::new(egui::Id::NULL);
    let label = |ui: &mut Ui| {
        let text = RichText::new(name).color(theme::weak_text(ui.visuals()));
        let mut r = ui.label(text);
        if !hint.is_empty() {
            r = r.on_hover_text(hint);
        }
        if let Some(mark) = mark {
            mark(ui);
        }
        id.set(r.id);
    };
    let (out, size) = place(ui, w, label, |ui| {
        let r = ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
            ui.horizontal_wrapped(|ui| add(ui, id.get()))
        });
        (r.inner.inner, r.inner.response.rect.size())
    });
    // 折り返した値は、次の行に置いて幅いっぱいを使う
    let need = if size.y > line { 1e4 } else { size.x };
    if need != w.value {
        ui.data_mut(|d| d.insert_temp(key, need));
        if need > w.value {
            ui.ctx().request_discard("a value needs more room");
        }
    }
    out
}

/// チェックの行: 名前はチェックの横に書き、値の列にそろえる。値の列に入らない長い名前は、左端から書く
pub fn check(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    check_marked(ui, on, name, None::<fn(&mut Ui)>)
}

/// 部品を並べ、入らない物は次の行に送る（部品の字の途中では折らない）
pub fn flow<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        add(ui)
    })
    .inner
}

/// 折り返す行（[`flow`]・[`row`]）の中で、続けて置く幅 w の組が行の残りに入らなければ、次の行から始める
pub fn keep(ui: &mut Ui, w: f32) {
    let used = ui.cursor().left() > ui.max_rect().left() + 0.5;
    if used && w > ui.available_size_before_wrap().x {
        ui.end_row();
    }
}

/// [`check`] に、名前のすぐ後ろに置く印 mark を付ける
pub fn check_marked(
    ui: &mut Ui,
    on: &mut bool,
    name: &str,
    mark: Option<impl FnOnce(&mut Ui)>,
) -> egui::Response {
    let s = ui.spacing();
    let mut w = s.icon_width + s.icon_spacing + text_width(ui, name, egui::TextStyle::Button);
    if mark.is_some() {
        w += MARK;
    }
    let left = name_width(ui) + GAP;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if left + w <= room(ui) {
            ui.add_space(left);
        }
        ui.set_max_width(room(ui));
        let r = ui.checkbox(on, name);
        if let Some(mark) = mark {
            ui.add_space(4.0);
            mark(ui);
        }
        r
    })
    .inner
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    /// 書いている間に値の欄が広がって次の行に移っても、フォーカスを保ち、続けて書ける
    #[test]
    fn a_growing_value_keeps_the_focus() {
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(260.0, 120.0))
            .build_ui_state(
                |ui, t: &mut String| {
                    row(ui, "A long name", |ui, id| {
                        ui.add(egui::TextEdit::singleline(t).desired_width(60.0))
                            .labelled_by(id);
                        let _ = ui.button(format!("b{}", " wide".repeat(t.len())));
                    });
                },
                String::new(),
            );
        let top = |h: &egui_kittest::Harness<'_, String>| {
            h.get_by_role(egui::accesskit::Role::TextInput).rect().top()
        };
        let y = top(&h);
        h.get_by_role(egui::accesskit::Role::TextInput).focus();
        h.run_steps(2);
        for c in ["1", "2", "3", "4"] {
            h.event(egui::Event::Text(c.into()));
            h.run_steps(3);
        }
        assert_eq!(h.state(), "1234");
        assert!(top(&h) > y + 10.0, "the value did not move below the name");
    }
}
