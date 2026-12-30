//! 追跡のカーネル（組の幅 V についてジェネリック。幅 1 が 1 本ずつの追跡）

use super::cold::{self, ColdLanes, MechHints};
use super::cold_freeform;
use super::lanes::{sel, Lanes, Mask};
use super::pol::{aperture_out_l, pol_surface_l, PolLanes, PolSoa};
use super::{ExtStep, LaneSink, Move, Plan, Sag, Search};
use crate::action::Act;
use crate::math::*;
use crate::shape::{Isect, Norm};
use crate::surface::{Aperture, SurfType};
use crate::trace::{self, RayOut, RayStatus};

/// 異常光の道を進む板（複屈折材の板の Mode 1・3）の中の光線の状態（今の面の局所座標）
#[derive(Debug, Clone, Copy)]
pub(super) struct ExtLane {
    /// 波数ベクトル n(θ) k̂（k̂ は波面法線）
    pub(super) m: V3,
}

/// 3 成分の組
#[doc(hidden)]
pub type VL<V> = [V; 3];

#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn sel3<V: Lanes>(m: V::B, a: VL<V>, b: VL<V>) -> VL<V> {
    [sel(m, a[0], b[0]), sel(m, a[1], b[1]), sel(m, a[2], b[2])]
}

/// a + b·s（光線ごとの s）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn axpy<V: Lanes>(a: VL<V>, b: VL<V>, s: V) -> VL<V> {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// M v（[`mv`] と同じ順）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn mv_l<V: Lanes>(m: &M3, v: &VL<V>) -> VL<V> {
    let row = |r: usize| v[0] * m[r][0] + v[1] * m[r][1] + v[2] * m[r][2];
    [row(0), row(1), row(2)]
}

/// Mᵀ v（[`mtv`] と同じ順）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn mtv_l<V: Lanes>(m: &M3, v: &VL<V>) -> VL<V> {
    let col = |r: usize| v[0] * m[0][r] + v[1] * m[1][r] + v[2] * m[2][r];
    [col(0), col(1), col(2)]
}

/// a · b（[`dot`] と同じ順）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn dot_l<V: Lanes>(a: &VL<V>, b: &VL<V>) -> V {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg_attr(not(debug_assertions), inline(always))]
#[doc(hidden)]
pub fn get<V: Lanes>(v: &VL<V>, i: usize) -> V3 {
    [v[0][i], v[1][i], v[2][i]]
}

#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn put<V: Lanes>(v: &mut VL<V>, i: usize, x: V3) {
    for c in 0..3 {
        v[c][i] = x[c];
    }
}

/// [`trace::powi`] の光線ごと版（指数は共通）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn powi_l<V: Lanes>(mut x: V, n: i32) -> V {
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
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn conic_root_l<V: Lanes>(ff: V, gg: V, aa: V, disc: V, sig: f64) -> V {
    let q = disc.sqrt() * sig;
    let near = ff / (gg + q);
    let far = (gg - q) / aa;
    let lin = ff / (gg * 2.0);
    sel((gg * sig).ge(0.0), near, sel(aa.ne(0.0), far, lin))
}

impl Sag {
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn eval_with<V: Lanes, const NEED_Z: bool>(&self, r2: V) -> (V, V) {
        let c = self.c;
        let arg = V::splat(1.0) - r2 * self.kcc;
        let root = if c != 0.0 {
            arg.max0().sqrt()
        } else {
            V::splat(1.0)
        };
        let mut z = if NEED_Z {
            r2 * c / (root + 1.0)
        } else {
            V::splat(0.0)
        };
        let mut dz = if c != 0.0 {
            sel(arg.gt(0.0), V::splat(c) / (root * 2.0), V::splat(f64::NAN))
        } else {
            V::splat(0.0)
        };
        for &(n, a, na) in &self.terms {
            if NEED_Z {
                let p = powi_l(r2, n);
                z += p * a;
            }
            let q = powi_l(r2, n - 1);
            dz += q * na;
        }
        (z, dz)
    }

    /// [`trace::sag`] の光線ごと版
    #[cfg_attr(not(debug_assertions), inline(always))]
    #[doc(hidden)]
    pub(super) fn eval<V: Lanes>(&self, r2: V) -> (V, V) {
        self.eval_with::<V, true>(r2)
    }

    /// [`trace::sag`] の d z / d (r²) だけの光線ごと版
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(super) fn eval_dz<V: Lanes>(&self, r2: V) -> V {
        self.eval_with::<V, false>(r2).1
    }
}

/// 光線ごとの面の番号（止まった面・けられた面。f64 で持つと比較・選択がまとめてできる）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn mark<V: Lanes>(x: V, m: V::B, j: f64) -> V {
    sel(m, V::splat(j), x)
}

/// 平らな法線 (0, 0, 1)
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn flat<V: Lanes>() -> VL<V> {
    [V::splat(0.0), V::splat(0.0), V::splat(1.0)]
}

/// N 本の光線（大域の位置 p0・方向 k0、光路長 0）を plan のとおりに追跡する（N は組の幅 V の光線の数）
#[cfg_attr(not(debug_assertions), inline(always))]
pub(super) fn run<V: ColdLanes, const N: usize, const AVX2: bool>(
    plan: &Plan,
    p0: &[V3; N],
    k0: &[V3; N],
    mut rec: Option<&mut dyn LaneSink>,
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
    // 回折次数が伝わらなかった光線
    let mut evan = [false; N];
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
        // ここまでに止まった光線（以後は NaN）
        let es: V::B = err.ne(0.0);
        // 複屈折材の板の中の光線があるか（その面の偏光は光線ごとのスカラーで）
        let cry_any = pol
            .as_deref()
            .is_some_and(|pr| pr.cry.iter().any(|c| c.is_some()));
        // GRIN の媒質の中を面との交点まで進めた光線（交点は面の上なので、下の交点の計算は飛ばす）
        let on_surf = st.grin.is_some();
        if on_surf {
            cold::grin_step::<V, N>(
                plan,
                st,
                es,
                &mut pl,
                &mut kl,
                &mut opl,
                &mut nprev,
                &mut err,
                &mut grin_k0,
                pe.as_mut(),
                pol.as_deref_mut(),
            );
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
                cold::move_ext(st, &mut ext);
            }
            if cry_any {
                cold::move_cry(st, pol.as_deref_mut());
            }
        }
        // 頂点面へ（GRIN の媒質から来た光線はもう面の上なので 0）
        let mut s = if on_surf { zero } else { -pl[2] / kl[2] };
        // 頂点面にほぼ沿う光線（90° 前後の視野の面 1 など）は頂点面との交点が遠くへ飛んで桁が落ちるので、曲面なら
        // 光線の上で頂点に最も近い点から測る（下の交点の式は z ≠ 0 の点からでも同じ根）
        let along: V::B = cold_freeform::grazing_l(&kl);
        let curved = match st.kind.isect {
            Isect::Plane => false,
            Isect::Std { .. } => d.c != 0.0,
            // トロイダル面は c が 0 でも x の曲率がある
            Isect::Newton | Isect::Figured => {
                d.c != 0.0
                    || d.typ() == SurfType::Toroidal
                    || d.x_section().is_some_and(|x| x.c != 0.0)
            }
        };
        let grazing = !on_surf && curved && along.any();
        if grazing {
            let near = zero - (pl[0] * kl[0] + pl[1] * kl[1] + pl[2] * kl[2]);
            s = sel(along, near, s);
        }
        // 交点を探し直すときの、面へ進む前の値
        let before = (st.search != Search::Never).then_some((pl, opl, err));
        // ニュートン法の答えを使わず、入る側の交点を探し直す光線: 基準の二次曲面に当たらない光線（頂点面から始めるので、
        // 遠い方の交点に落ちることがある）と、光が面から出ていく側の交点に落ちた光線
        let mut doubtful = V::B::splat(false);
        err = mark(err, err.eq(0.0) & !s.is_finite(), jf);
        pl = axpy(pl, kl, s);
        opl += nprev * s;
        // この面までに進んだ長さ（偏光の吸収）
        let mut s_tot = s;
        if !on_surf {
            match st.kind.isect {
                Isect::Plane => {}
                Isect::Newton | Isect::Figured => {
                    if st.search != Search::Never && d.typ() != SurfType::Toroidal {
                        doubtful = cold_freeform::misses_base(d, &pl, &kl);
                    }
                    let exits = if st.kind.isect == Isect::Figured {
                        cold_freeform::isect_figured::<V, N, AVX2>(
                            st, d, &mut pl, &kl, &nprev, &mut opl, &mut s_tot, &mut err,
                        )
                    } else if matches!(d.typ(), SurfType::ZernikeStd | SurfType::ZernikeFringe) {
                        cold_freeform::isect_zernike_step::<V, N, AVX2>(
                            st, d, &mut pl, &kl, &nprev, &mut opl, &mut s_tot, &mut err,
                        )
                    } else {
                        cold_freeform::isect_newton::<V, N, AVX2>(
                            st, d, &mut pl, &kl, &nprev, &mut opl, &mut s_tot, &mut err,
                        )
                    };
                    doubtful = doubtful | exits;
                }
                Isect::Std { asph } => {
                    let m: V::B = err.eq(0.0);
                    let c = d.c;
                    let mut s = zero;
                    if c != 0.0 {
                        let mut ff = (pl[0] * pl[0] + pl[1] * pl[1]) * c;
                        let mut gg = kl[2] - (pl[0] * kl[0] + pl[1] * kl[1]) * c;
                        if grazing {
                            let kz = pl[2] * st.k1 * c;
                            ff = sel(along, ff + kz * pl[2] - pl[2] * 2.0, ff);
                            gg = sel(along, gg - kz * kl[2], gg);
                        }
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
                        let mut slope = zero;
                        for _ in 0..60 {
                            if !act.any() {
                                break;
                            }
                            let q = axpy(pl, kl, s);
                            let r2 = q[0] * q[0] + q[1] * q[1];
                            let (z, dz) = st.sag.eval(r2);
                            let dg = kl[2] - dz * 2.0 * (q[0] * kl[0] + q[1] * kl[1]);
                            let dn = (q[2] - z) / dg;
                            ds = sel(act, dn, ds);
                            slope = sel(act, dg, slope);
                            s = sel(act, s - dn, s);
                            // 止める刻みは trace::newton_tol と同じ（NEWTON_STEP_MIN か s・z の丸めの 8 ulp の大きい方）
                            let t = (s.abs() + z.abs()) * (8.0 * f64::EPSILON);
                            let m = crate::tol::NEWTON_STEP_MIN;
                            let tol = sel(t.gt(m), t, V::splat(m));
                            act = act & dn.abs().gt(tol);
                        }
                        // trace::newton_done と同じ（act が落ちた光線は止める刻みに届いたか NaN）
                        let ok = ds.abs().le(crate::tol::NEWTON_ACCEPT)
                            | (!act & ds.abs().le((s.abs() + 1.0) * crate::tol::NEWTON_STEP_REL));
                        err = mark(err, newton & !ok, jf);
                        doubtful = newton & (slope * cold_freeform::facing(st, &kl)).lt(0.0);
                    }
                    pl = sel3(m, axpy(pl, kl, s), pl);
                    opl = sel(m, opl + nprev * s, opl);
                    s_tot = sel(m, s_tot + s, s_tot);
                }
            }
        }
        if let Some((pl0, opl0, err0)) = before {
            let steep =
                V::B::splat(st.search == Search::Steep) & (along | (kl[2] * st.sig).lt(0.0));
            let need = err0.eq(0.0) & (steep | doubtful | !err.eq(0.0));
            if need.any() {
                let s = cold_freeform::isect_search::<V, N>(st, d, &pl0, &kl, need);
                let found = s.is_finite();
                pl = sel3(found, axpy(pl0, kl, s), pl);
                opl = sel(found, opl0 + nprev * s, opl);
                s_tot = sel(found, s, s_tot);
                err = sel(found, err0, err);
            }
        }
        // 通ってきた媒質の吸収（振幅は内部透過率の 1/2 乗）
        if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
            if cry_any || pr.surf[j].it.is_some() {
                cold::pol_absorb(pr, e, j, es, &s_tot);
            }
        }
        // 機構部品の穴: 前の面の交点からこの面の交点までの線分（大域座標）。面の開口より手前で切る
        if !plan.mech.is_empty() {
            let live = err.eq(0.0) & vig.eq(0.0);
            let out = cold::mech_step::<V, N, AVX2>(
                &plan.mech,
                (j, &st.f),
                &pl,
                &mut mprev,
                &mut mhints,
                live,
                match &plan.mech.lead {
                    _ if ri > 0 => cold::MechFrom::Prev,
                    Some(l) => cold::MechFrom::Object(l, p0, k0),
                    None => cold::MechFrom::Skip,
                },
            );
            vig = mark(vig, out, jf);
        }
        // 開口
        let clip = match d.ap {
            Aperture::None => None,
            Aperture::Floating { .. }
                if !plan.floating_clip || plan.float_open.get(j) == Some(&true) =>
            {
                None
            }
            a => Some(a),
        };
        if let Some(a) = clip {
            let out = aperture_out_l(a, &pl);
            vig = mark(vig, out & vig.eq(0.0) & err.eq(0.0), jf);
        }
        // 面の後ろの屈折率（GRIN の媒質へは交点の値で）
        let mut nn = if st.keeps { nprev } else { V::splat(st.n_tab) };
        if st.grin_eval {
            cold::grin_eval_step::<V, N>(d, plan.lam, &pl, &mut nn, &mut err, jf);
        }
        // 偏光を光線ごとのスカラーで扱う面（複屈折材の板・貼り合わせ）
        let pol_scalar = pol.as_deref().is_some_and(|pr| {
            let ps = &pr.surf[j];
            cry_any || ps.cry.is_some() || ps.cement.is_some() || ps.cemented
        });
        // 異常光の道の面: 屈折は下で光線ごとに求める（ふつうの屈折はさせない）。入口の前の屈折率は n_ext_before
        let n_ext_before = nprev;
        if st.ext != ExtStep::None {
            cold::ext_prep_nprev(st.ext, &ext, &nn, &err, &mut nprev);
        }
        match st.kind.act {
            Act::CoordBrk => nn = nprev,
            Act::Paraxial => cold::act_paraxial::<V, N>(
                d.focal(),
                st.conj,
                &pl,
                &mut kl,
                &mut lens_opd,
                &err,
                es,
                pe.as_mut(),
            ),
            Act::User => cold::act_user::<V, N>(
                d,
                plan.lam,
                &pl,
                &mut kl,
                &nprev,
                &nn,
                &mut lens_opd,
                &mut err,
                es,
                jf,
                pe.as_mut(),
            ),
            // 平面で屈折率が変わらない面（鏡でない）は方向が変わらないので、法線を求めない
            // （求めても使わない。結果は同じビット）
            _ if !d.is_mirror()
                && st.kind.norm == Norm::Flat
                && st.kind.act != Act::Diffract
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
                let nvec: VL<V> = match st.kind.norm {
                    Norm::Flat => flat(),
                    Norm::Conic => {
                        let c = d.c;
                        [pl[0] * -c, pl[1] * -c, one - pl[2] * st.ck1]
                    }
                    Norm::Asph => {
                        let r2 = pl[0] * pl[0] + pl[1] * pl[1];
                        let dz = st.sag.eval_dz(r2);
                        err = mark(err, !dz.is_finite() & err.eq(0.0), jf);
                        [dz * -2.0 * pl[0], dz * -2.0 * pl[1], one]
                    }
                    Norm::Grad => {
                        if matches!(d.typ(), SurfType::ZernikeStd | SurfType::ZernikeFringe) {
                            cold_freeform::norm_zernike_step::<V, N, AVX2>(st, d, &pl, &mut err, jf)
                        } else {
                            cold_freeform::norm_cold::<V, N, AVX2>(st, d, &pl, &mut err, jf)
                        }
                    }
                    Norm::Figured => {
                        cold_freeform::norm_figured::<V, N, AVX2>(st, d, &pl, &mut err, jf)
                    }
                    Norm::Fresnel => {
                        cold_freeform::norm_fresnel_step::<V, N>(st, d, &pl, &mut err, jf)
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
                if matches!(st.ext, ExtStep::In { .. } | ExtStep::Out) {
                    cold::ext_refract(
                        st.ext,
                        &kin,
                        &nv,
                        &n_ext_before,
                        &mut kl,
                        &mut nn,
                        &mut err,
                        &mut tir,
                        &mut ext,
                        jf,
                    );
                }
                if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
                    if pol_scalar {
                        cold::pol_scalar_step(
                            sys,
                            pr,
                            e,
                            j,
                            st.ext,
                            &ext,
                            &kin,
                            &kl,
                            &nv,
                            &cosi,
                            &err,
                            d.is_mirror(),
                            plan.lam,
                        );
                    } else if !matches!(pr.surf[j].kind, trace::PolKind::None) {
                        let act = err.eq(0.0);
                        pol_surface_l(sys, pr, e, j, (&kin, &kl, &nv, cosi), d.is_mirror(), act);
                    }
                }
                if st.kind.fresnel && plan.opl {
                    cold::fresnel_step::<V, N>(
                        plan, st, d, &pl, &kin, &nprev, &nn, &mut opl, &mut err, jf,
                    );
                }
                if st.kind.act == Act::Diffract
                    || (st.kind.act == Act::Bend && d.user_shape().is_some_and(|u| u.has_phase()))
                {
                    cold::diffract_step::<V, N>(
                        plan,
                        d,
                        &pl,
                        &nv,
                        &nn,
                        &mut kl,
                        &mut opl,
                        &mut err,
                        &mut evan,
                        jf,
                        pe.as_mut(),
                    );
                }
            }
        }
        // 利用者定義の面・形の位置ごとの Jones（面の処理・回折の後、出射の向きの基底で）
        if let (Some(pr), Some(e)) = (pol.as_deref_mut(), pe.as_mut()) {
            if pr.surf[j].user_jones.is_some() {
                cold::user_jones_step(sys, pr, e, j, &pl, &kl, &err);
            }
            if pr.surf[j].density.is_some() {
                cold::density_step(pr, e, j, &pl, &err);
            }
        }
        // 異常光の道の板の中: 光路長を数える屈折率は m·ŝ のまま。出口を出た光線は等方な媒質へ
        if matches!(st.ext, ExtStep::Inside | ExtStep::Out) {
            cold::ext_finish(st.ext, &kl, &err, &mut nn, &mut ext);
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
        if let Some(r) = rec.as_deref_mut() {
            if r.wants(ri) {
                cold::record_step::<V, N>(r, ri, st, es, &pl, &kl, &opl);
            }
        }
    }
    if let (Some(pr), Some(e)) = (pol, pe) {
        cold::finish_pol(pr, &e, &err);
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
            surf if evan[i] => RayStatus::Evanescent { surf },
            surf => RayStatus::Missed { surf },
        },
        vig: vig[i] as usize,
        p: add(f.o, get(&pg, i)),
        k: get(&kg, i),
        lens_opd: lens_opd[i],
    })
}
