//! 開口・遮蔽の要素が図の断面で光を遮る区間

use super::*;

/// 開口・遮蔽が断面（縦 iv: 0 = x, 1 = y）で光を遮る区間 [mm]（要素の真ん中から縦の向き）。
/// 開口は縁から外へ 14 pt（s は図の 1 mm の画面の長さ）
pub(super) fn ap_segments(p: &Pick, iv: usize, s: f64) -> Vec<(f64, f64)> {
    let dy = p.decenter[iv];
    match p.ap().shape {
        ApShape::Obscuration => {
            let (lo, hi) = (p.ap().min.max(0.0), p.semi);
            if lo <= 0.0 {
                vec![(dy - hi, dy + hi)]
            } else {
                vec![(dy + lo, dy + hi), (dy - hi, dy - lo)]
            }
        }
        ApShape::Spider => {
            // 中心の腕の幅と、断面の向きに沿う腕（半径 semi まで）
            let hw = p.ap().spider_width.max(0.0) / 2.0;
            let mut v = vec![(dy - hw, dy + hw)];
            let n = p.ap().spider_arms.max(1);
            for k in 0..n {
                let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                let (c, s) = (a.cos(), a.sin());
                let (along, across) = if iv == 0 { (c, s) } else { (s, c) };
                if across.abs() < 1e-9 {
                    v.push(if along > 0.0 {
                        (dy, dy + p.semi)
                    } else {
                        (dy - p.semi, dy)
                    });
                }
            }
            v
        }
        _ => {
            let h = match p.ap().shape {
                ApShape::Circle => p.semi,
                _ => p.ap().half[iv],
            };
            let edge = 14.0 / s;
            let mut v = vec![(dy + h, dy + h + edge), (dy - h - edge, dy - h)];
            // 輪帯（内径）は真ん中を遮る
            if p.ap().shape == ApShape::Circle && p.ap().min > 0.0 {
                v.push((dy - p.ap().min, dy + p.ap().min));
            }
            v
        }
    }
}
