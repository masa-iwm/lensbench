//! 最後の面での光線の着地点・方向の、系のパラメータによる偏微分 d(x, y, l, m)/dpと、
//! 検出面を最後の面から dz ずらした面に置く追跡の後処理。
//!
//! 着地点の微分は、始点（物点、無限遠物体では始点の面の上の点）と開始方向を固定したもの（光線を同じに打ち出し、
//! 系だけを変える）。dOPL/dp（[`crate::fermat`]、端点を固定）とは固定するものが違う。座標は物体に固定した
//! 座標系で扱い、結果は最後の面（dz を与えたらずらした面）の局所座標の x・y と方向余弦 l・m。
//!
//! 方法: 1 回の追跡の記録から、最後の面の出力 y の随伴 W = dy/dσ（σ は光線の位置・方向の変化）を後ろの面から
//! 前へ運ぶ（面ごとの線形の写像の転置を掛ける。写像の行列は作らない）。面の形・媒質の屈折率のパラメータは、
//! その面での随伴から足す。座標系の剛体運動は、同じ運動が続く面の範囲 [s, e) の分が入口の随伴の差にまとまる。
//! 光線 1 本あたり O(面 + パラメータ)、4 本ずつの組で計算する。
//!
//! 対象のパラメータは dOPL/dp と同じ。理想レンズの面を通る追跡と、トロイダル面の形のパラメータは未対応。

use crate::action::Action;
use crate::error::Result;
use crate::fermat::{raw_frames_d, PrepParam};
use crate::math::*;
use crate::param::{Kind, Param};
use crate::shape::{sag, Shape};
use crate::shape_param::sag_uu;
use crate::surface::SurfType;
use crate::system::Trace;
use crate::System;
use crate::{invalid, notimpl, LockExt};
use rayon::prelude::*;

/// 出力の数（x, y, l, m）
const NY: usize = 4;

/// 回転の微分 Ω（反対称、Ω X = ω × X）の ω
fn omega_vec(om: &M3) -> V3 {
    [
        0.5 * (om[2][1] - om[1][2]),
        0.5 * (om[0][2] - om[2][0]),
        0.5 * (om[1][0] - om[0][1]),
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Refract,
    Mirror,
    Pass,
}

/// 着地点の微分の組の幅（AVX2 の f64 × 4）
const LW: usize = 4;
/// 作業の配列を持たない面
const NONE: usize = usize::MAX;
use crate::batch::lanes::Lanes;
type V4 = crate::batch::lanes::plain::F<LW>;
type VL4 = [V4; 3];

#[inline(always)]
fn ldot(a: VL4, b: VL4) -> V4 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline(always)]
fn ladd(a: VL4, b: VL4) -> VL4 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline(always)]
fn lsub(a: VL4, b: VL4) -> VL4 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline(always)]
fn lscale(a: VL4, s: V4) -> VL4 {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline(always)]
fn lcross(a: VL4, b: VL4) -> VL4 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// R x（R は面ごとに同じ）
#[inline(always)]
fn lmv(r: &M3, x: VL4) -> VL4 {
    [
        x[0] * r[0][0] + x[1] * r[0][1] + x[2] * r[0][2],
        x[0] * r[1][0] + x[1] * r[1][1] + x[2] * r[1][2],
        x[0] * r[2][0] + x[1] * r[2][1] + x[2] * r[2][2],
    ]
}
/// Rᵀ x
#[inline(always)]
fn lmtv(r: &M3, x: VL4) -> VL4 {
    [
        x[0] * r[0][0] + x[1] * r[1][0] + x[2] * r[2][0],
        x[0] * r[0][1] + x[1] * r[1][1] + x[2] * r[2][1],
        x[0] * r[0][2] + x[1] * r[1][2] + x[2] * r[2][2],
    ]
}
#[inline(always)]
fn pack(f: impl Fn(usize) -> V3) -> VL4 {
    let mut o = [V4::splat(0.0); 3];
    for l in 0..LW {
        let v = f(l);
        for c in 0..3 {
            o[c][l] = v[c];
        }
    }
    o
}

/// 組の作業の配列（スレッドごとに使い回す）
struct LaneScratch {
    geo: Vec<GeoL>,
    q_shape: Vec<[[V4; 3]; NY]>,
    q_dn: Vec<[[V4; 2]; NY]>,
    /// 面 k の入口の随伴 B[k]（大域の dX 3・dK 3）と R[k]（3）
    bw: Vec<[[V4; 9]; NY]>,
    /// 光路長: 面 k から後ろの G = n k_in − n' k_out（大域）の和と X×G の和（剛体運動の範囲の端の面）
    ob: Vec<[V4; 6]>,
    /// 光路長: 形のパラメータの面の G の局所の z
    ogz: Vec<V4>,
}

/// [`System::land_grad_raw`] の、光線によらない準備
struct LaneCtx<'a> {
    sys: &'a System,
    t: &'a Trace,
    dz: Option<f64>,
    ns: usize,
    np: usize,
    k_min: usize,
    br: &'a [(V3, M3)],
    r_first: M3,
    n_in: &'a [f64],
    n_out: &'a [f64],
    /// 面 k の形・屈折率の随伴、入口の随伴 B[k] を置く作業の配列の番号（要らない面は NONE）
    slot_shape: &'a [usize],
    slot_dn: &'a [usize],
    slot_b: &'a [usize],
    runs: &'a [Vec<(usize, usize, V3, V3)>],
    dn_ks: &'a [Vec<(usize, [f64; 2])>],
    sag_k: &'a [Option<usize>],
    pre: &'a [PrepParam],
    want_b0: bool,
    sel: Sel,
    /// 光路長の微分も（端点を固定。出力の成分を 1 つ足す）
    want_opl: bool,
    /// 物体面の座標系の回転（物点の動きの光路長への寄与）
    r_obj: Option<M3>,
    sp: &'a [SurfPre],
}

/// 着地点の微分で求める成分（[`System::land_grad_sel`]）。求めない成分は 0
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sel {
    /// x, y, l, m のすべて
    All,
    /// 位置 x, y だけ
    Pos,
    /// 方向 l, m だけ
    Dir,
}

/// 面の勾配 (−z_x, −z_y, 1) とサグの 2 階微分 (z_xx, z_xy, z_yy)（局所の交点 q で）
pub(crate) fn surf_gh(d: &crate::surface::Surface, pass: bool, q: V3) -> (V3, [f64; 3]) {
    if pass {
        return ([0.0, 0.0, 1.0], [0.0; 3]);
    }
    let sh = d.shape();
    if let Some((c, k, a)) = match sh {
        Shape::Conic { c, k } => Some((c, k, &[][..])),
        Shape::EvenAsphere(b) => Some((b.c, b.k, b.a)),
        _ => None,
    } {
        let u = q[0] * q[0] + q[1] * q[1];
        let (_, z1) = sag(c, k, a, u);
        let z2 = sag_uu(c, k, a, u);
        (
            [-2.0 * z1 * q[0], -2.0 * z1 * q[1], 1.0],
            [
                2.0 * z1 + 4.0 * z2 * q[0] * q[0],
                4.0 * z2 * q[0] * q[1],
                2.0 * z1 + 4.0 * z2 * q[1] * q[1],
            ],
        )
    } else {
        // トロイダル面・自由曲面。2 階微分は勾配の中心差分（Grid Sag の升目の境では片側に寄らない平均になる）。
        // 片側に面の値が無ければ（値のない升目・形の定義域の縁）、交点の勾配との片側差分
        let (_, zx, zy) = sh.sag(q[0], q[1]);
        let hh = 1e-5 * (1.0 + q[0].abs().max(q[1].abs()));
        let at = |x: f64, y: f64| {
            let (_, a, b) = sh.sag(x, y);
            [a, b]
        };
        let diff = |hi: [f64; 2], lo: [f64; 2]| {
            let ok = |v: &[f64; 2]| v.iter().all(|a| a.is_finite());
            let (hi, lo, w) = match (ok(&hi), ok(&lo)) {
                (true, false) => (hi, [zx, zy], hh),
                (false, true) => ([zx, zy], lo, hh),
                _ => (hi, lo, 2.0 * hh),
            };
            [(hi[0] - lo[0]) / w, (hi[1] - lo[1]) / w]
        };
        let [zxx, zxy] = diff(at(q[0] + hh, q[1]), at(q[0] - hh, q[1]));
        let [_, zyy] = diff(at(q[0], q[1] + hh), at(q[0], q[1] - hh));
        ([-zx, -zy, 1.0], [zxx, zxy, zyy])
    }
}

/// 面ごとの、光線によらない準備（[`lane_chunk`]）
struct SurfPre {
    mode: Mode,
    /// 方向を変えない面（座標ブレーク・Jones）
    pass: bool,
    /// 二次曲面・偶数次非球面の (c, k, r² の係数)。None はほかの形（勾配・2 階微分は 1 本ずつ）
    conic: Option<(f64, f64, Vec<f64>)>,
    /// 前の面の局所座標からこの面の局所座標への回転 R_kᵀ R_{k−1}（同じ回転なら None）
    rel: Option<M3>,
}

impl SurfPre {
    fn new(d: &crate::surface::Surface, r: &M3, r_prev: Option<&M3>) -> SurfPre {
        let pass = d.is_coord_break() || matches!(d.action(), Action::Jones(_));
        let mode = if d.is_mirror() {
            Mode::Mirror
        } else if pass {
            Mode::Pass
        } else {
            Mode::Refract
        };
        let conic = if pass {
            Some((0.0, 0.0, Vec::new()))
        } else {
            match d.shape() {
                Shape::Conic { c, k } => Some((c, k, Vec::new())),
                Shape::EvenAsphere(b) => Some((b.c, b.k, b.a.to_vec())),
                _ => None,
            }
        };
        let rel = match r_prev {
            Some(rp) if rp != r => Some(mm(&transpose(r), rp)),
            _ => None,
        };
        SurfPre {
            mode,
            pass,
            conic,
            rel,
        }
    }
}

/// 組の 1 つの面での幾何（その面の局所座標）
#[derive(Clone, Copy)]
struct GeoL {
    q: VL4,
    kin: VL4,
    kout: VL4,
    s: V4,
    g: VL4,
    h: [V4; 3],
}

/// 二次曲面・偶数次非球面の勾配 (−z_x, −z_y, 1) と 2 階微分 (z_xx, z_xy, z_yy)（[`sag`]・[`sag_uu`] と同じ式）
#[inline(always)]
fn conic_gh(c: f64, k: f64, a: &[f64], q: VL4) -> (VL4, [V4; 3]) {
    let one = V4::splat(1.0);
    let u = q[0] * q[0] + q[1] * q[1];
    let (mut z1, mut z2) = if c != 0.0 {
        let ac = (1.0 + k) * c * c;
        let arg = one - u * ac;
        let root = arg.max0().sqrt();
        // 面の外（arg ≤ 0）は NaN（sag と同じ）
        let z1 = V4::select(
            arg.gt(0.0),
            V4::splat(c) / (root * 2.0),
            V4::splat(f64::NAN),
        );
        (z1, V4::splat(c * ac) / (root * root * root * 4.0))
    } else {
        (V4::splat(0.0), V4::splat(0.0))
    };
    // Σ i a_i u^{i−1}、Σ i (i−1) a_i u^{i−2}（u^{i−1} を順に掛けて）
    let mut up = one; // u^{i−1}
    let mut upm = V4::splat(0.0); // u^{i−2}
    for (i, &ai) in a.iter().enumerate() {
        let p = (i + 1) as f64;
        if ai != 0.0 {
            z1 += up * (p * ai);
            if i >= 1 {
                z2 += upm * (p * (p - 1.0) * ai);
            }
        }
        upm = up;
        up = up * u;
    }
    let two = z1 * 2.0;
    (
        [-(two * q[0]), -(two * q[1]), one],
        [
            two + z2 * q[0] * q[0] * 4.0,
            z2 * q[0] * q[1] * 4.0,
            two + z2 * q[1] * q[1] * 4.0,
        ],
    )
}

#[inline]
fn lane_chunk_dispatch(
    c: &LaneCtx,
    scr: &mut LaneScratch,
    i0: usize,
    out: &mut [f64],
    b0: &mut [f64],
) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // 安全: AVX2・FMA があることを上で確かめた。積和は FMA にならない（四則のまま）ので結果は同じビット
            // 安全: 同上
            return unsafe {
                match c.sel {
                    Sel::All => lane_chunk_avx2::<0, 4>(c, scr, i0, out, b0),
                    Sel::Pos => lane_chunk_avx2::<0, 2>(c, scr, i0, out, b0),
                    Sel::Dir => lane_chunk_avx2::<2, 2>(c, scr, i0, out, b0),
                }
            };
        }
    }
    match c.sel {
        Sel::All => lane_chunk::<0, 4>(c, scr, i0, out, b0),
        Sel::Pos => lane_chunk::<0, 2>(c, scr, i0, out, b0),
        Sel::Dir => lane_chunk::<2, 2>(c, scr, i0, out, b0),
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn lane_chunk_avx2<const Y0: usize, const NO: usize>(
    c: &LaneCtx,
    scr: &mut LaneScratch,
    i0: usize,
    out: &mut [f64],
    b0: &mut [f64],
) {
    lane_chunk::<Y0, NO>(c, scr, i0, out, b0)
}

/// 光線 i0.. の組（最大 LW 本、out はその光線の [光線][パラメータ][NY（want_opl なら + 光路長）]、b0 は want_b0 なら
/// [光線][NY][6]）。
/// 随伴は面の局所座標で運び（隣の面と回転が同じなら変換なし）、大域（物体に固定した座標系）に直すのは剛体運動の
/// 範囲の端の面と最初の面だけ
#[inline(always)]
fn lane_chunk<const Y0: usize, const NO: usize>(
    c: &LaneCtx,
    scr: &mut LaneScratch,
    i0: usize,
    out: &mut [f64],
    b0: &mut [f64],
) {
    let t = c.t;
    let sf = &c.sys.surfaces;
    let n = t.rays.len();
    let nl = (n - i0).min(LW);
    // 組の余りは最後の光線を写して埋める（結果は捨てる）
    let idx: [usize; LW] = std::array::from_fn(|l| i0 + l.min(nl - 1));
    let (ns, np, k_min) = (c.ns, c.np, c.k_min);
    let z = V4::splat(0.0);
    let LaneScratch {
        geo,
        q_shape,
        q_dn,
        bw,
        ob,
        ogz,
    } = scr;
    let os = NY + usize::from(c.want_opl);
    geo.clear();
    // 面ごとの幾何
    let mut kprev = pack(|l| mtv(&c.r_first, t.k0[idx[l]]));
    let mut opl_prev = z;
    for (k, rs) in t.rec.iter().enumerate() {
        let sp = &c.sp[k];
        let q = pack(|l| rs.xyz[idx[l]]);
        let kout = pack(|l| rs.lmn[idx[l]]);
        let kin = match &sp.rel {
            Some(m) if k > 0 => lmv(m, kprev),
            _ => kprev,
        };
        let opl = V4::from_fn(|l| rs.opl[idx[l]]);
        let s = (opl - opl_prev) / c.n_in[k];
        opl_prev = opl;
        let (g, h) = match &sp.conic {
            Some((cc, kk, a)) if !sp.pass => conic_gh(*cc, *kk, a, q),
            Some(_) => ([z, z, V4::splat(1.0)], [z; 3]),
            None => {
                let d = &sf[rs.surf];
                let mut g = [z; 3];
                let mut h = [z; 3];
                for l in 0..LW {
                    let (gg, hh) = surf_gh(d, false, [q[0][l], q[1][l], q[2][l]]);
                    for cc in 0..3 {
                        g[cc][l] = gg[cc];
                        h[cc][l] = hh[cc];
                    }
                }
                (g, h)
            }
        };
        geo.push(GeoL {
            q,
            kin,
            kout,
            s,
            g,
            h,
        });
        kprev = kout;
    }
    // 随伴の逆伝播（局所座標）。a[y] = (dx 3, dk 3) の随伴（今の面の入口、その面の局所座標）
    let mut a = [[z; 6]; NY];
    for y in Y0..Y0 + NO {
        if c.slot_b[ns] != NONE {
            bw[c.slot_b[ns]][y] = [z; 9];
        }
    }
    // 面 k の入口の随伴を大域に直したもの（範囲の端・最初の面）
    let global_in = |k: usize, a: &[[V4; 6]; NY]| -> [[V4; 6]; NY] {
        let r = &c.br[k].1;
        let mut o = [[z; 6]; NY];
        for y in Y0..Y0 + NO {
            let ax = lmv(r, [a[y][0], a[y][1], a[y][2]]);
            let ak = lmv(r, [a[y][3], a[y][4], a[y][5]]);
            o[y] = [ax[0], ax[1], ax[2], ak[0], ak[1], ak[2]];
        }
        o
    };
    // 面 k の前の点・入る方向（大域）
    let prev_global = |k: usize| -> (VL4, VL4) {
        let gk = &geo[k];
        let (o, r) = &c.br[k];
        let kp = lmv(r, gk.kin);
        let xp = if k == 0 {
            let x = lmv(r, lsub(gk.q, lscale(gk.kin, gk.s)));
            ladd([V4::splat(o[0]), V4::splat(o[1]), V4::splat(o[2])], x)
        } else {
            let (op, rp) = &c.br[k - 1];
            let x = lmv(rp, geo[k - 1].q);
            ladd([V4::splat(op[0]), V4::splat(op[1]), V4::splat(op[2])], x)
        };
        (xp, kp)
    };
    for k in (k_min..ns).rev() {
        let gk = &geo[k];
        let sp = &c.sp[k];
        let last = k + 1 == ns;
        let lp = LocalPreL::new(gk, c.n_in[k], c.n_out[k]);
        let rel_next = if last { None } else { c.sp[k + 1].rel.as_ref() };
        for y in Y0..Y0 + NO {
            let (qa, ka) = if last {
                let mut qa = [z; 3];
                let mut ka = [z; 3];
                match y {
                    0 | 1 => {
                        qa[y] = V4::splat(1.0);
                        if let Some(zz) = c.dz {
                            let tt = (V4::splat(zz) - gk.q[2]) / gk.kout[2];
                            ka[y] = tt;
                            let cc = gk.kout[y] / gk.kout[2];
                            qa[2] = -cc;
                            ka[2] = -(cc * tt);
                        }
                    }
                    _ => ka[y - 2] = V4::splat(1.0),
                }
                (qa, ka)
            } else {
                // 次の面の入口の随伴（次の面の局所座標）をこの面の局所座標へ: Mᵀ
                let ax = [a[y][0], a[y][1], a[y][2]];
                let ak = [a[y][3], a[y][4], a[y][5]];
                match rel_next {
                    Some(m) => (lmtv(m, ax), lmtv(m, ak)),
                    None => (ax, ak),
                }
            };
            let (adx, adk, ash, adn) = local_vjp_l(gk, &lp, sp.mode, c.n_out[k], qa, ka);
            a[y] = [adx[0], adx[1], adx[2], adk[0], adk[1], adk[2]];
            if c.slot_shape[k] != NONE {
                q_shape[c.slot_shape[k]][y] = ash;
            }
            if c.slot_dn[k] != NONE {
                q_dn[c.slot_dn[k]][y] = adn;
            }
        }
        if c.slot_b[k] != NONE {
            let gw = global_in(k, &a);
            let (xp, kp) = prev_global(k);
            for y in Y0..Y0 + NO {
                let ax = [gw[y][0], gw[y][1], gw[y][2]];
                let ak = [gw[y][3], gw[y][4], gw[y][5]];
                let rot = ladd(lcross(xp, ax), lcross(kp, ak));
                bw[c.slot_b[k]][y] = [
                    ax[0], ax[1], ax[2], ak[0], ak[1], ak[2], rot[0], rot[1], rot[2],
                ];
            }
        }
    }
    // 面 k_min の入口の随伴（大域）。k_min = 0 なら開始の光線についての随伴
    let w_out = if k_min < ns {
        global_in(k_min, &a)
    } else {
        [[z; 6]; NY]
    };
    // 光路長（端点を固定）: 面 k の動き δX に n k_in·δX − n' k_out·δX（最後の面は出ていく側なし）。後ろからの和を
    // 範囲の端の面に置く
    if c.want_opl {
        let mut sg = [z; 3];
        let mut sx = [z; 3];
        if c.slot_b[ns] != NONE {
            ob[c.slot_b[ns]] = [z; 6];
        }
        for k in (k_min..ns).rev() {
            let gk = &geo[k];
            let gl = if k + 1 == ns {
                lscale(gk.kin, V4::splat(c.n_in[k]))
            } else {
                lsub(
                    lscale(gk.kin, V4::splat(c.n_in[k])),
                    lscale(gk.kout, V4::splat(c.n_out[k])),
                )
            };
            if c.slot_shape[k] != NONE {
                ogz[c.slot_shape[k]] = gl[2];
            }
            let (o, r) = &c.br[k];
            let gg = lmv(r, gl);
            let xg = ladd(
                [V4::splat(o[0]), V4::splat(o[1]), V4::splat(o[2])],
                lmv(r, gk.q),
            );
            sg = ladd(sg, gg);
            sx = ladd(sx, lcross(xg, gg));
            if c.slot_b[k] != NONE {
                ob[c.slot_b[k]] = [sg[0], sg[1], sg[2], sx[0], sx[1], sx[2]];
            }
        }
    }
    let k0o = match (c.want_opl, &c.r_obj) {
        (true, Some(r)) => Some(pack(|l| mtv(r, t.k0[idx[l]]))),
        _ => None,
    };
    // パラメータごとの寄与
    for q in 0..np {
        let mut o = [z; NY];
        let mut oo = z;
        if c.want_opl {
            for &(s, e, a, om) in &c.runs[q] {
                let (bs, be) = (&ob[c.slot_b[s]], &ob[c.slot_b[e]]);
                for cc in 0..3 {
                    oo += (bs[cc] - be[cc]) * a[cc];
                    oo += (bs[3 + cc] - be[3 + cc]) * om[cc];
                }
            }
            for &(k, dn) in &c.dn_ks[q] {
                oo += geo[k].s * dn[0];
            }
            let d0 = c.pre[q].d0;
            if let (Some(k0), true) = (k0o, d0 != [0.0; 3]) {
                oo +=
                    -(ldot(k0, [V4::splat(d0[0]), V4::splat(d0[1]), V4::splat(d0[2])]) * c.n_in[0]);
            }
        }
        for &(s, e, a, om) in &c.runs[q] {
            let src = [a[0], a[1], a[2], om[0], om[1], om[2]];
            for y in Y0..Y0 + NO {
                let (be, bs) = (&bw[c.slot_b[e]][y], &bw[c.slot_b[s]][y]);
                for cc in 0..3 {
                    o[y] += (be[cc] - bs[cc]) * src[cc];
                    o[y] += (be[6 + cc] - bs[6 + cc]) * src[3 + cc];
                }
            }
        }
        for &(k, dn) in &c.dn_ks[q] {
            for y in Y0..Y0 + NO {
                let qd = &q_dn[c.slot_dn[k]][y];
                o[y] += qd[0] * dn[0] + qd[1] * dn[1];
            }
        }
        if let Some(k) = c.sag_k[q] {
            let d = &sf[t.rec[k].surf];
            let sh = d.shape();
            // 形どおりの微分（sag_k は形に効くパラメータだけ）
            let ds = pack(|l| {
                let x = [geo[k].q[0][l], geo[k].q[1][l]];
                let v = sh.dsag(c.pre[q].kind, x[0], x[1]).unwrap_or_default();
                [v[0], v[1], v[2]]
            });
            for y in Y0..Y0 + NO {
                o[y] += ldot(q_shape[c.slot_shape[k]][y], ds);
            }
            if c.want_opl {
                oo += ds[0] * ogz[c.slot_shape[k]];
            }
        }
        // 物点の動き（開始方向は固定）。d0 があれば k_min = 0 で、w_out は面 0 の入口の随伴
        let d0 = c.pre[q].d0;
        if d0 != [0.0; 3] {
            for y in Y0..Y0 + NO {
                let wo = &w_out[y];
                o[y] += wo[0] * d0[0] + wo[1] * d0[1] + wo[2] * d0[2];
            }
        }
        for l in 0..nl {
            let i = i0 + l;
            let dst = &mut out[(l * np + q) * os..(l * np + q + 1) * os];
            if t.rays[i].status.surf().is_some() {
                dst.fill(f64::NAN);
            } else {
                for y in Y0..Y0 + NO {
                    dst[y] = o[y][l];
                }
                if c.want_opl {
                    dst[NY] = oo[l];
                }
            }
        }
    }
    // 開始の光線（面 0 の入口）についての随伴
    if c.want_b0 {
        for l in 0..nl {
            let dst = &mut b0[l * NY * 6..(l + 1) * NY * 6];
            let stopped = t.rays[i0 + l].status.surf().is_some();
            for y in Y0..Y0 + NO {
                for cc in 0..6 {
                    dst[y * 6 + cc] = if stopped { f64::NAN } else { w_out[y][cc][l] };
                }
            }
        }
    }
}

/// 面での屈折・反射の、随伴の入力によらない量（組）
struct LocalPreL {
    gk: V4,
    gn: V4,
    nv: VL4,
    cosi: V4,
    mu: f64,
    one_c2: V4,
    r: V4,
    sg: V4,
    gam: V4,
}

impl LocalPreL {
    #[inline(always)]
    fn new(g: &GeoL, nin: f64, nout: f64) -> LocalPreL {
        let gk = ldot(g.g, g.kin);
        let gn = ldot(g.g, g.g).sqrt();
        let inv = V4::splat(1.0) / gn;
        let nv = lscale(g.g, inv);
        let cosi = ldot(g.kin, nv);
        let mu = nin / nout;
        let one_c2 = V4::splat(1.0) - cosi * cosi;
        let disc = V4::splat(1.0) - one_c2 * (mu * mu);
        let r = disc.max0().sqrt();
        let sg = cosi.signum();
        let gam = sg * r - cosi * mu;
        LocalPreL {
            gk,
            gn,
            nv,
            cosi,
            mu,
            one_c2,
            r,
            sg,
            gam,
        }
    }
}

/// 局所座標の線形の写像（入る光線の変化 (dx, dk)、面の形の変化 (dz, dz_x, dz_y)、屈折率の変化 (dn_in, dn_out)
/// → 交点の変化 dq と出ていく方向の変化 dk'）の転置（随伴）: 出力の随伴 (qa, ka) から入力の随伴を返す。
/// 写像は ds = −(g·(dx + s dk) − dz)/(g·k)、dq = dx + s dk + k ds、法線の変化は勾配の変化
/// (−(z_xx dq_x + z_xy dq_y + dz_x), −(z_xy dq_x + z_yy dq_y + dz_y), 0) から、方向はスネルの式（鏡は反射の式）の微分
#[inline(always)]
fn local_vjp_l(
    g: &GeoL,
    p: &LocalPreL,
    mode: Mode,
    nout: f64,
    qa: VL4,
    ka: VL4,
) -> (VL4, VL4, [V4; 3], [V4; 2]) {
    let z = V4::splat(0.0);
    let mut a_dq = qa;
    let mut a_dk;
    let mut a_sh = [z; 3];
    let mut a_dn = [z; 2];
    if mode == Mode::Pass {
        a_dk = ka;
    } else {
        let (nv, cosi) = (p.nv, p.cosi);
        let (a_dcosi, mut a_dnv);
        if mode == Mode::Mirror {
            a_dk = ka;
            a_dcosi = ldot(ka, nv) * -2.0;
            a_dnv = lscale(ka, cosi * -2.0);
        } else {
            let mu = p.mu;
            let mut a_dmu = ldot(ka, g.kin);
            a_dk = lscale(ka, V4::splat(mu));
            let a_dgam = ldot(ka, nv);
            a_dnv = lscale(ka, p.gam);
            let a_dr = p.sg * a_dgam;
            a_dmu += -(cosi * a_dgam);
            let mut ac = a_dgam * -mu;
            a_dmu += -(p.one_c2 * mu / p.r * a_dr);
            ac += cosi * (mu * mu) / p.r * a_dr;
            a_dcosi = ac;
            a_dn = [a_dmu / nout, a_dmu * (-mu / nout)];
        }
        a_dk = ladd(a_dk, lscale(nv, a_dcosi));
        a_dnv = ladd(a_dnv, lscale(g.kin, a_dcosi));
        let a_dg = lscale(
            lsub(a_dnv, lscale(nv, ldot(nv, a_dnv))),
            V4::splat(1.0) / p.gn,
        );
        a_dq[0] = a_dq[0] - (g.h[0] * a_dg[0] + g.h[1] * a_dg[1]);
        a_dq[1] = a_dq[1] - (g.h[1] * a_dg[0] + g.h[2] * a_dg[1]);
        a_sh[1] = -a_dg[0];
        a_sh[2] = -a_dg[1];
    }
    let a_ds = ldot(g.kin, a_dq);
    let a_u = lsub(a_dq, lscale(g.g, a_ds / p.gk));
    a_sh[0] = a_ds / p.gk;
    (a_u, ladd(a_dk, lscale(a_u, g.s)), a_sh, a_dn)
}

impl System {
    /// 面ごとの記録つきの追跡 t（全面の記録、波長 w）から、光線ごとの最後の面での d(x, y, l, m)/dp を求める。
    /// `dz` を与えると、最後の面の局所座標の z = dz の平面での値（[`System::shift_end`] と同じ面）。
    /// 結果は行優先 [光線][パラメータ][x, y, l, m]。止まった光線は NaN。
    /// ピックアップで一緒に動く面の分も足す（[`System::grad_with_pickups`]）
    pub fn land_grad(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: Option<f64>,
    ) -> Result<Vec<f64>> {
        Ok(self
            .land_grad_impl(t, w, params, dz, false, Sel::All, false)?
            .0)
    }

    /// [`System::land_grad`] で、成分 sel だけを求める（ほかの成分は 0。逆伝播の量が減る）
    pub fn land_grad_sel(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: Option<f64>,
        sel: Sel,
    ) -> Result<Vec<f64>> {
        Ok(self.land_grad_impl(t, w, params, dz, false, sel, false)?.0)
    }

    /// [`System::land_grad`] と、開始の光線の位置・方向（物体に固定した座標系、[`System::start_rays_fixed`]）
    /// についての微分 d(x, y, l, m)/d(X, K)（行優先 [光線][x, y, l, m][X 3, K 3]、止まった光線は NaN）。
    /// パラメータで光線の始め方（入射瞳・エイミング）が動くとき、その動きを連鎖律で足すのに使う
    pub fn land_grad_start(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: Option<f64>,
        sel: Sel,
    ) -> Result<(Vec<f64>, Vec<f64>)> {
        let (g, b) = self.land_grad_impl(t, w, params, dz, true, sel, false)?;
        Ok((g, b.unwrap_or_default()))
    }

    /// [`System::land_grad_start`]（want_b0 のときだけ開始の光線についての微分も）と、光路長の微分
    /// （[`System::opl_grad`] と同じ、端点を固定）を 1 回の逆伝播で。返り値は (着地点 [光線][パラメータ][x, y, l, m]、
    /// 光路長 [光線][パラメータ]、開始の光線についての微分 [光線][x, y, l, m][X 3, K 3]（want_b0 でなければ空）)
    pub fn land_opl_grad(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        want_b0: bool,
        sel: Sel,
    ) -> Result<(Vec<f64>, Vec<f64>, Vec<f64>)> {
        let (g5, b) = self.land_grad_impl(t, w, params, None, want_b0, sel, true)?;
        let m = g5.len() / (NY + 1);
        let mut g = Vec::with_capacity(m * NY);
        let mut go = Vec::with_capacity(m);
        for c in g5.as_chunks::<{ NY + 1 }>().0 {
            g.extend_from_slice(&c[..NY]);
            go.push(c[NY]);
        }
        Ok((g, go, b.unwrap_or_default()))
    }

    /// 追跡 t の開始の光線（位置・方向）を、着地点の微分の座標系（物体に固定した座標系）で並べたもの
    /// （[光線][X 3, K 3]）。パラメータをずらした系どうしで比べられる（大域の座標系の基準の面が動いても変わらない）
    pub fn start_rays_fixed(&self, t: &Trace) -> Vec<f64> {
        // 着地点の微分の座標系は面 1 の変換の前の座標系（raw_frames_d の基準。大域では Frames::obj）
        let ob = self.frames().obj;
        let mut out = Vec::with_capacity(t.p0.len() * 6);
        for (p, k) in t.p0.iter().zip(&t.k0) {
            out.extend(mtv(&ob.r, sub(*p, ob.o)));
            out.extend(mtv(&ob.r, *k));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn land_grad_impl(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: Option<f64>,
        want_b0: bool,
        sel: Sel,
        want_opl: bool,
    ) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
        let n = t.rays.len();
        if self.grads_plain(params) {
            return self.land_grad_raw(t, w, params, dz, want_b0, sel, want_opl);
        }
        let os = NY + usize::from(want_opl);
        // grad_with_pickups は [行][パラメータ] の形を扱うので、[光線][成分][パラメータ] に並べ替えて渡す
        let to_rows = |g: Vec<f64>, np: usize| -> Vec<f64> {
            let mut r = vec![0.0; g.len()];
            for i in 0..n {
                for q in 0..np {
                    for c in 0..os {
                        r[(i * os + c) * np + q] = g[(i * np + q) * os + c];
                    }
                }
            }
            r
        };
        // 開始の光線についての微分はパラメータによらない（ピックアップで並べ直しても同じ）
        let b0 = std::sync::Mutex::new(None);
        let rows = self.grad_with_pickups(params, n * os, |p| {
            let (g, b) = self.land_grad_raw(t, w, p, dz, want_b0, sel, want_opl)?;
            if b.is_some() {
                *b0.lock_ok() = b;
            }
            Ok(to_rows(g, p.len()))
        })?;
        let np = params.len();
        let mut out = vec![0.0; rows.len()];
        for i in 0..n {
            for q in 0..np {
                for c in 0..os {
                    out[(i * np + q) * os + c] = rows[(i * os + c) * np + q];
                }
            }
        }
        let b0 = b0.into_inner().unwrap_or_else(|e| e.into_inner());
        Ok((out, b0))
    }

    /// want_b0 なら、開始の光線についての微分も（[`System::land_grad_start`]）
    #[allow(clippy::too_many_arguments)]
    fn land_grad_raw(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: Option<f64>,
        want_b0: bool,
        sel: Sel,
        want_opl: bool,
    ) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
        let n = t.rays.len();
        let np = params.len();
        let os = NY + usize::from(want_opl);
        let sf = &self.surfaces;
        let all = (1..=t.last).filter(|&j| !sf[j].ignore).count();
        if n > 0 && t.rec.len() != all {
            invalid!("landing derivatives need a trace that records all surfaces (record)");
        }
        for j in 1..=t.last {
            let d = &sf[j];
            if !d.ignore && d.action().is_ideal() {
                notimpl!("landing derivatives of rays through a paraxial lens or user-defined surface (surface {j})");
            }
            if !d.ignore
                && (matches!(d.action(), Action::Fresnel(_) | Action::Binary2(_))
                    || matches!(
                        d.typ(),
                        SurfType::Gradium | SurfType::Gradient9 | SurfType::Gradient5
                    )
                    || d.user_shape().is_some_and(|u| u.has_phase()))
            {
                notimpl!(
                    "landing derivatives of rays through surface {j} ({:?})",
                    d.typ()
                );
            }
        }
        if let Some(j) = self.extraordinary_entry(t.last) {
            notimpl!("landing derivatives of rays through the extraordinary path of a birefringent plate (surface {j})");
        }
        for p in params {
            if p.surface()
                .and_then(|j| sf.get(j))
                .is_some_and(|d| d.typ() == SurfType::Toroidal)
                && matches!(
                    p.kind,
                    Kind::Curv | Kind::Radius | Kind::Conic | Kind::Asph(_)
                )
            {
                notimpl!(
                    "landing derivatives of the shape parameters of a toroidal surface (surface {})",
                    p.surface().unwrap_or_default()
                );
            }
        }
        let owner = self.medium_owner();
        let pre: Vec<PrepParam> = params
            .iter()
            .map(|&p| self.prep_param(p, w, &owner))
            .collect::<Result<_>>()?;
        let ns = t.rec.len();
        if n == 0 || (np == 0 && !want_b0) {
            return Ok((
                vec![0.0; n * np * os],
                want_b0.then(|| vec![0.0; n * NY * 6]),
            ));
        }
        if ns == 0 {
            invalid!("landing derivatives: no surface to trace");
        }
        let fr = self.frames();
        let base = raw_frames_d(self, Param::new(0, Kind::Dn));
        let br: Vec<(V3, M3)> = t
            .rec
            .iter()
            .map(|rs| {
                let f = base[rs.surf].expect("記録した面の座標系");
                (f.o, f.r)
            })
            .collect();
        let (n_in, n_out, own_in) = self.rec_media(t, w);
        if want_opl {
            if let Some(j) = self.unrefracted_boundary(t, &n_in, &n_out) {
                notimpl!(
                    "dOPL/dp of rays through a Jones surface between different media (surface {j})"
                );
            }
        }
        // パラメータごとの剛体運動の範囲 [s, e)（a, ω）
        let same = |p: &(V3, V3), q: &(V3, V3)| {
            (0..3).all(|i| (p.0[i] - q.0[i]).abs() <= 1e-12 * (1.0 + p.0[i].abs()))
                && (0..3).all(|i| (p.1[i] - q.1[i]).abs() <= 1e-14 * (1.0 + p.1[i].abs()))
        };
        let runs: Vec<Vec<(usize, usize, V3, V3)>> = pre
            .iter()
            .map(|pp| {
                let mut out: Vec<(usize, usize, V3, V3)> = Vec::new();
                for (k, rs) in t.rec.iter().enumerate() {
                    let Some((a, om)) = pp.glob[rs.surf] else {
                        continue;
                    };
                    let m = (a, omega_vec(&om));
                    if let Some(r) = out.last_mut() {
                        if r.1 == k && same(&(r.2, r.3), &m) {
                            r.1 = k + 1;
                            continue;
                        }
                    }
                    out.push((k, k + 1, m.0, m.1));
                }
                out
            })
            .collect();
        // 屈折率の変化がかかる面（dn_in, dn_out）
        let dn_ks: Vec<Vec<(usize, [f64; 2])>> = pre
            .iter()
            .map(|pp| {
                (0..ns)
                    .filter_map(|k| {
                        let j = t.rec[k].surf;
                        let a = pp.dn[own_in[k]];
                        let b = if sf[j].is_mirror() || sf[j].is_coord_break() {
                            a
                        } else {
                            pp.dn[j]
                        };
                        (a != 0.0 || b != 0.0).then_some((k, [a, b]))
                    })
                    .collect()
            })
            .collect();
        // 形のパラメータがかかる面
        let sag_k: Vec<Option<usize>> = pre
            .iter()
            .map(|pp| {
                let shape = matches!(
                    pp.kind,
                    Kind::Curv
                        | Kind::Radius
                        | Kind::Conic
                        | Kind::Asph(_)
                        | Kind::Zern(_)
                        | Kind::User(_)
                ) && sf[pp.surf].takes_shape_param(pp.kind);
                if shape {
                    t.rec.iter().position(|rs| rs.surf == pp.surf)
                } else {
                    None
                }
            })
            .collect();
        let j0 = t.rec[0].surf;
        let r_first_glrs = fr.surf[j0].expect("面の座標系").r;
        // 形・屈折率の写像が要る面（要らない面では求めない。値には効かない）
        let mut need_shape = vec![false; ns];
        for k in sag_k.iter().flatten() {
            need_shape[*k] = true;
        }
        let mut need_dn = vec![false; ns];
        for v in &dn_ks {
            for &(k, _) in v {
                need_dn[k] = true;
            }
        }
        // どのパラメータも効かない手前の面は、写像も随伴も要らない（そこより前の値は使わない）
        let k_min = (0..np)
            .map(|q| {
                let mut m = ns;
                if pre[q].d0 != [0.0; 3] {
                    m = 0;
                }
                if let Some(r) = runs[q].first() {
                    m = m.min(r.0);
                }
                if let Some(&(k, _)) = dn_ks[q].first() {
                    m = m.min(k);
                }
                if let Some(k) = sag_k[q] {
                    m = m.min(k);
                }
                m
            })
            .min()
            .unwrap_or(ns);
        let k_min = if want_b0 { 0 } else { k_min };

        // 4 本ずつ（AVX2 の f64 × 4）: 光線ごとの幾何は 1 本ずつ求めて組に詰め、随伴の逆伝播と寄与の足し込みは
        // 組で。剛体運動の寄与は、範囲 [s, e) の面を一緒に動かす分が入口の随伴の差に縮む（W は面 k の入口の随伴
        // dy/dσ_in(k)、大域）: 平行移動 a は (B[e] − B[s])·a、回転 ω は (R[e] − R[s])·ω、R[k] = X_{k−1}×B_x[k] +
        // K_{k−1}×B_k[k]。最後の面の出力は局所の y なので B[ns] = R[ns] = 0
        let mut need_b = vec![false; ns + 1];
        for v in &runs {
            for &(s, e, _, _) in v {
                need_b[s] = true;
                need_b[e] = true;
            }
        }
        let slots = |need: &[bool]| -> (Vec<usize>, usize) {
            let mut m = 0;
            let v = need
                .iter()
                .map(|&x| {
                    if x {
                        m += 1;
                        m - 1
                    } else {
                        NONE
                    }
                })
                .collect();
            (v, m)
        };
        let (slot_shape, n_shape) = slots(&need_shape);
        let (slot_dn, n_dn) = slots(&need_dn);
        let (slot_b, n_b) = slots(&need_b);
        let sp: Vec<SurfPre> = t
            .rec
            .iter()
            .enumerate()
            .map(|(k, rs)| SurfPre::new(&sf[rs.surf], &br[k].1, k.checked_sub(1).map(|p| &br[p].1)))
            .collect();
        let ctx = LaneCtx {
            sys: self,
            t,
            dz,
            ns,
            np,
            k_min,
            br: &br,
            r_first: r_first_glrs,
            n_in: &n_in,
            n_out: &n_out,
            slot_shape: &slot_shape,
            slot_dn: &slot_dn,
            slot_b: &slot_b,
            runs: &runs,
            dn_ks: &dn_ks,
            sag_k: &sag_k,
            pre: &pre,
            want_b0,
            sel,
            want_opl,
            r_obj: fr.surf[0].map(|f| f.r),
            sp: &sp,
        };
        let new_scratch = || LaneScratch {
            geo: Vec::with_capacity(ns),
            q_shape: vec![[[V4::splat(0.0); 3]; NY]; n_shape],
            q_dn: vec![[[V4::splat(0.0); 2]; NY]; n_dn],
            bw: vec![[[V4::splat(0.0); 9]; NY]; n_b],
            ob: vec![[V4::splat(0.0); 6]; if want_opl { n_b } else { 0 }],
            ogz: vec![V4::splat(0.0); if want_opl { n_shape } else { 0 }],
        };
        // 組ごとに [光線][パラメータ][NY] と、want_b0 なら [光線][NY][6] へ直接書く
        let mut out = vec![0.0; n * np * os];
        let mut b0 = vec![0.0; if want_b0 { n * NY * 6 } else { 0 }];
        let par = n >= 64 && !crate::par::sequential();
        let c = crate::par::current();
        // 組（LW 本）を BLK 個ずつの塊で並列に（文脈は塊ごとに 1 回入れる）
        const BLK: usize = 8;
        let (wo, wb) = (LW * np * os, LW * NY * 6);
        let ng = n.div_ceil(LW);
        let run = |scr: &mut LaneScratch, blk: usize, o: &mut [f64], b: &mut [f64]| {
            let g0 = blk * BLK;
            let mut oi = o.chunks_mut(wo.max(1));
            let mut bi = b.chunks_mut(wb);
            for k in 0..BLK.min(ng - g0) {
                let o = if np > 0 {
                    oi.next().unwrap_or_default()
                } else {
                    &mut [][..]
                };
                let b = if want_b0 {
                    bi.next().unwrap_or_default()
                } else {
                    &mut [][..]
                };
                lane_chunk_dispatch(&ctx, scr, (g0 + k) * LW, o, b);
            }
        };
        if np == 0 && !want_b0 {
            return Ok((out, None));
        }
        let nblk = ng.div_ceil(BLK);
        if par {
            let ob: Vec<&mut [f64]> = if np > 0 {
                out.chunks_mut(BLK * wo).collect()
            } else {
                (0..nblk).map(|_| &mut [][..]).collect()
            };
            let bb: Vec<&mut [f64]> = if want_b0 {
                b0.chunks_mut(BLK * wb).collect()
            } else {
                (0..nblk).map(|_| &mut [][..]).collect()
            };
            ob.into_par_iter()
                .zip(bb)
                .enumerate()
                .for_each_init(new_scratch, |scr, (blk, (o, b))| {
                    crate::par::with_ctx(&c, || run(scr, blk, o, b))
                });
        } else {
            let mut scr = new_scratch();
            let mut ob = out.chunks_mut(BLK * wo.max(1));
            let mut bb = b0.chunks_mut(BLK * wb);
            for blk in 0..nblk {
                let o = if np > 0 {
                    ob.next().unwrap_or_default()
                } else {
                    &mut [][..]
                };
                let b = if want_b0 {
                    bb.next().unwrap_or_default()
                } else {
                    &mut [][..]
                };
                run(&mut scr, blk, o, b);
            }
        }
        Ok((out, want_b0.then_some(b0)))
    }

    /// 最後の面（t.last）の局所座標の z = dz の平面まで、追跡の結果 t を進める。位置 xyz・大域の p・
    /// 光路長 opl（と OpticStudio の生の光路長）を書き換える。方向は変えない。記録（rec）は変えない。
    /// 平面はその面の座標系に固定（面の傾き・偏心に従い、その面の厚さには依らない）。
    /// 返り値は光線ごとの進んだ道のり（止まった光線は NaN）
    pub fn shift_end(&self, t: &mut Trace, w: usize, dz: f64) -> Result<Vec<f64>> {
        if !dz.is_finite() {
            invalid!("dz is not finite ({dz})");
        }
        let j = t.last;
        let d = &self.surfaces[j];
        let nout = if d.is_mirror() || d.is_coord_break() {
            self.index_before(j, w)
        } else {
            self.n(j)[w]
        };
        let Some(f) = self.frames().surf[j] else {
            invalid!("surface {j} is ignored");
        };
        let mut ts = Vec::with_capacity(t.rays.len());
        for (i, r) in t.rays.iter_mut().enumerate() {
            let tt = (dz - r.xyz[2]) / r.lmn[2];
            let e = add(r.xyz, scale(r.lmn, tt));
            r.xyz = [e[0], e[1], dz];
            if r.status.surf().is_some() {
                r.xyz = [f64::NAN; 3];
            }
            r.p = add(f.o, mv(&f.r, r.xyz));
            r.opl += nout * tt;
            if let Some(o) = t.opl_os.get_mut(i) {
                *o += nout * tt;
            }
            ts.push(tt);
        }
        Ok(ts)
    }

    /// dOPL/dp（[`System::opl_grad`]、最後の面の x・y を固定）を、最後の面から dz ずらした平面の x・y を固定した
    /// 微分に直す。g は opl_grad の結果（[光線][パラメータ]）。t は全面の記録つきの、ずらす前の追跡。
    /// 平面は最後の面の座標系に固定なので、剛体運動の寄与は打ち消し合い、最後の面の形と後の媒質の屈折率の分だけが残る。
    /// ピックアップで一緒に動く面の分も足す
    pub fn opl_grad_shift(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: f64,
        g: &mut [f64],
    ) -> Result<()> {
        let corr = self.grad_with_pickups(params, t.rays.len(), |p| {
            let mut c = vec![0.0; t.rays.len() * p.len()];
            self.opl_grad_shift_raw(t, w, p, dz, &mut c)?;
            Ok(c)
        })?;
        for (a, b) in g.iter_mut().zip(corr) {
            *a += b;
        }
        Ok(())
    }

    fn opl_grad_shift_raw(
        &self,
        t: &Trace,
        w: usize,
        params: &[Param],
        dz: f64,
        g: &mut [f64],
    ) -> Result<()> {
        let np = params.len();
        let Some(rl) = t.rec.last() else {
            return Ok(());
        };
        let j = t.last;
        if rl.surf != j {
            invalid!("dOPL/dp with dz needs a record of all surfaces up to the last");
        }
        if let Some(j) = self.extraordinary_entry(j) {
            notimpl!("dOPL/dp of rays through the extraordinary path of a birefringent plate (surface {j})");
        }
        let owner = self.medium_owner();
        let d = &self.surfaces[j];
        let mirror_like = d.is_mirror() || d.is_coord_break();
        let nout = if mirror_like {
            self.index_before(j, w)
        } else {
            self.n(j)[w]
        };
        let own_in = (0..j)
            .rev()
            .find(|&i| i == 0 || (!self.surfaces[i].ignore && !self.surfaces[i].is_coord_break()))
            .unwrap_or(0);
        for (q, &p) in params.iter().enumerate() {
            let pp = self.prep_param(p, w, &owner)?;
            let dn = if mirror_like { pp.dn[own_in] } else { pp.dn[j] };
            let shape = p.surface() == Some(j)
                && matches!(
                    p.kind,
                    Kind::Curv
                        | Kind::Radius
                        | Kind::Conic
                        | Kind::Asph(_)
                        | Kind::Zern(_)
                        | Kind::User(_)
                )
                && d.takes_shape_param(p.kind);
            if dn == 0.0 && !shape {
                continue;
            }
            for i in 0..t.rays.len() {
                let x = rl.xyz[i];
                let k = rl.lmn[i];
                let tt = (dz - x[2]) / k[2];
                let mut v = dn * tt;
                if shape {
                    v -= nout * k[2] * crate::fermat::shape_dz(d, p.kind, x[0], x[1]);
                }
                g[i * np + q] += v;
            }
        }
        Ok(())
    }
}
