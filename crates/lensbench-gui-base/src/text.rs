//! 値の文字

use crate::i18n::{n_, tr, trf};

/// スポットの枠の下の RMS 半径（r は unit の値）。枠に入るものを [`fitting`] で選べるように、長い順の書き方
pub fn rms_radius(r: f64, unit: &str) -> [String; 3] {
    let r = lensbench_core::text::fmt_sig(r, 3);
    [
        trf("RMS radius {} {}", &[&r, &unit]),
        format!("RMS {r} {unit}"),
        format!("{r} {unit}"),
    ]
}

/// 枠が狭くて [`rms_radius`] のいちばん長い書き方が入らないときに、枠の並びの上に出す字
pub const RMS_LEGEND: &str = n_("Numbers under the boxes: RMS radius");

/// スクロールの中の図で素のホイールを回したときの案内。mac は動いている所が Mac か（修飾キーの名前が違う）
pub fn wheel_hint(mac: bool) -> &'static str {
    match mac {
        true => tr("⌘+wheel or pinch to zoom"),
        false => tr("Ctrl+wheel or pinch to zoom"),
    }
}

/// 図の道具「囲んで拡大」の説明。mac は [`wheel_hint`] と同じ
pub fn zoom_area_tip(mac: bool) -> &'static str {
    match mac {
        true => tr("Zoom to area: drag a box (also ⌘+drag)"),
        false => tr("Zoom to area: drag a box (also Ctrl+drag)"),
    }
}

/// [`wheel_hint`] を出す時間 [s]
pub const WHEEL_HINT_SECS: f64 = 1.5;

/// 並べて見せる書き方をそろえて選ぶ: 書き方ごとのいちばん広い幅 widths のうち、幅 w に入る最初のもの。どれも入らなければ最後
pub fn fitting(widths: &[f32], w: f32) -> usize {
    let last = widths.len().saturating_sub(1);
    // 丸めで 1 行に入らないと言わないように
    (widths.iter().position(|&x| x <= w + 0.5)).unwrap_or(last)
}

/// [`rms_radius`] の説明
pub const RMS_TIP: &str = n_("Root mean square distance of the rays from their centroid (a radius, not a diameter). The dashed circle is the Airy disk: when the spot is smaller than it, diffraction sets the real blur (see the PSF or the encircled energy)");

/// 縮尺の長さの文字（1 mm 以上は mm、1 µm 以上は µm、それより短ければ nm）
pub fn length(mm: f64) -> String {
    let (v, unit) = if mm >= 1.0 {
        (mm, "mm")
    } else if mm >= 1e-3 {
        (mm * 1e3, "µm")
    } else {
        (mm * 1e6, "nm")
    };
    // 1・2・5×10^n なので桁は丸めるだけでよい（浮動小数の誤差を消す）
    let v = (v * 1e6).round() / 1e6;
    format!("{} {unit}", lensbench_core::text::fmt_sig(v, 3))
}

/// 2D のレイアウトの点 p の座標の字。横は z、縦は y（xz なら x）で、どちらもグローバル座標（基準の面から）。unfold は
/// 展開した図（横は元の軸に沿って展開した位置で、グローバルの z ではない）。桁は 1 画素（px_per_mm は 1 mm の長さ）が
/// 見分けられる所まで
pub fn figure_point(p: [f64; 2], px_per_mm: f64, xz: bool, unfold: bool) -> String {
    let d = px_per_mm.log10().ceil().clamp(0.0, 6.0) as usize;
    let num = |x: f64| {
        let t = format!("{x:.d$}");
        // 丸めて 0 になる負の数
        match t.strip_prefix('-') {
            Some(u) if u.bytes().all(|b| matches!(b, b'0' | b'.')) => u.to_string(),
            _ => t,
        }
    };
    let head = if unfold { tr("Unfolded") } else { "" };
    let line = format!(
        "{head} z {}  {} {} mm",
        num(p[0]),
        if xz { "x" } else { "y" },
        num(p[1])
    );
    line.trim_start().to_string()
}

/// 途中で止まる光線を描いていない図の断り（n は描いていない数。無ければ None）
pub fn hidden_rays(n: usize) -> Option<String> {
    (n > 0).then(|| trf("Rays stopped on the way, not drawn: {}", &[&n]))
}

/// 機構部品の詳しい形で、描けずに除いた面のある図の断り（n は面の数。無ければ None）
pub fn missing_faces(n: usize) -> Option<String> {
    (n > 0).then(|| trf("Faces of the detailed mech shapes left out: {}", &[&n]))
}

/// 書き換え用の数の字（丸めない。無限大は `Infinity`）
pub fn edit_num(x: f64) -> String {
    if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else {
        format!("{x}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_points() {
        let t = |s, xz, un| figure_point([12.3456, -0.0004], s, xz, un);
        assert_eq!(t(1.0, false, false), "z 12  y 0 mm");
        assert_eq!(t(8.0, true, false), "z 12.3  x 0.0 mm");
        assert_eq!(t(2e4, false, false), "z 12.34560  y -0.00040 mm");
        assert!(t(8.0, false, true).ends_with(" z 12.3  y 0.0 mm"));
        assert_ne!(t(8.0, false, true), t(8.0, false, false));
    }

    #[test]
    fn lengths() {
        assert_eq!(length(20.0), "20 mm");
        assert_eq!(length(1.0), "1 mm");
        assert_eq!(length(0.5), "500 µm");
        assert_eq!(length(0.002), "2 µm");
        assert_eq!(length(0.0005), "500 nm");
        let mm = lensbench_draw::scale::nice_length(0.03).unwrap();
        assert_eq!(length(mm), "20 µm");
    }
}
