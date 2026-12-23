//! メニュー・右クリックの欄・浮かせた一覧の共通の部品。どれも窓に入らなければ縦に送る（Web 版の低い窓で下の項目が
//! 選べなかった）。GUI のメニューは `ui.menu_button`・`Response::context_menu` を直に呼ばず、ここの [`menu_button`]・
//! [`context_menu`]（入力欄があれば [`context_form`]）・[`scroll`] を使う（`public/clippy.toml`・根の `clippy.toml` の `disallowed-methods` で止める）。
//! キーボード（Shift+F10）で開く右クリックの欄（レンズデータ・マルチコンフィグで共通）もここ。中身は右クリックと同じ関数で描き、
//! 選んだ・Esc・外のクリックで閉じる

use egui::{Id, InnerResponse, IntoAtoms, Key, Pos2, Response, Ui};

/// 一覧の窓の高さ: 開いた位置から窓の下まで（低すぎる位置でも 200）。大きさを測るだけの最初のフレームは窓いっぱい
/// （入りきる長さなら、egui が窓に収まる位置へ動かす。下の余白で測ると、窓の下のほうで開いた欄が短いまま決まる）
pub fn list_height(ui: &Ui) -> f32 {
    let win = ui.ctx().content_rect();
    // 欄の枠の余白と線
    let line = ui.visuals().window_stroke.width;
    let m = ui.spacing().menu_margin;
    if ui.is_sizing_pass() {
        return (win.height() - m.sum().y - 2.0 * line).max(200.0);
    }
    let top = ui.next_widget_position().y;
    // 引くのは枠の分だけ（それより多く引くと、窓の下に接した欄がフレームごとに縮む）
    (win.bottom() - top - m.bottom as f32 - line).max(200.0)
}

/// 中身を、開いた位置から窓の下までの高さで縦に送れるように描く（入る間は送りを出さない）
pub fn scroll<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let h = list_height(ui);
    scroll_in(ui, h, body)
}

/// ボタンから開いた欄を、ボタンの下と上の広いほうに収まる高さで描く。どちらにも入らない長さをそのままにすると、欄が
/// 開いたボタン（ポインタの下）に重なり、続けて押すと項目を選んでしまう
pub fn dropdown<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.layer_id().id.with("room");
    if ui.is_sizing_pass() {
        // 最初のフレームの欄は、必ずボタンのすぐ下にある
        let win = ui.ctx().content_rect();
        let frame = ui.spacing().menu_margin.sum().y + 2.0 * ui.visuals().window_stroke.width;
        let top = ui.next_widget_position().y;
        let above = top - win.top() - ui.spacing().interact_size.y - 2.0 * frame;
        let below = win.bottom() - top - frame;
        ui.data_mut(|d| d.insert_temp(id, above.max(below).max(200.0)));
    }
    let room = ui.data(|d| d.get_temp(id)).unwrap_or(f32::INFINITY);
    let h = list_height(ui).min(room);
    scroll_in(ui, h, body)
}

fn scroll_in<R>(ui: &mut Ui, h: f32, body: impl FnOnce(&mut Ui) -> R) -> R {
    // 送りの欄は親の高さも超えない。浮かせた欄の親の高さは初めは 400（`Spacing::default_area_size`）、次からは前の
    // フレームの高さなので、広げておかないと窓に余白があっても 400 で切れる
    ui.set_max_height(h);
    egui::ScrollArea::vertical()
        .max_height(h)
        .show(ui, body)
        .inner
}

/// `ui.menu_button` の中身を縦に送れるように描く（下の項目まで届くメニュー）。メニューの中のメニューは横に開くので、
/// 窓いっぱいまで使う
pub fn menu_button<'a, R>(
    ui: &mut Ui,
    atoms: impl IntoAtoms<'a>,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    let nested = egui::containers::menu::is_in_menu(ui);
    #[allow(clippy::disallowed_methods)]
    ui.menu_button(atoms, |ui| {
        if nested {
            scroll(ui, add)
        } else {
            dropdown(ui, add)
        }
    })
}

/// `Response::context_menu` の中身を [`scroll`] で描く
pub fn context_menu(r: &Response, add: impl FnOnce(&mut Ui)) -> Option<InnerResponse<()>> {
    #[allow(clippy::disallowed_methods)]
    r.context_menu(|ui| scroll(ui, add))
}

/// 中に入力欄のある右クリックの欄。[`context_menu`] は中を押すとすぐ閉じるので、欄を押して打てない。こちらは外を押すか、
/// 中身が `ui.close()` を呼んだときだけ閉じる（操作を選んだら呼ぶ）
pub fn context_form(r: &Response, add: impl FnOnce(&mut Ui)) -> Option<InnerResponse<()>> {
    egui::Popup::context_menu(r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| scroll(ui, add))
}

/// 欄 `ui` の中の部品がフォーカスを持っている
pub(super) fn typing_in(ui: &Ui) -> bool {
    let focused = ui.memory(|m| m.focused());
    let at = focused.and_then(|id| ui.ctx().read_response(id));
    at.is_some_and(|r| r.layer_id == ui.layer_id())
}

/// 右クリックの欄を開くキー（Shift+F10）が押された
pub fn menu_key(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.shift && i.key_pressed(Key::F10))
}

/// `pos` に浮かせた欄を出す。`add` は中身を描き、何かを選んだら true を返す。
/// 戻り値は欄を閉じるとき true（選んだ・Esc・外のクリック。`fresh`（開いたフレーム）の外のクリックは数えない）
pub fn float_menu(
    ui: &Ui,
    id: Id,
    pos: Pos2,
    max_width: f32,
    fresh: bool,
    add: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let mut done = false;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_max_width(max_width);
                done = scroll(ui, add);
            });
        });
    // この Esc は欄のもの（下の選択・重ねた区画まで閉じない）
    done || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        || (!fresh && area.response.clicked_elsewhere())
}
