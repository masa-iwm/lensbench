//! メニュー・右クリックの欄・浮かせた一覧の共通の部品。どれも窓に入らなければ縦に送る（Web 版の低い窓で下の項目が
//! 選べなかった）。GUI のメニューは `ui.menu_button`・`Response::context_menu` を直に呼ばず、ここの [`menu_button`]・
//! [`context_menu`]・[`scroll`] を使う（`public/clippy.toml`・根の `clippy.toml` の `disallowed-methods` で止める）。
//! キーボード（Shift+F10）で開く右クリックの欄（レンズデータ・多重構成で共通）もここ。中身は右クリックと同じ関数で描き、
//! 選んだ・Esc・外のクリックで閉じる

use egui::{Id, InnerResponse, IntoAtoms, Key, Pos2, Response, Ui};

/// 一覧の窓の高さ: 開いた位置から窓の下まで（低すぎる位置でも 200）
pub(crate) fn list_height(ui: &Ui) -> f32 {
    let top = ui.next_widget_position().y;
    (ui.ctx().content_rect().bottom() - top - 16.0).max(200.0)
}

/// 中身を、開いた位置から窓の下までの高さで縦に送れるように描く（入る間は送りを出さない）
pub fn scroll<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .max_height(list_height(ui))
        .show(ui, body)
        .inner
}

/// `ui.menu_button` の中身を [`scroll`] で描く（下の項目まで届くメニュー）
pub fn menu_button<'a, R>(
    ui: &mut Ui,
    atoms: impl IntoAtoms<'a>,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    #[allow(clippy::disallowed_methods)]
    ui.menu_button(atoms, |ui| scroll(ui, add))
}

/// `Response::context_menu` の中身を [`scroll`] で描く
pub fn context_menu(r: &Response, add: impl FnOnce(&mut Ui)) -> Option<InnerResponse<()>> {
    #[allow(clippy::disallowed_methods)]
    r.context_menu(|ui| scroll(ui, add))
}

/// 右クリックの欄を開くキー（Shift+F10）が押された
pub(crate) fn menu_key(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.shift && i.key_pressed(Key::F10))
}

/// `pos` に浮かせた欄を出す。`add` は中身を描き、何かを選んだら true を返す。
/// 戻り値は欄を閉じるとき true（選んだ・Esc・外のクリック。`fresh`（開いたフレーム）の外のクリックは数えない）
pub(crate) fn float_menu(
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
    done || ui.input(|i| i.key_pressed(Key::Escape))
        || (!fresh && area.response.clicked_elsewhere())
}
