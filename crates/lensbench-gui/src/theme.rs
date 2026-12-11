//! 配色（暗い計測器風・明るい・OS に合わせる）とアクセント色。デザイン案（解析ビュー）の色に合わせる。

use egui::{Color32, CornerRadius, Stroke, Theme, ThemePreference, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) enum Mode {
    #[default]
    Dark,
    Light,
    /// OS の明暗に合わせる
    System,
}

/// アクセント色の候補（デザイン案の 4 色）
pub(crate) const ACCENTS: [[u8; 3]; 4] = [
    [0x4D, 0xB6, 0xFF],
    [0x7C, 0x9C, 0xFF],
    [0x3D, 0xD6, 0xB5],
    [0xFF, 0x9F, 0x43],
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Look {
    pub mode: Mode,
    pub accent: [u8; 3],
}

impl Default for Look {
    fn default() -> Self {
        Look {
            mode: Mode::Dark,
            accent: ACCENTS[0],
        }
    }
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// 波長・視野の色（短い波長から。デザイン案の F・d・C と光線の色）
pub(crate) fn series(i: usize) -> Color32 {
    const C: [u32; 8] = [
        0x4DB6FF, 0x8FD19E, 0xFF9F43, 0xFF7A6B, 0xC792EA, 0xF2C94C, 0x5FD7D7, 0xE6E9EE,
    ];
    rgb(C[i % C.len()])
}

/// 波長 [µm] の色（青 0.45 → 赤 0.68、範囲の外は端の色）
pub(crate) fn wave_color(um: f64) -> Color32 {
    let t = ((um - 0.45) / (0.68 - 0.45)).clamp(0.0, 1.0) as f32;
    let stops = [rgb(0x6FA8FF), rgb(0x8FD19E), rgb(0xF2C94C), rgb(0xFF7A6B)];
    let x = t * 3.0;
    let i = (x.floor() as usize).min(2);
    let f = x - i as f32;
    let (a, b) = (stops[i], stops[i + 1]);
    let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * f).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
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
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent);
    v
}

/// 窓の配色に使う（パネルの見出しの文字など）
pub(crate) fn weak_text(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0x9AA3AF)
    } else {
        rgb(0x5B6573)
    }
}

/// 誤りの文字・印（色は場所ごとに書かずここから取る）
pub(crate) fn error(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0xFF7A6B)
    } else {
        rgb(0xC0392B)
    }
}

/// 注意（計算中・確かめてほしい値）
pub(crate) fn warn(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0xF2C94C)
    } else {
        rgb(0x9A6A00)
    }
}

/// うまくいった・準備ができた
pub(crate) fn ok(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0x8FD19E)
    } else {
        rgb(0x2E7D32)
    }
}

/// 前の結果より良い（小さい）差
pub(crate) fn better(v: &Visuals) -> Color32 {
    ok(v)
}

/// 前の結果より悪い（大きい）差。誤りの赤とは別の橙にする
pub(crate) fn worse(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0xFF9F43)
    } else {
        rgb(0xB85C00)
    }
}

/// 図の上で選んだものの強調（面の縁・ガラスマップの点）
pub(crate) fn highlight(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0xFF8A3D)
    } else {
        rgb(0xE06C00)
    }
}

/// 図のガラスの塗り（断面は半透明、3D は面の陰を付けて塗るので不透明）
pub(crate) fn glass_fill(v: &Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_rgba_unmultiplied(0x2B, 0x4A, 0x66, 150)
    } else {
        Color32::from_rgba_unmultiplied(0xCD, 0xE4, 0xF8, 200)
    }
}

/// 3D の図のガラスの色（陰を付ける前）
pub(crate) fn glass_3d(v: &Visuals) -> Color32 {
    if v.dark_mode {
        rgb(0x4A7AA6)
    } else {
        rgb(0x9CC6EC)
    }
}

/// 図の鏡・BS の分ける面の塗り
pub(crate) fn mirror_fill(_v: &Visuals) -> Color32 {
    Color32::from_rgba_unmultiplied(0x9A, 0xA3, 0xAF, 160)
}

/// 3D の図の鏡の色（陰を付ける前）
pub(crate) fn mirror_3d(_v: &Visuals) -> Color32 {
    rgb(0xA8AFB8)
}

/// 図の機構部品の塗りと縁
pub(crate) fn mech_fill(_v: &Visuals) -> Color32 {
    Color32::from_rgba_unmultiplied(0x9A, 0x8C, 0x7A, 0x60)
}
pub(crate) fn mech_line(_v: &Visuals) -> Color32 {
    rgb(0x7A6C5A)
}
/// 3D の図の機構部品の色（陰を付ける前）
pub(crate) fn mech_3d(_v: &Visuals) -> Color32 {
    rgb(0x9A8C7A)
}

/// 3D の座標軸 x・y・z の色
pub(crate) const AXES: [Color32; 3] = [
    Color32::from_rgb(0xD9, 0x53, 0x4F),
    Color32::from_rgb(0x4C, 0xAF, 0x50),
    Color32::from_rgb(0x42, 0x8B, 0xCA),
];

pub(crate) fn apply(ctx: &egui::Context, look: &Look) {
    let a = Color32::from_rgb(look.accent[0], look.accent[1], look.accent[2]);
    for (theme, mut v) in [(Theme::Dark, dark(a)), (Theme::Light, light(a))] {
        v.selection.bg_fill = a.gamma_multiply(if v.dark_mode { 0.45 } else { 0.35 });
        v.selection.stroke = Stroke::new(1.0_f32, a);
        v.hyperlink_color = a;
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
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        // 表（egui_extras 0.38）のセルの余白。0.37 までは item_spacing をセルの間に空けていたので、その半分を余白にして
        // 行の間隔（行の高さ＋6）と列の間隔（＋8）を前と同じにする。表はどれも `edge_margin(false)` で外の縁の余白を
        // 表の外へ出し、中身を表の周りと揃える（縁にも余白を取ると中身が右下へずれ、右端の列が欠ける）
        s.visuals.table.cell_margin = egui::Margin::symmetric(4, 3);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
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

/// 初めて触られたら（タッチの画面と分かったら）指の大きさの見た目に当て直す。毎フレーム呼ぶ
pub(crate) fn follow_touch(ctx: &egui::Context, look: &Look) {
    let touch = ctx.input(|i| i.has_touch_screen());
    if touch && !ctx.data(|d| d.get_temp::<bool>(touch_id()).unwrap_or(false)) {
        apply(ctx, look);
    }
}

/// アクセント色
pub(crate) fn accent(look: &Look) -> Color32 {
    Color32::from_rgb(look.accent[0], look.accent[1], look.accent[2])
}
