//! 2D のレイアウト図の断面: 立体と面を局所の yz 面・xz 面で切った線

use super::{Face, Solid};
use lensbench_core::math::V3;

/// 2D の断面: 立体の外形（局所の yz 面で切った閉じた折れ線）を大域座標で返す。
/// 凸多面体の立体（[`Solid::poly`]）は大域の yz 面へ投影した外形
pub fn solid_section(sd: &Solid, n: usize) -> Vec<V3> {
    if let Some(p) = &sd.poly {
        return p.outline(2, 1);
    }
    let mut pts = Vec::with_capacity(2 * n + 4);
    let r = sd.rim;
    let f = &sd.front;
    let ys = |n: usize| -> Vec<f64> {
        (0..=n)
            .map(|i| -r + 2.0 * r * i as f64 / n as f64)
            .collect()
    };
    for y in ys(n) {
        pts.push(f.point(0.0, y));
    }
    for y in ys(n).into_iter().rev() {
        pts.push(sd.back_point(0.0, y));
    }
    pts
}

/// 2D の断面（局所の yz 面、xz なら xz 面）を、穴で切れる所で分けた多角形の並び（穴が断面を横切らなければ
/// [`solid_section`]・[`solid_section_xz`] の 1 つ）
pub fn solid_sections(sd: &Solid, n: usize, xz: bool) -> Vec<Vec<V3>> {
    let whole = || {
        if xz {
            solid_section_xz(sd, n)
        } else {
            solid_section(sd, n)
        }
    };
    let Some((c, rh)) = sd.hole.filter(|_| sd.poly.is_none()) else {
        return vec![whole()];
    };
    // 断面の線（xz なら y = 0、ほかは x = 0）の上の穴の区間
    let (across, along) = if xz { (c[1], c[0]) } else { (c[0], c[1]) };
    if across.abs() >= rh {
        return vec![whole()];
    }
    let w = (rh * rh - across * across).sqrt();
    let r = sd.rim;
    let (a, b) = (along - w, along + w);
    let at = |u: f64| if xz { (u, 0.0) } else { (0.0, u) };
    let mut out = Vec::new();
    for (lo, hi) in [(-r, a.min(r)), (b.max(-r), r)] {
        if hi <= lo {
            continue;
        }
        let m = ((n as f64 * (hi - lo) / (2.0 * r)).ceil() as usize).max(1);
        let us: Vec<f64> = (0..=m)
            .map(|i| lo + (hi - lo) * i as f64 / m as f64)
            .collect();
        let mut pts: Vec<V3> = us
            .iter()
            .map(|&u| {
                let (x, y) = at(u);
                sd.front.point(x, y)
            })
            .collect();
        pts.extend(us.iter().rev().map(|&u| {
            let (x, y) = at(u);
            sd.back_point(x, y)
        }));
        out.push(pts);
    }
    out
}

/// 2D の断面: 面の線（局所の yz 面）
pub fn face_section(f: &Face, n: usize) -> Vec<V3> {
    let r = f.semi;
    (0..=n)
        .map(|i| f.point(0.0, -r + 2.0 * r * i as f64 / n as f64))
        .collect()
}

/// [`solid_section`] の局所の xz 面の版（多面体は大域の z・x へ投影した外形）
pub fn solid_section_xz(sd: &Solid, n: usize) -> Vec<V3> {
    if let Some(p) = &sd.poly {
        return p.outline(2, 0);
    }
    let r = sd.rim;
    let xs: Vec<f64> = (0..=n)
        .map(|i| -r + 2.0 * r * i as f64 / n as f64)
        .collect();
    let mut pts: Vec<V3> = xs.iter().map(|&x| sd.front.point(x, 0.0)).collect();
    pts.extend(xs.iter().rev().map(|&x| sd.back_point(x, 0.0)));
    pts
}

/// [`face_section`] の局所の xz 面の版
pub fn face_section_xz(f: &Face, n: usize) -> Vec<V3> {
    let r = f.semi;
    (0..=n)
        .map(|i| f.point(-r + 2.0 * r * i as f64 / n as f64, 0.0))
        .collect()
}
