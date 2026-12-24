//! 配色の設定と色の値（デザイン案（解析ビュー）の色）。`dark` は暗い配色か。ツールキットの部品の配色へ当てる所は
//! ツールキットの側（egui は lensbench-gui-kit の `theme`）。

use lensbench_draw::color::Rgba;
use lensbench_draw::view2d::Style2;
use lensbench_draw::view3d::Style3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    #[default]
    Dark,
    Light,
    /// OS の明暗に合わせる
    System,
}

/// アクセント色の候補（デザイン案の 4 色）
pub const ACCENTS: [[u8; 3]; 4] = [
    [0x4D, 0xB6, 0xFF],
    [0x7C, 0x9C, 0xFF],
    [0x3D, 0xD6, 0xB5],
    [0xFF, 0x9F, 0x43],
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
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

/// アクセント色で書く字・線の色。明るい配色では、白い地と選んだ所の薄いアクセント色の地で読める濃さにする
pub fn accent_ink(dark: bool, accent: [u8; 3]) -> Rgba {
    let [r, g, b] = accent.map(|x| if dark { x } else { x / 2 });
    Rgba::hex(u32::from_be_bytes([0, r, g, b]))
}

/// 波長・視野・重ねた状態の色（短い波長から。デザイン案の F・d・C と光線の色）。色の数を超えたレイアウトの光線は、
/// 線の種類で見分ける（[`lensbench_draw::rays::dash`]）
pub fn series(i: usize) -> Rgba {
    const C: [u32; lensbench_draw::rays::COLORS] = [
        0x4DB6FF, 0x8FD19E, 0xFF9F43, 0xFF7A6B, 0xC792EA, 0xF2C94C, 0x5FD7D7, 0xE6E9EE,
    ];
    Rgba::hex(C[i % C.len()])
}

/// 波長 [µm] の色（青 0.45 → 赤 0.68、範囲の外は端の色）
pub fn wave_color(um: f64) -> Rgba {
    let t = ((um - 0.45) / (0.68 - 0.45)).clamp(0.0, 1.0) as f32;
    let stops = [0x6FA8FF, 0x8FD19E, 0xF2C94C, 0xFF7A6B].map(Rgba::hex);
    let x = t * 3.0;
    let i = (x.floor() as usize).min(2);
    let f = x - i as f32;
    let (a, b) = (stops[i], stops[i + 1]);
    let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * f).round() as u8;
    Rgba::rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// 明暗の配色で分ける色
const fn pick(dark: bool, d: u32, l: u32) -> Rgba {
    Rgba::hex(if dark { d } else { l })
}

/// 弱い文字（パネルの見出しなど）
pub const fn weak_text(dark: bool) -> Rgba {
    pick(dark, 0x9AA3AF, 0x5B6573)
}

/// 誤りの文字・印（色は場所ごとに書かずここから取る）
pub const fn error(dark: bool) -> Rgba {
    pick(dark, 0xFF7A6B, 0xC0392B)
}

/// 注意（計算中・確かめてほしい値）
pub const fn warn(dark: bool) -> Rgba {
    pick(dark, 0xF2C94C, 0x9A6A00)
}

/// うまくいった・準備ができた
pub const fn ok(dark: bool) -> Rgba {
    pick(dark, 0x8FD19E, 0x2E7D32)
}

/// 今の状態（条件の帯の状態、状態の表の今の列、状態ごとに変える値の印）
pub const fn state(dark: bool) -> Rgba {
    pick(dark, 0xC4A7FF, 0x6B4BC3)
}

/// 前の結果より良い（小さい）差
pub const fn better(dark: bool) -> Rgba {
    ok(dark)
}

/// 前の結果より悪い（大きい）差。誤りの赤とは別の橙にする
pub const fn worse(dark: bool) -> Rgba {
    pick(dark, 0xFF9F43, 0xB85C00)
}

/// 図の上で選んだものの強調（面の縁・ガラスマップの点）
pub const fn highlight(dark: bool) -> Rgba {
    pick(dark, 0xFF8A3D, 0xE06C00)
}

/// 図の線・字の一番強い色（像面・板）
pub const fn strong(dark: bool) -> Rgba {
    pick(dark, 0xE6E9EE, 0x000000)
}

/// 図の光軸の線
pub const fn axis(dark: bool) -> Rgba {
    pick(dark, 0x262C35, 0xBEBEBE)
}

/// 図のセンサ
pub const fn sensor(dark: bool) -> Rgba {
    pick(dark, 0xFF8F00, 0xFF6400)
}

/// 解析の図の色と語
pub fn style_plot(dark: bool) -> lensbench_draw::plot::Style<'static> {
    lensbench_draw::plot::Style {
        ink: pick(dark, 0xE6E9EE, 0x222222),
        weak: weak_text(dark),
        back: pick(dark, 0x1E2227, 0xF7F8FA),
        series: &series,
        wave: &wave_color,
        intensity: crate::i18n::tr("Intensity"),
    }
}

/// 2D のレイアウトの色（断面のガラスは半透明）
pub fn style2(dark: bool, accent: Rgba) -> Style2<'static> {
    Style2 {
        accent,
        weak: weak_text(dark),
        glass: if dark {
            Rgba::unmultiplied(0x2B, 0x4A, 0x66, 150)
        } else {
            Rgba::unmultiplied(0xCD, 0xE4, 0xF8, 200)
        },
        mirror: Rgba::unmultiplied(0x9A, 0xA3, 0xAF, 160),
        mech_fill: Rgba::unmultiplied(0x9A, 0x8C, 0x7A, 0x60),
        mech_line: Rgba::hex(0x7A6C5A),
        highlight: highlight(dark),
        axis: axis(dark),
        image: strong(dark),
        sensor: sensor(dark),
        series: &series,
    }
}

/// 3D のレイアウトの色（面の陰を付ける前。陰を付けて塗るので不透明）
pub fn style3(dark: bool, accent: Rgba) -> Style3<'static> {
    Style3 {
        glass: pick(dark, 0x4A7AA6, 0x9CC6EC),
        mirror: Rgba::hex(0xA8AFB8),
        plate: strong(dark),
        sensor: sensor(dark),
        mech: Rgba::hex(0x9A8C7A),
        accent,
        series: &series,
    }
}
