//! 追跡カーネルの自由曲面・トロイダル・Irregular・Tilted・Fresnel の交点と法線。
//!
//! 重いベクトル処理（Zernike・Odd Asphere・トロイダル・Grid Sag・Irregular・Tilted）は共有の実装を
//! `#[inline(never)]` の関数に切り出し、x86_64 では `Wide`（16 本）用に `avx2,fma` 版も用意する。

use super::cold::ColdLanes;
use super::kernel::{axpy, conic_root_l, flat, get, mark, mtv_l, put, sel3, VL};
#[cfg(target_arch = "x86_64")]
use super::lanes::Wide;
use super::lanes::{sel, Lanes, Mask};
use super::{Sag, Step};
use crate::action::Action;
use crate::biconic::BiconicXy;
use crate::freeform::{GridLanes, GridSag, ZernSag};
use crate::math::*;
use crate::shape::{toroid_quadric, Irregular, Norm, Shape};
use crate::surface::{SurfType, Surface};

/// 面の形（Irregular は計画に前もって作ったもの、Zernike は呼び出し元で先に分岐し [`Surface::zernike_parts`] を使う）
#[inline(always)]
fn step_shape<'s>(st: &Step, d: &'s Surface) -> Shape<'s> {
    match st.irr {
        Some(ir) if st.kind.isect != crate::shape::Isect::Figured => Shape::Irregular(ir),
        _ => d.shape(),
    }
}

macro_rules! avx2_call {
    ($avx2:expr, $simd:expr, $base:expr) => {{
        #[cfg(target_arch = "x86_64")]
        if $avx2 {
            // 安全: AVX2・FMA のある実行経路からのみ呼ぶ
            unsafe { $simd }
        } else {
            $base
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = $avx2;
            $base
        }
    }};
}

/// 奇数次非球面の矢高と (∂z/∂x, ∂z/∂y) の光線の組の版（[`Shape::sag`] の OddAsphere の枝と同じ演算を同じ順に）。
/// cone は円錐の部分だけの [`Sag`]
#[cfg_attr(not(debug_assertions), inline(always))]
fn odd_sag_l<V: Lanes>(cone: &Sag, b: &[f64], x: V, y: V) -> (V, V, V) {
    let r2 = x * x + y * y;
    let (z0, dz) = cone.eval(r2);
    let (mut z, mut zx, mut zy) = (z0, dz * 2.0 * x, dz * 2.0 * y);
    let r = r2.sqrt();
    let zero = V::splat(0.0);
    let (mut a, mut ar) = (zero, zero);
    for (i, &bi) in b.iter().enumerate() {
        if bi != 0.0 {
            let n = (i + 1) as i32;
            a += super::kernel::powi_l(r, n) * bi;
            ar += super::kernel::powi_l(r, n - 1) * (n as f64 * bi);
        }
    }
    z += a;
    let pos = r.gt(0.0);
    zx = sel(pos, zx + ar * x / r, zx);
    zy = sel(pos, zy + ar * y / r, zy);
    (z, zx, zy)
}

/// トロイダル面の矢高と (∂z/∂x, ∂z/∂y) の光線の組の版（[`crate::shape::sag_toroidal`] と同じ演算を同じ順に）。
/// sag は YZ 面の曲線（c・k・y² の係数）
#[cfg_attr(not(debug_assertions), inline(always))]
fn toroidal_sag_l<V: Lanes>(sag: &Sag, cx: f64, x: V, y: V) -> (V, V, V) {
    let (zy, dzr) = sag.eval(y * y);
    let dzy = y * 2.0 * dzr;
    if cx == 0.0 {
        return (zy, V::splat(0.0), dzy);
    }
    let nan = V::splat(f64::NAN);
    let b = V::splat(1.0) - zy * cx;
    let ce = V::splat(cx) / b;
    let arg = V::splat(1.0) - ce * ce * x * x;
    let ok = b.gt(0.0) & arg.gt(0.0);
    let root = arg.max0().sqrt();
    (
        sel(ok, zy + ce * x * x / (root + 1.0), nan),
        sel(ok, ce * x / root, nan),
        sel(ok, dzy / root, nan),
    )
}

/// Irregular の形の座標の矢高と勾配の光線の組の版（[`crate::shape::Irregular`] の local と同じ演算を同じ順に）
#[cfg_attr(not(debug_assertions), inline(always))]
fn irr_local_l<V: Lanes>(cone: &Sag, ir: &Irregular, x: V, y: V) -> (V, V, V) {
    let (zs, za, zc) = (ir.zs, ir.za, ir.zc);
    let (z0, dz) = cone.eval(x * x + y * y);
    let (mut z, mut zx, mut zy) = (z0, dz * 2.0 * x, dz * 2.0 * y);
    let r = ir.radius;
    if r > 0.0 && (zs != 0.0 || za != 0.0 || zc != 0.0) {
        let (sa, ca) = ir.pre().1;
        let v = (-x * sa + y * ca) / r;
        let rho2 = (x * x + y * y) / (r * r);
        let (r2x, r2y) = (x * 2.0 / (r * r), y * 2.0 / (r * r));
        let (vx, vy) = (-sa / r, ca / r);
        z += rho2 * zs * rho2 + v * za * v + rho2 * zc * v;
        zx += rho2 * (zs * 2.0) * r2x + v * (za * 2.0) * vx + (r2x * v + rho2 * vx) * zc;
        zy += rho2 * (zs * 2.0) * r2y + v * (za * 2.0) * vy + (r2y * v + rho2 * vy) * zc;
    }
    (z, zx, zy)
}

/// Grid Sag の矢高と勾配の光線の組の版（[`Shape::sag`] の GridSag の枝と同じ演算: 偶数次非球面 + Zernike の項を組で、
/// 格子の補間は光線ごとに）。格子の値のない点は NaN
#[cfg_attr(not(debug_assertions), inline(always))]
fn grid_sag_l<V: Lanes, const NEED_Z: bool>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    grid: Option<&mut GridLanes<V>>,
    x: V,
    y: V,
) -> (V, V, V) {
    let (mut z, mut zx, mut zy) = zern_sag_l::<V, NEED_Z>(sag, terms, x, y);
    if let Some(g) = grid {
        let (a, ax, ay) = g.eval(x, y);
        if NEED_Z {
            z += a;
        }
        zx += ax;
        zy += ay;
    }
    (z, zx, zy)
}

/// Zernike の面の矢高と (∂z/∂x, ∂z/∂y) の光線の組の版（[`Shape::sag`] の Zernike の枝と同じ演算を同じ順に:
/// 偶数次非球面 + Zernike の項）。`NEED_Z = false` のときは勾配だけ求める
#[cfg_attr(not(debug_assertions), inline(always))]
fn zern_sag_l<V: Lanes, const NEED_Z: bool>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    x: V,
    y: V,
) -> (V, V, V) {
    let r2 = x * x + y * y;
    let (z, dz) = if NEED_Z {
        sag.eval(r2)
    } else {
        (V::splat(0.0), sag.eval_dz(r2))
    };
    let (mut z, mut zx, mut zy) = (z, dz * 2.0 * x, dz * 2.0 * y);
    if let Some(zs) = terms {
        let (a, ax, ay) = if NEED_Z {
            zs.eval_l(x, y)
        } else {
            let (ax, ay) = zs.eval_grad_l(x, y);
            (V::splat(0.0), ax, ay)
        };
        if NEED_Z {
            z += a;
        }
        zx += ax;
        zy += ay;
    }
    (z, zx, zy)
}

/// 頂点面にほぼ沿う光線（[`crate::shape::is_grazing`] の光線の組の版）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn grazing_l<V: Lanes>(kl: &VL<V>) -> V::B {
    kl[2].abs().lt(crate::tol::GRAZING_N)
}

/// 係数の項で曲がる面との交点までの距離を、光線の上で面を挟む区間を探して求める（need の光線だけ。無ければ NaN。
/// [`super::Search`]）。頂点に最も近い点（そこに面が無ければ、軸に最も近い点）から光線の上を離れていって、光が面に入る
/// 交点を挟み、その区間の中で解く。基準の曲率がほぼ 0 の面に急な角度で当たる光線は、入る交点が無ければ出ていく交点
#[inline(never)]
pub(super) fn isect_search<V: Lanes, const N: usize>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    kl: &VL<V>,
    need: V::B,
) -> V {
    let sh = step_shape(st, d);
    let need = sel(need, V::splat(1.0), V::splat(0.0));
    let sig = facing(st, kl);
    V::from_fn(|i| {
        if i >= N || need[i] == 0.0 {
            return f64::NAN;
        }
        let k = get(kl, i);
        let p = get(pl, i);
        let mut close = -dot(p, k);
        let at = |t: f64| add(p, scale(k, t));
        let q = at(close);
        if !sh.sag(q[0], q[1]).0.is_finite() {
            // 半球の縁の近くなど。面のある範囲は軸のまわりなので、軸に最も近い点から
            close = -(p[0] * k[0] + p[1] * k[1]) / (k[0] * k[0] + k[1] * k[1]);
        }
        let p = at(close);
        // 面からの z の離れ（面の後ろ側、光の進む側なら正）と、距離での微分、矢高
        let g = |t: f64| {
            let q = add(p, scale(k, t));
            let (z, zx, zy) = sh.sag(q[0], q[1]);
            let slope = k[2] - zx * k[0] - zy * k[1];
            (sig[i] * (q[2] - z), sig[i] * slope, z)
        };
        let steep = crate::shape::is_grazing(k) || k[2] * st.sig < 0.0;
        match bracket(
            |t| (g(t).0, g(t).1),
            steep && st.search == super::Search::Steep,
        ) {
            // 矢高の段（格子の縁・項が切れる縁）で符号が変わっただけの所は交点でない。段がごく低ければ、光線は段の壁を
            // 通り、どちらの側の面にも交点が無いので、縁の上の点を交点とする
            Some((a, b)) => {
                let t = root_in(a, b, g);
                let (v, dv, z) = g(t);
                if crate::trace::newton_done(v / dv, t, z) || v.abs() <= crate::tol::SAG_STEP_MAX {
                    close + t
                } else {
                    f64::NAN
                }
            }
            None => f64::NAN,
        }
    })
}

/// g = (値, 微分) の符号が負から正に変わる（光が面に入る）区間を、0 の近くから探す（端は (0 に近い側, 遠い側)）。
/// g は面の後ろ側で正。0 が後ろ側なら、入った所は手前にある。前側なら先にあるが、g が減っていく所なら、手前の最初の山が
/// 後ろ側に届くかを先に見る（90° を超える光線では、後ろ側にいる短い区間が手前にあり、近い側の端は出ていく交点）。
/// exit なら、無いとき出ていく交点も探す
fn bracket(g: impl Fn(f64) -> (f64, f64), exit: bool) -> Option<(f64, f64)> {
    let (g0, dg0) = g(0.0);
    if !g0.is_finite() {
        return None;
    }
    let step = g0.abs().max(1e-6);
    if behind(g0, dg0) {
        let enter = cross(&g, 0.0, -1.0, step, false);
        return enter.or_else(|| exit.then(|| cross(&g, 0.0, 1.0, step, false)).flatten());
    }
    (dg0 < 0.0)
        .then(|| cross(&g, 0.0, -1.0, step, true))
        .flatten()
        .and_then(|(_, t)| cross(&g, t, -1.0, step, false))
        .or_else(|| cross(&g, 0.0, 1.0, step, false))
        .or_else(|| exit.then(|| cross(&g, 0.0, -1.0, step, false)).flatten())
}

/// 面の後ろ側か。面の上なら、出ていく所は後ろ側と同じに扱う
fn behind(v: f64, dv: f64) -> bool {
    v > 0.0 || (v == 0.0 && dv < 0.0)
}

/// from から dir の向きへ、離れた距離の 1/4 ずつ（初めは step の 1/4 ずつ）進んで、面の反対側に出る区間
/// (手前の端, 反対側の端) を返す。続く 2 点の間に g の山（面に最も近づく所）があれば、その頂上が反対側に届いて
/// いないかも見る（反対側にいる区間が刻みより短い光線）。面が無くなったら、その縁までを二分で詰める。
/// first なら最初の山までで止める
fn cross(
    g: impl Fn(f64) -> (f64, f64),
    from: f64,
    dir: f64,
    step: f64,
    first: bool,
) -> Option<(f64, f64)> {
    let (v0, d0) = g(from);
    let side = behind(v0, d0);
    // 面に近づいているか
    let nearing = |dv: f64| (dv * dir > 0.0) != side;
    let (mut near, mut out) = (0.0, 1e9);
    let mut was = nearing(d0);
    for _ in 0..240 {
        let ahead = near + 0.25 * step.max(near);
        let t = if ahead < out {
            ahead
        } else {
            0.5 * (near + out)
        };
        let (v, dv) = g(from + dir * t);
        if !v.is_finite() {
            out = t;
        } else if behind(v, dv) != side {
            return Some((from + dir * near, from + dir * t));
        } else {
            let now = nearing(dv);
            if was && !now {
                // 山は near と t の間
                let (mut a, mut b) = (near, t);
                while b - a > 1e-12 * b {
                    let m = 0.5 * (a + b);
                    if m <= a || m >= b {
                        break;
                    }
                    let (v, dv) = g(from + dir * m);
                    if behind(v, dv) != side {
                        return Some((from + dir * a, from + dir * m));
                    }
                    if nearing(dv) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                if first {
                    return None;
                }
            }
            (near, was) = (t, now);
        }
        if out - near <= 1e-12 * out {
            break;
        }
    }
    None
}

/// 区間 (a, b) の両端で符号の違う g = (値, 微分, 矢高) の根。区間から出る刻みは二分にするニュートン法
fn root_in(a: f64, b: f64, g: impl Fn(f64) -> (f64, f64, f64)) -> f64 {
    let sb = g(b).0;
    let (mut a, mut b) = (a, b);
    let mut t = 0.5 * (a + b);
    for _ in 0..200 {
        let (v, dv, z) = g(t);
        if v == 0.0 {
            break;
        }
        if v * sb > 0.0 {
            b = t;
        } else {
            a = t;
        }
        let newton = t - v / dv;
        let next = if newton >= a.min(b) && newton <= a.max(b) {
            newton
        } else {
            0.5 * (a + b)
        };
        let ds = next - t;
        t = next;
        if !(ds.abs() > crate::trace::newton_tol(t, z)) {
            break;
        }
    }
    t
}

/// 二次曲面（c・k）との交点の 2 次式の (ff, gg, aa, 判別式)（[`crate::freeform`] の conic_isect と同じ演算）
#[cfg_attr(not(debug_assertions), inline(always))]
fn conic_terms<V: Lanes>(c: f64, k: f64, pl: &VL<V>, kl: &VL<V>) -> (V, V, V, V) {
    let mut ff = (pl[0] * pl[0] + pl[1] * pl[1]) * c;
    let mut gg = kl[2] - (pl[0] * kl[0] + pl[1] * kl[1]) * c;
    let along = grazing_l(kl);
    if along.any() {
        let kz = pl[2] * (1.0 + k) * c;
        ff = sel(along, ff + (kz * pl[2] - pl[2] * 2.0), ff);
        gg = sel(along, gg - kz * kl[2], gg);
    }
    let aa = (kl[0] * kl[0] + kl[1] * kl[1] + kl[2] * (1.0 + k) * kl[2]) * c;
    (ff, gg, aa, gg * gg - aa * ff)
}

/// 二次曲面 cx x² + c y² + kz z² − 2z = 0 との交点の 2 次式の (ff, gg, aa, 判別式)（[`crate::shape`] の quadric_isect と同じ演算）
#[cfg_attr(not(debug_assertions), inline(always))]
fn quadric_terms<V: Lanes>((c, cx, kz): (f64, f64, f64), pl: &VL<V>, kl: &VL<V>) -> (V, V, V, V) {
    let ff = pl[0] * cx * pl[0] + pl[1] * c * pl[1] + pl[2] * kz * pl[2] - pl[2] * 2.0;
    let gg = kl[2] - pl[0] * cx * kl[0] - pl[1] * c * kl[1] - pl[2] * kz * kl[2];
    let aa = kl[0] * cx * kl[0] + kl[1] * c * kl[1] + kl[2] * kz * kl[2];
    (ff, gg, aa, gg * gg - aa * ff)
}

/// 二次曲面 (c, cx, kz) との交点（交わらなければ or）
#[cfg_attr(not(debug_assertions), inline(always))]
fn quadric_isect_l<V: Lanes>(q: (f64, f64, f64), pl: &VL<V>, kl: &VL<V>, sig: f64, or: V) -> V {
    let (ff, gg, aa, disc) = quadric_terms(q, pl, kl);
    let r = conic_root_l(ff, gg, aa, disc, sig);
    sel(disc.ge(0.0) & r.is_finite(), r, or)
}

/// 面 d の基準の二次曲面（ニュートン法の初めの値を求める面）と交わらない光線
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn misses_base<V: Lanes>(d: &Surface, pl: &VL<V>, kl: &VL<V>) -> V::B {
    let disc = match (d.typ(), d.nominal()) {
        (SurfType::BiconicXy, Shape::BiconicXy(b)) => quadric_terms(b.quadric(), pl, kl).3,
        _ => conic_terms(d.c, d.k, pl, kl).3,
    };
    disc.lt(0.0)
}

/// 二次曲面（c・k）との交点（交わらなければ 0。[`crate::freeform`] の conic_isect と同じ演算）
#[cfg_attr(not(debug_assertions), inline(always))]
fn conic_isect_l<V: Lanes>(c: f64, k: f64, pl: &VL<V>, kl: &VL<V>, sig: f64) -> V {
    let zero = V::splat(0.0);
    if c == 0.0 {
        return zero;
    }
    let (ff, gg, aa, disc) = conic_terms(c, k, pl, kl);
    let r = conic_root_l(ff, gg, aa, disc, sig);
    sel(disc.ge(0.0) & r.is_finite(), r, zero)
}

/// 光が面に入る向き（+1・−1。面の後ろ側の z の符号）。初めの面では面の後ろの空間の向き（90° を超える視野の光も面には表から
/// 入る）、ほかの面では光線の進む向き（座標ブレークで裏返した後は、空間の向きと逆に進む）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn facing<V: Lanes>(st: &Step, kl: &VL<V>) -> V {
    if st.first {
        V::splat(st.sig)
    } else {
        kl[2].signum()
    }
}

/// ニュートン法の交点: (距離, 求まらない光線, 光が面から出ていく側の交点に落ちた光線)
pub(super) type Root<V> = (V, <V as Lanes>::B, <V as Lanes>::B);

/// 面 f(x, y) = (z, ∂z/∂x, ∂z/∂y) との交点までの距離のニュートン法の光線の組の版（[`crate::freeform::isect_with`]・
/// トロイダル面の交点と同じ演算を同じ順に）。s は初期値、go は反復する光線、sig は光が面に
/// 入る向き（[`facing`]）。[`Root`] を返す
macro_rules! newton_l {
    ($pl:expr, $kl:expr, $s:expr, $go:expr, $sig:expr, |$x:ident, $y:ident| $f:expr) => {{
        let (pl, kl): (&VL<V>, &VL<V>) = ($pl, $kl);
        let go: <V as Lanes>::B = $go;
        let mut s: V = $s;
        let mut act = go;
        let mut ds = V::splat(f64::NAN);
        let mut slope = ds;
        for _ in 0..60 {
            if !act.any() {
                break;
            }
            let q = axpy(*pl, *kl, s);
            let (z, zx, zy): (V, V, V) = {
                let ($x, $y) = (q[0], q[1]);
                $f
            };
            let dg = kl[2] - zx * kl[0] - zy * kl[1];
            let dn = (q[2] - z) / dg;
            ds = sel(act, dn, ds);
            slope = sel(act, dg, slope);
            s = sel(act, s - dn, s);
            let t = (s.abs() + z.abs()) * (8.0 * f64::EPSILON);
            let tm = crate::tol::NEWTON_STEP_MIN;
            let tol = sel(t.gt(tm), t, V::splat(tm));
            act = act & dn.abs().gt(tol);
        }
        // trace::newton_done と同じ（act が落ちた光線は止める刻みに届いたか NaN）
        let ok = ds.abs().le(crate::tol::NEWTON_ACCEPT) | (!act & ds.abs().le((s.abs() + 1.0) * crate::tol::NEWTON_STEP_REL));
        (s, go & !ok, go & (slope * $sig).lt(0.0))
    }};
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_zernike_impl<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let s = conic_isect_l(c, k, pl, kl, st.sig);
    newton_l!(pl, kl, s, m, facing(st, kl), |x, y| zern_sag_l::<V, true>(
        &st.sag, terms, x, y
    ))
}

#[cfg(debug_assertions)]
#[inline(never)]
fn isect_zernike_base<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_zernike_impl(st, c, k, terms, pl, kl, m)
}

#[cfg(all(target_arch = "x86_64", debug_assertions))]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn isect_zernike_avx2(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_zernike_impl(st, c, k, terms, pl, kl, m)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_odd_asph_impl<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let cone = Sag::cone(c, k);
    let s0 = conic_isect_l(c, k, pl, kl, st.sig);
    newton_l!(pl, kl, s0, m, facing(st, kl), |x, y| odd_sag_l(
        &cone, b, x, y
    ))
}

#[inline(never)]
fn isect_odd_asph_base<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_odd_asph_impl(st, c, k, b, pl, kl, m)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn isect_odd_asph_avx2(
    st: &Step,
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_odd_asph_impl(st, c, k, b, pl, kl, m)
}

#[cfg_attr(not(debug_assertions), inline(always))]
#[allow(clippy::too_many_arguments)]
fn isect_toroid_impl<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    a: &[f64],
    cx: f64,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let zero = V::splat(0.0);
    let along = grazing_l(kl);
    // 初期値は y だけの二次曲面（円柱面）との交点
    let mut s0 = zero;
    if c != 0.0 {
        // （[`crate::shape`] の toroidal_isect と同じ順に掛ける）
        let ff = pl[1] * c * pl[1];
        let gg = kl[2] - pl[1] * c * kl[1];
        let aa = (kl[1] * kl[1] + kl[2] * (1.0 + k) * kl[2]) * c;
        let disc = gg * gg - aa * ff;
        let r = conic_root_l(ff, gg, aa, disc, st.sig);
        s0 = sel(disc.ge(0.0) & r.is_finite(), r, zero);
    }
    let all = cx != 0.0 || a.iter().any(|&v| v != 0.0);
    if cx != 0.0 || along.any() {
        // x にも曲がる面と、頂点面にほぼ沿う光線は x・y の両方の曲率から
        s0 = quadric_isect_l(toroid_quadric(c, k, cx), pl, kl, st.sig, s0);
    }
    let go = if all {
        m
    } else {
        m & (s0.eq(0.0) | along) & V::B::splat(c != 0.0)
    };
    let (s1, bad, exits) = newton_l!(pl, kl, s0, go, facing(st, kl), |x, y| toroidal_sag_l(
        &st.sag, cx, x, y
    ));
    (sel(go, s1, s0), bad, exits)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn isect_toroid_base<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    a: &[f64],
    cx: f64,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_toroid_impl(st, c, k, a, cx, pl, kl, m)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn isect_toroid_avx2(
    st: &Step,
    c: f64,
    k: f64,
    a: &[f64],
    cx: f64,
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_toroid_impl(st, c, k, a, cx, pl, kl, m)
}

#[cfg_attr(not(debug_assertions), inline(always))]
#[allow(clippy::too_many_arguments)]
fn isect_grid_sag_impl<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let s0 = conic_isect_l(c, k, pl, kl, st.sig);
    // 反復の間は光線ごとの升目の係数を控えて使い回す
    let mut gl = grid.map(GridLanes::new);
    newton_l!(pl, kl, s0, m, facing(st, kl), |x, y| {
        grid_sag_l::<V, true>(&st.sag, terms, gl.as_mut(), x, y)
    })
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn isect_grid_sag_base<V: Lanes>(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_grid_sag_impl(st, c, k, terms, grid, pl, kl, m)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn isect_grid_sag_avx2(
    st: &Step,
    c: f64,
    k: f64,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_grid_sag_impl(st, c, k, terms, grid, pl, kl, m)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_irregular_impl<V: Lanes>(
    st: &Step,
    ir: Irregular,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    // 光線を形の座標 Q = Mᵀ (P − d) に写し、その頂点面から（[`crate::shape::Irregular`] の isect と同じ）
    let (mm, _) = ir.pre();
    let dd = [pl[0] - ir.decenter[0], pl[1] - ir.decenter[1], pl[2]];
    let q0 = mtv_l(mm, &dd);
    let kq = mtv_l(mm, kl);
    let near = V::splat(0.0) - (q0[0] * kq[0] + q0[1] * kq[1] + q0[2] * kq[2]);
    let s0 = sel(grazing_l(&kq), near, -q0[2] / kq[2]);
    let q1 = axpy(q0, kq, s0);
    let cone = Sag::cone(ir.c, ir.k);
    let s1 = conic_isect_l(ir.c, ir.k, &q1, &kq, st.sig);
    let (s1, bad, exits) = newton_l!(&q1, &kq, s1, m, facing(st, kl), |x, y| irr_local_l(
        &cone, &ir, x, y
    ));
    (s0 + s1, bad | (m & !s0.is_finite()), exits)
}

#[inline(never)]
fn isect_irregular_base<V: Lanes>(
    st: &Step,
    ir: Irregular,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_irregular_impl(st, ir, pl, kl, m)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn isect_irregular_avx2(
    st: &Step,
    ir: Irregular,
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_irregular_impl(st, ir, pl, kl, m)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_tilted_impl<V: Lanes>(tan: [f64; 2], sig: V, pl: &VL<V>, kl: &VL<V>, m: V::B) -> Root<V> {
    let (a, b) = (V::splat(tan[0]), V::splat(tan[1]));
    newton_l!(pl, kl, V::splat(0.0), m, sig, |x, y| (a * x + b * y, a, b))
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_biconic_impl<V: Lanes>(
    st: &Step,
    b: &BiconicXy,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let s0 = quadric_isect_l(b.quadric(), pl, kl, st.sig, V::splat(0.0));
    newton_l!(pl, kl, s0, m, facing(st, kl), |x, y| b
        .sag_l::<V, true>(x, y))
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn isect_scalar<V: Lanes, const N: usize>(
    sh: &Shape<'_>,
    sig: f64,
    jf: f64,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V {
    let mut slope = V::splat(0.0);
    for i in 0..N {
        if err[i] == 0.0 {
            let (pi, ki) = (get(pl, i), get(kl, i));
            let (s, bad) = sh.isect(pi, ki, sig);
            if bad {
                err[i] = jf;
            }
            let q = add(pi, scale(ki, s));
            let (_, zx, zy) = sh.sag(q[0], q[1]);
            slope[i] = ki[2] - zx * ki[0] - zy * ki[1];
            put(pl, i, q);
            opl[i] += nprev[i] * s;
            s_tot[i] += s;
        }
    }
    slope
}

#[cfg_attr(not(debug_assertions), inline(always))]
#[allow(clippy::too_many_arguments)]
fn isect_newton_impl<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V::B {
    let sh = step_shape(st, d);
    let jf = st.j as f64;
    let m: V::B = err.eq(0.0);
    let (s, bad, exits) = match sh {
        Shape::OddAsphere { c, k, b } => avx2_call!(
            AVX2,
            V::isect_odd_asph_avx2(st, c, k, b, pl, kl, m),
            isect_odd_asph_base(st, c, k, b, pl, kl, m)
        ),
        Shape::Toroid { c, k, a, cx } => avx2_call!(
            AVX2,
            V::isect_toroid_avx2(st, c, k, a, cx, pl, kl, m),
            isect_toroid_base(st, c, k, a, cx, pl, kl, m)
        ),
        Shape::GridSag { base, terms, grid } => avx2_call!(
            AVX2,
            V::isect_grid_sag_avx2(st, base.c, base.k, terms, grid, pl, kl, m),
            isect_grid_sag_base(st, base.c, base.k, terms, grid, pl, kl, m)
        ),
        Shape::Irregular(ir) => avx2_call!(
            AVX2,
            V::isect_irregular_avx2(st, ir, pl, kl, m),
            isect_irregular_base(st, ir, pl, kl, m)
        ),
        Shape::Tilted { tan, .. } => isect_tilted_impl(tan, facing(st, kl), pl, kl, m),
        Shape::BiconicXy(b) => isect_biconic_impl(st, &b, pl, kl, m),
        _ => {
            let slope = isect_scalar::<V, N>(&sh, st.sig, jf, pl, kl, nprev, opl, s_tot, err);
            return (slope * facing(st, kl)).lt(0.0);
        }
    };
    // 反復で求まらない光線は誤りにする。位置・光路長は求まらなくても進める（光線ごとの版と同じ）
    *err = mark(*err, bad, jf);
    *pl = sel3(m, axpy(*pl, *kl, s), *pl);
    *opl = sel(m, *opl + *nprev * s, *opl);
    *s_tot = sel(m, *s_tot + s, *s_tot);
    exits
}

/// Zernike Sag（Standard・Fringe）の交点。戻り値は [`isect_newton`] と同じ。最適化ビルドではカーネルへ展開し呼び出し境界と構造体戻しを省き、
/// debug では別関数にしてカーネルのスタックを抑える（形は [`Surface::shape`] と同じ [`Surface::zernike_parts`]）
#[cfg_attr(not(debug_assertions), inline(always))]
#[allow(clippy::too_many_arguments)]
pub(super) fn isect_zernike_step<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V::B {
    let (base, terms) = d.zernike_parts();
    let jf = st.j as f64;
    let m: V::B = err.eq(0.0);
    #[cfg(debug_assertions)]
    let (s, bad, exits) = avx2_call!(
        AVX2,
        V::isect_zernike_avx2(st, base.c, base.k, terms, pl, kl, m),
        isect_zernike_base(st, base.c, base.k, terms, pl, kl, m)
    );
    #[cfg(not(debug_assertions))]
    let (s, bad, exits) = {
        let _ = AVX2;
        isect_zernike_impl(st, base.c, base.k, terms, pl, kl, m)
    };
    *err = mark(*err, bad, jf);
    *pl = sel3(m, axpy(*pl, *kl, s), *pl);
    *opl = sel(m, *opl + *nprev * s, *opl);
    *s_tot = sel(m, *s_tot + s, *s_tot);
    exits
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn isect_newton_base<V: ColdLanes, const N: usize>(
    st: &Step,
    d: &Surface,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V::B {
    isect_newton_impl::<V, N, false>(st, d, pl, kl, nprev, opl, s_tot, err)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn isect_newton_avx2(
    st: &Step,
    d: &Surface,
    pl: &mut VL<Wide>,
    kl: &VL<Wide>,
    nprev: &Wide,
    opl: &mut Wide,
    s_tot: &mut Wide,
    err: &mut Wide,
) -> <Wide as Lanes>::B {
    isect_newton_impl::<Wide, { super::L }, true>(st, d, pl, kl, nprev, opl, s_tot, err)
}

/// ニュートン法による面との交点。戻り値は、光が面から出ていく側の交点に落ちた光線（Odd Asphere・トロイダル・Grid Sag・Irregular・Tilted・その他。Zernike は [`isect_zernike_step`]）
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn isect_newton<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V::B {
    #[cfg(target_arch = "x86_64")]
    if AVX2 {
        // 安全: AVX2・FMA のある実行経路（run_avx2）からだけ呼ぶ
        return unsafe { V::isect_newton_avx2(st, d, pl, kl, nprev, opl, s_tot, err) };
    }
    isect_newton_base::<V, N>(st, d, pl, kl, nprev, opl, s_tot, err)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_zernike_impl<V: Lanes>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    let (_, zx, zy) = zern_sag_l::<V, false>(sag, terms, pl[0], pl[1]);
    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
    [-zx, -zy, V::splat(1.0)]
}

/// Zernike Sag（Standard・Fringe）の法線（規格化前。形は [`Surface::shape`] と同じ [`Surface::zernike_parts`]）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn norm_zernike_step<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    let (_, terms) = d.zernike_parts();
    #[cfg(debug_assertions)]
    {
        avx2_call!(
            AVX2,
            V::norm_zernike_avx2(&st.sag, terms, pl, err, jf),
            norm_zernike_base(&st.sag, terms, pl, err, jf)
        )
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = AVX2;
        norm_zernike_impl(&st.sag, terms, pl, err, jf)
    }
}

#[cfg(debug_assertions)]
#[inline(never)]
fn norm_zernike_base<V: Lanes>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    norm_zernike_impl(sag, terms, pl, err, jf)
}

#[cfg(all(target_arch = "x86_64", debug_assertions))]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_zernike_avx2(
    sag: &Sag,
    terms: Option<&ZernSag>,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_zernike_impl(sag, terms, pl, err, jf)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_grid_sag_impl<V: Lanes>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    let mut gl = grid.map(GridLanes::new);
    let (_, zx, zy) = grid_sag_l::<V, false>(sag, terms, gl.as_mut(), pl[0], pl[1]);
    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
    [-zx, -zy, V::splat(1.0)]
}

#[inline(never)]
fn norm_grid_sag_base<V: Lanes>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    norm_grid_sag_impl(sag, terms, grid, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_grid_sag_avx2(
    sag: &Sag,
    terms: Option<&ZernSag>,
    grid: Option<&GridSag>,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_grid_sag_impl(sag, terms, grid, pl, err, jf)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_odd_asph_impl<V: Lanes>(
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    let (_, zx, zy) = odd_sag_l(&Sag::cone(c, k), b, pl[0], pl[1]);
    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
    [-zx, -zy, V::splat(1.0)]
}

#[inline(never)]
fn norm_odd_asph_base<V: Lanes>(
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    norm_odd_asph_impl(c, k, b, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_odd_asph_avx2(
    c: f64,
    k: f64,
    b: &[f64],
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_odd_asph_impl(c, k, b, pl, err, jf)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_toroid_impl<V: Lanes>(sag: &Sag, cx: f64, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    let (_, zx, zy) = toroidal_sag_l(sag, cx, pl[0], pl[1]);
    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
    [-zx, -zy, V::splat(1.0)]
}

#[inline(never)]
fn norm_toroid_base<V: Lanes>(sag: &Sag, cx: f64, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    norm_toroid_impl(sag, cx, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_toroid_avx2(
    sag: &Sag,
    cx: f64,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_toroid_impl(sag, cx, pl, err, jf)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_irregular_impl<V: Lanes>(ir: Irregular, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    // [`crate::shape::Irregular`] の normal_at と同じ演算を同じ順に
    let (m, _) = ir.pre();
    let dd = [pl[0] - ir.decenter[0], pl[1] - ir.decenter[1], pl[2]];
    let qx = dd[0] * m[0][0] + dd[1] * m[1][0] + dd[2] * m[2][0];
    let qy = dd[0] * m[0][1] + dd[1] * m[1][1] + dd[2] * m[2][1];
    let (_, fx, fy) = irr_local_l(&Sag::cone(ir.c, ir.k), &ir, qx, qy);
    let gz = V::splat(m[2][2]) - fx * m[2][0] - fy * m[2][1];
    let gx = V::splat(m[0][2]) - fx * m[0][0] - fy * m[0][1];
    let gy = V::splat(m[1][2]) - fx * m[1][0] - fy * m[1][1];
    let (nx, ny) = (gx / gz, gy / gz);
    *err = mark(*err, !(nx.is_finite() & ny.is_finite()) & err.eq(0.0), jf);
    [nx, ny, V::splat(1.0)]
}

#[inline(never)]
fn norm_irregular_base<V: Lanes>(ir: Irregular, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    norm_irregular_impl(ir, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_irregular_avx2(
    ir: Irregular,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_irregular_impl(ir, pl, err, jf)
}

/// 光線ごとのスカラーで法線（の傾き）を求める
fn lane_normal<V: Lanes, const N: usize>(
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
    f: impl Fn(f64, f64) -> V3,
) -> VL<V> {
    let mut nv = flat();
    for i in 0..N {
        let v = f(pl[0][i], pl[1][i]);
        if !(v[0].is_finite() && v[1].is_finite()) && err[i] == 0.0 {
            err[i] = jf;
        }
        put(&mut nv, i, v);
    }
    nv
}

#[inline(never)]
fn norm_grad_scalar<V: Lanes, const N: usize>(
    sh: &Shape<'_>,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    lane_normal::<V, N>(pl, err, jf, |x, y| {
        let (_, zx, zy) = sh.sag(x, y);
        [-zx, -zy, 1.0]
    })
}

#[inline(never)]
fn norm_fresnel_scalar<V: Lanes, const N: usize>(
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    match d.action() {
        Action::Fresnel(b) => lane_normal::<V, N>(pl, err, jf, |x, y| b.normal(x, y)),
        _ => unreachable!("Fresnel の法線は Fresnel の面だけ"),
    }
}

/// Fresnel・Cylinder Fresnel の法線（規格化前）。
/// 径方向の Fresnel（`SurfType::Fresnel`）は `st.sag` で光線の組のまま求め、Cylinder Fresnel はスカラーの別関数へ
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn norm_fresnel_step<V: Lanes, const N: usize>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    if d.typ() == SurfType::Fresnel {
        let r2 = pl[0] * pl[0] + pl[1] * pl[1];
        let dz = st.sag.eval_dz(r2);
        let vx = dz * -2.0 * pl[0];
        let vy = dz * -2.0 * pl[1];
        *err = mark(*err, !(vx.is_finite() & vy.is_finite()) & err.eq(0.0), jf);
        [vx, vy, V::splat(1.0)]
    } else {
        norm_fresnel_scalar::<V, N>(d, pl, err, jf)
    }
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_cold_impl<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    match st.kind.norm {
        Norm::Grad => {
            let sh = step_shape(st, d);
            match sh {
                Shape::GridSag { terms, grid, .. } => avx2_call!(
                    AVX2,
                    V::norm_grid_sag_avx2(&st.sag, terms, grid, pl, err, jf),
                    norm_grid_sag_base(&st.sag, terms, grid, pl, err, jf)
                ),
                Shape::OddAsphere { c, k, b } => avx2_call!(
                    AVX2,
                    V::norm_odd_asph_avx2(c, k, b, pl, err, jf),
                    norm_odd_asph_base(c, k, b, pl, err, jf)
                ),
                Shape::Toroid { cx, .. } => avx2_call!(
                    AVX2,
                    V::norm_toroid_avx2(&st.sag, cx, pl, err, jf),
                    norm_toroid_base(&st.sag, cx, pl, err, jf)
                ),
                // Irregular は交点の 3 次元の位置から（矢高のニュートン法を解き直さない）
                Shape::Irregular(ir) => avx2_call!(
                    AVX2,
                    V::norm_irregular_avx2(ir, pl, err, jf),
                    norm_irregular_base(ir, pl, err, jf)
                ),
                Shape::Tilted { tan: [a, b], .. } => {
                    if !(a.is_finite() && b.is_finite()) {
                        *err = mark(*err, err.eq(0.0), jf);
                    }
                    [V::splat(-a), V::splat(-b), V::splat(1.0)]
                }
                Shape::BiconicXy(b) => {
                    let (_, zx, zy) = b.sag_l::<V, false>(pl[0], pl[1]);
                    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
                    [-zx, -zy, V::splat(1.0)]
                }
                _ => norm_grad_scalar::<V, N>(&sh, pl, err, jf),
            }
        }
        _ => flat(),
    }
}

#[inline(never)]
fn norm_cold_base<V: ColdLanes, const N: usize>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    norm_cold_impl::<V, N, false>(st, d, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_cold_avx2(
    st: &Step,
    d: &Surface,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_cold_impl::<Wide, { super::L }, true>(st, d, pl, err, jf)
}

/// 自由曲面・トロイダル・Tilted の法線（規格化前。Zernike は [`norm_zernike_step`]、Fresnel は [`norm_fresnel_step`]）
#[inline(always)]
pub(super) fn norm_cold<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    #[cfg(target_arch = "x86_64")]
    if AVX2 {
        // 安全: AVX2・FMA のある実行経路（run_avx2）からだけ呼ぶ
        return unsafe { V::norm_cold_avx2(st, d, pl, err, jf) };
    }
    norm_cold_base::<V, N>(st, d, pl, err, jf)
}

/// そのまま足す項を足した矢高と勾配（公差の試行だけが通る。ふだんの道に埋め込まない）
#[inline(never)]
fn add_terms<V: Lanes>(t: &ZernSag, (z, zx, zy): (V, V, V), x: V, y: V) -> (V, V, V) {
    let (a, ax, ay) = t.eval_l(x, y);
    (z + a, zx + ax, zy + ay)
}

/// 面の誤差を足した形の矢高と勾配を、光線の組で求める道具（[`crate::figure`]）。格子は升目の係数を控えて使い回す
struct FiguredLanes<'a, V: Lanes> {
    st: &'a Step,
    /// 設計の形（Irregular は計画に前もって作ったもの）
    base: Shape<'a>,
    cone: Sag,
    base_grid: Option<GridLanes<'a, V>>,
    zern: Option<&'a ZernSag>,
    grid: Option<GridLanes<'a, V>>,
    /// そのまま足す項
    added: Option<&'a ZernSag>,
    gain: f64,
    sc: (f64, f64),
}

impl<'a, V: Lanes> FiguredLanes<'a, V> {
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn new(st: &'a Step, d: &'a Surface) -> Option<Self> {
        let e = d.figure()?;
        let base = st.irr.map_or_else(|| d.nominal(), Shape::Irregular);
        let (gain, sc) = e.pre();
        Some(FiguredLanes {
            st,
            base,
            cone: Sag::cone(d.c, d.k),
            base_grid: match base {
                Shape::GridSag { grid, .. } => grid.map(GridLanes::new),
                _ => None,
            },
            zern: e.zern(),
            grid: e.grid().map(GridLanes::new),
            added: e.added(),
            gain,
            sc,
        })
    }

    /// 設計の形の矢高と勾配
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn nominal<const NEED_Z: bool>(&mut self, x: V, y: V) -> (V, V, V) {
        let zero = V::splat(0.0);
        let sag = &self.st.sag;
        match self.base {
            Shape::Plane => (zero, zero, zero),
            Shape::Conic { .. } => zern_sag_l::<V, NEED_Z>(&self.cone, None, x, y),
            Shape::EvenAsphere(_) => zern_sag_l::<V, NEED_Z>(sag, None, x, y),
            Shape::Zernike { terms, .. } => zern_sag_l::<V, NEED_Z>(sag, terms, x, y),
            Shape::GridSag { terms, .. } => {
                grid_sag_l::<V, NEED_Z>(sag, terms, self.base_grid.as_mut(), x, y)
            }
            Shape::OddAsphere { b, .. } => odd_sag_l(&self.cone, b, x, y),
            Shape::Toroid { cx, .. } => toroidal_sag_l(sag, cx, x, y),
            Shape::BiconicXy(b) => b.sag_l::<V, NEED_Z>(x, y),
            Shape::Tilted { tan: [a, b], .. } => {
                let (a, b) = (V::splat(a), V::splat(b));
                (a * x + b * y, a, b)
            }
            Shape::ConicTilted { tan: [a, b], .. } => {
                let (z, zx, zy) = zern_sag_l::<V, NEED_Z>(&self.cone, None, x, y);
                (z + x * a + y * b, zx + a, zy + b)
            }
            sh => {
                let (mut z, mut zx, mut zy) = (zero, zero, zero);
                for i in 0..V::N {
                    (z[i], zx[i], zy[i]) = sh.sag(x[i], y[i]);
                }
                (z, zx, zy)
            }
        }
    }

    /// 誤差を足した矢高と勾配（`NEED_Z = false` のときは勾配だけ）
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn sag<const NEED_Z: bool>(&mut self, x: V, y: V) -> (V, V, V) {
        let (z0, zx0, zy0) = self.nominal::<NEED_Z>(x, y);
        let (s, c) = self.sc;
        let (u, v) = (x * c + y * s, y * c - x * s);
        let zero = V::splat(0.0);
        let (mut z, mut zu, mut zv) = match self.zern {
            Some(t) if NEED_Z => t.eval_l(u, v),
            Some(t) => {
                let (a, b) = t.eval_grad_l(u, v);
                (zero, a, b)
            }
            None => (zero, zero, zero),
        };
        if let Some(g) = &mut self.grid {
            let (a, au, av) = g.eval(u, v);
            z += a;
            zu += au;
            zv += av;
        }
        let sum = (
            z0 + z * self.gain,
            zx0 + (zu * c - zv * s) * self.gain,
            zy0 + (zu * s + zv * c) * self.gain,
        );
        self.added.map_or(sum, |t| add_terms(t, sum, x, y))
    }

    /// 交点を探し始める距離: 設計の形の、基準の二次曲面との交点
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn start(&self, pl: &VL<V>, kl: &VL<V>) -> V {
        let (sig, zero) = (self.st.sig, V::splat(0.0));
        match self.base {
            Shape::Conic { c, k }
            | Shape::ConicTilted { c, k, .. }
            | Shape::OddAsphere { c, k, .. }
            | Shape::User { c, k, .. } => conic_isect_l(c, k, pl, kl, sig),
            Shape::EvenAsphere(b)
            | Shape::Zernike { base: b, .. }
            | Shape::GridSag { base: b, .. } => conic_isect_l(b.c, b.k, pl, kl, sig),
            Shape::Irregular(ir) => conic_isect_l(ir.c, ir.k, pl, kl, sig),
            Shape::Toroid { c, k, cx, .. } => {
                quadric_isect_l(toroid_quadric(c, k, cx), pl, kl, sig, zero)
            }
            Shape::BiconicXy(b) => quadric_isect_l(b.quadric(), pl, kl, sig, zero),
            Shape::Plane | Shape::Tilted { .. } | Shape::Cylinder(_) | Shape::Figured(_) => zero,
        }
    }
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn isect_figured_impl<V: Lanes>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    let Some(mut f) = FiguredLanes::<V>::new(st, d) else {
        unreachable!("the plan marks only surfaces with a figure error")
    };
    let s0 = f.start(pl, kl);
    newton_l!(pl, kl, s0, m, facing(st, kl), |x, y| f.sag::<true>(x, y))
}

#[inline(never)]
fn isect_figured_base<V: Lanes>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    kl: &VL<V>,
    m: V::B,
) -> Root<V> {
    isect_figured_impl(st, d, pl, kl, m)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn isect_figured_avx2(
    st: &Step,
    d: &Surface,
    pl: &VL<Wide>,
    kl: &VL<Wide>,
    m: <Wide as Lanes>::B,
) -> Root<Wide> {
    isect_figured_impl(st, d, pl, kl, m)
}

/// 面の誤差を足した形との交点。戻り値は [`isect_newton`] と同じ
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn isect_figured<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &mut VL<V>,
    kl: &VL<V>,
    nprev: &V,
    opl: &mut V,
    s_tot: &mut V,
    err: &mut V,
) -> V::B {
    let m: V::B = err.eq(0.0);
    let (s, bad, exits) = avx2_call!(
        AVX2,
        V::isect_figured_avx2(st, d, pl, kl, m),
        isect_figured_base(st, d, pl, kl, m)
    );
    *err = mark(*err, bad, st.j as f64);
    *pl = sel3(m, axpy(*pl, *kl, s), *pl);
    *opl = sel(m, *opl + *nprev * s, *opl);
    *s_tot = sel(m, *s_tot + s, *s_tot);
    exits
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn norm_figured_impl<V: Lanes>(st: &Step, d: &Surface, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    let Some(mut f) = FiguredLanes::<V>::new(st, d) else {
        unreachable!("the plan marks only surfaces with a figure error")
    };
    let (_, zx, zy) = f.sag::<false>(pl[0], pl[1]);
    *err = mark(*err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
    [-zx, -zy, V::splat(1.0)]
}

#[inline(never)]
fn norm_figured_base<V: Lanes>(st: &Step, d: &Surface, pl: &VL<V>, err: &mut V, jf: f64) -> VL<V> {
    norm_figured_impl(st, d, pl, err, jf)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
pub(super) unsafe fn norm_figured_avx2(
    st: &Step,
    d: &Surface,
    pl: &VL<Wide>,
    err: &mut Wide,
    jf: f64,
) -> VL<Wide> {
    norm_figured_impl(st, d, pl, err, jf)
}

/// 面の誤差を足した形の法線（規格化前）
#[inline(always)]
pub(super) fn norm_figured<V: ColdLanes, const N: usize, const AVX2: bool>(
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    err: &mut V,
    jf: f64,
) -> VL<V> {
    avx2_call!(
        AVX2,
        V::norm_figured_avx2(st, d, pl, err, jf),
        norm_figured_base(st, d, pl, err, jf)
    )
}
