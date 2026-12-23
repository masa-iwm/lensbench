//! 図の縮尺（スケールバー）の刻みと置き方。長さの軸の無い図（レイアウト図・スポット図・3D の正射影）に、きりの
//! よい長さの棒とその長さを出す。拡大縮小に合わせて長さを選び直す。字はツールキットの側が組んで大きさを渡す

use crate::geom::{anchor, v2, Align, V2};

/// 幅 `width` の図の縮尺の棒の長さの上限 [px]
pub fn max_width(width: f32) -> f32 {
    (width / 5.0).clamp(40.0, 160.0)
}

/// 1・2・5×10^n mm のうち、max_mm 以下で最大の長さ。max_mm が正でなければ None
pub fn nice_length(max_mm: f64) -> Option<f64> {
    if !(max_mm.is_finite() && max_mm > 0.0) {
        return None;
    }
    let e = max_mm.log10().floor();
    let p = 10f64.powf(e);
    let m = max_mm / p;
    let k = if m >= 5.0 {
        5.0
    } else if m >= 2.0 {
        2.0
    } else {
        1.0
    };
    Some(k * p)
}

/// 1・2・5×10^n mm のうち、min_mm 以上で最小の長さ（スポット図の自動の枠の幅）。min_mm が正でなければ None
pub fn nice_up(min_mm: f64) -> Option<f64> {
    let d = nice_length(min_mm)?;
    if d >= min_mm * (1.0 - 1e-12) {
        return Some(d);
    }
    let e = d.log10().floor();
    let m = (d / 10f64.powf(e)).round();
    Some(
        if m < 2.0 {
            2.0
        } else if m < 5.0 {
            5.0
        } else {
            10.0
        } * 10f64.powf(e),
    )
}

/// 縮尺の棒と字の場所
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// 棒と、両端の縦の短い線
    pub lines: [[V2; 2]; 3],
    /// 字の左上
    pub text: V2,
}

/// 長さ mm の縮尺を置く。px_per_mm は図の 1 mm の画面の長さ、text は組んだ字の大きさ、anchor は棒と字を合わせた
/// 箱の角（align の向き。棒は寄せる側にそろえ、字は棒の上の真ん中）。棒が短すぎれば None
pub fn bar(anchor_at: V2, align: [Align; 2], px_per_mm: f64, mm: f64, text: V2) -> Option<Bar> {
    let w = (mm * px_per_mm) as f32;
    if w.is_nan() || w < 4.0 {
        return None;
    }
    let th = text.y + 2.0;
    // 棒と字を合わせた箱を anchor に置く
    let r = anchor(align, anchor_at, v2(w.max(text.x), th + 5.0));
    // 棒は箱の寄せる側にそろえる（左下なら左端から）
    let x0 = match align[0] {
        Align::Min => r.left(),
        Align::Center => r.center().x - w / 2.0,
        Align::Max => r.right() - w,
    };
    let x1 = x0 + w;
    let y = r.bottom() - 2.0;
    let tick = |x: f32| [v2(x, y - 4.0), v2(x, y + 1.0)];
    let tx = ((x0 + x1) / 2.0 - text.x / 2.0).max(r.left());
    Some(Bar {
        lines: [[v2(x0, y), v2(x1, y)], tick(x0), tick(x1)],
        text: v2(tx, r.top()),
    })
}

/// 棒の長さの上限 max_px に入る、きりのよい長さ [mm]
pub fn auto_length(px_per_mm: f64, max_px: f32) -> Option<f64> {
    nice_length(max_px as f64 / px_per_mm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_lengths() {
        assert_eq!(nice_length(1.0), Some(1.0));
        assert_eq!(nice_length(1.9), Some(1.0));
        assert_eq!(nice_length(2.0), Some(2.0));
        assert_eq!(nice_length(4.99), Some(2.0));
        assert_eq!(nice_length(7.0), Some(5.0));
        assert_eq!(nice_length(73.0), Some(50.0));
        assert!((nice_length(0.03).unwrap() - 0.02).abs() < 1e-12);
        assert_eq!(nice_length(0.0), None);
        assert_eq!(nice_length(f64::NAN), None);
        assert_eq!(nice_up(1.0), Some(1.0));
        assert_eq!(nice_up(1.1), Some(2.0));
        assert_eq!(nice_up(2.5), Some(5.0));
        assert_eq!(nice_up(7.0), Some(10.0));
        assert!((nice_up(0.031).unwrap() - 0.05).abs() < 1e-12);
    }

    /// 左下に寄せた棒は箱の左端から、字は棒の上の真ん中。短すぎる棒は出さない
    #[test]
    fn bar_places_line_and_text() {
        let b = bar(
            v2(10.0, 100.0),
            [Align::Min, Align::Max],
            2.0,
            20.0,
            v2(30.0, 12.0),
        )
        .unwrap();
        // 箱: 幅 40・高さ 12+2+5=19、左下が (10, 100)
        assert_eq!(b.lines[0], [v2(10.0, 98.0), v2(50.0, 98.0)]);
        assert_eq!(b.lines[1], [v2(10.0, 94.0), v2(10.0, 99.0)]);
        assert_eq!(b.text, v2(15.0, 81.0));
        // 右に寄せて字が棒より広ければ、箱は字の幅で、棒は箱の右端に
        let b = bar(
            v2(10.0, 100.0),
            [Align::Max, Align::Max],
            1.0,
            10.0,
            v2(30.0, 12.0),
        )
        .unwrap();
        assert_eq!(b.lines[0], [v2(0.0, 98.0), v2(10.0, 98.0)]);
        assert_eq!(b.text, v2(-10.0, 81.0));
        assert!(bar(V2::ZERO, [Align::Min, Align::Min], 1.0, 3.0, V2::ZERO).is_none());
        assert_eq!(auto_length(2.0, 90.0), Some(20.0));
    }
}
