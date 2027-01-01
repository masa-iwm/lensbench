//! 体積・質量の項（[`TermKind::Volume`]）: 面の間の要素の体積と、ガラスの要素の質量

use super::surf::{surface_value, SurfQ};
use super::*;
use lensbench_core::surface::Surface;

/// 屈折率分布の媒質の密度 [g/cm³]（カタログに密度がないので、OpticStudio のマニュアルの仮定の値）
const GRIN_DENSITY: f64 = 3.6;

/// 半径の向きの Gauss-Legendre の節点の数（区間ごと）・角度の分割の数
const RADIAL: usize = 24;
const ANGULAR: usize = 32;

#[path = "dls_shape.rs"]
mod shape;

pub(super) fn check(i: usize, k: &TermKind, s: &System) -> Result<()> {
    if let TermKind::Shape { .. } = k {
        return shape::check(i, k, s);
    }
    let TermKind::Volume {
        surf,
        to,
        mass,
        cylinder,
        ..
    } = k
    else {
        unreachable!("not a volume term");
    };
    if *mass && *cylinder {
        invalid!("term {i}: mass and cylinder of a volume term can't go together");
    }
    if *surf == 0 || surf > to || *to >= s.image() {
        invalid!(
            "term {i}: volume of surfaces {surf} to {to} (1 to {})",
            s.image() - 1
        );
    }
    term(s, k).map(|_| ())
}

pub(super) fn term(s: &System, k: &TermKind) -> Result<TermOut> {
    if let TermKind::Shape { .. } = k {
        return shape::term(s, k);
    }
    let TermKind::Volume {
        surf,
        to,
        mass,
        clear,
        cylinder,
        target,
    } = k
    else {
        unreachable!("not a volume term");
    };
    // ミラーの後の向き・座標ブレークを挟む要素は OpticStudio で確かめていない
    if mirror_in(s, 1, *to + 1) {
        invalid!("volume of surfaces {surf} to {to}: systems with mirrors are not supported yet");
    }
    let rad = |i: usize| -> Result<f64> {
        if *clear {
            Ok(s.surfaces[i].semi)
        } else {
            Ok(surface_value(s, i, SurfQ::MechDiam, 0.0, 0.0, s.primary)? / 2.0)
        }
    };
    // 面の形が終わる半径。円形の開口の面は開口の最大の半径で終わり、clear はチップゾーンを数えない（OpticStudio 26.1 で実測）
    let flat = |i: usize| {
        if *clear {
            s.shape_radius(i, false, 1.0)
        } else {
            s.shape_radius(i, true, 1.0)
        }
    };
    if *cylinder {
        let mut r: f64 = 0.0;
        let mut len: f64 = 0.0;
        for j in *surf..=*to + 1 {
            r = r.max(rad(j)?);
            if j <= *to {
                len += s.surfaces[j].t;
            }
        }
        // mm³ → cm³
        let v = std::f64::consts::PI * r * r * len.abs() / 1000.0;
        if !v.is_finite() {
            invalid!("the volume of surfaces {surf} to {to} is not finite");
        }
        return Ok((vec![v - target], None));
    }
    let mut v = 0.0;
    for j in *surf..=*to {
        let (a, b) = (&s.surfaces[j], &s.surfaces[j + 1]);
        if a.ignore || b.ignore || a.is_coord_break() || b.is_coord_break() {
            invalid!(
                "volume of surface {j}: elements next to ignored surfaces or coordinate breaks are not supported yet"
            );
        }
        let rho = if *mass {
            match density(s, j)? {
                Some(d) => d,
                None => continue,
            }
        } else {
            1.0
        };
        // 要素の外径。clear は開口の半径（円柱の項の clear はクリア半径のまま。OpticStudio 26.1 で実測）
        let r = if *clear {
            s.shape_radius(j, false, 1.0)
                .max(s.shape_radius(j + 1, false, 1.0))
        } else {
            rad(j)?.max(rad(j + 1)?)
        };
        // mm³ → cm³
        v += rho * element(a, b, r, [flat(j), flat(j + 1)]) / 1000.0;
    }
    if !v.is_finite() {
        invalid!("the volume of surfaces {surf} to {to} is not finite");
    }
    Ok((vec![v - target], None))
}

/// 面 j の後の媒質の密度 [g/cm³]。空気は None（質量に数えない）
fn density(s: &System, j: usize) -> Result<Option<f64>> {
    use lensbench_core::material::Material;
    let f = &s.surfaces[j];
    if f.grin().is_some() {
        return Ok(Some(GRIN_DENSITY));
    }
    match &f.mat {
        m if m.is_air() || !m.is_medium() => Ok(None),
        Material::Glass(name) => {
            let Some(g) = s.glasses.get(name) else {
                invalid!("surface {j}: glass {name} is not in the catalogs");
            };
            match g.props.map(|p| p.density) {
                Some(d) if d > 0.0 => Ok(Some(d)),
                _ => invalid!("surface {j}: glass {name} has no density in the catalog"),
            }
        }
        _ => invalid!("surface {j}: the material has no density (only catalog glasses)"),
    }
}

/// 面 a・b の間の、半径 r の円柱の中の体積 [mm³]: ∫∫ (t + 矢高_b − 矢高_a) dA。面 a・b は半径 flat の外で縁の高さのまま
fn element(a: &Surface, b: &Surface, r: f64, flat: [f64; 2]) -> f64 {
    let sag = |f: &Surface, e: f64, x: f64, y: f64| {
        let h = x.hypot(y);
        let k = if h > e && h > 0.0 { e / h } else { 1.0 };
        f.nominal().sag(x * k, y * k).0
    };
    // 半径の区間の境目（矢高は平らになる半径で折れる）
    let mut cuts = vec![0.0, r];
    cuts.extend(flat.into_iter().filter(|&h| h > 0.0 && h < r));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let (gx, gw) = lensbench_core::opd::gauss_legendre(RADIAL);
    let mut v = 0.0;
    for w in cuts.windows(2) {
        let (h0, h1) = (w[0], w[1]);
        for (x, wx) in gx.iter().zip(&gw) {
            // h = h1 − (h1 − h0) u²、u は 1 → 0: 球の半径で終わる面の矢高の √(h1 − h) を滑らかにする
            let u = (1.0 - x) / 2.0;
            let h = h1 - (h1 - h0) * u * u;
            let d = (h1 - h0) * u;
            let mut ring = 0.0;
            for i in 0..ANGULAR {
                let (sn, cs) = (std::f64::consts::TAU * i as f64 / ANGULAR as f64).sin_cos();
                let (px, py) = (h * cs, h * sn);
                ring += a.t + sag(b, flat[1], px, py) - sag(a, flat[0], px, py);
            }
            v += wx * d * h * ring * std::f64::consts::TAU / ANGULAR as f64;
        }
    }
    v
}
