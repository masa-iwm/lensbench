//! 実光線の追跡の部品（屈折・回折・Fresnel の光路長・理想レンズ・光線の状態と記録）。偏光の面ごとの処理は
//! trace/pol.rs、開口の判定は trace/aperture.rs、面の形・交点・法線は [`crate::shape`]、面の働きは [`crate::action`]。
//! 追跡のカーネル本体は [`crate::batch`]（1 本ずつとまとめ追跡を 1 つのジェネリックな実装で）。

#[doc(hidden)]
pub mod aperture;
#[doc(hidden)]
pub mod pol;
#[doc(hidden)]
pub mod uniaxial;

#[doc(hidden)]
pub use aperture::{aperture_margin, aperture_out};
pub use pol::{apply_jones, CryKind, PolKind, PolSurf, UserJones};
pub(crate) use pol::{cmv, pol_step, rotate_min, CryState, CNAN3, CV3};

use crate::math::*;

pub use crate::shape::{powi, sag, sag_toroidal};

/// 光線の追跡が止まったか・その理由
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RayStatus {
    /// 最後の面まで届いた（けられたかは [`RayOut::vig`]）
    #[default]
    Ok,
    /// 面 surf に当たらなかった（交点がない・面の定義域の外・媒質の外・数値が有限でない）
    Missed { surf: usize },
    /// 面 surf で全反射した
    Tir { surf: usize },
    /// 面 surf の回折次数が伝わらない（回折の後の向きが無い）
    Evanescent { surf: usize },
    /// 光線のエイミング（瞳座標・絞りの点を通る光線の解き）に失敗した。stop は絞りの面
    AimFailed { stop: usize },
}

impl RayStatus {
    /// 最後の面まで届いた
    #[inline]
    pub fn is_ok(self) -> bool {
        self == RayStatus::Ok
    }
    /// 止まった面（エイミングの失敗は絞りの面）。届いたなら None
    #[inline]
    pub fn surf(self) -> Option<usize> {
        match self {
            RayStatus::Ok => None,
            RayStatus::Missed { surf }
            | RayStatus::Tir { surf }
            | RayStatus::Evanescent { surf } => Some(surf),
            RayStatus::AimFailed { stop } => Some(stop),
        }
    }
    /// 数で表した止まった面（届いたなら 0）。Python・JSON の `err` の欄（前の約束と同じ数）
    #[inline]
    pub fn code(self) -> usize {
        self.surf().unwrap_or(0)
    }
    /// 誤りの文に入れる理由（英語、訳は lensbench-lang の lang/ja.tsv）
    pub fn why(self) -> &'static str {
        match self {
            RayStatus::Ok => "ok",
            RayStatus::Missed { .. } => "missed",
            RayStatus::Tir { .. } => "total reflection",
            RayStatus::Evanescent { .. } => "evanescent diffraction order",
            RayStatus::AimFailed { .. } => "ray aiming failed",
        }
    }
    /// 理由の名前（"ok"・"missed"・"tir"・"evanescent"・"aim_failed"）
    pub fn name(self) -> &'static str {
        match self {
            RayStatus::Ok => "ok",
            RayStatus::Missed { .. } => "missed",
            RayStatus::Tir { .. } => "tir",
            RayStatus::Evanescent { .. } => "evanescent",
            RayStatus::AimFailed { .. } => "aim_failed",
        }
    }
}

/// 追跡した光線の本数を、届いたか・止まった理由で数えたもの（解析の結果で、何本がなぜ除かれたかを示す）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct RayCounts {
    /// 追跡した本数
    pub total: usize,
    /// 最後の面まで届き、けられなかった本数
    pub ok: usize,
    /// 面の開口でけられた本数
    pub vignetted: usize,
    /// 面に当たらなかった本数（[`RayStatus::Missed`]）
    pub missed: usize,
    /// 全反射した本数（[`RayStatus::Tir`]）
    pub tir: usize,
    /// 回折次数が伝わらなかった本数（[`RayStatus::Evanescent`]）
    pub evanescent: usize,
    /// エイミングに失敗した本数（[`RayStatus::AimFailed`]）
    pub aim_failed: usize,
}

impl RayCounts {
    /// 1 本を数える（vig はけられた面、0 ならけられていない）
    pub fn add(&mut self, st: RayStatus, vig: usize) {
        self.total += 1;
        match st {
            RayStatus::Ok if vig == 0 => self.ok += 1,
            RayStatus::Ok => self.vignetted += 1,
            RayStatus::Missed { .. } => self.missed += 1,
            RayStatus::Tir { .. } => self.tir += 1,
            RayStatus::Evanescent { .. } => self.evanescent += 1,
            RayStatus::AimFailed { .. } => self.aim_failed += 1,
        }
    }

    /// 本数を足し合わせる
    pub fn merge(&mut self, o: &RayCounts) {
        self.total += o.total;
        self.ok += o.ok;
        self.vignetted += o.vignetted;
        self.missed += o.missed;
        self.tir += o.tir;
        self.evanescent += o.evanescent;
        self.aim_failed += o.aim_failed;
    }

    /// 除かれた本数（届かなかった・けられた）
    pub fn lost(&self) -> usize {
        self.total - self.ok
    }
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct RayOut {
    /// 最後の面の局所座標での位置・方向（方向は物理的な向き）
    pub xyz: V3,
    pub lmn: V3,
    /// 幾何的な光路長（理想レンズの位相を含まない）
    pub opl: f64,
    /// 追跡が止まったか・その理由。止まった光線の位置・方向・光路長・記録は NaN
    pub status: RayStatus,
    /// けられた面（0 = けられていない）。けられても追跡は続く
    pub vig: usize,
    /// 大域の位置・方向
    pub p: V3,
    pub k: V3,
    /// 理想レンズの位相（OPD に足す）
    pub lens_opd: f64,
}

/// 面ごとの記録（追跡の内側で 1 本ずつ書く。結果は [`crate::system::RecSurf`] に並べ替える）
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct RecEntry {
    pub surf: usize,
    pub xyz: V3,
    pub lmn: V3,
    pub opl: f64,
    pub p: V3,
}

/// 交点のニュートン法を止める刻みの大きさ: [`crate::tol::NEWTON_STEP_MIN`] か、距離 s・矢高 z の丸め（8 ulp）の大きい方。
/// 矢高が数十 mm の大きな面では q[2] − z の丸めが下限を超え、収束しても 60 反復まで回っていた
#[inline(always)]
pub(crate) fn newton_tol(s: f64, z: f64) -> f64 {
    (8.0 * f64::EPSILON * (s.abs() + z.abs())).max(crate::tol::NEWTON_STEP_MIN)
}

/// 交点のニュートン法の最後の刻み ds（距離 s・矢高 z）で求まったか: 止める刻み [`newton_tol`] に届いたか、
/// [`crate::tol::NEWTON_ACCEPT`] 以下で、
/// 距離に比べて十分小さい（[`crate::tol::NEWTON_STEP_REL`]）か。NaN は求まらない
#[inline(always)]
pub(crate) fn newton_done(ds: f64, s: f64, z: f64) -> bool {
    let ds = ds.abs();
    ds <= newton_tol(s, z).max(crate::tol::NEWTON_ACCEPT)
        && ds <= crate::tol::NEWTON_STEP_REL * (1.0 + s.abs())
}

/// 追跡の内側で面ごとの記録を受け取る（k は無視しない面の通し番号）
pub(crate) trait RecSink {
    fn put(&mut self, k: usize, e: RecEntry);
    /// 通し番号 k の記録を受け取るか（受け取らない面は記録の値を作らない。既定は全面）
    #[inline(always)]
    fn wants(&self, _k: usize) -> bool {
        true
    }
}

impl RecSink for Vec<RecEntry> {
    #[inline(always)]
    fn put(&mut self, k: usize, e: RecEntry) {
        self[k] = e;
    }
}

impl RecEntry {
    pub const NAN: RecEntry = RecEntry {
        surf: 0,
        xyz: NAN3,
        lmn: NAN3,
        opl: f64::NAN,
        p: NAN3,
    };
}

/// 方向 k を単位法線 nv の面で屈折する（屈折率 n1 → n2、mirror なら反射）。全反射なら None
#[inline]
#[doc(hidden)]
pub fn bend(k: V3, nv: V3, n1: f64, n2: f64, mirror: bool) -> Option<V3> {
    let cosi = dot(k, nv);
    if mirror {
        return Some(sub(k, scale(nv, 2.0 * cosi)));
    }
    if n1 == n2 {
        return Some(k);
    }
    let mu = n1 / n2;
    let disc = 1.0 - mu * mu * (1.0 - cosi * cosi);
    if !(disc >= 0.0) {
        return None;
    }
    Some(add(
        scale(k, mu),
        scale(nv, cosi.signum() * disc.sqrt() - mu * cosi),
    ))
}

/// [`fresnel_opl`] の積分の Gauss–Kronrod 15 点（G7・K15）: [-1, 1] の 0 以上の節点と K15 の重み
/// （0 は最後）。G7 の節点は奇数番目
const GK_X: [f64; 8] = [
    0.9914553711208126,
    0.9491079123427585,
    0.8648644233597691,
    0.7415311855993945,
    0.5860872354676911,
    0.4058451513773972,
    0.20778495500789848,
    0.0,
];
const GK_WK: [f64; 8] = [
    0.022935322010529224,
    0.06309209262997856,
    0.10479001032225019,
    0.14065325971552592,
    0.1690047266392679,
    0.19035057806478542,
    0.20443294007529889,
    0.20948214108472782,
];
/// G7 の重み（GK_X の 1・3・5・7 番目の節点）
const GK_WG: [f64; 4] = [
    0.1294849661688697,
    0.27970539148927664,
    0.3818300505051189,
    0.4179591836734694,
];

/// 始めに試す Gauss–Kronrod 7 点（G3・K7）: 0 以上の節点と K7 の重み（0 は最後）。G3 の節点は 1 番目と 0
const GK7_X: [f64; 4] = [
    0.9604912687080203,
    0.7745966692414834,
    0.43424374934680254,
    0.0,
];
const GK7_WK: [f64; 4] = [
    0.10465622602646726,
    0.26848808986833345,
    0.40139741477596225,
    0.45091653865847414,
];
/// G3 の重み（±0.7746…、0）
const GK7_WG: [f64; 2] = [5.0 / 9.0, 8.0 / 9.0];

/// [`fresnel_opl`] の積分の許す誤差 [mm]（線分の長さ 1 mm あたり。半分に分けた区間には長さの割合で）
const FRESNEL_TOL: f64 = 1e-14;
/// [`fresnel_opl`] の区間を半分に分ける深さの上限（2^12 区間）
const FRESNEL_DEPTH: u32 = 12;

/// Fresnel・Cylinder Fresnel の面の光路長の足し分。基準点 a から交点 b への線分上の
/// ∫ (n2 k2 − n1 k1)·dr（k1 は入射の方向で一定、k2 は線分上の各点の傾きでの屈折の方向）。
/// 平面の上の段差の高さを位相に置き換えたもので、OpticStudio 26.1 と一致する（合成系 F1・C1 で 1e-10。
/// 基準点は同じ視野・波長の主光線の交点）。途中で全反射すれば None。
/// 積分は Gauss–Kronrod 15 点（G7 との差が許す誤差を超える区間だけ半分に分ける）。被積分関数は滑らかなので、
/// ふつうは線分全体の 15 点で足りる
#[doc(hidden)]
pub fn fresnel_opl(
    fb: &crate::action::FresnelBend,
    mirror: bool,
    k1: V3,
    n1: f64,
    n2: f64,
    a: [f64; 2],
    b: [f64; 2],
) -> Option<f64> {
    let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
    if ux == 0.0 && uy == 0.0 {
        return Some(0.0);
    }
    // 線分上の位置 f（0..1）での被積分関数（線分の長さを掛けた形）
    let g = |f: f64| -> Option<f64> {
        let (x, y) = (a[0] + ux * f, a[1] + uy * f);
        let nv = normalize(fb.normal(x, y));
        let k2 = bend(k1, nv, n1, n2, mirror)?;
        Some((n2 * k2[0] - n1 * k1[0]) * ux + (n2 * k2[1] - n1 * k1[1]) * uy)
    };
    let tol = FRESNEL_TOL * (ux.hypot(uy)).max(1.0);
    // 線分全体の 7 点で足りればそれで（ゆるい形の面のふつうの場合）、足りなければ 15 点から分けていく
    let t = match gk7(&g)? {
        (k, e) if e <= tol => k,
        _ => gk_adapt(&g, 0.0, 1.0, tol, FRESNEL_DEPTH)?,
    };
    t.is_finite().then_some(t)
}

/// [0, 1] の ∫ g を Gauss–Kronrod 7 点で: (K7, |K7 − G3|)
fn gk7(g: &impl Fn(f64) -> Option<f64>) -> Option<(f64, f64)> {
    let fc = g(0.5)?;
    let mut k = GK7_WK[3] * fc;
    let mut gs = GK7_WG[1] * fc;
    for i in 0..3 {
        let d = 0.5 * GK7_X[i];
        let s = g(0.5 - d)? + g(0.5 + d)?;
        k += GK7_WK[i] * s;
        if i == 1 {
            gs += GK7_WG[0] * s;
        }
    }
    let (k, gs) = (0.5 * k, 0.5 * gs);
    Some((k, (k - gs).abs()))
}

/// [lo, hi] の ∫ g を Gauss–Kronrod 15 点で。K15 と G7 の差が tol を超えれば半分に分ける（深さ depth まで）
fn gk_adapt(
    g: &impl Fn(f64) -> Option<f64>,
    lo: f64,
    hi: f64,
    tol: f64,
    depth: u32,
) -> Option<f64> {
    let (c, h) = (0.5 * (lo + hi), 0.5 * (hi - lo));
    let fc = g(c)?;
    let mut k = GK_WK[7] * fc;
    let mut gs = GK_WG[3] * fc;
    for i in 0..7 {
        let d = h * GK_X[i];
        let s = g(c - d)? + g(c + d)?;
        k += GK_WK[i] * s;
        if i % 2 == 1 {
            gs += GK_WG[i / 2] * s;
        }
    }
    let (k, gs) = (k * h, gs * h);
    if (k - gs).abs() <= tol || depth == 0 {
        return Some(k);
    }
    Some(gk_adapt(g, lo, c, 0.5 * tol, depth - 1)? + gk_adapt(g, c, hi, 0.5 * tol, depth - 1)?)
}

/// 回折面（Binary 2）の方向の変化: 屈折の後の方向 k（屈折率 n）の接線成分に、位相の勾配 g = (λ/2π)∇Φ の
/// 接平面への射影を足す（n′k′_t = n k_t + g_t）。法線成分は向きを保って長さを合わせる。エバネッセントなら None
#[inline]
pub(crate) fn diffract(k: V3, nv: V3, n: f64, g: [f64; 2]) -> Option<V3> {
    let gv = [g[0], g[1], 0.0];
    let gt = sub(gv, scale(nv, dot(gv, nv)));
    let m = add(scale(k, n), gt);
    let mn = dot(k, nv);
    let tv = sub(m, scale(nv, dot(m, nv)));
    let q = n * n - dot(tv, tv);
    if !(q >= 0.0) {
        return None;
    }
    Some(scale(add(tv, scale(nv, mn.signum() * q.sqrt())), 1.0 / n))
}

const NAN3: V3 = [f64::NAN; 3];

/// 点 a から原点までと点 r までの道のりの差 |a| − |a − r|。a が遠いと 2 つの長さの引き算は桁落ちする（|a| = 1e11 mm で
/// 約 1e-5 mm）ので、引かない形で求める
#[inline(always)]
pub(crate) fn path_diff(a: V3, r: V3) -> f64 {
    let s = norm(a) + norm(sub(a, r));
    if s == 0.0 {
        return 0.0;
    }
    (2.0 * dot(a, r) - dot(r, r)) / s
}

/// 理想レンズ（焦点距離 f の薄肉、z = 0 面）: 新しい方向と OPD 用の位相
#[doc(hidden)]
#[inline(always)]
pub fn paraxial(f: f64, pl: V3, kl: V3, z_obj: f64) -> (V3, f64) {
    let sz = kl[2].signum();
    let t = [kl[0] / kl[2].abs(), kl[1] / kl[2].abs()];
    let r = [pl[0], pl[1]];
    let t2 = [t[0] - r[0] / f, t[1] - r[1] / f];
    let nn = (1.0 + t2[0] * t2[0] + t2[1] * t2[1]).sqrt();
    let k2 = [t2[0] / nn, t2[1] / nn, sz / nn];
    let rr = [r[0], r[1], 0.0];
    if crate::tol::infinite_dist(z_obj) {
        let ff = [f * t[0], f * t[1], f];
        // 入ってくる平行光の面内の位相は実際の方向の k·r（光が −z へ進むときも x・y の成分はそのまま）
        let kin = [kl[0], kl[1], kl[2].abs()];
        // 像点 ff までの道のりの符号だけが f の符号で変わる（凹では ff から出る）。入ってくる側の位相は変わらない
        return (k2, f.signum() * path_diff(ff, rr) - dot(kin, rr));
    }
    let p = [r[0] + t[0] * z_obj, r[1] + t[1] * z_obj, z_obj];
    let zi = 1.0 / (1.0 / f + 1.0 / z_obj);
    // 物点側の道のりの、原点を通る光線との差
    let d_in = (-z_obj).signum() * path_diff(p, rr);
    if crate::tol::infinite_dist(zi) {
        // 物体が前側焦点にある（出ていく光は平行光）: 平行光の波面までの道のり C − k2·r を一定にする
        return (k2, d_in + dot(k2, rr));
    }
    let pi = [p[0] * (zi / z_obj), p[1] * (zi / z_obj), zi];
    (k2, d_in + zi.signum() * path_diff(pi, rr))
}
