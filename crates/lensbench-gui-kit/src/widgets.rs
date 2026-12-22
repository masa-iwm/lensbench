//! パネルが共有する小さな部品。文字の欄・表のセルの数の読み、補完の並べ方、JSON の数の読み、図の拡大・移動の操作

use crate::draw as cv;
use egui::{Pos2, Response, Ui, Vec2};
use serde_json::Value;

use lensbench_gui_base::i18n::trf;

pub mod a11y;
pub mod cell;
pub mod cell_ime;
pub mod choices;
pub mod fields;
pub mod fig_nav;
pub mod help;
pub mod key_turn;
pub mod menu;
pub mod name_edit;
pub mod num;
pub mod pick_rows;
pub mod scale_bar;
pub mod sheet;
pub mod soft_kbd;
pub use num::Num;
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

/// 文字の欄の数。空は None、数でない・有限でない（inf・nan）は誤り（`what` は欄の名前）
pub fn parse_num(s: &str, what: &str) -> Result<Option<f64>, String> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(Some)
        .ok_or_else(|| trf("Value of {} is not a number: {}", &[&what, &t]))
}

/// 横に流す表の下の余白（横のスクロールバーが最後の行に重ならない）。ScrollArea::horizontal の中、表の後に置く
pub fn scroll_gap(ui: &mut egui::Ui) {
    let s = ui.spacing().scroll;
    ui.add_space(s.bar_width + s.bar_inner_margin + s.bar_outer_margin + 2.0);
}

/// 候補の並べ方: 前方一致なら Some(true)、名前か説明の部分一致なら Some(false)、合わなければ None。
/// 名前・説明・打った文字は同じ大小（小文字か大文字）に揃えて渡す（補完つきの欄で共通）
pub fn match_rank(name: &str, desc: &str, q: &str) -> Option<bool> {
    if name.starts_with(q) {
        Some(true)
    } else if name.contains(q) || desc.contains(q) {
        Some(false)
    } else {
        None
    }
}

/// JSON の数（inf は `{"$f": "inf"}`）。数でなければ None
pub fn json_num(v: &Value) -> Option<f64> {
    if let Some(x) = v.as_f64() {
        return Some(x);
    }
    match v.get("$f").and_then(Value::as_str) {
        Some("inf") => Some(f64::INFINITY),
        Some("-inf") => Some(f64::NEG_INFINITY),
        _ => None,
    }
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
            let tip = tool_tip(t);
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

fn tool_tip(t: Tool) -> &'static str {
    match t {
        Tool::In => lensbench_gui_base::i18n::tr("Zoom in"),
        Tool::Out => lensbench_gui_base::i18n::tr("Zoom out"),
        Tool::Area => {
            lensbench_gui_base::i18n::tr("Zoom to area: drag a box (also Ctrl+drag, ⌘+drag on Mac)")
        }
        Tool::Fit => lensbench_gui_base::i18n::tr(
            "Fit all (also Home, 0 or F, or double-click an empty spot)",
        ),
    }
}

/// [`pan_zoom`] の右下の道具と、囲んでいる枠を描く（図を描いた後に呼ぶ）
pub fn paint_zoom_tools(ui: &Ui, resp: &Response) {
    // 図の画像を写す間は道具・案内を描かない
    if fig_nav::pending_shot(ui.ctx()).is_some_and(|s| s.fig == resp.id) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_num_rejects_non_finite() {
        assert_eq!(parse_num(" 2.5 ", "x"), Ok(Some(2.5)));
        assert_eq!(parse_num("  ", "x"), Ok(None));
        for s in ["inf", "-inf", "nan", "NaN", "abc"] {
            assert!(parse_num(s, "x").is_err(), "{s}");
        }
    }

    #[test]
    fn match_rank_orders() {
        assert_eq!(match_rank("n-bk7", "schott", "n-b"), Some(true));
        assert_eq!(match_rank("n-bk7", "schott", "bk"), Some(false));
        assert_eq!(match_rank("n-bk7", "schott", "sch"), Some(false));
        assert_eq!(match_rank("n-bk7", "schott", "zz"), None);
    }

    #[test]
    fn json_num_reads_inf() {
        assert_eq!(json_num(&json!(3)), Some(3.0));
        assert_eq!(json_num(&json!({"$f": "inf"})), Some(f64::INFINITY));
        assert_eq!(json_num(&json!({"$f": "-inf"})), Some(f64::NEG_INFINITY));
        assert_eq!(json_num(&json!("x")), None);
    }
}
