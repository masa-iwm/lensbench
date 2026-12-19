//! プロジェクトの面の開口（JSON）を core の面の開口にする

use super::*;
use lensbench_core::surface::Aperture;

/// 面の開口（JSON）を面の開口に。浮動の開口は半径 semi
pub(crate) fn surf_ap(ap: Option<SurfAperture>, semi: f64) -> Aperture {
    match ap {
        None => Aperture::None,
        Some(SurfAperture::Circular {
            min,
            max,
            dx,
            dy,
            hole_dx: hdx,
            hole_dy: hdy,
        }) => Aperture::Circular {
            min,
            max,
            dx,
            dy,
            hdx,
            hdy,
        },
        Some(SurfAperture::Rect { hx, hy, dx, dy }) => Aperture::Rect { hx, hy, dx, dy },
        Some(SurfAperture::Ellipse { hx, hy, dx, dy }) => Aperture::Ellipse { hx, hy, dx, dy },
        Some(SurfAperture::Obscuration { min, max, dx, dy }) => Aperture::Obsc { min, max, dx, dy },
        Some(SurfAperture::Spider {
            width,
            arms,
            dx,
            dy,
        }) => Aperture::Spider {
            width,
            arms,
            dx,
            dy,
        },
        Some(SurfAperture::Floating { semi: s }) => Aperture::Floating {
            semi: s.unwrap_or(semi),
        },
    }
}
