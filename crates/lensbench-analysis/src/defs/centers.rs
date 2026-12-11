//! 面ごとの見かけの曲率中心・頂点の表: 前（物体側）から面 1〜j−1 を通して、後ろ（像側）から面 j+1〜最後の面を
//! 通して見た、面 j の曲率中心と頂点の像の位置と倍率（近軸、YZ 面）。心出し・オートコリメーション・干渉計の
//! アライメントで使う。
//!
//! 換算した傾き (y, n·u) の行列 [[A, B], [C, D]]（[`lensbench_core::report::cardinal_span`] と同じ作り）で、実際の点と
//! 見かけの点が共役（全体の B = 0）になる位置を解く。位置は展開した向き（光の進む向き）で解き、鏡の数の偶奇で
//! 面の局所 z（物理的な向き）に直す。

use lensbench_core::math::{add, mtv, mv, normalize, sub, V3};
use lensbench_core::surface::After;
use lensbench_core::system::Frame;
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::wave;
use crate::registry::{Analysis, Cx, Meta};

/// 見かけの曲率中心の表の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CentersParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Find the points with real rays of this height [mm] in the vertex plane of the reference surface (surface 1 seen from the front, the last surface seen from the back) instead of paraxially
    #[schemars(extend("x-min" = 0))]
    pub height: Option<f64>,
}

/// 見かけの点（無限遠は位置・倍率が null）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct ApparentPoint {
    /// 基準の面の頂点からの位置 [mm]（基準の面の局所 z）
    pub position: Option<f64>,
    /// バージェンス 1000 n / position [1/m]（n は見る側の媒質の屈折率。無限遠は 0）
    pub vergence: f64,
    /// 実際の点に対する見かけの点の横倍率（実光線で求めたときは null）
    pub lateral: Option<f64>,
    /// 実際の点に対する見かけの点の角倍率（見かけの光線の傾き / 実際の光線の傾き。実光線ではその光線の傾きの正接の比）
    pub angular: Option<f64>,
}

/// 面 1 つの行
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CenterRow {
    pub surface: usize,
    /// 曲率半径 [mm]（平面は null）
    pub radius: Option<f64>,
    /// 前（物体側、面 1 の頂点が基準）から見た曲率中心と頂点
    pub front_center: ApparentPoint,
    pub front_vertex: ApparentPoint,
    /// 後ろ（像側、最後の面の頂点が基準）から見た曲率中心と頂点
    pub back_center: ApparentPoint,
    pub back_vertex: ApparentPoint,
}

/// 見かけの曲率中心の表の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CentersOut {
    pub unit: String,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 波長 [µm]
    pub wavelength: f64,
    /// 前から見る基準の面（面 1）と、後ろから見る基準の面（像面の手前の最後の面）
    pub front_reference: usize,
    pub back_reference: usize,
    /// 実光線の基準の面の頂点の接平面での高さ [mm]（近軸のときは null）
    pub height: Option<f64>,
    /// 前・後ろから見る空間の屈折率（鏡が奇数枚なら後ろは負）
    pub front_index: f64,
    pub back_index: f64,
    pub surfaces: Vec<CenterRow>,
    pub warnings: Vec<String>,
}

pub(super) struct CurvatureCenters;

impl Analysis for CurvatureCenters {
    type Params = CentersParams;
    type Output = CentersOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "curvature-centers",
            about: "Apparent centres of curvature and vertices of each surface seen from the front and from the back",
            help: "For each surface, where its centre of curvature and its vertex appear when seen from the front (through the surfaces before it, measured from the vertex of surface 1) and from the back (through the surfaces after it, measured from the vertex of the last surface before the image), with the vergence 1000 n / position [1/m] and the lateral and angular magnifications of the apparent point against the actual one. Paraxial in the Y-Z plane at the chosen wavelength. Positions are along the local z of the reference surface (the physical direction, as in cardinal). The apparent centre of a flat surface is the image of a point at infinity (the focal point of the surfaces in front), infinite only when nothing is in front. Tilts, decenters and coordinate breaks are not followed (a warning says so). With --height, the points are found with real rays of that height in the vertex plane of the reference surface (where they leave the axis of the reference surface; the lateral magnification is then null), to see where a strong surface departs from the paraxial value. Used for centring, autocollimation and interferometer alignment",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &CentersParams) -> Result<CentersOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        if let Some(h) = p.height {
            if !(h.is_finite() && h > 0.0) {
                return Err(Error::Invalid(format!(
                    "height {}: the ray height must be a positive number",
                    h
                )));
            }
        }
        centers(s, w, p.height)
    }
}

/// 面 a から b（ともに無視しない面）までの換算した傾きの行列 [[A, B], [C, D]]（面 a の頂点の前 → 面 b の頂点の後）
fn matrix(s: &System, a: usize, b: usize, w: usize) -> [f64; 4] {
    let n0 = s.index_before(a, w);
    let n1 = s.index_before(b + 1, w);
    let (ya, ua) = s.ptrace_from(a, 1.0, 0.0, w, Some(b));
    let (yb, ub) = s.ptrace_from(a, 0.0, 1.0, w, Some(b));
    [ya[b], yb[b] / n0, n1 * ua[b], n1 * ub[b] / n0]
}

/// 面 a から面 b の頂点までの局所 z の差（間の無視しない面の厚さの和。共軸のとき）
fn offset(s: &System, a: usize, b: usize) -> f64 {
    (a..b)
        .filter(|&k| !s.surfaces[k].ignore)
        .map(|k| s.surfaces[k].t)
        .sum()
}

/// 面 1..k（k を含む）の鏡の数の偶奇（+1 か −1）
fn parity(s: &System, k: usize) -> f64 {
    s.surfaces[1..=k]
        .iter()
        .filter(|d| !d.ignore && d.is_mirror())
        .fold(1.0, |a, _| -a)
}

fn point(pos: f64, n: f64, lateral: f64, angular: f64) -> ApparentPoint {
    let fin = pos.is_finite();
    ApparentPoint {
        position: fin.then_some(pos),
        vergence: if fin && pos != 0.0 {
            1000.0 * n / pos
        } else {
            0.0
        },
        lateral: (fin && lateral.is_finite()).then_some(lateral),
        angular: (fin && angular.is_finite()).then_some(angular),
    }
}

/// 大域の点・向きを面の局所座標へ
fn local(f: &Frame, p: V3, k: V3) -> (V3, V3) {
    (mtv(&f.r, sub(p, f.o)), mtv(&f.r, k))
}

/// 1 変数の根 g(x) = 0 を割線法で（x0・x1 から）。収まらなければ None
fn secant(mut x0: f64, mut x1: f64, g: impl Fn(f64) -> Option<f64>) -> Option<f64> {
    let mut g0 = g(x0)?;
    for _ in 0..60 {
        let g1 = g(x1)?;
        if g1 == 0.0 || (x1 - x0).abs() <= 1e-15 * x1.abs().max(1e-300) {
            return Some(x1);
        }
        if g1 == g0 {
            return None;
        }
        let x2 = x1 - g1 * (x1 - x0) / (g1 - g0);
        if !x2.is_finite() {
            return None;
        }
        (x0, g0, x1) = (x1, g1, x2);
    }
    None
}

/// 実光線で見かけの点を求める道具（波長 w、基準の面での光線の高さ h）
struct Real<'a> {
    s: &'a System,
    w: usize,
    h: f64,
}

impl Real<'_> {
    fn frame(&self, k: usize) -> Result<Frame> {
        self.s.frames().surf[k]
            .ok_or_else(|| Error::Invalid(format!("surface {k} has no position")))
    }

    /// 1 本の光線（大域の p・k）を面 from から to まで追う。止まれば None
    fn trace(&self, from: usize, to: usize, p: V3, k: V3) -> Result<Option<(V3, V3)>> {
        let o = &self.s.trace_from(from, to, &[p], &[k], self.w)?[0];
        Ok(o.status.is_ok().then_some((o.p, o.k)))
    }

    /// 前から: 面 first の頂点の接平面で高さ h、傾き u の光線を面 prev まで追い、面 j の局所の点 (0, 0, zp)（無限遠は
    /// 軸と平行）を通る u を解く。見かけの位置は −h/u（面 first の頂点から）。角倍率は u / 面 j の前の傾き。
    /// guess は近軸の位置
    fn front(
        &self,
        first: usize,
        prev: usize,
        j: usize,
        zp: f64,
        guess: f64,
    ) -> Result<Option<(f64, f64)>> {
        let (f0, fj) = (self.frame(first)?, self.frame(j)?);
        let start = add(f0.o, mv(&f0.r, [0.0, self.h, 0.0]));
        let ray = |u: f64| -> Option<(V3, V3)> {
            let k = mv(&f0.r, normalize([0.0, u, 1.0]));
            let (p, k) = self.trace(first, prev, start, k).ok()??;
            Some(local(&fj, p, k))
        };
        let g = |u: f64| -> Option<f64> {
            let (p, k) = ray(u)?;
            Some(if zp.is_finite() {
                p[1] + (zp - p[2]) * k[1] / k[2]
            } else {
                k[1] / k[2]
            })
        };
        // 平面の中心（無限遠）は、軸に沿う光線が面 j の軸に沿って届くときだけ軸の上に見える（傾けた平面は null）
        if !zp.is_finite() {
            let axial = self
                .trace(first, prev, f0.o, mv(&f0.r, [0.0, 0.0, 1.0]))?
                .map(|(p, k)| local(&fj, p, k));
            if axial.is_none_or(|(p, k)| (k[1] / k[2]).abs() > 1e-9 || p[1].abs() > 1e-9) {
                return Ok(None);
            }
        }
        let u0 = if guess.is_finite() && guess != 0.0 {
            -self.h / guess
        } else {
            0.0
        };
        let u1 = u0 + (1e-3 * u0.abs()).max(1e-7);
        let Some(u) = secant(u0, u1, g) else {
            return Ok(None);
        };
        let Some((_, k)) = ray(u) else {
            return Ok(None);
        };
        let pos = if u == 0.0 { f64::INFINITY } else { -self.h / u };
        Ok(Some((pos, u / (k[1] / k[2].abs()))))
    }

    /// 後ろから: 面 j の局所の点 (0, 0, zp) から傾き v（無限遠は軸からの高さ v の平行な光線）で出て、面 next から
    /// last まで追った光線が面 last の頂点の接平面で高さ h になる v を解く。見かけの位置は出た光線が面 last の軸と交わる所（面 last の
    /// 局所 z）。角倍率は出た光線の傾き / v。q は面 j の後の光の向き（局所 z に対して ±1）
    fn back(
        &self,
        j: usize,
        next: usize,
        last: usize,
        zp: f64,
        q: f64,
    ) -> Result<Option<(f64, f64)>> {
        let (fj, fl) = (self.frame(j)?, self.frame(last)?);
        let ray = |v: f64| -> Option<(V3, V3)> {
            let (p, k) = if zp.is_finite() {
                ([0.0, 0.0, zp], normalize([0.0, v * q, q]))
            } else {
                ([0.0, v, 0.0], [0.0, 0.0, q])
            };
            let (p, k) = self
                .trace(next, last, add(fj.o, mv(&fj.r, p)), mv(&fj.r, k))
                .ok()??;
            Some(local(&fl, p, k))
        };
        let g = |v: f64| ray(v).map(|(p, k)| p[1] - p[2] * k[1] / k[2] - self.h);
        // 平面の中心（無限遠）は、面 j の軸に沿う光線が面 last の軸に沿って出るときだけ軸の上に見える
        if !zp.is_finite()
            && ray(0.0).is_none_or(|(p, k)| (k[1] / k[2]).abs() > 1e-9 || p[1].abs() > 1e-9)
        {
            return Ok(None);
        }
        // 高さは v にほぼ比例するので、小さな v の傾きから始める
        let e = 1e-6;
        let Some(ye) = ray(e).map(|(p, k)| p[1] - p[2] * k[1] / k[2]) else {
            return Ok(None);
        };
        if ye == 0.0 {
            return Ok(None);
        }
        let v0 = self.h * e / ye;
        let Some(v) = secant(v0, v0 * (1.0 + 1e-3), g) else {
            return Ok(None);
        };
        let Some((p, k)) = ray(v) else {
            return Ok(None);
        };
        let pos = if k[1] == 0.0 {
            f64::INFINITY
        } else {
            p[2] - p[1] * k[2] / k[1]
        };
        let ang = if zp.is_finite() {
            (k[1] / k[2].abs()) / v
        } else {
            f64::NAN
        };
        Ok(Some((pos, ang)))
    }
}

/// 波長 w（0 始まり）の表。height は実光線の基準の面での高さ（None は近軸）
pub(super) fn centers(s: &System, w: usize, height: Option<f64>) -> Result<CentersOut> {
    let img = s.image();
    let real: Vec<usize> = (1..img)
        .filter(|&j| !s.surfaces[j].ignore && !s.surfaces[j].is_coord_break())
        .collect();
    let (Some(&first), Some(&last)) = (real.first(), real.last()) else {
        return Err(Error::Invalid(
            "no surface between the object and the image".into(),
        ));
    };
    let n0 = s.index_before(first, w);
    let n_l = s.index_before(img, w);
    let sgn_l = parity(s, last);
    let mut warnings = Vec::new();
    // 実光線は面の置き方（傾き・偏心）のまま追う
    if height.is_none()
        && (1..img).any(|k| {
            let d = &s.surfaces[k];
            !d.ignore
                && ((d.is_coord_break() && d.cb().iter().any(|&v| v != 0.0))
                    || d.before.is_some()
                    || !matches!(d.after, After::None | After::Reverse))
        })
    {
        warnings.push(
            "tilts, decenters and coordinate breaks are not followed: the table is paraxial along each surface's local axis"
                .into(),
        );
    }
    let mut rows = Vec::new();
    for (i, &j) in real.iter().enumerate() {
        let c = s.surfaces[j].c;
        let radius = (c != 0.0).then(|| 1.0 / c);
        let zc = if c != 0.0 { 1.0 / c } else { f64::INFINITY };
        // 前から: 実際の点は面 j の前の媒質、面 first..=prev を通して物体空間へ
        let front = |zp: f64| -> ApparentPoint {
            if i == 0 {
                return point(zp, n0, 1.0, 1.0);
            }
            let prev = real[i - 1];
            let [a, b, cc, d] = matrix(s, first, prev, w);
            let n1 = s.index_before(j, w);
            let pj = parity(s, prev);
            // 面 prev の頂点からの位置（展開した向き）
            let zu = pj * (zp + offset(s, prev, j));
            if !zu.is_finite() {
                return point(n0 * d / cc, n0, f64::NAN, f64::NAN);
            }
            let (num, den) = (b + d * zu / n1, a + cc * zu / n1);
            let pos = n0 * num / den;
            let dt = d - cc * pos / n0;
            point(pos, n0, 1.0 / den, n1 / (n0 * dt))
        };
        // 後ろから: 実際の点は面 j の後の媒質、面 next..=last を通して像空間へ
        let back = |zp: f64| -> ApparentPoint {
            if i + 1 == real.len() {
                return point(zp, n_l, 1.0, 1.0);
            }
            let next = real[i + 1];
            let [a, b, cc, d] = matrix(s, next, last, w);
            let nj = s.index_before(next, w);
            let q = parity(s, j);
            let zu = q * (zp - offset(s, j, next));
            if !zu.is_finite() {
                return point(sgn_l * -n_l * a / cc, n_l, f64::NAN, f64::NAN);
            }
            let dt = d - cc * zu / nj;
            let su = -n_l * (b - a * zu / nj) / dt;
            point(sgn_l * su, n_l, a + cc * su / n_l, nj * dt / n_l)
        };
        let mut row = CenterRow {
            surface: j,
            radius,
            front_center: front(zc),
            front_vertex: front(0.0),
            back_center: back(zc),
            back_vertex: back(0.0),
        };
        if let Some(h) = height {
            let r = Real { s, w, h };
            let mut fail = false;
            if i > 0 {
                let prev = real[i - 1];
                for (zp, pt) in [(zc, &mut row.front_center), (0.0, &mut row.front_vertex)] {
                    let guess = pt.position.unwrap_or(f64::INFINITY);
                    match r.front(first, prev, j, zp, guess)? {
                        Some((pos, ang)) => *pt = point(pos, n0, f64::NAN, ang),
                        None => {
                            *pt = point(f64::NAN, n0, f64::NAN, f64::NAN);
                            fail = true;
                        }
                    }
                }
            }
            if i + 1 < real.len() {
                let next = real[i + 1];
                let q = parity(s, j);
                for (zp, pt) in [(zc, &mut row.back_center), (0.0, &mut row.back_vertex)] {
                    match r.back(j, next, last, zp, q)? {
                        Some((pos, ang)) => *pt = point(pos, n_l, f64::NAN, ang),
                        None => {
                            *pt = point(f64::NAN, n_l, f64::NAN, f64::NAN);
                            fail = true;
                        }
                    }
                }
            }
            if fail {
                warnings.push(format!(
                    "surface {}: no real ray of height {} mm finds an apparent point (the ray misses a surface, is totally reflected or does not converge, or the surface is flat and tilted against the beam); its position is null",
                    j,
                    h
                ));
            }
        }
        rows.push(row);
    }
    Ok(CentersOut {
        unit: "mm".into(),
        wave: w + 1,
        wavelength: s.wavelengths[w],
        front_reference: first,
        back_reference: last,
        height,
        front_index: n0,
        back_index: sgn_l * n_l,
        surfaces: rows,
        warnings,
    })
}
