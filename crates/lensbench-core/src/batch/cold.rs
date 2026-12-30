//! 追跡カーネルのまれな面・重い処理（`#[inline(never)]` にして、共通の球面・非球面のループを小さく保つ）。

#[cfg(target_arch = "x86_64")]
use super::cold_freeform::{self, Root};
use super::kernel::{dot_l, get, mv_l, put, ExtLane, VL};
use super::lanes::{sel, Lanes, Mask};
#[cfg(target_arch = "x86_64")]
use super::lanes::{One, Wide};
use super::pol::{PolLanes, PolSoa};
#[cfg(target_arch = "x86_64")]
use super::Sag;
use super::{ExtStep, LaneSink, MechBody, MechGroup, MechSet, Move, Plan, Step};
use crate::action::Action;
#[cfg(target_arch = "x86_64")]
use crate::freeform::{GridSag, ZernSag};
use crate::math::*;
#[cfg(target_arch = "x86_64")]
use crate::shape::Irregular;
use crate::surface::Surface;
use crate::system::{Frame, System};
use crate::trace::{self, uniaxial, RecEntry};

/// 軸の向きごとの部品の群（初めの 4 つ）の、前の段で重なった部品の範囲の端（[`super::MechGroup::overlapping`]）
pub(super) type MechHints = [[usize; 2]; 4];

/// x86_64 の `Wide`（16 本）だけ `#[target_feature(enable = "avx2,fma")]` の関数へ安全に繋ぐためのディスパッチトレイト
#[cfg(target_arch = "x86_64")]
#[allow(clippy::too_many_arguments)]
pub(super) trait ColdLanes: Lanes {
    unsafe fn isect_figured_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn norm_figured_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    unsafe fn mech_step_avx2(
        ms: &MechSet,
        at: (usize, &Frame),
        pl: &VL<Self>,
        mprev: &mut VL<Self>,
        hints: &mut MechHints,
        live: Self::B,
        from: MechFrom,
    ) -> Self::B;
    unsafe fn isect_newton_avx2(
        st: &Step,
        d: &Surface,
        pl: &mut VL<Self>,
        kl: &VL<Self>,
        nprev: &Self,
        opl: &mut Self,
        s_tot: &mut Self,
        err: &mut Self,
    ) -> Self::B;
    #[cfg(debug_assertions)]
    unsafe fn isect_zernike_avx2(
        st: &Step,
        c: f64,
        k: f64,
        terms: Option<&ZernSag>,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn isect_odd_asph_avx2(
        st: &Step,
        c: f64,
        k: f64,
        b: &[f64],
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn isect_toroid_avx2(
        st: &Step,
        c: f64,
        k: f64,
        a: &[f64],
        cx: f64,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn isect_grid_sag_avx2(
        st: &Step,
        c: f64,
        k: f64,
        terms: Option<&ZernSag>,
        grid: Option<&GridSag>,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn isect_irregular_avx2(
        st: &Step,
        ir: Irregular,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self>;
    unsafe fn norm_cold_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    #[cfg(debug_assertions)]
    unsafe fn norm_zernike_avx2(
        sag: &Sag,
        terms: Option<&ZernSag>,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    unsafe fn norm_grid_sag_avx2(
        sag: &Sag,
        terms: Option<&ZernSag>,
        grid: Option<&GridSag>,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    unsafe fn norm_odd_asph_avx2(
        c: f64,
        k: f64,
        b: &[f64],
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    unsafe fn norm_toroid_avx2(
        sag: &Sag,
        cx: f64,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
    unsafe fn norm_irregular_avx2(
        ir: Irregular,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self>;
}

#[cfg(target_arch = "x86_64")]
impl ColdLanes for One {
    unsafe fn isect_figured_avx2(
        _: &Step,
        _: &Surface,
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_figured_avx2(
        _: &Step,
        _: &Surface,
        _: &VL<Self>,
        _: &mut Self,
        _: f64,
    ) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn mech_step_avx2(
        _: &MechSet,
        _: (usize, &Frame),
        _: &VL<Self>,
        _: &mut VL<Self>,
        _: &mut MechHints,
        _: Self::B,
        _: MechFrom,
    ) -> Self::B {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn isect_newton_avx2(
        _: &Step,
        _: &Surface,
        _: &mut VL<Self>,
        _: &VL<Self>,
        _: &Self,
        _: &mut Self,
        _: &mut Self,
        _: &mut Self,
    ) -> Self::B {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    #[cfg(debug_assertions)]
    unsafe fn isect_zernike_avx2(
        _: &Step,
        _: f64,
        _: f64,
        _: Option<&ZernSag>,
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn isect_odd_asph_avx2(
        _: &Step,
        _: f64,
        _: f64,
        _: &[f64],
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn isect_toroid_avx2(
        _: &Step,
        _: f64,
        _: f64,
        _: &[f64],
        _: f64,
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn isect_grid_sag_avx2(
        _: &Step,
        _: f64,
        _: f64,
        _: Option<&ZernSag>,
        _: Option<&GridSag>,
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn isect_irregular_avx2(
        _: &Step,
        _: Irregular,
        _: &VL<Self>,
        _: &VL<Self>,
        _: Self::B,
    ) -> Root<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_cold_avx2(
        _: &Step,
        _: &Surface,
        _: &VL<Self>,
        _: &mut Self,
        _: f64,
    ) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    #[cfg(debug_assertions)]
    unsafe fn norm_zernike_avx2(
        _: &Sag,
        _: Option<&ZernSag>,
        _: &VL<Self>,
        _: &mut Self,
        _: f64,
    ) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_grid_sag_avx2(
        _: &Sag,
        _: Option<&ZernSag>,
        _: Option<&GridSag>,
        _: &VL<Self>,
        _: &mut Self,
        _: f64,
    ) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_odd_asph_avx2(
        _: f64,
        _: f64,
        _: &[f64],
        _: &VL<Self>,
        _: &mut Self,
        _: f64,
    ) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_toroid_avx2(_: &Sag, _: f64, _: &VL<Self>, _: &mut Self, _: f64) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
    unsafe fn norm_irregular_avx2(_: Irregular, _: &VL<Self>, _: &mut Self, _: f64) -> VL<Self> {
        unreachable!("AVX2 dispatch is only for Wide")
    }
}

#[cfg(target_arch = "x86_64")]
impl ColdLanes for Wide {
    #[inline(always)]
    unsafe fn isect_figured_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_figured_avx2(st, d, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn norm_figured_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_figured_avx2(st, d, pl, err, jf) }
    }
    #[inline(always)]
    unsafe fn mech_step_avx2(
        ms: &MechSet,
        at: (usize, &Frame),
        pl: &VL<Self>,
        mprev: &mut VL<Self>,
        hints: &mut MechHints,
        live: Self::B,
        from: MechFrom,
    ) -> Self::B {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { mech_step_avx2(ms, at, pl, mprev, hints, live, from) }
    }
    #[inline(always)]
    unsafe fn isect_newton_avx2(
        st: &Step,
        d: &Surface,
        pl: &mut VL<Self>,
        kl: &VL<Self>,
        nprev: &Self,
        opl: &mut Self,
        s_tot: &mut Self,
        err: &mut Self,
    ) -> Self::B {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_newton_avx2(st, d, pl, kl, nprev, opl, s_tot, err) }
    }
    #[cfg(debug_assertions)]
    #[inline(always)]
    unsafe fn isect_zernike_avx2(
        st: &Step,
        c: f64,
        k: f64,
        terms: Option<&ZernSag>,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_zernike_avx2(st, c, k, terms, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn isect_odd_asph_avx2(
        st: &Step,
        c: f64,
        k: f64,
        b: &[f64],
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_odd_asph_avx2(st, c, k, b, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn isect_toroid_avx2(
        st: &Step,
        c: f64,
        k: f64,
        a: &[f64],
        cx: f64,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_toroid_avx2(st, c, k, a, cx, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn isect_grid_sag_avx2(
        st: &Step,
        c: f64,
        k: f64,
        terms: Option<&ZernSag>,
        grid: Option<&GridSag>,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_grid_sag_avx2(st, c, k, terms, grid, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn isect_irregular_avx2(
        st: &Step,
        ir: Irregular,
        pl: &VL<Self>,
        kl: &VL<Self>,
        m: Self::B,
    ) -> Root<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::isect_irregular_avx2(st, ir, pl, kl, m) }
    }
    #[inline(always)]
    unsafe fn norm_cold_avx2(
        st: &Step,
        d: &Surface,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_cold_avx2(st, d, pl, err, jf) }
    }
    #[cfg(debug_assertions)]
    #[inline(always)]
    unsafe fn norm_zernike_avx2(
        sag: &Sag,
        terms: Option<&ZernSag>,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_zernike_avx2(sag, terms, pl, err, jf) }
    }
    #[inline(always)]
    unsafe fn norm_grid_sag_avx2(
        sag: &Sag,
        terms: Option<&ZernSag>,
        grid: Option<&GridSag>,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_grid_sag_avx2(sag, terms, grid, pl, err, jf) }
    }
    #[inline(always)]
    unsafe fn norm_odd_asph_avx2(
        c: f64,
        k: f64,
        b: &[f64],
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_odd_asph_avx2(c, k, b, pl, err, jf) }
    }
    #[inline(always)]
    unsafe fn norm_toroid_avx2(
        sag: &Sag,
        cx: f64,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_toroid_avx2(sag, cx, pl, err, jf) }
    }
    #[inline(always)]
    unsafe fn norm_irregular_avx2(
        ir: Irregular,
        pl: &VL<Self>,
        err: &mut Self,
        jf: f64,
    ) -> VL<Self> {
        // 安全: AVX2・FMA があることを呼び出し元で保証する
        unsafe { cold_freeform::norm_irregular_avx2(ir, pl, err, jf) }
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub(super) trait ColdLanes: Lanes {}
#[cfg(not(target_arch = "x86_64"))]
impl<V: Lanes> ColdLanes for V {}

/// 異常光の道を進む板の中の波数ベクトルを、次の面の座標系へ移す
#[inline(never)]
pub(super) fn move_ext<const N: usize>(st: &Step, ext: &mut [Option<ExtLane>; N]) {
    for x in ext.iter_mut().flatten() {
        x.m = match st.mv {
            Move::Shift(_) => x.m,
            Move::Rel(q) => mv(&q.r, x.m),
            Move::First => mtv(&st.f.r, x.m),
        };
    }
}

/// 複屈折材の板の中の結晶軸を、次の面の座標系へ移す
#[inline(never)]
pub(super) fn move_cry<const N: usize>(st: &Step, pol: Option<&mut PolLanes<'_, N>>) {
    for c in pol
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

/// GRIN の媒質の中を面との交点まで組の光線を進める
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn grin_step<V: Lanes, const N: usize>(
    plan: &Plan,
    st: &Step,
    es: V::B,
    pl: &mut VL<V>,
    kl: &mut VL<V>,
    opl: &mut V,
    nprev: &mut V,
    err: &mut V,
    grin_k0: &mut [Option<V3>; N],
    mut pe: Option<&mut PolSoa<V>>,
    mut pol: Option<&mut PolLanes<'_, N>>,
) {
    let g = st.grin.expect("GRIN step");
    let jf = st.j as f64;
    for i in 0..N {
        if es.at(i) {
            continue;
        }
        let loc = (get(pl, i), get(kl, i));
        match grin_lane(plan, st, loc, i, grin_k0, pe.as_deref_mut()) {
            Some((pq, kq, dl, n)) => {
                put(pl, i, pq);
                put(kl, i, kq);
                opl[i] += dl;
                nprev[i] = n;
            }
            None => {
                err[i] = jf;
                put(pl, i, [f64::NAN; 3]);
                put(kl, i, [f64::NAN; 3]);
            }
        }
        // 板の結晶軸も方向と同じ変換で（座標ブレークから戻す変換は軸にかけない）
        if let Some(c) = pol.as_deref_mut().and_then(|pr| pr.cry[i].as_mut()) {
            c.axis = mv(&g.rr, c.axis);
        }
    }
}

/// GRIN の媒質の入口で、交点の屈折率を求める
#[inline(never)]
pub(super) fn grin_eval_step<V: Lanes, const N: usize>(
    d: &Surface,
    lam: f64,
    pl: &VL<V>,
    nn: &mut V,
    err: &mut V,
    jf: f64,
) {
    let g = d.grin().expect("GRIN data of a GRIN step");
    for i in 0..N {
        if err[i] == 0.0 {
            match g.eval(lam, get(pl, i)) {
                Some((n, _)) => nn[i] = n,
                None => err[i] = jf,
            }
        }
    }
}

/// 機構部品の段で見る線分の始まり
#[derive(Clone, Copy)]
pub(super) enum MechFrom<'a> {
    /// 前の面の交点
    Prev,
    /// 物体（光線の始点と向き、大域座標）
    Object(&'a crate::mech::Lead, &'a [V3], &'a [V3]),
    /// 見ない（途中の面から始めた追跡の最初の面）
    Skip,
}

/// 機構部品の段: この面の交点（局所座標 pl）を大域座標にして、前の面の交点からの線分で穴の外に出る光線を返す
/// （線分の始まりは `from`）。`at` は面の番号と座標系。交点は mprev に残す
#[inline(always)]
pub(super) fn mech_step<V: ColdLanes, const N: usize, const AVX2: bool>(
    ms: &MechSet,
    at: (usize, &Frame),
    pl: &VL<V>,
    mprev: &mut VL<V>,
    hints: &mut MechHints,
    live: V::B,
    from: MechFrom,
) -> V::B {
    #[cfg(target_arch = "x86_64")]
    if AVX2 {
        // 安全: AVX2・FMA のある実行経路（run_avx2）からだけ呼ぶ
        return unsafe { V::mech_step_avx2(ms, at, pl, mprev, hints, live, from) };
    }
    mech_step_base::<V, N>(ms, at, pl, mprev, hints, live, from)
}

#[inline(never)]
fn mech_step_base<V: Lanes, const N: usize>(
    ms: &MechSet,
    at: (usize, &Frame),
    pl: &VL<V>,
    mprev: &mut VL<V>,
    hints: &mut MechHints,
    live: V::B,
    from: MechFrom,
) -> V::B {
    mech_step_impl::<V, N>(ms, at, pl, mprev, hints, live, from)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline(never)]
unsafe fn mech_step_avx2(
    ms: &MechSet,
    at: (usize, &Frame),
    pl: &VL<Wide>,
    mprev: &mut VL<Wide>,
    hints: &mut MechHints,
    live: <Wide as Lanes>::B,
    from: MechFrom,
) -> <Wide as Lanes>::B {
    mech_step_impl::<Wide, { super::L }>(ms, at, pl, mprev, hints, live, from)
}

#[cfg_attr(not(debug_assertions), inline(always))]
fn mech_step_impl<V: Lanes, const N: usize>(
    ms: &MechSet,
    at: (usize, &Frame),
    pl: &VL<V>,
    mprev: &mut VL<V>,
    hints: &mut MechHints,
    live: V::B,
    from: MechFrom,
) -> V::B {
    let (j, f) = at;
    let q = mv_l(&f.r, pl);
    let b: VL<V> = [q[0] + f.o[0], q[1] + f.o[1], q[2] + f.o[2]];
    if let MechFrom::Object(lead, p, k) = from {
        for i in (0..N).filter(|&i| live.at(i)) {
            put(mprev, i, lead.start(p[i], k[i], get(&b, i)));
        }
    }
    let out = if !matches!(from, MechFrom::Skip) && live.any() {
        let mut out = mech_out::<V, N>(ms, mprev, &b, live, hints);
        // 部品が保持する素子の外を通った光線
        for l in crate::mech::landings_at(&ms.lands, j) {
            out = out | (live & l.misses_l(&b));
        }
        out
    } else {
        V::B::splat(false)
    };
    *mprev = b;
    out
}

/// 線分の軸上の範囲が [plo, phi] と重なる光線
#[cfg_attr(not(debug_assertions), inline(always))]
fn mech_z_in<V: Lanes>(g: &MechGroup, a: &VL<V>, b: &VL<V>, plo: f64, phi: f64) -> V::B {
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

/// 機構部品の壁に当たる光線（前の面の交点 a からこの面の交点 b までの線分、大域座標）。live の光線だけ見る。
/// 線分と軸上の範囲が重なる部品だけを調べ、両端が一番細い穴の内側なら穴の外に出ない（軸からの距離の 2 乗は
/// 線分の上で下に凸）。残りを [`crate::mech::segment_clipped`] で
#[cfg_attr(not(debug_assertions), inline(always))]
fn mech_out<V: Lanes, const N: usize>(
    ms: &MechSet,
    a: &VL<V>,
    b: &VL<V>,
    live: V::B,
    hints: &mut MechHints,
) -> V::B {
    let mut out = V::B::splat(false);
    let mut lv = [V::splat(0.0); 3];
    let mut hv = [V::splat(0.0); 3];
    for c in 0..3 {
        let (u, w) = (a[c], b[c]);
        let lt = u.lt(w);
        let (x, y) = (sel(lt, u, w), sel(lt, w, u));
        lv[c] = sel(x.eq(x), x, V::splat(f64::INFINITY));
        hv[c] = sel(y.eq(y), y, V::splat(f64::NEG_INFINITY));
    }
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
            let MechBody {
                o,
                m,
                bores,
                outline,
            } = &ms.parts[k];
            let clipped = |u: V3, w: V3| {
                bores
                    .iter()
                    .any(|bo| crate::mech::segment_clipped(u, w, bo, outline))
            };
            if ms.plain[k] {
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

/// 通ってきた媒質の吸収と複屈折材の板の距離（偏光追跡）
#[inline(never)]
pub(super) fn pol_absorb<V: Lanes, const N: usize>(
    pr: &mut PolLanes<N>,
    e: &mut PolSoa<V>,
    j: usize,
    es: V::B,
    s_tot: &V,
) {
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

/// 異常光の道の面に入る前の屈折率の引き継ぎ
#[inline(never)]
pub(super) fn ext_prep_nprev<V: Lanes, const N: usize>(
    ext_step: ExtStep,
    ext: &[Option<ExtLane>; N],
    nn: &V,
    err: &V,
    nprev: &mut V,
) {
    for i in 0..N {
        if err[i] == 0.0 && (ext[i].is_some() || matches!(ext_step, ExtStep::In { .. })) {
            nprev[i] = nn[i];
        }
    }
}

/// 理想レンズの面
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn act_paraxial<V: Lanes, const N: usize>(
    focal: f64,
    conj: f64,
    pl: &VL<V>,
    kl: &mut VL<V>,
    lens_opd: &mut V,
    err: &V,
    es: V::B,
    mut pe: Option<&mut PolSoa<V>>,
) {
    for i in 0..N {
        if !es.at(i) {
            let k1 = get(kl, i);
            let (k2, dl) = trace::paraxial(focal, get(pl, i), k1, conj);
            // 電場は方向の変化と同じ最小の回転で回す（振幅は変えない。OpticStudio との照合は未確認）
            if let (Some(e), true) = (pe.as_deref_mut(), err[i] == 0.0) {
                e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
            }
            put(kl, i, k2);
            lens_opd[i] += dl;
        }
    }
}

/// 利用者定義の面
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn act_user<V: Lanes, const N: usize>(
    d: &Surface,
    lam: f64,
    pl: &VL<V>,
    kl: &mut VL<V>,
    nprev: &V,
    nn: &V,
    lens_opd: &mut V,
    err: &mut V,
    es: V::B,
    jf: f64,
    mut pe: Option<&mut PolSoa<V>>,
) {
    let u = match d.action() {
        Action::User(u) => u,
        _ => None,
    };
    for i in 0..N {
        if es.at(i) {
            continue;
        }
        let k1 = get(kl, i);
        let out = u.and_then(|u| {
            u.instance()
                .deflect(get(pl, i), k1, nprev[i], nn[i], lam)
                .filter(|(k2, dl)| k2.iter().all(|v| v.is_finite()) && dl.is_finite())
        });
        match out {
            Some((k2, dl)) if err[i] == 0.0 => {
                // 電場は理想レンズと同じく、方向の変化と同じ最小の回転で回す
                if let Some(e) = pe.as_deref_mut() {
                    e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
                }
                put(kl, i, k2);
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

/// 異常光の道の入口・出口の屈折
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn ext_refract<V: Lanes, const N: usize>(
    ext_step: ExtStep,
    kin: &VL<V>,
    nv: &VL<V>,
    n_ext_before: &V,
    kl: &mut VL<V>,
    nn: &mut V,
    err: &mut V,
    tir: &mut V::B,
    ext: &mut [Option<ExtLane>; N],
    jf: f64,
) {
    match ext_step {
        ExtStep::In { axis, no, ne } => {
            for i in 0..N {
                if err[i] != 0.0 {
                    continue;
                }
                let u = get(kin, i);
                match uniaxial::refract_in(u, n_ext_before[i], get(nv, i), axis, no, ne) {
                    Some((m, s)) => {
                        put(kl, i, s);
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
                match uniaxial::refract_out(x.m, get(kin, i), get(nv, i), nn[i]) {
                    Some(k2) => put(kl, i, k2),
                    None => {
                        err[i] = jf;
                        tir.set(i, true);
                    }
                }
            }
        }
        ExtStep::None | ExtStep::Inside => {}
    }
}

/// 複屈折材の板・貼り合わせ面の偏光（光線ごとのスカラー処理）
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn pol_scalar_step<V: Lanes, const N: usize>(
    sys: &System,
    pr: &mut PolLanes<N>,
    e: &mut PolSoa<V>,
    j: usize,
    ext_step: ExtStep,
    ext: &[Option<ExtLane>; N],
    kin: &VL<V>,
    kl: &VL<V>,
    nv: &VL<V>,
    cosi: &V,
    err: &V,
    mirror: bool,
    lam: f64,
) {
    for i in 0..N {
        if err[i] != 0.0 {
            continue;
        }
        let mut x = e.lane(i);
        // 異常光の道の板の境界の係数・位相は波面法線の向きで（入口は後ろ、出口は前）
        let (mut ki, mut ko, mut ci) = (get(kin, i), get(kl, i), cosi[i]);
        match (ext_step, ext[i]) {
            (ExtStep::In { .. }, Some(xl)) => ko = normalize(xl.m),
            (ExtStep::Out, Some(xl)) => {
                ki = normalize(xl.m);
                ci = dot(ki, get(nv, i));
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
            (ki, ko, get(nv, i), ci),
            mirror,
            lam,
        );
        // 異常光の道の板: 光線の長さを波面法線の向きの厚さに直す係数 k̂·ŝ
        if let (ExtStep::In { .. }, Some(xl), Some(c)) = (ext_step, ext[i], pr.cry[i].as_mut()) {
            c.proj = dot(normalize(xl.m), get(kl, i));
        }
        e.set_lane(i, &x);
    }
}

/// Fresnel・Cylinder Fresnel の面の光路長
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn fresnel_step<V: Lanes, const N: usize>(
    plan: &Plan,
    st: &Step,
    d: &Surface,
    pl: &VL<V>,
    kin: &VL<V>,
    nprev: &V,
    nn: &V,
    opl: &mut V,
    err: &mut V,
    jf: f64,
) {
    let Action::Fresnel(bend) = d.action() else {
        return;
    };
    for i in 0..N {
        if err[i] == 0.0 {
            let a = [pl[0][i], pl[1][i]];
            match trace::fresnel_opl(
                &bend,
                d.is_mirror(),
                get(kin, i),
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

/// 面の位相（Binary 1・2、回折格子、利用者定義の形の面）による回折
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn diffract_step<V: Lanes, const N: usize>(
    plan: &Plan,
    d: &Surface,
    pl: &VL<V>,
    nv: &VL<V>,
    nn: &V,
    kl: &mut VL<V>,
    opl: &mut V,
    err: &mut V,
    evan: &mut [bool; N],
    jf: f64,
    mut pe: Option<&mut PolSoa<V>>,
) {
    let Some(phase) = d.diffraction() else {
        return;
    };
    let sc = plan.lam * 1e-3 / (2.0 * std::f64::consts::PI);
    for i in 0..N {
        if err[i] != 0.0 {
            continue;
        }
        let (x, y) = (pl[0][i], pl[1][i]);
        let (ph, gx, gy) = phase.phase(x, y);
        opl[i] += sc * ph;
        let k1 = get(kl, i);
        match trace::diffract(k1, get(nv, i), nn[i], [sc * gx, sc * gy]) {
            Some(k2) => {
                // 電場は方向の変化と同じ最小の回転で回す（振幅は変えない。OpticStudio との照合は未確認）
                if let Some(e) = pe.as_deref_mut() {
                    e.rotate_lane(i, cross(k1, k2), dot(k1, k2));
                }
                put(kl, i, k2);
            }
            None => {
                err[i] = jf;
                evan[i] = gx.is_finite() && gy.is_finite();
            }
        }
    }
}

/// 利用者定義の面・形の位置ごとの Jones 行列
#[inline(never)]
pub(super) fn user_jones_step<V: Lanes, const N: usize>(
    sys: &System,
    pr: &mut PolLanes<N>,
    e: &mut PolSoa<V>,
    j: usize,
    pl: &VL<V>,
    kl: &VL<V>,
    err: &V,
) {
    let surf = pr.surf;
    if let Some(uj) = surf[j].user_jones.as_ref() {
        for i in 0..N {
            if err[i] != 0.0 || pr.err[i].is_some() {
                continue;
            }
            match uj.at(pl[0][i], pl[1][i]) {
                Ok(m) => {
                    let mut x = e.lane(i);
                    trace::apply_jones(&mut x, get(kl, i), &m);
                    e.set_lane(i, &x);
                }
                Err(er) => {
                    pr.err[i] = Some(er.at(sys.surf_label(j)));
                }
            }
        }
    }
}

/// 半径で変わる光学濃度: 局所座標の交点の半径での振幅の透過を全入力の電場にかける
#[inline(never)]
pub(super) fn density_step<V: Lanes, const N: usize>(
    pr: &PolLanes<N>,
    e: &mut PolSoa<V>,
    j: usize,
    pl: &VL<V>,
    err: &V,
) {
    if let Some(t) = pr.surf[j].density.as_ref() {
        let a = V::from_fn(|i| {
            if err[i] == 0.0 && pr.err[i].is_none() {
                t.amplitude(pl[0][i], pl[1][i])
            } else {
                1.0
            }
        });
        e.scale(a);
    }
}

/// 異常光の道の板の中・出口の後処理
#[inline(never)]
pub(super) fn ext_finish<V: Lanes, const N: usize>(
    ext_step: ExtStep,
    kl: &VL<V>,
    err: &V,
    nn: &mut V,
    ext: &mut [Option<ExtLane>; N],
) {
    match ext_step {
        ExtStep::Inside => {
            for i in 0..N {
                if let Some(x) = ext[i].filter(|_| err[i] == 0.0) {
                    nn[i] = dot(x.m, get(kl, i));
                }
            }
        }
        ExtStep::Out => *ext = [None; N],
        ExtStep::None | ExtStep::In { .. } => {}
    }
}

/// 面ごとの記録を書き出す
#[inline(never)]
pub(super) fn record_step<V: Lanes, const N: usize>(
    r: &mut dyn LaneSink,
    ri: usize,
    st: &Step,
    es: V::B,
    pl: &VL<V>,
    kl: &VL<V>,
    opl: &V,
) {
    let j = st.j;
    let pg = mv_l(&st.f.r, pl);
    for i in 0..N {
        let e = if es.at(i) {
            RecEntry {
                surf: j,
                ..RecEntry::NAN
            }
        } else {
            RecEntry {
                surf: j,
                xyz: get(pl, i),
                lmn: get(kl, i),
                opl: opl[i],
                p: add(st.f.o, get(&pg, i)),
            }
        };
        r.put(i, ri, e);
    }
}

/// 追跡の終わりに偏光の電場を書き戻す
#[inline(never)]
pub(super) fn finish_pol<V: Lanes, const N: usize>(pr: &mut PolLanes<N>, e: &PolSoa<V>, err: &V) {
    let np = pr.np;
    for i in 0..N {
        let dead = err[i] != 0.0 || pr.err[i].is_some();
        for q in 0..np {
            pr.e[i * np + q] = if dead { trace::CNAN3 } else { e.get(i, q) };
        }
    }
}
