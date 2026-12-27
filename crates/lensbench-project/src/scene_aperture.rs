//! 場面の面の開口が、空間で同じ所を通すか（局所の向きの違う面どうしを比べる）

use crate::scene::Face;
use lensbench_core::math::{add, mv};
use lensbench_core::surface::Aperture;
use lensbench_core::system::Frame;
use lensbench_core::trace::aperture_out;

/// 場面の面 g の開口 a と、頂点が同じ面（座標 f）の開口 b が、同じ所を通すか
pub(crate) fn same(g: &Face, a: Aperture, f: &Frame, b: Aperture) -> bool {
    let r = size(a).max(size(b));
    if r == 0.0 {
        return true;
    }
    // 開口の縁や対称の軸に乗らないように、中心をずらした格子の点で
    const N: usize = 40;
    let at = |i: usize| r * (2.0 * (i as f64 + 0.417) / N as f64 - 1.0);
    (0..N * N).all(|k| {
        let p = [at(k / N), at(k % N) * 0.991, 0.0];
        let q = g.to_local(add(f.o, mv(&f.r, p)));
        aperture_out(b, p) == aperture_out(a, [q[0], q[1], 0.0])
    })
}

/// 開口を囲む円の、頂点からの半径（開口が無ければ 0）
fn size(a: Aperture) -> f64 {
    match a {
        Aperture::None | Aperture::Floating { .. } => 0.0,
        Aperture::Circular { max, dx, dy, .. } | Aperture::Obsc { max, dx, dy, .. } => {
            dx.hypot(dy) + max
        }
        Aperture::Rect { hx, hy, dx, dy } | Aperture::Ellipse { hx, hy, dx, dy } => {
            dx.hypot(dy) + hx.hypot(hy)
        }
        // 腕は無限に伸びるので、中心の近く
        Aperture::Spider { width, dx, dy, .. } => dx.hypot(dy) + 5.0 * width,
    }
}
