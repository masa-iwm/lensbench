//! 追跡のカーネル（組の幅 V についてジェネリック。幅 1 が 1 本ずつの追跡）

use super::lanes::{sel, Lanes, Mask};
use super::pol::{aperture_out_l, pol_surface_l, PolLanes, PolSoa};
use super::{ExtStep, LaneSink, Move, Plan, Sag, Step};
use crate::action::{Act, Action};
use crate::freeform::ZernSag;
use crate::math::*;
use crate::shape::{Isect, Norm, Shape};
use crate::surface::Aperture;
use crate::trace::{self, uniaxial, RayOut, RayStatus, RecEntry};

/// 異常光の道を進む板（複屈折材の板の Mode 1・3）の中の光線の状態（今の面の局所座標）
#[derive(Debug, Clone, Copy)]
struct ExtLane {
    /// 波数ベクトル n(θ) k̂（k̂ は波面法線）
    m: V3,
}

/// 3 成分の組
#[doc(hidden)]
pub type VL<V> = [V; 3];

#[inline(always)]
pub(super) fn sel3<V: Lanes>(m: V::B, a: VL<V>, b: VL<V>) -> VL<V> {
    [sel(m, a[0], b[0]), sel(m, a[1], b[1]), sel(m, a[2], b[2])]
}

/// a + b·s（光線ごとの s）
#[inline(always)]
fn axpy<V: Lanes>(a: VL<V>, b: VL<V>, s: V) -> VL<V> {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// M v（[`mv`] と同じ順）
#[inline(always)]
pub(super) fn mv_l<V: Lanes>(m: &M3, v: &VL<V>) -> VL<V> {
    let row = |r: usize| v[0] * m[r][0] + v[1] * m[r][1] + v[2] * m[r][2];
    [row(0), row(1), row(2)]
}

/// Mᵀ v（[`mtv`] と同じ順）
#[inline(always)]
pub(super) fn mtv_l<V: Lanes>(m: &M3, v: &VL<V>) -> VL<V> {
    let col = |r: usize| v[0] * m[0][r] + v[1] * m[1][r] + v[2] * m[2][r];
    [col(0), col(1), col(2)]
}

/// a · b（[`dot`] と同じ順）
#[inline(always)]
pub(super) fn dot_l<V: Lanes>(a: &VL<V>, b: &VL<V>) -> V {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline(always)]
#[doc(hidden)]
pub fn get<V: Lanes>(v: &VL<V>, i: usize) -> V3 {
    [v[0][i], v[1][i], v[2][i]]
}

#[inline(always)]
fn put<V: Lanes>(v: &mut VL<V>, i: usize, x: V3) {
    for c in 0..3 {
        v[c][i] = x[c];
    }
}

/// [`trace::powi`] の光線ごと版（指数は共通）
#[inline(always)]
fn powi_l<V: Lanes>(mut x: V, n: i32) -> V {
    let mut n = n as u32;
    let mut r = V::splat(1.0);
    loop {
        if n & 1 != 0 {
            r = r * x;
        }
        n /= 2;
        if n == 0 {
            return r;
        }
        x = x * x;
    }
}

/// [`crate::shape::conic_root`] の光線ごと版（3 つの場合をすべて計算して選ぶ。同じ演算なので同じビット）
#[inline(always)]
fn conic_root_l<V: Lanes>(ff: V, gg: V, aa: V, disc: V, sig: f64) -> V {
    let q = disc.sqrt() * sig;
    let near = ff / (gg + q);
    let far = (gg - q) / aa;
    let lin = ff / (gg * 2.0);
    sel((gg * sig).ge(0.0), near, sel(aa.ne(0.0), far, lin))
}

impl Sag {
    /// [`trace::sag`] の光線ごと版
    #[inline(always)]
    #[doc(hidden)]
    pub(super) fn eval<V: Lanes>(&self, r2: V) -> (V, V) {
        let c = self.c;
        let arg = V::splat(1.0) - r2 * self.kcc;
        let root = if c != 0.0 {
            arg.max0().sqrt()
        } else {
            V::splat(1.0)
        };
        let mut z = r2 * c / (root + 1.0);
        let mut dz = if c != 0.0 {
            sel(arg.gt(0.0), V::splat(c) / (root * 2.0), V::splat(f64::NAN))
        } else {
            V::splat(0.0)
        };
        for &(n, a, na) in &self.terms {
            let p = powi_l(r2, n);
            let q = powi_l(r2, n - 1);
            z += p * a;
            dz += q * na;
        }
        (z, dz)
    }
}

/// 奇数次非球面の矢高と (∂z/∂x, ∂z/∂y) の光線の組の版（[`Shape::sag`] の OddAsphere の枝と同じ演算を同じ順に）。
/// cone は円錐の部分だけの [`Sag`]
#[inline(always)]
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
            a += powi_l(r, n) * bi;
            ar += powi_l(r, n - 1) * (n as f64 * bi);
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
#[inline(always)]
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
#[inline(always)]
fn irr_local_l<V: Lanes>(cone: &Sag, ir: &crate::shape::Irregular, x: V, y: V) -> (V, V, V) {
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
#[inline(always)]
fn grid_sag_l<V: Lanes>(
    sag: &Sag,
    terms: Option<&ZernSag>,
    grid: Option<&mut crate::freeform::GridLanes<V>>,
    x: V,
    y: V,
) -> (V, V, V) {
    let (mut z, mut zx, mut zy) = zern_sag_l(sag, terms, x, y);
    if let Some(g) = grid {
        let (a, ax, ay) = g.eval(x, y);
        z += a;
        zx += ax;
        zy += ay;
    }
    (z, zx, zy)
}

/// 面 f(x, y) = (z, ∂z/∂x, ∂z/∂y) との交点までの距離のニュートン法の光線の組の版（[`crate::freeform::isect_with`]・
/// トロイダル面の交点と同じ演算を同じ順に）。s は初期値、go は反復する光線。(s, 求まらない光線)
macro_rules! newton_l {
    ($pl:expr, $kl:expr, $s:expr, $go:expr, |$x:ident, $y:ident| $f:expr) => {{
        // 関数とクロージャで渡すと、クロージャが avx2 の版の外に組まれて遅くなる（面の式はここに展開する）
        let (pl, kl): (&VL<V>, &VL<V>) = ($pl, $kl);
        let go: <V as Lanes>::B = $go;
        let mut s: V = $s;
        let mut act = go;
        let mut ds = V::splat(f64::NAN);
        for _ in 0..60 {
            if !act.any() {
                break;
            }
            let q = axpy(*pl, *kl, s);
            let (z, zx, zy): (V, V, V) = {
                let ($x, $y) = (q[0], q[1]);
                $f
            };
            let dn = (q[2] - z) / (kl[2] - zx * kl[0] - zy * kl[1]);
            ds = sel(act, dn, ds);
            s = sel(act, s - dn, s);
            let t = (s.abs() + z.abs()) * (8.0 * f64::EPSILON);
            let tm = crate::tol::NEWTON_STEP_MIN;
            let tol = sel(t.gt(tm), t, V::splat(tm));
            act = act & dn.abs().gt(tol);
        }
        (s, go & !ds.abs().le(1e-10))
    }};
}

/// 二次曲面（c・k）との交点（交わらなければ 0。[`crate::freeform`] の conic_isect と同じ演算）
#[inline(always)]
fn conic_isect_l<V: Lanes>(c: f64, k: f64, pl: &VL<V>, kl: &VL<V>, sig: f64) -> V {
    let zero = V::splat(0.0);
    if c == 0.0 {
        return zero;
    }
    let ff = (pl[0] * pl[0] + pl[1] * pl[1]) * c;
    let gg = kl[2] - (pl[0] * kl[0] + pl[1] * kl[1]) * c;
    let aa = (kl[0] * kl[0] + kl[1] * kl[1] + kl[2] * (1.0 + k) * kl[2]) * c;
    let disc = gg * gg - aa * ff;
    let r = conic_root_l(ff, gg, aa, disc, sig);
    sel(disc.ge(0.0) & r.is_finite(), r, zero)
}

/// Zernike の面の矢高と (∂z/∂x, ∂z/∂y) の光線の組の版（[`Shape::sag`] の Zernike の枝と同じ演算を同じ順に:
/// 偶数次非球面 + Zernike の項）
#[inline(always)]
fn zern_sag_l<V: Lanes>(sag: &Sag, terms: Option<&ZernSag>, x: V, y: V) -> (V, V, V) {
    let (z, dz) = sag.eval(x * x + y * y);
    let (mut z, mut zx, mut zy) = (z, dz * 2.0 * x, dz * 2.0 * y);
    if let Some(zs) = terms {
        let (a, ax, ay) = zs.eval_l(x, y);
        z += a;
        zx += ax;
        zy += ay;
    }
    (z, zx, zy)
}

/// 面の形（Irregular は計画に前もって作ったもの）
#[inline(always)]
fn step_shape<'s>(st: &Step, d: &'s crate::surface::Surface) -> Shape<'s> {
    match st.irr {
        Some(ir) => Shape::Irregular(ir),
        None => d.shape(),
    }
}

/// 光線ごとの面の番号（止まった面・けられた面。f64 で持つと比較・選択がまとめてできる）
#[inline(always)]
fn mark<V: Lanes>(x: V, m: V::B, j: f64) -> V {
    sel(m, V::splat(j), x)
}

/// 平らな法線 (0, 0, 1)
#[inline(always)]
fn flat<V: Lanes>() -> VL<V> {
    [V::splat(0.0), V::splat(0.0), V::splat(1.0)]
}

/// GRIN の媒質の中を、媒質の始まりの面の局所座標で面との交点まで進める（光線 i）。
/// 戻り値は (この面の局所座標の位置・方向, 光路長, 交点の屈折率)。届かなければ None
#[allow(clippy::too_many_arguments)]
fn grin_lane<V: Lanes, const N: usize>(
    plan: &Plan,
    st: &Step,
    loc: (V3, V3),
    i: usize,
    k0: &mut [Option<V3>; N],
    pe: Option<&mut PolSoa<V>>,
) -> Option<(V3, V3, f64, f64)> {
    let g = st.grin.expect("GRIN step");
    let sys = plan.sys;
    let d = &sys.surfaces[st.j];
    let gs = &sys.surfaces[g.gj];
    let gm = gs.grin().expect("GRIN data of a GRIN step");
    let lam = plan.lam;
    let (rr, tt) = (g.rr, g.tt);
    let mut loc = loc;
    let mut pe = pe;
    // 直前の面が座標ブレークなら、その局所座標から GRIN の面の局所座標へ戻す
    if let Some((rb, tb)) = g.back {
        loc = (add(mv(&rb, loc.0), tb), mv(&rb, loc.1));
        if let Some(e) = pe.as_deref_mut() {
            for q in 0..e.re.len() {
                let x = trace::cmv(&rb, e.get(i, q));
                e.put(i, q, x);
            }
        }
    }
    let cb = d.is_coord_break();
    // 次の面は光線の後ろにもありうる（厚さ 0 の傾けた座標ブレーク、座標ブレークの後の負の厚さなど。
    // [`crate::grin::propagate_to`]）
    let kz = mv(&rr, loc.1)[2];
    let ex = if cb {
        let fx = |q: V3| add(mv(&rr, q), tt)[2];
        crate::grin::propagate_to(gm, lam, loc.0, loc.1, fx, g.max_len, kz)
    } else {
        crate::grin::next_shape(d).and_then(|sh| {
            let fx = |q: V3| {
                let q2 = add(mv(&rr, q), tt);
                q2[2] - sh.sag(q2[0], q2[1]).0
            };
            crate::grin::propagate_to(gm, lam, loc.0, loc.1, fx, g.max_len, kz)
        })
    };
    let Some(e) = ex else {
        k0[i] = None;
        return None;
    };
    // 媒質に入ったときの方向（GRIN の面の局所座標）
    let kin0 = *k0[i].get_or_insert(loc.1);
    if let (Some(pe), false) = (pe.as_deref_mut(), cb) {
        // 電場は、媒質に入ったときからの方向の変化と同じ最小の回転で回す（媒質の中の偏光の変化は
        // 見ない。座標ブレークで区切っても同じ回転になるよう、次の実在の面でまとめて回す）
        pe.rotate_lane(i, cross(kin0, e.k), dot(kin0, e.k));
    }
    if !cb {
        k0[i] = None;
    }
    // 電場も方向と同じ変換で今の面の局所座標へ
    if let Some(pe) = pe {
        for q in 0..pe.re.len() {
            let x = trace::cmv(&rr, pe.get(i, q));
            pe.put(i, q, x);
        }
    }
    Some((add(mv(&rr, e.p), tt), mv(&rr, e.k), e.opl, e.n))
}

/// 軸の向きごとの部品の群（初めの 4 つ）の、前の段で重なった部品の範囲の端（[`super::MechGroup::overlapping`]）
type MechHints = [[usize; 2]; 4];

/// 機構部品の段: この面の交点（局所座標 pl）を大域座標にして、前の面の交点からの線分で穴の外に出る光線を返す
/// （check でなければ見ない）。交点は mprev に残す
#[inline(always)]
fn mech_step<V: Lanes, const N: usize>(
    ms: &super::MechSet,
    f: &crate::system::Frame,
    pl: &VL<V>,
    mprev: &mut VL<V>,
    hints: &mut MechHints,
    live: V::B,
    check: bool,
) -> V::B {
    let q = mv_l(&f.r, pl);
    let b: VL<V> = [q[0] + f.o[0], q[1] + f.o[1], q[2] + f.o[2]];
    let out = if check && live.any() {
        mech_out::<V, N>(ms, mprev, &b, live, hints)
    } else {
        V::B::splat(false)
    };
    *mprev = b;
    out
}

/// 線分の軸上の範囲が [plo, phi] と重なる光線
#[inline(always)]
fn mech_z_in<V: Lanes>(g: &super::MechGroup, a: &VL<V>, b: &VL<V>, plo: f64, phi: f64) -> V::B {
    let ax = [
        V::splat(g.axis[0]),
        V::splat(g.axis[1]),
        V::splat(g.axis[2]),
    ];
    let (za, zb) = (dot_l(&ax, a), dot_l(&ax, b));
    // 軸上の範囲の下・上
    let zlo = sel(za.lt(zb), za, zb);
    let zhi = sel(za.lt(zb), zb, za);
    zhi.ge(plo) & zlo.le(phi)
}

/// 機構部品の穴の外に出る光線（前の面の交点 a からこの面の交点 b までの線分、大域座標）。live の光線だけ見る。
/// 線分と軸上の範囲が重なる部品だけを調べ、両端が一番細い穴の内側なら穴の外に出ない（軸からの距離の 2 乗は
/// 線分の上で下に凸）。残りを [`crate::mech::segment_clipped`] で
#[inline(always)]
fn mech_out<V: Lanes, const N: usize>(
    ms: &super::MechSet,
    a: &VL<V>,
    b: &VL<V>,
    live: V::B,
    hints: &mut MechHints,
) -> V::B {
    let mut out = V::B::splat(false);
    // 光線の組の両端の x・y・z の範囲（下・上）。回転のない部品で、組の光線がまとめて穴の内側かを見るのにも使う。
    // NaN（止まった光線）は外し、けられた光線などが入っても範囲が広がるだけ（判定は live の光線だけ）。
    // 組の演算になるよう、比較と選択だけの素のループで（f64::min や閉包では組の演算にならず数倍遅い）
    let mut lv = [V::splat(0.0); 3];
    let mut hv = [V::splat(0.0); 3];
    for c in 0..3 {
        let (u, w) = (a[c], b[c]);
        let lt = u.lt(w);
        let (x, y) = (sel(lt, u, w), sel(lt, w, u));
        lv[c] = sel(x.eq(x), x, V::splat(f64::INFINITY));
        hv[c] = sel(y.eq(y), y, V::splat(f64::NEG_INFINITY));
    }
    // 光線の組の中の下・上（6 本の比較の鎖を並べて。配列の木で縮めるとメモリの書き戻しで待つ）
    let mut r = [[0.0; 2]; 3];
    for c in 0..3 {
        r[c] = [lv[c][0], hv[c][0]];
    }
    for i in 1..N {
        for c in 0..3 {
            let (x, y) = (lv[c][i], hv[c][i]);
            r[c][0] = if x < r[c][0] { x } else { r[c][0] };
            r[c][1] = if y > r[c][1] { y } else { r[c][1] };
        }
    }
    let bx = [r[0][0], r[0][1], r[1][0], r[1][1]];
    for (gi, g) in ms.groups.iter().enumerate() {
        // 線分の軸上の範囲の、生きている光線の下と上。軸が z（ふつうの部品）なら軸上の位置は z そのもの（dot と同じ値）
        let (lo, hi) = if g.axis == [0.0, 0.0, 1.0] {
            (r[2][0], r[2][1])
        } else {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for i in (0..N).filter(|&i| live.at(i)) {
                let (za, zb) = (dot(g.axis, get(a, i)), dot(g.axis, get(b, i)));
                lo = lo.min(za).min(zb);
                hi = hi.max(za).max(zb);
            }
            (lo, hi)
        };
        if !(lo <= hi) {
            continue;
        }
        let mut nohint = [0, 0];
        let hint = match hints.get_mut(gi) {
            Some(h) => h,
            None => &mut nohint,
        };
        for (plo, phi, k) in g.overlapping(lo, hi, hint) {
            let (o, m, bores) = &ms.parts[k];
            let clipped = |u: V3, w: V3| {
                bores
                    .iter()
                    .any(|bo| crate::mech::segment_clipped(u, w, bo))
            };
            if ms.plain[k] {
                // 回転のない部品（ふつうの鏡筒・ケージ）はずらしだけ（mtv(I3, v) と同じ値）。
                // 組の両端の x・y の範囲の一番遠い角が一番細い穴の内側なら、どの光線も外に出ない
                let fx = (bx[0] - o[0]).abs().max((bx[1] - o[0]).abs());
                let fy = (bx[2] - o[1]).abs().max((bx[3] - o[1]).abs());
                if fx * fx + fy * fy <= ms.inner2[k] {
                    continue;
                }
                let u: VL<V> = [a[0] - o[0], a[1] - o[1], a[2] - o[2]];
                let w: VL<V> = [b[0] - o[0], b[1] - o[1], b[2] - o[2]];
                let r2 = ms.inner2[k];
                let inside =
                    (u[0] * u[0] + u[1] * u[1]).le(r2) & (w[0] * w[0] + w[1] * w[1]).le(r2);
                let need = live & !out & !inside & mech_z_in::<V>(g, a, b, plo, phi);
                if need.any() {
                    for i in (0..N).filter(|&i| need.at(i)) {
                        if clipped(get(&u, i), get(&w, i)) {
                            out.set(i, true);
                        }
                    }
                }
            } else {
                let m_in = live & !out & mech_z_in::<V>(g, a, b, plo, phi);
                for i in (0..N).filter(|&i| m_in.at(i)) {
                    let (u, w) = (mtv(m, sub(get(a, i), *o)), mtv(m, sub(get(b, i), *o)));
                    if clipped(u, w) {
                        out.set(i, true);
                    }
                }
            }
        }
    }
    out
}

/// N 本の光線（大域の位置 p0・方向 k0、光路長 0）を plan のとおりに追跡する（N は組の幅 V の光線の数）
#[inline(always)]
pub(super) fn run<V: Lanes, const N: usize, R: LaneSink>(
    plan: &Plan,
    p0: &[V3; N],
    k0: &[V3; N],
    mut rec: Option<&mut R>,
    mut pol: Option<&mut PolLanes<'_, N>>,
) -> [RayOut; N] {
    const { assert!(N == V::N) };
    let sys = plan.sys;
    let mut pe: Option<PolSoa<V>> = pol.as_deref().map(PolSoa::new);
    let nan = V::splat(f64::NAN);
    let nan3 = [nan; 3];
    let zero = V::splat(0.0);
    let one = V::splat(1.0);
    let p: VL<V> = [0, 1, 2].map(|c| V::from_fn(|i| p0[i][c]));
    let k: VL<V> = [0, 1, 2].map(|c| V::from_fn(|i| k0[i][c]));
    // 止まった面・けられた面の番号（f64 で持つと比較・選択がまとめてできる）
    let mut err = zero;
    let mut tir = V::B::splat(false);
    let mut vig = zero;
    let mut opl = zero;
    let mut lens_opd = zero;
    // 前の面の後ろの媒質の屈折率（GRIN の媒質では光線ごと）
    let mut nprev = V::splat(plan.n_first);
    // 今いる面の局所座標の位置・方向
    let mut pl = nan3;
    let mut kl = nan3;
    // GRIN の媒質に入ったときの方向（光線ごと、座標ブレークを挟んで進むあいだ持つ）
    let mut grin_k0: [Option<V3>; N] = [None; N];
    // 異常光の道を進む板の中の光線（光線の向きは kl、光路長を数える屈折率 nprev は m·kl）
    let mut ext: [Option<ExtLane>; N] = [None; N];
    // 機構部品を見るときの、前の面の交点（大域座標）
    let mut mprev: VL<V> = nan3;
    let mut mhints: MechHints = [[0; 2]; 4];
    for (ri, st) in plan.steps.iter().enumerate() {
        let j = st.j;
        let d = &sys.surfaces[j];
        let jf = j as f64;
        // 面の形（交点・法線を形の式で求める面だけ。面ごとに 1 回）
        let sh = if matches!(st.kind.isect, Isect::Newton) || matches!(st.kind.norm, Norm::Grad) {
            step_shape(st, d)
        } else {
            Shape::Plane
        };
        // ここまでに止まった光線（以後は NaN）
        let es: V::B = err.ne(0.0);
        // 複屈折材の板の中の光線があるか（その面の偏光は光線ごとのスカラーで）
        let cry_any = pol
            .as_deref()
            .is_some_and(|pr| pr.cry.iter().any(|c| c.is_some()));
        // GRIN の媒質の中を面との交点まで進めた光線（交点は面の上なので、下の交点の計算は飛ばす）
        let on_surf = st.grin.is_some();
        if let Some(g) = st.grin {
            for i in 0..N {
                if es.at(i) {
                    continue;
                }
                let loc = (get(&pl, i), get(&kl, i));
                match grin_lane(plan, st, loc, i, &mut grin_k0, pe.as_mut()) {
                    Some((pq, kq, dl, n)) => {
                        put(&mut pl, i, pq);
                        put(&mut kl, i, kq);
                        opl[i] += dl;
                        nprev[i] = n;
                    }
                    None => {
                        err[i] = jf;
                        put(&mut pl, i, [f64::NAN; 3]);
                        put(&mut kl, i, [f64::NAN; 3]);
                    }
                }
                // 板の結晶軸も方向と同じ変換で（座標ブレークから戻す変換は軸にかけない）
                if let Some(c) = pol.as_deref_mut().and_then(|pr| pr.cry[i].as_mut()) {
                    c.axis = mv(&g.rr, c.axis);
                }
            }
        } else {
            match st.mv {
                Move::Shift(dz) => {
                    pl[2] = pl[2] + dz;
                }
                Move::Rel(q) => {
                    pl = mv_l(&q.r, &pl);
                    for c in 0..3 {
                        pl[c] = pl[c] + q.t[c];
                    }
                    kl = mv_l(&q.r, &kl);
                }
                Move::First => {
                    let o = st.f.o;
                    let dp = {
                        let f = |c: usize| p[c] - o[c];
                        [f(0), f(1), f(2)]
                    };
                    pl = mtv_l(&st.f.r, &dp);
                    kl = mtv_l(&st.f.r, &k);
                }
            }
            // 電場も方向と同じ変換で今の面の局所座標へ（止まった光線の値は最後に NaN にする）
            if let Some(e) = pe.as_mut() {
                match st.mv {
                    Move::Shift(_) => {}
                    Move::Rel(q) => e.mv(&q.r),
                    Move::First => e.mtv(&st.f.r),
                }
            }
            // 異常光の板の中の波数ベクトルも方向と同じ変換で
            if plan.ext_any {
                for x in ext.iter_mut().flatten() {
                    x.m = match st.mv {
                        Move::Shift(_) => x.m,
                        Move::Rel(q) => mv(&q.r, x.m),
                        Move::First => mtv(&st.f.r, x.m),
                    };
                }
            }
            if cry_any {
                for c in pol
                    .as_deref_mut()
                    .expect("polarization state when tracing crystals")
                    .cry
                    .iter_mut()
                    .flatten()
                {
                    c.axis = match st.mv {
                        Move::Shift(_) => c.axis,
                        Move::Rel(q) => mv(&q.r, c.axis),
                        Move::First => mtv(&st.f.r, c.axis),
                    };
                }
            }
        }
        // 頂点面へ（GRIN の媒質から来た光線はもう面の上なので 0）
        let s = if on_surf { zero } else { -pl[2] / kl[2] };
        err = mark(err, err.eq(0.0) & !s.is_finite(), jf);
        pl = axpy(pl, kl, s);
        opl += nprev * s;
        // この面までに進んだ長さ（偏光の吸収）
        let mut s_tot = s;
        if !on_surf {
            // 光線ごとのスカラーで交点を求める（s は頂点面からの長さ、bad は求まらない）
            let mut lane_isect = |f: &dyn Fn(V3, V3) -> (f64, bool)| {
                for i in 0..N {
                    if err[i] == 0.0 {
                        let (pi, ki) = (get(&pl, i), get(&kl, i));
                        let (s, bad) = f(pi, ki);
                        if bad {
                            err[i] = jf;
                        }
                        put(&mut pl, i, add(pi, scale(ki, s)));
                        opl[i] += nprev[i] * s;
                        s_tot[i] += s;
                    }
                }
            };
            match st.kind.isect {
                Isect::Plane => {}
                // Zernike の面は光線の組のまま（[`Shape::isect`] の Zernike の枝・[`crate::freeform::isect_with`] と
                // 同じ演算を同じ順に。光線ごとの反復の回数も同じ）
                Isect::Newton if matches!(sh, Shape::Zernike { .. }) => {
                    let Shape::Zernike { base, terms } = sh else {
                        unreachable!("matched above")
                    };
                    let m: V::B = err.eq(0.0);
                    // 初期値: 基準の二次曲面との交点（交わらなければ 0）
                    let mut s = zero;
                    if base.c != 0.0 {
                        let c = base.c;
                        let ff = (pl[0] * pl[0] + pl[1] * pl[1]) * c;
                        let gg = kl[2] - (pl[0] * kl[0] + pl[1] * kl[1]) * c;
                        let aa =
                            (kl[0] * kl[0] + kl[1] * kl[1] + kl[2] * (1.0 + base.k) * kl[2]) * c;
                        let disc = gg * gg - aa * ff;
                        let r = conic_root_l(ff, gg, aa, disc, st.sig);
                        s = sel(disc.ge(0.0) & r.is_finite(), r, zero);
                    }
                    let (s, bad) =
                        newton_l!(&pl, &kl, s, m, |x, y| zern_sag_l(&st.sag, terms, x, y));
                    // !(|ds| <= 1e-10)（NaN も）は求まらない。位置・光路長は求まらなくても進める（光線ごとの版と同じ）
                    err = mark(err, bad, jf);
                    pl = sel3(m, axpy(pl, kl, s), pl);
                    opl = sel(m, opl + nprev * s, opl);
                    s_tot = sel(m, s_tot + s, s_tot);
                }
                // 奇数次非球面・トロイダル面も光線の組のまま（光線ごとの版と同じ演算を同じ順に）
                Isect::Newton
                    if matches!(
                        sh,
                        Shape::OddAsphere { .. }
                            | Shape::Toroid { .. }
                            | Shape::Irregular(_)
                            | Shape::GridSag { .. }
                    ) =>
                {
                    let m: V::B = err.eq(0.0);
                    let (s, bad) = match sh {
                        Shape::OddAsphere { c, k, b } => {
                            let cone = Sag::cone(c, k);
                            let s0 = conic_isect_l(c, k, &pl, &kl, st.sig);
                            newton_l!(&pl, &kl, s0, m, |x, y| odd_sag_l(&cone, b, x, y))
                        }
                        Shape::Toroid { c, k, a, cx } => {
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
                            let go = if all {
                                m
                            } else {
                                m & s0.eq(0.0) & V::B::splat(c != 0.0)
                            };
                            let (s1, bad) = newton_l!(&pl, &kl, s0, go, |x, y| {
                                toroidal_sag_l(&st.sag, cx, x, y)
                            });
                            (sel(go, s1, s0), bad)
                        }
                        Shape::GridSag { base, terms, grid } => {
                            let s0 = conic_isect_l(base.c, base.k, &pl, &kl, st.sig);
                            // 反復の間は光線ごとの升目の係数を控えて使い回す
                            let mut gl = grid.map(crate::freeform::GridLanes::new);
                            newton_l!(&pl, &kl, s0, m, |x, y| {
                                grid_sag_l(&st.sag, terms, gl.as_mut(), x, y)
                            })
                        }
                        // 光線を形の座標 Q = Mᵀ (P − d) に写し、その頂点面から（[`crate::shape::Irregular`] の isect と同じ）
                        Shape::Irregular(ir) => {
                            let (mm, _) = ir.pre();
                            let dd = [pl[0] - ir.decenter[0], pl[1] - ir.decenter[1], pl[2]];
                            let q0 = mtv_l(mm, &dd);
                            let kq = mtv_l(mm, &kl);
                            let s0 = -q0[2] / kq[2];
                            let q1 = axpy(q0, kq, s0);
                            let cone = Sag::cone(ir.c, ir.k);
                            let s1 = conic_isect_l(ir.c, ir.k, &q1, &kq, st.sig);
                            let (s1, bad) =
                                newton_l!(&q1, &kq, s1, m, |x, y| irr_local_l(&cone, &ir, x, y));
                            (s0 + s1, bad | (m & !s0.is_finite()))
                        }
                        _ => unreachable!("matched above"),
                    };
                    err = mark(err, bad, jf);
                    pl = sel3(m, axpy(pl, kl, s), pl);
                    opl = sel(m, opl + nprev * s, opl);
                    s_tot = sel(m, s_tot + s, s_tot);
                }
                Isect::Newton => lane_isect(&|pi, ki| sh.isect(pi, ki, st.sig)),
                Isect::Std { asph } => {
                    let m: V::B = err.eq(0.0);
                    let c = d.c;
                    let mut s = zero;
                    if c != 0.0 {
                        let ff = (pl[0] * pl[0] + pl[1] * pl[1]) * c;
                        let gg = kl[2] - (pl[0] * kl[0] + pl[1] * kl[1]) * c;
                        let aa = (kl[0] * kl[0] + kl[1] * kl[1] + kl[2] * st.k1 * kl[2]) * c;
                        let disc = gg * gg - aa * ff;
                        s = conic_root_l(ff, gg, aa, disc.max0(), st.sig);
                        // !(disc >= 0)（NaN も）か s が有限でない
                        err = mark(err, m & !(disc.ge(0.0) & s.is_finite()), jf);
                    }
                    if asph {
                        let mut act: V::B = m & err.eq(0.0);
                        let newton = act;
                        let mut ds = zero;
                        for _ in 0..60 {
                            if !act.any() {
                                break;
                            }
                            let q = axpy(pl, kl, s);
                            let r2 = q[0] * q[0] + q[1] * q[1];
                            let (z, dz) = st.sag.eval(r2);
                            let dn =
                                (q[2] - z) / (kl[2] - dz * 2.0 * (q[0] * kl[0] + q[1] * kl[1]));
                            ds = sel(act, dn, ds);
                            s = sel(act, s - dn, s);
                            // 止める刻みは trace::newton_tol と同じ（NEWTON_STEP_MIN か s・z の丸めの 8 ulp の大きい方）
                            let t = (s.abs() + z.abs()) * (8.0 * f64::EPSILON);
                            let m = crate::tol::NEWTON_STEP_MIN;
                            let tol = sel(t.gt(m), t, V::splat(m));
                            act = act & dn.abs().gt(tol);
                        }
                        // !(|ds| <= 1e-10)（NaN も）
                        err = mark(err, newton & !ds.abs().le(1e-10), jf);
                    }
                    pl = sel3(m, axpy(pl, kl, s), pl);
                    opl = sel(m, opl + nprev * s, opl);
                    s_tot = sel(m, s_tot + s, s_tot);
                }
            }
        }
        // 通ってきた媒質の吸収（振幅は内部透過率の 1/2 乗）
        if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
            for (i, c) in pr.cry.iter_mut().enumerate() {
                if let Some(c) = c {
                    c.len += s_tot[i];
                }
            }
            let ps = &pr.surf[j];
            if ps.it.is_some() {
                let la = ps.la;
                let a = V::from_fn(|i| {
                    if es.at(i) || s_tot[i] == 0.0 {
                        1.0
                    } else {
                        (la * s_tot[i]).exp()
                    }
                });
                e.scale(a);
            }
        }
        // 機構部品の穴: 前の面の交点からこの面の交点までの線分（大域座標）。面の開口より手前で切る
        if !plan.mech.is_empty() {
            let live = err.eq(0.0) & vig.eq(0.0);
            let out = mech_step::<V, N>(
                &plan.mech,
                &st.f,
                &pl,
                &mut mprev,
                &mut mhints,
                live,
                ri > 0,
            );
            vig = mark(vig, out, jf);
        }
        // 開口
        let clip = match d.ap {
            Aperture::None => None,
            Aperture::Floating { .. } if !plan.floating_clip => None,
            a => Some(a),
        };
        if let Some(a) = clip {
            let out = aperture_out_l(a, &pl);
            vig = mark(vig, out & vig.eq(0.0) & err.eq(0.0), jf);
        }
        // 面の後ろの屈折率（GRIN の媒質へは交点の値で）
        let mut nn = V::splat(st.n_tab);
        if st.grin_eval {
            let g = d.grin().expect("GRIN data of a GRIN step");
            for i in 0..N {
                if err[i] == 0.0 {
                    match g.eval(plan.lam, get(&pl, i)) {
                        Some((n, _)) => nn[i] = n,
                        None => err[i] = jf,
                    }
                }
            }
        }
        // 偏光を光線ごとのスカラーで扱う面（複屈折材の板・貼り合わせ）
        let pol_scalar = pol.as_deref().is_some_and(|pr| {
            let ps = &pr.surf[j];
            cry_any || ps.cry.is_some() || ps.cement.is_some() || ps.cemented
        });
        // 異常光の道の面: 屈折は下で光線ごとに求める（ふつうの屈折はさせない）。入口の前の屈折率は n_ext_before
        let n_ext_before = nprev;
        if st.ext != ExtStep::None {
            for i in 0..N {
                if err[i] == 0.0 && (ext[i].is_some() || matches!(st.ext, ExtStep::In { .. })) {
                    nprev[i] = nn[i];
                }
            }
        }
        match st.kind.act {
            Act::CoordBrk => nn = nprev,
            Act::Paraxial => {
                for i in 0..N {
                    if !es.at(i) {
                        let k1 = get(&kl, i);
                        let (k2, dl) = trace::paraxial(d.focal(), get(&pl, i), k1, st.conj);
                        // 電場は方向の変化と同じ最小の回転で回す（振幅は変えない。OpticStudio との照合は未確認）
                        if let (Some(e), true) = (pe.as_mut(), err[i] == 0.0) {
                            e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
                        }
                        put(&mut kl, i, k2);
                        lens_opd[i] += dl;
                    }
                }
            }
            Act::User => {
                let u = match d.action() {
                    Action::User(u) => u,
                    _ => None,
                };
                for i in 0..N {
                    if es.at(i) {
                        continue;
                    }
                    let k1 = get(&kl, i);
                    let out = u.and_then(|u| {
                        u.instance()
                            .deflect(get(&pl, i), k1, nprev[i], nn[i], plan.lam)
                            .filter(|(k2, dl)| k2.iter().all(|v| v.is_finite()) && dl.is_finite())
                    });
                    match out {
                        Some((k2, dl)) if err[i] == 0.0 => {
                            // 電場は理想レンズと同じく、方向の変化と同じ最小の回転で回す
                            if let Some(e) = pe.as_mut() {
                                e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
                            }
                            put(&mut kl, i, k2);
                            lens_opd[i] += dl;
                        }
                        Some(_) => {}
                        None => {
                            if err[i] == 0.0 {
                                err[i] = jf;
                            }
                        }
                    }
                }
            }
            // 平面で屈折率が変わらない面（鏡でない）は方向が変わらないので、法線を求めない
            // （求めても使わない。結果は同じビット）
            _ if !d.is_mirror()
                && st.kind.norm == Norm::Flat
                && st.kind.act != Act::Binary2
                && !pol_scalar
                && (st.kind.act == Act::Jones || st.n_uniform.is_some_and(|(a, b)| a == b)) =>
            {
                // 偏光は法線 (0, 0, 1) で面の処理をする（法線を求めたときと同じ値）
                if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
                    if !matches!(pr.surf[j].kind, trace::PolKind::None) {
                        let nv: VL<V> = flat();
                        let cosi = dot_l(&kl, &nv);
                        let act = err.eq(0.0);
                        pol_surface_l(sys, pr, e, j, (&kl, &kl, &nv, cosi), false, act);
                    }
                }
            }
            _ => {
                // 光線ごとのスカラーで法線（の傾き）を求める
                let lane_normal = |err: &mut V, f: &dyn Fn(f64, f64) -> V3| -> VL<V> {
                    let mut nv = flat();
                    for i in 0..N {
                        let v = f(pl[0][i], pl[1][i]);
                        if !(v[0].is_finite() && v[1].is_finite()) && err[i] == 0.0 {
                            err[i] = jf;
                        }
                        put(&mut nv, i, v);
                    }
                    nv
                };
                let nvec: VL<V> = match st.kind.norm {
                    Norm::Grad if matches!(sh, Shape::Zernike { .. }) => {
                        let Shape::Zernike { terms, .. } = sh else {
                            unreachable!("matched above")
                        };
                        let (_, zx, zy) = zern_sag_l(&st.sag, terms, pl[0], pl[1]);
                        err = mark(err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
                        [-zx, -zy, one]
                    }
                    Norm::Grad
                        if matches!(
                            sh,
                            Shape::OddAsphere { .. } | Shape::Toroid { .. } | Shape::GridSag { .. }
                        ) =>
                    {
                        let (zx, zy) = match sh {
                            Shape::GridSag { terms, grid, .. } => {
                                let mut gl = grid.map(crate::freeform::GridLanes::new);
                                let (_, zx, zy) =
                                    grid_sag_l(&st.sag, terms, gl.as_mut(), pl[0], pl[1]);
                                (zx, zy)
                            }
                            Shape::OddAsphere { c, k, b } => {
                                let (_, zx, zy) = odd_sag_l(&Sag::cone(c, k), b, pl[0], pl[1]);
                                (zx, zy)
                            }
                            Shape::Toroid { cx, .. } => {
                                let (_, zx, zy) = toroidal_sag_l(&st.sag, cx, pl[0], pl[1]);
                                (zx, zy)
                            }
                            _ => unreachable!("matched above"),
                        };
                        err = mark(err, !(zx.is_finite() & zy.is_finite()) & err.eq(0.0), jf);
                        [-zx, -zy, one]
                    }
                    // Irregular は交点の 3 次元の位置から（矢高のニュートン法を解き直さない）
                    Norm::Grad if matches!(sh, Shape::Irregular(_)) => {
                        let Shape::Irregular(ir) = sh else {
                            unreachable!("matched above")
                        };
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
                        err = mark(err, !(nx.is_finite() & ny.is_finite()) & err.eq(0.0), jf);
                        [nx, ny, one]
                    }
                    Norm::Grad => lane_normal(&mut err, &|x, y| {
                        let (_, zx, zy) = sh.sag(x, y);
                        [-zx, -zy, 1.0]
                    }),
                    Norm::Fresnel => match d.action() {
                        Action::Fresnel(b) => lane_normal(&mut err, &|x, y| b.normal(x, y)),
                        _ => unreachable!("Fresnel の法線は Fresnel の面だけ"),
                    },
                    Norm::Asph => {
                        let r2 = pl[0] * pl[0] + pl[1] * pl[1];
                        let (_, dz) = st.sag.eval(r2);
                        err = mark(err, !dz.is_finite() & err.eq(0.0), jf);
                        [dz * -2.0 * pl[0], dz * -2.0 * pl[1], one]
                    }
                    Norm::Flat => flat(),
                    Norm::Conic => {
                        let c = d.c;
                        [pl[0] * -c, pl[1] * -c, one - pl[2] * st.ck1]
                    }
                };
                let inv = one / (nvec[0] * nvec[0] + nvec[1] * nvec[1] + nvec[2] * nvec[2]).sqrt();
                let nv: VL<V> = [nvec[0] * inv, nvec[1] * inv, nvec[2] * inv];
                let cosi = kl[0] * nv[0] + kl[1] * nv[1] + kl[2] * nv[2];
                let kin = kl;
                if d.is_mirror() {
                    kl = {
                        let f = |c: usize| kl[c] - nv[c] * (cosi * 2.0);
                        [f(0), f(1), f(2)]
                    };
                    nn = nprev;
                } else if st.kind.act == Act::Jones {
                } else if let Some((a, b)) = st.n_uniform {
                    // 前後の屈折率がどの光線でも同じ（GRIN の媒質が絡まない）: 比は数 1 つ
                    if b != a {
                        let mu = a / b;
                        let mu2 = mu * mu;
                        let disc = one - (one - cosi * cosi) * mu2;
                        let total = !disc.ge(0.0) & err.eq(0.0);
                        err = mark(err, total, jf);
                        tir = tir | total;
                        let t = cosi.signum() * disc.max0().sqrt() - cosi * mu;
                        kl = {
                            let f = |c: usize| kl[c] * mu + nv[c] * t;
                            [f(0), f(1), f(2)]
                        };
                    }
                } else {
                    let refr = nn.ne(nprev);
                    if refr.any() {
                        let mu = nprev / nn;
                        let mu2 = mu * mu;
                        let disc = one - mu2 * (one - cosi * cosi);
                        let total = refr & !disc.ge(0.0) & err.eq(0.0);
                        err = mark(err, total, jf);
                        tir = tir | total;
                        let t = cosi.signum() * disc.max0().sqrt() - mu * cosi;
                        kl = sel3(
                            refr,
                            {
                                let f = |c: usize| kl[c] * mu + nv[c] * t;
                                [f(0), f(1), f(2)]
                            },
                            kl,
                        );
                    }
                }
                // 異常光の道の入口・出口の屈折
                match st.ext {
                    ExtStep::In { axis, no, ne } => {
                        for i in 0..N {
                            if err[i] != 0.0 {
                                continue;
                            }
                            let u = get(&kin, i);
                            match uniaxial::refract_in(
                                u,
                                n_ext_before[i],
                                get(&nv, i),
                                axis,
                                no,
                                ne,
                            ) {
                                Some((m, s)) => {
                                    put(&mut kl, i, s);
                                    nn[i] = dot(m, s);
                                    ext[i] = Some(ExtLane { m });
                                }
                                None => {
                                    err[i] = jf;
                                    tir.set(i, true);
                                }
                            }
                        }
                    }
                    ExtStep::Out => {
                        for i in 0..N {
                            let Some(x) = ext[i].filter(|_| err[i] == 0.0) else {
                                continue;
                            };
                            match uniaxial::refract_out(x.m, get(&kin, i), get(&nv, i), nn[i]) {
                                Some(k2) => put(&mut kl, i, k2),
                                None => {
                                    err[i] = jf;
                                    tir.set(i, true);
                                }
                            }
                        }
                    }
                    ExtStep::None | ExtStep::Inside => {}
                }
                if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
                    if pol_scalar {
                        for i in 0..N {
                            if err[i] != 0.0 {
                                continue;
                            }
                            let mut x = e.lane(i);
                            // 異常光の道の板の境界の係数・位相は波面法線の向きで（入口は後ろ、出口は前）
                            let (mut ki, mut ko, mut ci) = (get(&kin, i), get(&kl, i), cosi[i]);
                            match (st.ext, ext[i]) {
                                (ExtStep::In { .. }, Some(xl)) => ko = normalize(xl.m),
                                (ExtStep::Out, Some(xl)) => {
                                    ki = normalize(xl.m);
                                    ci = dot(ki, get(&nv, i));
                                }
                                _ => {}
                            }
                            trace::pol_step(
                                sys,
                                pr.surf,
                                j,
                                &mut x,
                                &mut pr.cry[i],
                                &mut pr.err[i],
                                (ki, ko, get(&nv, i), ci),
                                d.is_mirror(),
                                plan.lam,
                            );
                            // 異常光の道の板: 光線の長さを波面法線の向きの厚さに直す係数 k̂·ŝ
                            if let (ExtStep::In { .. }, Some(xl), Some(c)) =
                                (st.ext, ext[i], pr.cry[i].as_mut())
                            {
                                c.proj = dot(normalize(xl.m), get(&kl, i));
                            }
                            e.set_lane(i, &x);
                        }
                    } else if !matches!(pr.surf[j].kind, trace::PolKind::None) {
                        let act = err.eq(0.0);
                        pol_surface_l(sys, pr, e, j, (&kin, &kl, &nv, cosi), d.is_mirror(), act);
                    }
                }
                // 働きの見方は使う面でだけ作る（どの面でも通る所なので）。光路長を使わない追跡では Fresnel の積分を省く
                let fres = match (st.kind.fresnel && plan.opl).then(|| d.action()) {
                    Some(Action::Fresnel(b)) => Some(b),
                    _ => None,
                };
                if let Some(bend) = fres {
                    for i in 0..N {
                        if err[i] == 0.0 {
                            let a = [pl[0][i], pl[1][i]];
                            match trace::fresnel_opl(
                                &bend,
                                d.is_mirror(),
                                get(&kin, i),
                                nprev[i],
                                nn[i],
                                plan.fresnel_ref(st.j),
                                a,
                            ) {
                                Some(e) => opl[i] += e,
                                None => err[i] = jf,
                            }
                        }
                    }
                }
                let bin2 = match (st.kind.act == Act::Binary2).then(|| d.action()) {
                    Some(Action::Binary2(b)) => b,
                    _ => None,
                };
                // 利用者定義の形の面の位相（Binary 2 と同じ扱い）
                let uph = match bin2 {
                    None if st.kind.act == Act::Bend => d.user_shape().filter(|u| u.has_phase()),
                    _ => None,
                };
                if bin2.is_some() || uph.is_some() {
                    let sc = plan.lam * 1e-3 / (2.0 * std::f64::consts::PI);
                    for i in 0..N {
                        if err[i] != 0.0 {
                            continue;
                        }
                        let (x, y) = (pl[0][i], pl[1][i]);
                        let (ph, gx, gy) = match (bin2, uph) {
                            (Some(b), _) => b.phase(x, y),
                            (None, Some(u)) => u.phase(x, y).unwrap_or((f64::NAN, 0.0, 0.0)),
                            (None, None) => unreachable!("one of them is given"),
                        };
                        opl[i] += sc * ph;
                        let k1 = get(&kl, i);
                        match trace::diffract(k1, get(&nv, i), nn[i], [sc * gx, sc * gy]) {
                            Some(k2) => {
                                // 電場は方向の変化と同じ最小の回転で回す（振幅は変えない。OpticStudio との照合は未確認）
                                if let Some(e) = pe.as_mut() {
                                    e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
                                }
                                put(&mut kl, i, k2);
                            }
                            None => err[i] = jf,
                        }
                    }
                }
            }
        }
        // 利用者定義の面・形の位置ごとの Jones（面の処理・回折の後、出射の向きの基底で）
        if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
            let surf = pr.surf;
            if let Some(uj) = surf[j].user_jones.as_ref() {
                for i in 0..N {
                    if err[i] != 0.0 || pr.err[i].is_some() {
                        continue;
                    }
                    match uj.at(pl[0][i], pl[1][i]) {
                        Ok(m) => {
                            let mut x = e.lane(i);
                            trace::apply_jones(&mut x, get(&kl, i), &m);
                            e.set_lane(i, &x);
                        }
                        Err(er) => {
                            pr.err[i] = Some(er.at(sys.surf_label(j)));
                        }
                    }
                }
            }
        }
        // 異常光の道の板の中: 光路長を数える屈折率は m·ŝ のまま。出口を出た光線は等方な媒質へ
        match st.ext {
            ExtStep::Inside => {
                for i in 0..N {
                    if let Some(x) = ext[i].filter(|_| err[i] == 0.0) {
                        nn[i] = dot(x.m, get(&kl, i));
                    }
                }
            }
            ExtStep::Out => ext = [None; N],
            ExtStep::None | ExtStep::In { .. } => {}
        }
        // 面の中で方向・位置が有限でなくなった光線（理想レンズの kl[2] = 0、屈折率 NaN など）もこの面で止める
        // （最後の面でも「err = 0 なら有限」を守る）
        let fin = pl[0].is_finite()
            & pl[1].is_finite()
            & pl[2].is_finite()
            & kl[0].is_finite()
            & kl[1].is_finite()
            & kl[2].is_finite()
            & opl.is_finite();
        err = mark(err, err.eq(0.0) & !fin, jf);
        let bad: V::B = err.ne(0.0);
        pl = sel3(bad, nan3, pl);
        kl = sel3(bad, nan3, kl);
        opl = sel(bad, nan, opl);
        nprev = nn;
        if let Some(r) = rec.as_deref_mut().filter(|r| r.wants(ri)) {
            let pg = mv_l(&st.f.r, &pl);
            for i in 0..N {
                let e = if es.at(i) {
                    RecEntry {
                        surf: j,
                        ..RecEntry::NAN
                    }
                } else {
                    RecEntry {
                        surf: j,
                        xyz: get(&pl, i),
                        lmn: get(&kl, i),
                        opl: opl[i],
                        p: add(st.f.o, get(&pg, i)),
                    }
                };
                r.put(i, ri, e);
            }
        }
    }
    if let (Some(pr), Some(e)) = (pol, pe) {
        let np = pr.np;
        for i in 0..N {
            let dead = err[i] != 0.0 || pr.err[i].is_some();
            for q in 0..np {
                pr.e[i * np + q] = if dead { trace::CNAN3 } else { e.get(i, q) };
            }
        }
    }
    // 大域の位置・方向は最後の面でだけ求める（追う面がなければ始めのまま）
    let Some(f) = plan.steps.last().map(|s| s.f) else {
        return std::array::from_fn(|i| RayOut {
            xyz: [f64::NAN; 3],
            lmn: [f64::NAN; 3],
            opl: 0.0,
            status: RayStatus::Ok,
            vig: 0,
            p: p0[i],
            k: k0[i],
            lens_opd: 0.0,
        });
    };
    let pg = mv_l(&f.r, &pl);
    let kg = mv_l(&f.r, &kl);
    std::array::from_fn(|i| RayOut {
        xyz: get(&pl, i),
        lmn: get(&kl, i),
        opl: opl[i],
        status: match err[i] as usize {
            0 => RayStatus::Ok,
            surf if tir.at(i) => RayStatus::Tir { surf },
            surf => RayStatus::Missed { surf },
        },
        vig: vig[i] as usize,
        p: add(f.o, get(&pg, i)),
        k: get(&kg, i),
        lens_opd: lens_opd[i],
    })
}
