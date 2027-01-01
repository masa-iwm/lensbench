//! 配色（暗い計測器風・明るい・OS に合わせる）とアクセント色を egui に当てる。色の値と設定の型は
//! [`lensbench_gui_base::colors`]。文字の印の色は、今の配色（`Visuals`）から引く口をここに置く。

use egui::{Color32, CornerRadius, Stroke, Theme, ThemePreference, Visuals};

use crate::draw::color;
use lensbench_gui_base::colors::{self, Look, Mode};

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// 波長・視野の色（[`colors::series`]）
pub fn series(i: usize) -> Color32 {
    color(colors::series(i))
}

/// 波長 [µm] の色（[`colors::wave_color`]）
pub fn wave_color(um: f64) -> Color32 {
    color(colors::wave_color(um))
}

fn dark(accent: Color32) -> Visuals {
    let mut v = Visuals::dark();
    let text = rgb(0xE6E9EE);
    let line = rgb(0x262C35);
    v.panel_fill = rgb(0x13171C);
    v.window_fill = rgb(0x161A20);
    v.extreme_bg_color = rgb(0x0F1216);
    v.faint_bg_color = rgb(0x1A1F26);
    v.code.bg_color = rgb(0x1A1F26);
    v.window_stroke = Stroke::new(1.0_f32, line);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = rgb(0x161A20);
    w.noninteractive.weak_bg_fill = rgb(0x161A20);
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, line);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, text);
    w.inactive.bg_fill = rgb(0x1A1F26);
    w.inactive.weak_bg_fill = rgb(0x1A1F26);
    w.inactive.bg_stroke = Stroke::new(1.0_f32, rgb(0x2F3640));
    w.inactive.fg_stroke = Stroke::new(1.0_f32, text);
    w.hovered.bg_fill = rgb(0x222831);
    w.hovered.weak_bg_fill = rgb(0x222831);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, accent.gamma_multiply(0.7));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, text);
    w.active.bg_fill = rgb(0x1F2A36);
    w.active.weak_bg_fill = rgb(0x1F2A36);
    w.active.bg_stroke = Stroke::new(1.0_f32, accent);
    w.active.fg_stroke = Stroke::new(2.0_f32, text);
    w.open.bg_fill = rgb(0x1F2A36);
    w.open.weak_bg_fill = rgb(0x1F2A36);
    w.open.fg_stroke = Stroke::new(1.0_f32, text);
    v
}

fn light(accent: Color32) -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = rgb(0xF4F6F8);
    v.window_fill = rgb(0xFFFFFF);
    v.extreme_bg_color = rgb(0xFFFFFF);
    v.faint_bg_color = rgb(0xEEF1F4);
    // 入力の欄は背景も白に近く、枠が無いと欄に見えない
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, rgb(0x9AA4B0));
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent);
    v
}

/// 弱い文字（パネルの見出しなど）
pub fn weak_text(v: &Visuals) -> Color32 {
    color(colors::weak_text(v.dark_mode))
}

/// 誤りの文字・印（色は場所ごとに書かずここから取る）
pub fn error(v: &Visuals) -> Color32 {
    color(colors::error(v.dark_mode))
}

/// 注意（計算中・確かめてほしい値）
pub fn warn(v: &Visuals) -> Color32 {
    color(colors::warn(v.dark_mode))
}

/// うまくいった・準備ができた
pub fn ok(v: &Visuals) -> Color32 {
    color(colors::ok(v.dark_mode))
}

/// 今の状態（条件の帯の状態、状態の表の今の列、状態ごとに変える値の印）
pub fn state(v: &Visuals) -> Color32 {
    color(colors::state(v.dark_mode))
}

/// 前の結果より良い（小さい）差
pub fn better(v: &Visuals) -> Color32 {
    color(colors::better(v.dark_mode))
}

/// 前の結果より悪い（大きい）差
pub fn worse(v: &Visuals) -> Color32 {
    color(colors::worse(v.dark_mode))
}

pub fn apply(ctx: &egui::Context, look: &Look) {
    let a = Color32::from_rgb(look.accent[0], look.accent[1], look.accent[2]);
    for (theme, mut v) in [(Theme::Dark, dark(a)), (Theme::Light, light(a))] {
        v.selection.bg_fill = a.gamma_multiply(if v.dark_mode { 0.45 } else { 0.35 });
        let ink = color(colors::accent_ink(v.dark_mode, look.accent));
        v.selection.stroke = Stroke::new(1.0_f32, ink);
        v.hyperlink_color = ink;
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(6);
        }
        v.slider_trailing_fill = true;
        ctx.set_visuals_of(theme, v);
    }
    ctx.set_theme(match look.mode {
        Mode::Dark => ThemePreference::Dark,
        Mode::Light => ThemePreference::Light,
        Mode::System => ThemePreference::System,
    });
    let touch = ctx.input(|i| i.has_touch_screen());
    ctx.all_styles_mut(|s| {
        // 選んだ行などへは 1 回で飛ぶ（egui の既定は 0.1〜0.3 秒かけて動き、選ぶたびに待たされる）
        s.scroll_animation = egui::style::ScrollAnimation::none();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        // 表（egui_extras 0.38）のセルの余白。0.37 までは item_spacing をセルの間に空けていたので、その半分を余白にして
        // 行の間隔（行の高さ＋6）と列の間隔（＋8）を前と同じにする。表はどれも `edge_margin(false)` で外の縁の余白を
        // 表の外へ出し、中身を表の周りと揃える（縁にも余白を取ると中身が右下へずれ、右端の列が欠ける）
        s.visuals.table.cell_margin = egui::Margin::symmetric(4, 3);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        // 送れる欄の細いバーは、マウスを乗せる前から見せる（egui の既定は乗せるまで見えず、表の右に続きがあると気付けない）
        s.spacing.scroll.dormant_handle_opacity = 0.5;
        s.spacing.scroll.floating_width = 3.0;
        if touch {
            // タッチ: ボタン・欄・スクロールのつまみを指で押せる大きさに
            s.spacing.button_padding = egui::vec2(10.0, 8.0);
            s.spacing.interact_size.y = 34.0;
            s.spacing.icon_width = 20.0;
            s.spacing.icon_width_inner = 12.0;
            s.spacing.scroll.bar_width = 14.0;
            s.spacing.scroll.floating = false;
        }
    });
    ctx.data_mut(|d| d.insert_temp(touch_id(), touch));
}

fn touch_id() -> egui::Id {
    egui::Id::unique("lensbench-touch-style")
}

/// 初めて触られたら（タッチの画面と分かったら）指の大きさの見た目に当て直し、候補の一覧（ComboBox）の高さを窓に
/// 合わせる。毎フレーム呼ぶ
pub fn follow_screen(ctx: &egui::Context, look: &Look) {
    let touch = ctx.input(|i| i.has_touch_screen());
    if touch && !ctx.data(|d| d.get_temp::<bool>(touch_id()).unwrap_or(false)) {
        apply(ctx, look);
    }
    let s = ctx.global_style();
    // 行の高さはフォントで変わる（Windows の日本語のフォントは、字の行が高い）
    let font = egui::TextStyle::Button.resolve(&s);
    let text = ctx.fonts_mut(|f| f.row_height(&font)) + 2.0 * s.spacing.button_padding.y;
    let row = text.max(s.spacing.interact_size.y) + s.spacing.item_spacing.y;
    let h = list_height(ctx.content_rect().height(), row);
    if s.spacing.combo_height != h {
        ctx.all_styles_mut(|s| s.spacing.combo_height = h);
    }
}

/// 候補の一覧の高さ。egui の既定の 200 では 7 つ目が隠れる。窓の真ん中の欄から開いても上か下に収まり、浮かせた欄の
/// 初めの高さ 400（`Spacing::default_area_size`）も超えない高さにする。入りきらないときに続きがあると分かるように、
/// 一番下の行は半分だけ見せる
fn list_height(window: f32, row: f32) -> f32 {
    const FRAME: f32 = 16.0;
    let room = ((window - row) / 2.0 - FRAME).clamp(200.0, 400.0 - FRAME);
    ((room / row - 0.5).floor() + 0.5) * row
}

/// アクセント色
pub fn accent(look: &Look) -> Color32 {
    Color32::from_rgb(look.accent[0], look.accent[1], look.accent[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::rgba;

    /// 候補の一覧は、窓の半分と 400 に収まり、一番下の行が半分だけ見える
    #[test]
    fn lists_show_half_of_the_last_row() {
        for (window, row, rows) in [
            (860.0, 28.0, 13.5),
            (768.0, 28.0, 12.5),
            (500.0, 28.0, 7.5),
            (300.0, 28.0, 6.5),
            (800.0, 40.0, 8.5),
        ] {
            assert_eq!(list_height(window, row), rows * row, "{window} {row}");
        }
    }

    /// 明るい配色でも、選んだ所の字とリンクの字は地との明るさの比が 4.5 以上（WCAG の本文の線。どのアクセント色でも）
    #[test]
    fn accent_text_is_readable_on_light() {
        let lum = |c: egui::Rgba| 0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b();
        for accent in colors::ACCENTS {
            let ctx = egui::Context::default();
            let mode = Mode::Light;
            apply(&ctx, &Look { mode, accent });
            let v = &ctx.style_of(Theme::Light).visuals;
            let picked = v.window_fill.blend(v.selection.bg_fill);
            for (ground, text) in [
                (picked, v.selection.stroke.color),
                (v.window_fill, v.hyperlink_color),
            ] {
                let ratio = (lum(ground.into()) + 0.05) / (lum(text.into()) + 0.05);
                assert!(ratio >= 4.5, "{accent:?}: {ratio}");
            }
        }
    }

    /// 図の光軸・像面・センサの色は、部品の配色（egui に当てたもの）の枠線・強い字・注意の色と同じ
    #[test]
    fn figure_colors_match_the_visuals() {
        let ctx = egui::Context::default();
        apply(&ctx, &Look::default());
        for theme in [Theme::Dark, Theme::Light] {
            let v = &ctx.style_of(theme).visuals;
            assert_eq!(v.dark_mode, theme == Theme::Dark);
            let d = v.dark_mode;
            assert_eq!(
                colors::axis(d),
                rgba(v.widgets.noninteractive.bg_stroke.color)
            );
            assert_eq!(colors::strong(d), rgba(v.strong_text_color()));
            assert_eq!(colors::sensor(d), rgba(v.warn_fg_color));
        }
    }
}
