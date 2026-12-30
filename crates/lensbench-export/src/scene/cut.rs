//! 面を開口の形に切り出して描く範囲

use lensbench_core::math::*;
use lensbench_core::surface::{Aperture, Surface};

use super::{back_basis, Face, Outline};

/// 開口の形に描く範囲（中心、形、円なら半径）: 偏心した円の開口（描くのはその円だけ。軸外放物面鏡の親の面の大きな円板を
/// 描かない）と、楕円・矩形の開口（偏心が無くても）。穴（min）は [`Solid::hole`] で描く
pub(super) fn cut_out(d: &Surface) -> Option<([f64; 2], Outline, f64)> {
    match d.ap {
        Aperture::Circular { max, dx, dy, .. } if max > 0.0 && (dx != 0.0 || dy != 0.0) => {
            Some(([dx, dy], Outline::Circle, max))
        }
        Aperture::Ellipse { hx, hy, dx, dy } if hx > 0.0 && hy > 0.0 => {
            Some(([dx, dy], Outline::Ellipse([hx, hy]), 0.0))
        }
        Aperture::Rect { hx, hy, dx, dy } if hx > 0.0 && hy > 0.0 => {
            Some(([dx, dy], Outline::Rect([hx, hy]), 0.0))
        }
        _ => None,
    }
}

/// 面を、開口の形に切り出して描く面にする（切り出す開口が無ければそのまま）
pub(super) fn cut_face(f: Face, d: &Surface) -> Face {
    match cut_out(d) {
        Some((off, outline, r)) => f.cut_to(off, outline, r),
        None => f,
    }
}

/// 玉の前後の面を、開口の形に切り出す。切り出せるのは、2 面とも楕円か 2 面とも矩形の開口のときと、2 面が同じ偏心した円の
/// 開口のとき。ほか（片方の面だけの開口、種類の違う開口）は玉の外形が決まらないので None（円のまま描く）。
/// 開口の角で縁の厚みが無くなる玉（丸いレンズの上の四角い開口など）も、その形の玉は作れないので None
///
/// 2 面の軸と開口の辺の向きがそろっていれば、外形は 1 つの柱なので、2 面とも両方の開口を囲む大きさにする（円の玉の外径が
/// 2 面の大きい方なのと同じ）。傾いた面・中で回した面は、それぞれの開口の形のまま、縁どうしを側面で結ぶ
pub(super) fn cut_pair(
    (fa, da): (&Face, &Surface),
    (fb, db): (&Face, &Surface),
) -> Option<[Face; 2]> {
    let (ca, cb) = (cut_out(da)?, cut_out(db)?);
    if ca.1 == Outline::Circle || cb.1 == Outline::Circle {
        // 同じ円の切り出しだけ
        return (ca == cb).then(|| {
            [
                fa.clone().cut_at(ca.0, ca.2 + da.chip_zone),
                fb.clone().cut_at(cb.0, cb.2 + db.chip_zone),
            ]
        });
    }
    if std::mem::discriminant(&ca.1) != std::mem::discriminant(&cb.1) {
        return None;
    }
    let (oa, ob) = (ca.1.widened(da.chip_zone), cb.1.widened(db.chip_zone));
    let fits = |f: &Face, o: Outline| f.outline == o;
    if let Some([(pa, qa), (pb, qb)]) = common(fa, (ca.0, oa), fb, (cb.0, ob)) {
        let (a, b) = (
            fa.clone().cut_to(pa, qa, 0.0),
            fb.clone().cut_to(pb, qb, 0.0),
        );
        // 広げた先でサグが決まらない（縮められた）・縁の厚みが無いなら、広げない
        if fits(&a, qa) && fits(&b, qb) && has_edge(&a, &b) {
            return Some([a, b]);
        }
    }
    let (a, b) = (
        fa.clone().cut_to(ca.0, oa, 0.0),
        fb.clone().cut_to(cb.0, ob, 0.0),
    );
    has_edge(&a, &b).then_some([a, b])
}

/// 側面で結ぶ前後の縁の点のどこでも、真ん中と同じ向きの厚みがあるか
pub(super) fn has_edge(a: &Face, b: &Face) -> bool {
    let (bx, by) = back_basis(a, b);
    let (bx, by) = (mtv(&b.frame.r, bx), mtv(&b.frame.r, by));
    let thick = |r: f64, t: f64| {
        let (c, s) = (r * t.cos(), r * t.sin());
        let p = a.point(a.semi * c, a.semi * s);
        let q = b.point(
            b.semi * (c * bx[0] + s * by[0]),
            b.semi * (c * bx[1] + s * by[1]),
        );
        dot(sub(q, p), a.axis())
    };
    let mid = thick(0.0, 0.0);
    // 45° + k·90°（長方形の角）を含む
    (0..64).all(|k| {
        let t = std::f64::consts::TAU * k as f64 / 64.0;
        thick(1.0, t) * mid.signum() > 1e-6 * mid.abs()
    })
}

/// 切り出しの中心と形
pub(super) type Cut = ([f64; 2], Outline);

/// 軸が平行で、開口の辺の向きが 90° の倍数でそろった 2 面の、両方の開口を囲む形（面ごとの局所座標で）。
/// 中心の違う楕円は、囲む楕円が 1 つに決まらないので None
pub(super) fn common(fa: &Face, (oa, sa): Cut, fb: &Face, (ob, sb): Cut) -> Option<[Cut; 2]> {
    const EPS: f64 = 1e-9;
    if norm(cross(fa.axis(), fb.axis())) > EPS {
        return None;
    }
    // 後ろの面の局所の x・y の向きを、前の面の局所座標で
    let [x, y] = [0, 1].map(|i| mtv(&fa.frame.r, col(&fb.frame.r, i)));
    let turned = x[0].abs() < 0.5;
    if (if turned { x[0] } else { x[1] }).abs() > EPS {
        return None;
    }
    let o = mtv(&fa.frame.r, sub(fb.frame.o, fa.frame.o));
    let (ha, hb) = (sa.half()?, sb.half()?);
    let swap = |h: [f64; 2]| if turned { [h[1], h[0]] } else { h };
    let hb = swap(hb);
    let cb: [f64; 2] = std::array::from_fn(|i| o[i] + ob[0] * x[i] + ob[1] * y[i]);
    let concentric = (0..2).all(|i| (oa[i] - cb[i]).abs() <= EPS * (1.0 + ha[i]));
    let (c, h) = if concentric {
        (oa, [ha[0].max(hb[0]), ha[1].max(hb[1])])
    } else if matches!(sa, Outline::Rect(_)) {
        let lo: [f64; 2] = std::array::from_fn(|i| (oa[i] - ha[i]).min(cb[i] - hb[i]));
        let hi: [f64; 2] = std::array::from_fn(|i| (oa[i] + ha[i]).max(cb[i] + hb[i]));
        (
            std::array::from_fn(|i| 0.5 * (lo[i] + hi[i])),
            std::array::from_fn(|i| 0.5 * (hi[i] - lo[i])),
        )
    } else {
        return None;
    };
    let d = [c[0] - o[0], c[1] - o[1]];
    let back = [x, y].map(|v| d[0] * v[0] + d[1] * v[1]);
    Some([(c, sa.with(h)), (back, sb.with(swap(h)))])
}
