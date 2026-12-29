//! 面を開口の形に切り出して描く範囲

use lensbench_core::surface::{Aperture, Surface};

use super::{Face, Outline};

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
