//! 実光線による解析: 瞳の標本、スポット、OPD（射出瞳の参照球）、波面マップ、Zernike。
//!
//! OPD は OpticStudio と同じ（ROPD「射出瞳」）: 参照球の中心は主波長の主光線の像点、主光線が射出瞳面
//! （像面から EXPP）と交わる点を通る。各光線を像面から参照球まで戻し、(主光線の光路 − 光線の光路) を
//! その光線の波長の波数で表す（主光線はその波長のもの）。ROPD「無限遠」は主光線に垂直な平面。

use lensbench_core::coating::C64;
use lensbench_core::error::Result;
use lensbench_core::math::*;
use lensbench_core::pupil::{PupilAmp, PupilFunction, PupilGrid, WaveAmp};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::{invalid, notimpl, par::scoped, TanSag, Waves};

#[doc(hidden)]
pub mod at_surface;
#[doc(hidden)]
pub mod mtf;
#[doc(hidden)]
pub mod mtf_frame;
#[doc(hidden)]
pub mod spot;
pub(crate) mod wave_rms;
#[doc(hidden)]
pub mod zernike;
pub use at_surface::at_surface;
pub use lensbench_core::opd::*;
pub use mtf::*;
pub use mtf_frame::MtfAxes;
use mtf_frame::MtfFrame;
pub(crate) use spot::spot_of_with;
pub use spot::{apodized, apodized_amplitude, spot, spot_arms, spot_points, spot_pupil, Spot};
pub use zernike::*;

/// 波面マップの格子 p_i = (i − n/2)/(n/2 − 1)（[`PupilGrid::WavefrontMap`]、OpticStudio の Wavefront Map と同じ）
pub fn wavefront_grid(n: usize) -> Vec<f64> {
    PupilGrid::WavefrontMap(n).axis().unwrap_or_default()
}

#[non_exhaustive]
pub struct Wavefront {
    /// 波面 [波]（行優先、行 = y。座標は正規化瞳、x・y 共通の [`wavefront_grid`]。瞳の外・けられは NaN）
    pub w: lensbench_core::grid::Grid2,
    pub pv: f64,
    /// 平均を除いた RMS [波]。平均も二乗平均も、瞳のアポダイゼーションの振幅で重みを付ける
    pub rms: f64,
}

/// 波面の P-V・RMS を出すのに要る、像面に届いた点の数。1〜2 点（半径 0 で固定した面を通る主光線だけなど）では、
/// 収差が無いのと区別の付かない 0 になるので、全部けられたのと同じ扱いにする
pub(crate) const MIN_POINTS: usize = 3;

pub fn wavefront(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    n: usize,
    ref_primary: bool,
) -> Result<Wavefront> {
    let grid = PupilGrid::WavefrontMap(n);
    let r = PupilFunction::trace(s, field, w, grid, ref_primary)?;
    let g = wavefront_grid(n);
    let ww = r.map();
    let (v, a): (Vec<f64>, Vec<f64>) = (0..r.len())
        .filter_map(|q| r.get(q).map(|d| (d, r.amp[q])))
        .unzip();
    if v.len() < MIN_POINTS {
        invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no valid rays (all vignetted)");
    }
    let rms = wave_rms::variance(&v, &a).sqrt();
    let pv =
        v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
    Ok(Wavefront {
        w: lensbench_core::grid::Grid2::from_rows(g.clone(), g, ww),
        pv,
        rms,
    })
}

/// 像空間の光学的な方向余弦 n′·(L, M)（n′ は像空間の屈折率、(L, M) は媒質の中の光線の向き）の、正規化瞳 (px, py) に対する
/// 傾き J = n′·∂(L, M)/∂(px, py)（2×2、行が L・M）。回折の目盛りは J と真空の波長 λ0 の比で決まる（媒質の中の波長
/// λ0 / n′ と幾何の向きの比と同じ）ので、使う側は屈折率を掛けず λ0 で割る。
/// 瞳の縁の光線の差で見積もる。これらは基準の光線なので開口・遮蔽は無視する（OpticStudio と同じ）。
/// 縁の光線が像面まで届かない（面を外れるなど）視野では、軸ごとに内側の点（±0.75, ±0.5, ±0.25）の
/// 差で、それも届かないなら主光線との片側の差で見積もる
#[doc(hidden)]
pub fn pupil_jacobian(s: &System, field: FieldSel, w: usize) -> Result<[[f64; 2]; 2]> {
    pupil_jacobian_along(s, field, w, PUPIL_XY)
}

/// 正規化瞳の px・py の向き
const PUPIL_XY: [[f64; 2]; 2] = [[1.0, 0.0], [0.0, 1.0]];

/// [`pupil_jacobian`] で、瞳の px・py の代わりに瞳の単位ベクトル e[0]・e[1] の向きに微分したもの（列が e[0]・e[1]、
/// 行は像面の局所の L・M のまま）
pub(crate) fn pupil_jacobian_along(
    s: &System,
    field: FieldSel,
    w: usize,
    e: [[f64; 2]; 2],
) -> Result<[[f64; 2]; 2]> {
    Ok(optical(s, w, dir_jacobian(s, field, w, e)?))
}

/// 媒質の中の向きの傾き ∂(L, M)/∂p を光学的な方向余弦の傾き n′·∂(L, M)/∂p に
pub(crate) fn optical(s: &System, w: usize, j: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    let n = s.image_index(w).abs();
    j.map(|r| r.map(|v| v * n))
}

/// [`pupil_jacobian_along`] の屈折率を掛ける前（媒質の中の向きの傾き）
fn dir_jacobian(s: &System, field: FieldSel, w: usize, e: [[f64; 2]; 2]) -> Result<[[f64; 2]; 2]> {
    if s.afocal {
        return afocal_jacobian(s, field, w, e);
    }
    let r = s.try_trace(
        field,
        &[e[0][0], -e[0][0], e[1][0], -e[1][0]],
        &[e[0][1], -e[0][1], e[1][1], -e[1][1]],
        Some(w),
        None,
        false,
    )?;
    let rim = (0..4).all(|i| r.traced(i));
    let rim_j = |dir: &[V3]| {
        let d = |i: usize, j: usize, c: usize| 0.5 * (dir[i][c] - dir[j][c]);
        [[d(0, 1, 0), d(2, 3, 0)], [d(0, 1, 1), d(2, 3, 1)]]
    };
    // 開口が 0 か（像空間が平行光か）は光線の向きの差で決める。参照球の上の位置で決まる向きは、平行光でも
    // 参照球の半径が有限なので 0 にならない
    let jr = if rim {
        let lmn: Vec<V3> = r.rays.iter().map(|x| x.lmn).collect();
        rim_j(&lmn)
    } else {
        dir_jacobian_inner(s, field, w, e)?
    };
    check_aperture(&jr)?;
    if !rim {
        return Ok(jr);
    }
    Ok(rim_j(&ref_dirs(s, field, &r)?))
}

/// 傾き J のどちらの列（瞳の 1 つの向きに動いたときの像側の向きの変化）も 0 でないか。対角で見ると、像面の軸が瞳の軸に
/// 対して 90° 回った系を開口 0 とみなす
fn opens(jm: &[[f64; 2]; 2]) -> bool {
    (0..2).all(|c| jm[0][c].hypot(jm[1][c]) > lensbench_core::tol::JACOBIAN_MIN)
}

/// 光線の向きの差で求めた傾き J の列が 0（像空間が平行光）か、行が平行（斜めに回った円柱の線の焦点。1 つの向きには
/// 平行光）なら、MTF・PSF は求めない
pub(crate) fn check_aperture(jm: &[[f64; 2]; 2]) -> Result<()> {
    if !opens(jm) {
        notimpl!("MTF: the image space aperture is 0 (afocal?)");
    }
    let [[a, b], [c, d]] = *jm;
    let flat = lensbench_core::tol::JACOBIAN_FLAT * a.hypot(b) * c.hypot(d);
    if !((a * d - b * c).abs() > flat) {
        notimpl!("MTF: the image space aperture is 0 (afocal?)");
    }
    Ok(())
}

/// 光線 r の、参照球の上の点から参照の主光線の像点（球の中心）へ向かう向き（[`pupil_jacobian`] の傾きに使う）。
/// FFT の PSF の核 exp(−2πi x·ΔL / λ) の ΔL は参照球の上の点の位置で決まる向きで、光線の向きではない。収差が無ければ
/// 両者は同じだが、大きな焦点ずれでは光線は本当の焦点へ向かうので、光線の向きの差では像の目盛りが (R − δ) / R に縮む
/// （R は参照球の半径、δ は焦点ずれ）。参照球が無い（無限遠の基準）ときは光線の向きのまま
pub(crate) fn ref_dirs(
    s: &System,
    field: FieldSel,
    r: &lensbench_core::system::Trace,
) -> Result<Vec<V3>> {
    let ray_dirs = || (0..r.rays.len()).map(|i| r.rays[i].lmn).collect();
    let c = s.try_trace(field, &[0.0], &[0.0], Some(s.primary), None, false)?;
    if !c.traced(0) {
        return Ok(ray_dirs());
    }
    let (pc, kc) = (c.rays[0].xyz, c.rays[0].lmn);
    let lensbench_core::pupil::RefSurface::Sphere {
        center,
        radius,
        sign,
    } = lensbench_core::pupil::RefSurface::of(s, pc, kc)
    else {
        return Ok(ray_dirs());
    };
    let mut out = Vec::with_capacity(r.rays.len());
    for ray in &r.rays {
        let (q, k) = (ray.xyz, ray.lmn);
        let dd = sub(q, center);
        let b = dot(dd, k);
        let cc = dot(dd, dd) - radius * radius;
        let disc = b * b - cc;
        if !(disc >= 0.0) {
            return Ok(ray_dirs());
        }
        let t = if sign > 0.0 {
            -b - disc.sqrt()
        } else {
            -b + disc.sqrt()
        };
        let on = add(q, scale(k, t));
        let mut v = scale(sub(center, on), 1.0 / radius);
        if dot(v, k) < 0.0 {
            v = scale(v, -1.0);
        }
        out.push(v);
    }
    Ok(out)
}

/// アフォーカル像空間の [`pupil_jacobian`]: 像の座標は角度 θ [単位]、ビームの幅 X [mm] とすると
/// 位相は 2π X θ u / λ（u = 1 単位のラジアン、λ は媒質の中の波長）なので、−∂X/∂p · u を ∂L/∂p の代わりにする。X は OPD の基準と同じ
/// 射出瞳の位置の主光線に垂直な平面での位置。符号は像面の前に焦点距離 F の理想レンズを置いた
/// 系（L′ = L − X/F、x = F θ）と同じ向き。けられて縁の光線が通らないときは内側の点で差をとる
fn afocal_jacobian(
    s: &System,
    field: FieldSel,
    w: usize,
    e: [[f64; 2]; 2],
) -> Result<[[f64; 2]; 2]> {
    const A: [f64; 4] = [1.0, 0.75, 0.5, 0.25];
    let (mut px, mut py) = (vec![0.0], vec![0.0]);
    for axis in 0..2 {
        for a in A {
            for v in [a, -a] {
                let (x, y) = (v * e[axis][0], v * e[axis][1]);
                px.push(x);
                py.push(y);
            }
        }
    }
    let r = s.try_trace(field, &px, &py, Some(w), None, false)?;
    if !r.traced(0) {
        return Err(lensbench_core::Error::Invalid(s.advise_aiming(
            "MTF: the chief ray doesn't reach the image (the pupil size can't be set)",
            true,
        ))
        .with_code(lensbench_core::error::code::PUPIL_VIGNETTED));
    }
    let (q0, k0) = (r.rays[0].xyz, r.rays[0].lmn);
    // 射出瞳の位置で主光線に垂直な平面（OPD の基準の平面、[`to_ref`]）まで光線を延ばした点の、主光線からの差。
    // 射出瞳が無限遠なら像面の主光線の点を通る平面
    let expp = s.exit_pupil();
    let pe = if lensbench_core::pupil::exit_pupil_near(expp) {
        add(q0, scale(k0, (expp - q0[2]) / k0[2]))
    } else {
        q0
    };
    // 平面の向き: e2 = ŷ から主光線の成分を除いたもの、e1 = e2 × k0（主光線が y・z 面で傾くとき、e2 の向きの
    // 1 rad が atan(m/n) の 1 rad）
    let e2 = {
        let v = sub([0.0, 1.0, 0.0], scale(k0, k0[1]));
        scale(v, 1.0 / dot(v, v).sqrt())
    };
    let e1 = [
        e2[1] * k0[2] - e2[2] * k0[1],
        e2[2] * k0[0] - e2[0] * k0[2],
        e2[0] * k0[1] - e2[1] * k0[0],
    ];
    let perp = |i: usize| {
        let (q, k) = (r.rays[i].xyz, r.rays[i].lmn);
        let x = add(q, scale(k, dot(sub(pe, q), k0) / dot(k, k0)));
        let d = sub(x, pe);
        [dot(d, e1), dot(d, e2)]
    };
    let u = s.afocal_unit.radians();
    let mut col = [[0.0; 2]; 2];
    for (axis, c) in col.iter_mut().enumerate() {
        let k = |ia: usize, neg: bool| 1 + axis * 2 * A.len() + 2 * ia + neg as usize;
        let Some(ia) = (0..A.len()).find(|&ia| r.traced(k(ia, false)) && r.traced(k(ia, true)))
        else {
            invalid!(code = lensbench_core::error::code::PUPIL_VIGNETTED; "MTF: rays on the pupil axes are vignetted (the pupil size can't be set)");
        };
        let (p, m) = (perp(k(ia, false)), perp(k(ia, true)));
        let h = 2.0 * A[ia];
        *c = [-(p[0] - m[0]) / h * u, -(p[1] - m[1]) / h * u];
    }
    let jm = [[col[0][0], col[1][0]], [col[0][1], col[1][1]]];
    if !opens(&jm) {
        notimpl!("MTF: the beam width of the afocal image space is 0");
    }
    Ok(jm)
}

/// [`pupil_jacobian`] のフォールバック: 瞳の縁が届かないとき、軸ごとに届く内側の点で差をとる
#[doc(hidden)]
pub fn pupil_jacobian_inner(s: &System, field: FieldSel, w: usize) -> Result<[[f64; 2]; 2]> {
    Ok(optical(s, w, dir_jacobian_inner(s, field, w, PUPIL_XY)?))
}

fn dir_jacobian_inner(
    s: &System,
    field: FieldSel,
    w: usize,
    e: [[f64; 2]; 2],
) -> Result<[[f64; 2]; 2]> {
    const A: [f64; 3] = [0.75, 0.5, 0.25];
    // 主光線、x の軸の ±a、y の軸の ±a の順
    let (mut px, mut py) = (vec![0.0], vec![0.0]);
    for axis in 0..2 {
        for a in A {
            for v in [a, -a] {
                let (x, y) = (v * e[axis][0], v * e[axis][1]);
                px.push(x);
                py.push(y);
            }
        }
    }
    let r = s.try_trace(field, &px, &py, Some(w), None, false)?;
    let lm = |i: usize| [r.rays[i].lmn[0], r.rays[i].lmn[1]];
    let mut col = [[0.0; 2]; 2];
    for (axis, c) in col.iter_mut().enumerate() {
        let k = |ia: usize, neg: bool| 1 + axis * 2 * A.len() + 2 * ia + neg as usize;
        let sym = (0..A.len()).find(|&ia| r.traced(k(ia, false)) && r.traced(k(ia, true)));
        let d = if let Some(ia) = sym {
            let (p, m) = (lm(k(ia, false)), lm(k(ia, true)));
            let h = 2.0 * A[ia];
            [(p[0] - m[0]) / h, (p[1] - m[1]) / h]
        } else {
            if !r.traced(0) {
                return Err(lensbench_core::Error::Invalid(s.advise_aiming(
                    "MTF: the chief ray doesn't reach the image (the pupil size can't be set)",
                    true,
                ))
                .with_code(lensbench_core::error::code::PUPIL_VIGNETTED));
            }
            let o = lm(0);
            let one = (0..A.len())
                .flat_map(|ia| [(ia, false), (ia, true)])
                .find(|&(ia, neg)| r.traced(k(ia, neg)));
            let Some((ia, neg)) = one else {
                invalid!(code = lensbench_core::error::code::PUPIL_VIGNETTED; "MTF: rays inside the pupil are vignetted too (the pupil size can't be set)");
            };
            let p = lm(k(ia, neg));
            let h = if neg { -A[ia] } else { A[ia] };
            [(p[0] - o[0]) / h, (p[1] - o[1]) / h]
        };
        *c = d;
    }
    // col[axis] = ∂(L, M)/∂p_axis → 行が L・M
    Ok([[col[0][0], col[1][0]], [col[0][1], col[1][1]]])
}
