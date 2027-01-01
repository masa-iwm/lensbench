//! パネルが共有する小さな部品。文字の欄・表のセルの数の読み、補完の並べ方、JSON の数の読み、図の拡大・移動の操作

use crate::draw as cv;
use egui::{Pos2, Response, Ui, Vec2};

pub mod a11y;
pub mod cell;
pub mod cell_ime;
pub mod choices;
pub mod fields;
pub mod fig_nav;
pub mod help;
pub mod key_turn;
pub mod mark;
pub mod menu;
pub mod mods;
pub mod name_edit;
pub mod num;
pub mod outside;
pub mod pick_rows;
pub mod scale_bar;
pub mod sheet;
pub mod soft_kbd;
pub mod word;
pub use num::{plain_number, Num};
pub use word::word;
#[cfg(test)]
mod ui_tests;

/// 自前で描く図（レイアウト・スポット・ガラスマップなど）に名前を付ける（AccessKit の木に画像として出て、
/// 読み上げ・画面の試験が図を探せる）。name は図の種類と、何の図かが分かる短い文を作る関数（AccessKit が
/// 要るときだけ呼ばれ、要らない exe では文字列を作らない）。name は egui の Context を握ったまま呼ばれるので、中で
/// ui・ctx（data・style など）を読まない（読むと止まる）
pub fn name_figure(r: &egui::Response, name: impl Fn() -> String) {
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, r.enabled(), name()));
}

/// 見出しの無い入力欄（薄い字の例だけのもの）に名前を付ける（AccessKit の木に出て、読み上げ・画面の試験が欄を
/// 探せる）。egui の TextEdit は薄い字を木に出さないので、その文を名前にし、値は欄の文字のまま
pub fn name_field(r: &egui::Response, name: &str, text: &str) {
    r.widget_info(|| {
        let mut w = egui::WidgetInfo::labeled(egui::Role::TextInput, r.enabled(), name);
        w.current_text_value = Some(text.to_owned());
        w
    });
}

fn refused_id() -> egui::Id {
    egui::Id::unique("lensbench-refused-text")
}

/// 欄を離れたときに断った字の理由を置く（値は元のまま。欄はもう書き換え中でないので、アプリが下の行に出す）
pub fn refuse(ctx: &egui::Context, why: String) {
    ctx.data_mut(|d| d.insert_temp(refused_id(), why));
    ctx.request_repaint();
}

/// 前に見てから断った字があれば、その理由
pub fn take_refused(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp(refused_id()))
}

/// 折り返す行（`horizontal_wrapped`）で、幅 w の塊が行の残りに入らなければ先に折り返す。ComboBox や組にした
/// 部品は行の端で折り返されず、パネルの右で切れるので、その前に呼ぶ
pub fn wrap_before(ui: &mut egui::Ui, w: f32) {
    // 折り返す行の available_width は折り返した後の幅（行の全幅）を返すので、行の残りはカーソルから測る
    // 行の先頭（左端）では折り返さない（塊がパネルより広いと空の行ができる）
    let at_start = ui.cursor().left() <= ui.max_rect().left() + 0.5;
    if !at_start && ui.max_rect().right() - ui.cursor().left() < w {
        ui.end_row();
    }
}

/// [`wrap_before`] の、ComboBox n 個（とその前の名前 label_w）の幅
pub fn combos_width(ui: &egui::Ui, n: usize, label_w: f32) -> f32 {
    let s = ui.spacing();
    n as f32 * (s.combo_width + s.item_spacing.x) + label_w
}

/// 表の土台。セルの中身は左から、行の高さの真ん中に並べる。`TableBuilder` は置く所の並べ方（ふつうは上から下）を
/// そのまま継ぐので、直に使うと字が行の上に寄り、右寄せ（縦は真ん中）の数と同じ行で高さがずれる
#[allow(clippy::disallowed_methods)] // ここが共通の入口
pub fn table(ui: &mut Ui) -> egui_extras::TableBuilder<'_> {
    egui_extras::TableBuilder::new(ui).cell_layout(egui::Layout::left_to_right(egui::Align::Center))
}

/// 縦に送る欄 area を、縦のスクロールバーが右の余白 margin の中に出るように描く。egui のバーは中身の上に重なるので、そのままだと
/// 欄の右端のボタン（表の行の「✖」など）がバーの下になって押せない。中身の幅はバーが出ても出なくても同じ
pub fn scroll_beside<R>(
    ui: &mut Ui,
    margin: f32,
    area: egui::ScrollArea,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let rect = ui.available_rect_before_wrap();
    let s = ui.spacing().scroll;
    let (width, inside) = (rect.width(), s.floating_allocated_width);
    let mut wide = rect;
    wide.max.x += margin;
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(wide));
    side.spacing_mut().scroll.floating_allocated_width = s.bar_width;
    let r = area.show(&mut side, |ui| {
        // 中の横に送る表などは、これまでどおり
        ui.spacing_mut().scroll.floating_allocated_width = inside;
        ui.set_max_width(width.min(ui.available_width()));
        add(ui)
    });
    ui.allocate_rect(side.min_rect().intersect(rect), egui::Sense::hover());
    r.inner
}

/// 横に流す表の下の余白（横のスクロールバーが最後の行に重ならない）。ScrollArea::horizontal の中、表の後に置く
pub fn scroll_gap(ui: &mut egui::Ui) {
    let s = ui.spacing().scroll;
    ui.add_space(s.bar_width + s.bar_inner_margin + s.bar_outer_margin + 2.0);
}

use lensbench_draw::nav::{self as nav, BoxZoom, Tool};
pub use lensbench_draw::nav::{FigMenu, NavOpts, PanZoom, ZOOM_STEP};

/// 図・グラフの上の拡大・移動の操作の当て板。決まり（どの入力が何の操作になるか）は [`lensbench_draw::nav`] にあり、
/// ここは egui の入力を [`nav::Input`] に直し、囲んで拡大の状態を図ごとに egui の一時データに持ち、右下の道具・
/// 右クリックのメニュー・案内を egui で出すだけ。タッチの長押しは egui の右クリックと同じ扱いでメニュー
fn box_id(resp: &Response) -> egui::Id {
    resp.id.with("box_zoom")
}

fn box_state(ui: &Ui, resp: &Response) -> BoxZoom {
    ui.data(|d| d.get_temp(box_id(resp)).unwrap_or_default())
}

/// タッチの画面か（一度でも触られた）。タッチでは図の道具を常に出し、指で押せる大きさにする
pub fn touch_screen(ui: &Ui) -> bool {
    ui.input(|i| i.has_touch_screen())
}

/// 2 本以上の指で触っている間の、指の中心の場所と動き（ピンチの拡大縮小は `zoom_delta` に入る）
pub fn multi_touch(ui: &Ui) -> Option<(Pos2, Vec2)> {
    ui.input(|i| i.multi_touch())
        .filter(|m| m.num_touches >= 2)
        .map(|m| (m.center_pos, m.translation_delta))
}

/// 道具のボタンの場所（[`nav::tool_rects`] を画面の矩形で）
fn tool_rects(rect: egui::Rect, touch: bool) -> Vec<(Tool, egui::Rect)> {
    nav::tool_rects(cv::rect2(rect), touch)
        .into_iter()
        .map(|(t, r)| (t, cv::rect(r)))
        .collect()
}

/// 囲んで拡大のドラッグ中か（図は左ドラッグのほかの役（選ぶ・動かす・回す・移動）をしない）
pub fn box_zooming(ui: &Ui, resp: &Response) -> bool {
    box_state(ui, resp).drag.is_some()
}

/// そのフレームのドラッグ（[`nav::pans`] に渡す分）
fn drag_of(ui: &Ui, resp: &Response) -> nav::Drag {
    nav::Drag {
        any: resp.dragged(),
        primary: resp.dragged_by(egui::PointerButton::Primary),
        middle: resp.dragged_by(egui::PointerButton::Middle),
        space: ui.input(|i| i.key_down(egui::Key::Space)),
        multi_touch: multi_touch(ui).is_some(),
    }
}

/// 移動のドラッグ中か（[`nav::pans`]。囲んで拡大の間は除く）
pub fn pan_zoom_pans(ui: &Ui, resp: &Response, left_pans: bool) -> bool {
    nav::pans(drag_of(ui, resp), left_pans, box_zooming(ui, resp))
}

/// 図がキーを受けるか: ポインタが図の上にあるか図にフォーカスがあり、ほかの欄（入力欄・表）がキーを取っていない
pub fn keys_active(ui: &Ui, resp: &Response) -> bool {
    (resp.hovered() || resp.has_focus()) && ui.memory(|m| m.focused().is_none_or(|f| f == resp.id))
}

/// egui の修飾キー
fn mods(m: egui::Modifiers) -> nav::Mods {
    nav::Mods {
        command: m.command,
        alt: m.alt,
        none: m.is_none(),
    }
}

/// このフレームに押したキー（図がキーを受けないときは空）
fn keys_of(ui: &Ui, resp: &Response) -> nav::Keys {
    if !keys_active(ui, resp) {
        return nav::Keys::default();
    }
    use egui::Key;
    ui.input(|i| {
        let k = |key| i.key_pressed(key);
        nav::Keys {
            active: true,
            home: k(Key::Home),
            plus: k(Key::Plus) || k(Key::Equals),
            minus: k(Key::Minus),
            fit: k(Key::Num0) || k(Key::F),
            backspace: k(Key::Backspace),
            arrows: [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
            ]
            .map(k),
        }
    })
}

/// `resp`（click_and_drag で取った図の場所）の上の操作を読む（決め事は [`NavOpts`]、決まりは [`nav::read`]）。
/// 拡大したホイールは外のスクロールに渡さない。右下の道具・囲んだ枠・案内は、図を描いた後に [`paint_zoom_tools`] で描く
pub fn pan_zoom(ui: &Ui, resp: &Response, opts: NavOpts) -> PanZoom {
    let rect = resp.rect;
    let mut st = box_state(ui, resp);
    let touch = touch_screen(ui);
    let hovered = ui.rect_contains_pointer(rect);
    let mut tool = None;
    if st.tools_shown(hovered, touch) {
        for (t, b) in tool_rects(rect, touch) {
            let tip = tool_tip(t, ui.ctx().os().is_mac());
            let r = ui.interact(b, resp.id.with(("zoom_tool", t)), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
            if r.on_hover_text(tip).clicked() {
                tool = Some(t);
            }
        }
    }
    // resp の値は ctx の入力を読むので、ui.input の中では読まない（同じ錠を二度取って止まる）
    let (mods, escape, press_origin, zoom_delta, zoom_delta_2d, scroll) = ui.input(|i| {
        (
            mods(i.modifiers),
            i.key_pressed(egui::Key::Escape),
            i.pointer.press_origin(),
            i.zoom_delta(),
            i.zoom_delta_2d(),
            i.smooth_scroll_delta,
        )
    });
    let inp = nav::Input {
        rect: cv::rect2(rect),
        hovered,
        hover: resp.hover_pos().map(cv::v),
        tool,
        escape,
        drag_started: resp.drag_started_by(egui::PointerButton::Primary),
        press_origin: press_origin.map(cv::v),
        pointer: resp.interact_pointer_pos().map(cv::v),
        drag: drag_of(ui, resp),
        drag_delta: cv::vv(resp.drag_delta()),
        double_clicked: resp.double_clicked(),
        multi: multi_touch(ui).map(|(c, d)| (cv::v(c), cv::vv(d))),
        mods,
        keys: keys_of(ui, resp),
        zoom_delta,
        zoom_delta_2d: cv::vv(zoom_delta_2d),
        scroll: cv::vv(scroll),
    };
    let r = nav::read(&inp, &mut st, opts);
    ui.data_mut(|d| d.insert_temp(box_id(resp), st));
    let mut out = r.pz;
    if r.eat_scroll {
        ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    }
    if r.hint {
        fig_nav::show_hint(ui, resp);
    }
    fig_nav::context_menu(resp, opts, &mut out);
    fig_nav::tick_shot(ui, resp);
    if r.crosshair {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    out
}

/// このフレームの Ctrl（⌘）＋ホイールとピンチの拡大の倍率（素のホイールは読まず外のスクロールに残す）。拡大したら外に渡さない
pub fn take_wheel_zoom(ui: &Ui) -> Option<f32> {
    // Ctrl（⌘）＋ホイールとピンチは egui が zoom_delta にする（そのときスクロールの量は 0）
    let f = ui.input(|i| i.zoom_delta());
    if (f - 1.0).abs() <= 1e-6 {
        return None;
    }
    ui.ctx().input_mut(|i| {
        i.smooth_scroll_delta = Vec2::ZERO;
    });
    Some(f)
}

/// 図の道具の説明。mac は動いている OS（ブラウザの中でも）が Mac か
fn tool_tip(t: Tool, mac: bool) -> &'static str {
    match t {
        Tool::In => lensbench_gui_base::i18n::tr("Zoom in"),
        Tool::Out => lensbench_gui_base::i18n::tr("Zoom out"),
        Tool::Area => lensbench_gui_base::text::zoom_area_tip(mac),
        Tool::Fit => lensbench_gui_base::i18n::tr(
            "Fit all (also Home, 0 or F, or double-click an empty spot)",
        ),
    }
}

/// [`pan_zoom`] の右下の道具と、囲んでいる枠を描く（図を描いた後に呼ぶ）
pub fn paint_zoom_tools(ui: &Ui, resp: &Response) {
    // 図の画像を写す間（印刷の間は操作を止めてある）は道具・案内を描かない
    let shot = fig_nav::pending_shot(ui.ctx()).is_some_and(|s| s.fig == resp.id);
    if shot || crate::image_util::shooting(ui.ctx()) || !ui.is_enabled() {
        return;
    }
    fig_nav::paint_hint(ui, resp);
    let st = box_state(ui, resp);
    let p = ui.painter_at(resp.rect);
    if let Some(b) = st.shown_box().map(cv::rect) {
        let c = ui.visuals().selection.bg_fill;
        p.rect(
            b,
            0.0,
            c.gamma_multiply(0.15),
            egui::Stroke::new(1.0_f32, c),
            egui::StrokeKind::Inside,
        );
    }
    let touch = touch_screen(ui);
    if !st.tools_shown(ui.rect_contains_pointer(resp.rect), touch) {
        return;
    }
    for (t, b) in tool_rects(resp.rect, touch) {
        let id = resp.id.with(("zoom_tool", t));
        let w = match ui.ctx().read_response(id) {
            Some(r) => ui
                .style()
                .interact_selectable(&r, t == Tool::Area && st.armed),
            None => ui.visuals().widgets.inactive,
        };
        p.rect(
            b,
            4.0,
            w.weak_bg_fill,
            w.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let font = egui::FontId::proportional(match (t == Tool::Fit, touch) {
            (true, false) => 12.0,
            (true, true) => 15.0,
            (false, _) => 14.0,
        });
        let col = w.text_color();
        match t {
            Tool::Area => {
                // 点線の四角（字形に依らない）
                let r = b.shrink(if touch { 9.0 } else { 6.0 });
                let pts = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                p.extend(egui::Shape::dashed_line(
                    &pts,
                    egui::Stroke::new(1.0_f32, col),
                    2.0,
                    2.0,
                ));
            }
            Tool::In | Tool::Out => {
                // ＋・－（字形に依らない）
                let c = b.center();
                let h = if touch { 8.0 } else { 5.0 };
                let s = egui::Stroke::new(if touch { 2.0_f32 } else { 1.5 }, col);
                p.line_segment([c - egui::vec2(h, 0.0), c + egui::vec2(h, 0.0)], s);
                if t == Tool::In {
                    p.line_segment([c - egui::vec2(0.0, h), c + egui::vec2(0.0, h)], s);
                }
            }
            Tool::Fit => {
                p.text(
                    b.center(),
                    egui::Align2::CENTER_CENTER,
                    lensbench_gui_base::i18n::tr("Fit"),
                    font,
                    col,
                );
            }
        }
    }
}

/// 中身 `body` をスクロールする所 `area` に描く。画面の外の紙（[`crate::image_util::off_screen`]）では、全部をそのまま描く
pub fn scrolled<R>(
    ui: &mut egui::Ui,
    area: egui::ScrollArea,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    if crate::image_util::off_screen(ui.ctx()) {
        return ui.scope(body).inner;
    }
    area.show(ui, body).inner
}
