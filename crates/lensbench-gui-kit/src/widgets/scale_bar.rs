//! 図の縮尺（スケールバー）の当て板。長さの刻みと棒・字の置き方は [`lensbench_draw::scale`]、ここは字を組んで
//! egui で描く

use crate::draw as cv;
use egui::{Align2, Color32, FontId, Painter, Pos2, Stroke};
use lensbench_draw::geom::Align;
use lensbench_draw::scale;

/// 長さの文字（1 mm 以上は mm、1 µm 以上は µm、それより短ければ nm）
pub fn length_text(mm: f64) -> String {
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

/// 縮尺の文字の字体
fn font() -> FontId {
    FontId::proportional(11.0)
}

/// 縮尺（文字と棒を合わせた箱）の高さ。文字を組んだ高さから求める（日本語の字体では µ などで行が高くなる）
pub fn height(ctx: &egui::Context) -> f32 {
    let th = ctx.fonts_mut(|f| {
        f.layout_no_wrap("200 µm nm".into(), font(), Color32::WHITE)
            .size()
            .y
    });
    th + 2.0 + 5.0
}

/// 縮尺を描く。px_per_mm は図の 1 mm の画面の長さ、max_px は棒の長さの上限、anchor は棒と文字を合わせた箱の
/// 角（align の向き。棒は寄せる側にそろえ、文字は棒の上の真ん中）。長さが決まらなければ描かない
pub fn draw(
    painter: &Painter,
    anchor: Pos2,
    align: Align2,
    px_per_mm: f64,
    max_px: f32,
    color: Color32,
) {
    let Some(mm) = scale::auto_length(px_per_mm, max_px) else {
        return;
    };
    draw_len(painter, anchor, align, px_per_mm, mm, color);
}

/// 長さ mm を決めた縮尺を描く（[`draw`] と同じ置き方。利用者が長さを指定したとき）
pub fn draw_len(
    painter: &Painter,
    anchor: Pos2,
    align: Align2,
    px_per_mm: f64,
    mm: f64,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(length_text(mm), font(), color);
    let one = |a: egui::Align| match a {
        egui::Align::Min => Align::Min,
        egui::Align::Center => Align::Center,
        egui::Align::Max => Align::Max,
    };
    let al = [one(align.x()), one(align.y())];
    let Some(b) = scale::bar(cv::v(anchor), al, px_per_mm, mm, cv::vv(galley.size())) else {
        return;
    };
    let st = Stroke::new(1.5_f32, color);
    for [p0, p1] in b.lines {
        painter.line_segment([cv::pos(p0), cv::pos(p1)], st);
    }
    painter.galley(cv::pos(b.text), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_texts() {
        assert_eq!(length_text(20.0), "20 mm");
        assert_eq!(length_text(1.0), "1 mm");
        assert_eq!(length_text(0.5), "500 µm");
        assert_eq!(length_text(0.002), "2 µm");
        assert_eq!(length_text(0.0005), "500 nm");
        assert_eq!(length_text(scale::nice_length(0.03).unwrap()), "20 µm");
    }
}
