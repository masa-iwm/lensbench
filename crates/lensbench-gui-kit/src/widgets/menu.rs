//! メニュー・右クリックの欄・浮かせた一覧の共通の部品。どれも窓に入らなければ縦に送る（Web 版の低い窓で下の項目が
//! 選べなかった）。GUI のメニューは `ui.menu_button`・`Response::context_menu` を直に呼ばず、ここの [`menu_button`]・
//! [`context_menu`]（入力欄があれば [`context_form`]）・[`scroll`] を使う（`public/clippy.toml`・根の `clippy.toml` の `disallowed-methods` で止める）。
//! キーボード（Shift+F10）で開く右クリックの欄（レンズデータ・マルチコンフィグで共通）もここ。中身は右クリックと同じ関数で描き、
//! 選んだ・Esc・外のクリックで閉じる

use egui::containers::menu::{MenuState, SubMenu};
use egui::{
    FocusDirection, Id, InnerResponse, IntoAtoms, Key, Modifiers, Popup, Pos2, Response, Ui,
};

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
    menu_button_in(ui, atoms, false, add)
}

/// [`menu_button`]。中を押しても閉じない（数の欄や、続けて切り替える印のあるメニュー。済んだら `ui.close()` を呼ぶ）
pub fn menu_button_stay<'a, R>(
    ui: &mut Ui,
    atoms: impl IntoAtoms<'a>,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    menu_button_in(ui, atoms, true, add)
}

/// [`menu_button`]。`keep_open` なら、中を押しても閉じない（外を押すか、中身が `ui.close()` を呼んだときだけ閉じる。
/// 印の付く項目を続けて切り替えられる）。中のメニューの閉じ方は、根のメニューのものに従う
fn menu_button_in<'a, R>(
    ui: &mut Ui,
    atoms: impl IntoAtoms<'a>,
    keep_open: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    if !egui::containers::menu::is_in_menu(ui) {
        if keep_open {
            let config = egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let (response, inner) = egui::containers::menu::MenuButton::new(atoms)
                .config(config)
                .ui(ui, |ui| dropdown(ui, add));
            return InnerResponse::new(inner.map(|i| i.inner), response);
        }
        #[allow(clippy::disallowed_methods)]
        return ui.menu_button(atoms, |ui| dropdown(ui, add));
    }
    let parent = ui.layer_id().id;
    let row = egui::Rect::from_min_size(
        ui.next_widget_position(),
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
    );
    #[allow(clippy::disallowed_methods)]
    ui.menu_button(atoms, |ui| {
        let r = scroll(ui, add);
        // Esc で閉じるのは一番内のメニューだけ（egui は全部閉じる）。ポインタが開いた項目の上なら、閉じてもまた開くので
        // egui に任せる
        let over = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| row.contains(p));
        if !over && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            MenuState::from_id(ui.ctx(), parent, |s| s.open_item = None);
        }
        r
    })
}

/// 帯で開いているメニュー（[`bar`] が覚える）
#[derive(Clone, Copy)]
struct Open {
    /// 開いた欄の id
    popup: Id,
    /// 名前にフォーカスを置いてキーで開いた（閉じてもフォーカスを残す）
    keyed: bool,
    /// 最後に見たポインタの位置。ここから動いたときだけ、載った名前へ移る（止まっているポインタは、キーで移った
    /// メニューを戻さない）。コマごとの動き（`pointer.delta`）で見ると、帯を描かないコマの移動を落とす
    pointer: Option<Pos2>,
}

/// キー（Alt・F10）で帯に移っている間の様子（[`enter_bar`]）
#[derive(Clone, Copy)]
struct Keyed {
    /// 今の名前の番号
    at: usize,
    /// 移る前にフォーカスを持っていた部品
    back: Option<Id>,
    /// 名前にフォーカスを置くのはこれから（帯に移った）。置いた後にフォーカスが離れたら、帯を離れたと見る
    new: bool,
}

fn keyed_id() -> Id {
    Id::unique("menu-bar-keyed")
}

fn keyed(ctx: &egui::Context) -> Option<Keyed> {
    ctx.data(|d| d.get_temp(keyed_id()))
}

/// Alt だけを押して離した（ほかのキー・ボタン・送りと一緒に使った Alt、窓を替えた Alt は数えない）。毎フレーム呼ぶ。
/// Web 版はブラウザが、macOS は字を打つのに Alt を使うので、受けない
pub fn alt_alone(ctx: &egui::Context) -> bool {
    use egui::Event;
    if cfg!(target_arch = "wasm32") || ctx.os().is_mac() {
        return false;
    }
    let id = Id::unique("menu-bar-alt");
    let mut down = ctx.data(|d| d.get_temp(id)).unwrap_or(false);
    let was = down;
    let mut hit = false;
    let focused = ctx.input(|i| {
        for e in &i.events {
            match e {
                Event::Key {
                    key: Key::AltLeft | Key::AltRight,
                    pressed,
                    repeat,
                    modifiers: m,
                    ..
                } => match pressed {
                    // AltGr は Ctrl と一緒に届く
                    true => {
                        down = (down || !repeat) && !(m.ctrl || m.shift || i.pointer.any_down())
                    }
                    false => hit = std::mem::take(&mut down),
                },
                Event::PointerMoved(_) | Event::MouseMoved(_) | Event::ModifiersChanged(_) => {}
                _ => (down, hit) = (false, false),
            }
        }
        i.focused
    });
    down &= focused;
    if down != was {
        ctx.data_mut(|d| d.insert_temp(id, down));
    }
    hit && focused
}

/// キーで帯の最初のメニューの名前に移る。もう移っているか、メニューが開いていれば、閉じて元の場所に戻る
pub fn enter_bar(ctx: &egui::Context) {
    let open = Popup::is_any_open(ctx);
    if open {
        Popup::close_all(ctx);
    }
    if keyed(ctx).is_some() {
        leave_bar(ctx);
    } else if !open {
        let k = Keyed {
            at: 0,
            back: ctx.memory(|m| m.focused()),
            new: true,
        };
        ctx.data_mut(|d| d.insert_temp(keyed_id(), k));
        ctx.request_repaint();
    }
}

/// 開いているメニューを閉じ、キーで帯に移っていれば元の場所に戻る（ほかの窓・区画がキーを受ける前に呼ぶ）
pub fn leave(ctx: &egui::Context) {
    Popup::close_all(ctx);
    leave_bar(ctx);
}

/// 帯から、移る前の部品に戻る（部品が無かったなら、どこにもフォーカスを置かない。表のキーはそのとき表が受ける）
fn leave_bar(ctx: &egui::Context) {
    let Some(k) = keyed(ctx) else { return };
    ctx.data_mut(|d| d.remove::<Keyed>(keyed_id()));
    ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f);
        }
        if let Some(id) = k.back {
            m.request_focus(id);
        }
    });
    ctx.request_repaint();
}

/// どのメニューも開いていない帯の上のキー: ← → で隣の名前、↓ で開く（Enter・Space はボタンとして開く）、Esc で元の
/// 場所へ。`closed` は、このフレームにメニューが閉じた
fn walk_bar(ui: &Ui, buttons: &[Response], closed: bool) {
    let ctx = ui.ctx();
    let Some(mut k) = keyed(ctx) else { return };
    // ほかを押したら、押した先に任せる
    if ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released()) {
        ctx.data_mut(|d| d.remove::<Keyed>(keyed_id()));
        for b in buttons {
            b.surrender_focus();
        }
        return;
    }
    // ほかの部品がフォーカスを取ったら、取り返さない（メニューが閉じたコマは、項目にあったフォーカスを名前に戻す）
    let mut own = k.new || closed;
    if !own && !buttons.iter().any(Response::has_focus) {
        ctx.data_mut(|d| d.remove::<Keyed>(keyed_id()));
        return;
    }
    let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    // メニューの Esc は名前に戻るだけ。項目を選んで閉じたら、元の場所へ
    if closed != esc {
        return leave_bar(ctx);
    }
    // 名前と名前の間のキーは egui のフォーカスの動きに任せない（帯の外の部品へ移る）
    let hit = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let (left, right, down) = (
        hit(Key::ArrowLeft),
        hit(Key::ArrowRight),
        hit(Key::ArrowDown),
    );
    let tab = ctx.input(|i| i.key_pressed(Key::Tab));
    if tab {
        ctx.data_mut(|d| d.remove::<Keyed>(keyed_id()));
        return;
    }
    let n = buttons.len();
    k.at = (k.at.min(n - 1) + n + usize::from(right) - usize::from(left)) % n;
    k.new = false;
    own |= left || right;
    ctx.data_mut(|d| d.insert_temp(keyed_id(), k));
    let b = &buttons[k.at];
    if own {
        b.request_focus();
    }
    if down {
        Popup::open_id(ctx, Popup::default_response_id(b));
        ctx.request_repaint();
    }
    lock_arrows(ctx, b.id, !down);
}

/// 名前 id にフォーカスがある間、矢印と Esc で egui がフォーカスを動かさないようにする（false で戻す）
fn lock_arrows(ctx: &egui::Context, id: Id, on: bool) {
    let f = egui::EventFilter {
        horizontal_arrows: on,
        vertical_arrows: on,
        escape: on,
        ..Default::default()
    };
    ctx.memory_mut(|m| m.set_focus_lock_filter(id, f));
}

/// 横に並ぶメニューの帯。`add(ui, k)` は k 番目のメニューの中身を描く。名前のボタンを返す（メニューの中なら空）。1 つ開いている間は、ポインタを隣の名前に載せるか
/// ← → で隣が開く（子のメニューのある項目の → と、子のメニューの中の ← は egui の決まりのまま: 子に入る・戻る）。
/// メニューの中（「☰」にまとめた形）に置くと、子のメニューの並びになる。中を押しても閉じない（項目は選んだら `ui.close()` を呼ぶ。
/// 印の付く項目は呼ばずに、開いたまま続けて切り替える）
pub fn bar(ui: &mut Ui, names: &[&str], mut add: impl FnMut(&mut Ui, usize)) -> Vec<Response> {
    if egui::containers::menu::is_in_menu(ui) {
        for (k, n) in names.iter().enumerate() {
            menu_button(ui, *n, |ui| add(ui, k));
        }
        return Vec::new();
    }
    let ctx = ui.ctx().clone();
    let key = ui.scope_id().with("menu-bar");
    let was: Option<Open> = ui.data(|d| d.get_temp(key));
    // 押したキーがどのメニューの物かは、描く前（egui がフォーカスを動かす前）の様子で見る
    let focus = ctx.memory(|m| m.focused());
    let layer = focus
        .and_then(|f| ctx.read_response(f))
        .map(|r| r.layer_id.id);
    let sub = was.is_some_and(|o| MenuState::from_id(&ctx, o.popup, |s| s.open_item.is_some()));

    let names = names.iter().enumerate();
    let buttons: Vec<Response> = names
        .map(|(k, n)| menu_button_in(ui, *n, true, |ui| add(ui, k)).response)
        .collect();
    let popup = |k: usize| Popup::default_response_id(&buttons[k]);
    let Some(now) = (0..buttons.len()).find(|&k| Popup::is_id_open(&ctx, popup(k))) else {
        if let Some(o) = was {
            ui.data_mut(|d| d.remove::<Open>(key));
            // ポインタで開いたメニューが閉じた後のキー（Space など）で、また開かない
            for b in buttons.iter().filter(|_| !o.keyed) {
                b.surrender_focus();
            }
        }
        walk_bar(ui, &buttons, was.is_some());
        return buttons;
    };
    if let Some(k) = keyed(&ctx) {
        ctx.data_mut(|d| d.insert_temp(keyed_id(), Keyed { at: now, ..k }));
        // 開いたメニューの中へは egui の ↓ で入る
        lock_arrows(&ctx, buttons[now].id, false);
    }
    let pointer = ctx.pointer_latest_pos();
    let open = Open {
        popup: popup(now),
        keyed: was.map_or(buttons[now].has_focus(), |o| o.keyed),
        pointer,
    };
    ui.data_mut(|d| d.insert_temp(key, open));
    // メニューが替わったコマ。ここで来た移動とキーも見る（遅いコマでは、止める前の最後の移動がここに来る）
    let new = was.is_none_or(|o| o.popup != popup(now));
    if new {
        // ↓ で最初の項目へ入れるように、名前にフォーカスを置く
        buttons[now].request_focus();
    }

    let moved = was.is_some_and(|o| o.pointer != pointer);
    let over = buttons.iter().position(Response::hovered);
    let step = || {
        let dir = arrow(ui)?;
        if new {
            return was.map(|_| dir);
        }
        let in_menu = |id: Id| layer == Some(id);
        let mine = match dir {
            // 子のメニューの中の ← は、開いた項目へ戻る
            -1 => match focus {
                Some(f) => buttons[now].id == f || in_menu(popup(now)),
                None => !sub,
            },
            // 子のメニューのある項目の → は、子に入る
            _ => !focus.zip(layer).is_some_and(|(f, l)| {
                let child = SubMenu::id_from_widget_id(f);
                MenuState::from_id(&ctx, l, |s| s.open_item == Some(child))
            }),
        };
        mine.then_some(dir)
    };
    let n = buttons.len() as isize;
    let to = over
        .filter(|&k| moved && k != now)
        .or_else(|| step().map(|dir| (now as isize + dir).rem_euclid(n) as usize));
    if let Some(k) = to.filter(|&k| k != now) {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        Popup::open_id(&ctx, popup(k));
        ctx.request_repaint();
    }
    buttons
}

/// 押した ←（-1）・→（1）。字の欄に打っている間は None
fn arrow(ui: &Ui) -> Option<isize> {
    if ui.ctx().text_edit_focused() {
        return None;
    }
    let hit = |k| ui.input(|i| i.modifiers.is_none() && i.key_pressed(k));
    match (hit(Key::ArrowLeft), hit(Key::ArrowRight)) {
        (true, false) => Some(-1),
        (false, true) => Some(1),
        _ => None,
    }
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
    ui.input(|i| super::mods::of_key(i, &[Key::F10]).shift && i.key_pressed(Key::F10))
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
    super::outside::watch_menu(ui.ctx());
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
