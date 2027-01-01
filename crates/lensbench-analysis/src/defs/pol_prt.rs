//! 1 本の光線の偏光追跡の面ごとの表（OpticStudio の Polarization Ray Trace）
//!
//! 光線の道は順次の追跡（面ごとの記録）、電場は面ごとに前の面の後の電場を局所座標へ移し、媒質の内部透過率と伝搬の
//! 位相 exp(−i k n τ) をかけ、境界の s・p の係数（偏光追跡と同じ [`Iface`]）をかけて進める。s・p の向きは
//! OpticStudio の約束（S = 法線 × 入射の向き、P = 向き × S、法線は z が負の向き）。

use lensbench_core::coating::{media_keys, Coatings, Iface, C64};
use lensbench_core::math::*;
use lensbench_core::system::{PolBasis, PolIn, TraceOpts};
use lensbench_core::trace::PolKind;
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::pol::{ellipse, wave_one, PolInput, PolUsed};
use crate::registry::{Analysis, Cx, Meta};

/// 無限遠の物体の最初の道のりは面 1 の頂点の面から測る。向きの z 成分がこれ以下の光線（視野 90°）はその面と交わらないので、
/// 光線の上で頂点に最も近い点から測る
const ALONG: f64 = 1e-12;

/// 偏光の追跡の表の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PolRayTraceParams {
    /// Normalized field x coordinate
    pub hx: f64,
    /// Normalized field y coordinate
    pub hy: f64,
    /// Normalized pupil x coordinate
    pub px: f64,
    /// Normalized pupil y coordinate
    pub py: f64,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    #[schemars(extend("x-min" = 1))]
    pub wave: Option<usize>,
    /// Positions and vectors in global coordinates (relative to the global reference surface) instead of each surface's local coordinates
    pub global: bool,
    #[serde(flatten)]
    pub pol: PolInput,
}

impl Default for PolRayTraceParams {
    fn default() -> Self {
        PolRayTraceParams {
            hx: 0.0,
            hy: 0.0,
            px: 0.0,
            py: 0.0,
            wave: None,
            global: false,
            pol: PolInput::default(),
        }
    }
}

/// 複素数（実部, 虚部）
type Cx2 = [f64; 2];

/// 1 つの面の表
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PrtSurface {
    pub surface: usize,
    /// 面の前の媒質
    pub medium: String,
    /// 前の面（面 1 は無限遠の物体なら面 1 の z = 0 の面、その面と交わらない視野 90° は頂点に最も近い点、ほかは物点）からの道のり [mm]
    pub tau: f64,
    /// 媒質の強度の吸収係数 [1/mm]
    pub alpha: f64,
    /// 内部透過率（強度）exp(−α τ)
    pub internal_t: f64,
    /// 伝搬の位相 exp(−i 2π n τ / λ)
    pub phase_factor: Cx2,
    /// 交点
    pub xyz: [f64; 3],
    /// 入射の向き
    pub k_in: [f64; 3],
    /// 入射角・出射角の cos
    pub cos_in: f64,
    pub cos_out: f64,
    /// 出射の向き
    pub k_out: [f64; 3],
    /// 法線（z が負の向き）
    pub normal: [f64; 3],
    /// 入射の S・P の向き
    pub s: [f64; 3],
    pub p: [f64; 3],
    /// 境界の前の電場（x, y, z）と s・p 成分、強度
    pub e_before: [Cx2; 3],
    pub e_before_sp: [Cx2; 2],
    pub i_before: f64,
    /// 膜の名前（膜なしの境界・境界でない面は null）
    pub coating: Option<String>,
    /// 強度の反射率・透過率・吸収（s, p）
    pub r: [f64; 2],
    pub t: [f64; 2],
    pub a: [f64; 2],
    /// 透過の二色性 |Ts − Tp| / (Ts + Tp)
    pub diattenuation: f64,
    /// 膜の解析の約束の振幅（s, p。位相の基準は膜の入射側の面）
    pub field_r: [Cx2; 2],
    pub field_t: [Cx2; 2],
    /// 偏光追跡でかける振幅（s, p。膜の層の位相を含む）
    pub ray_r: [Cx2; 2],
    pub ray_t: [Cx2; 2],
    /// 境界の後の電場の s・p 成分と強度
    pub e_after_sp: [Cx2; 2],
    pub i_after: f64,
    /// 出射の S・P の向き
    pub s_out: [f64; 3],
    pub p_out: [f64; 3],
    /// 境界の後の電場（x, y, z）
    pub e_after: [Cx2; 3],
    /// x・y の位相の差 [deg]、x・y の偏光の楕円の長軸・短軸の半径と向き [deg]（0〜180）
    pub phase_xy: f64,
    pub major: f64,
    pub minor: f64,
    pub angle: f64,
}

/// 偏光の追跡の表の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PolRayTraceOut {
    /// 波長 [µm]
    pub wavelength: f64,
    pub hx: f64,
    pub hy: f64,
    pub px: f64,
    pub py: f64,
    /// 座標が大域（global）か
    pub global: bool,
    pub surfaces: Vec<PrtSurface>,
    /// 像面での強度（入射の |J|² = 1 に対する比）
    pub total: f64,
    /// 使った入射の偏光
    pub input: PolUsed,
    pub warnings: Vec<String>,
}

fn c2(z: C64) -> Cx2 {
    [z.re, z.im]
}
fn cv2(e: [C64; 3]) -> [Cx2; 3] {
    e.map(c2)
}
fn cdot(e: [C64; 3], v: V3) -> C64 {
    e[0] * v[0] + e[1] * v[1] + e[2] * v[2]
}
fn comb(a: C64, u: V3, b: C64, v: V3) -> [C64; 3] {
    [0, 1, 2].map(|i| a * u[i] + b * v[i])
}
/// 回転 r（大域 = r · 局所）の転置をかける
fn mtv(r: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|c| r[0][c] * v[0] + r[1][c] * v[1] + r[2][c] * v[2])
}
fn mv(r: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|i| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2])
}
fn cmtv(r: &M3, e: [C64; 3]) -> [C64; 3] {
    [0, 1, 2].map(|c| e[0] * r[0][c] + e[1] * r[1][c] + e[2] * r[2][c])
}
fn cmv(r: &M3, e: [C64; 3]) -> [C64; 3] {
    [0, 1, 2].map(|i| e[0] * r[i][0] + e[1] * r[i][1] + e[2] * r[i][2])
}
fn isum(e: &[C64]) -> f64 {
    e.iter().map(|c| c.norm_sqr()).sum()
}

pub(super) struct PolRayTrace;

impl Analysis for PolRayTrace {
    type Params = PolRayTraceParams;
    type Output = PolRayTraceOut;

    fn meta(&self) -> Meta {
        Meta {
            name: "pol-ray-trace",
            about: "Polarization ray trace: the field, s and p vectors and coating coefficients of one ray at each surface",
            help: "Polarization ray trace of one ray (normalized field hx, hy and pupil px, py) for an input polarization (the system's, or jx, jy, phase_x and phase_y; y if the system is unpolarized), surface by surface (OpticStudio's Polarization Ray Trace): the path length, internal transmittance and propagation phase factor exp(−i 2π n τ / λ) from the previous surface, the intersection, directions, normal (the z component negative) and s and p vectors (S = normal × incident direction, P = direction × S), the electric field before and after the boundary in x, y, z and in s and p, the intensity reflection, transmission and absorption, the amplitude coefficients both as in the coating analysis (field_r, field_t) and as applied by the polarization trace (ray_r, ray_t, with the layer phases), and the polarization ellipse of the x and y components. Coordinates are local to each surface unless global. The coatings are the system's. Birefringent and user-defined Jones surfaces are not supported",
        }
    }

    fn run(&self, cx: &Cx<'_>, p: &PolRayTraceParams) -> Result<PolRayTraceOut> {
        let s = cx.system;
        let w = wave_one(s, p.wave)?;
        let (input, j) = p.pol.one(s)?;
        let co = Coatings::for_system(s)?;
        let surfaces = chain(s, &co, w, (p.hx, p.hy), (p.px, p.py), j, p.global)?;
        Ok(PolRayTraceOut {
            wavelength: s.wavelengths[w],
            hx: p.hx,
            hy: p.hy,
            px: p.px,
            py: p.py,
            global: p.global,
            total: surfaces.last().map_or(f64::NAN, |x| x.i_after),
            surfaces,
            input,
            warnings: Vec::new(),
        })
    }
}

/// 1 本の光線（正規化視野 (hx, hy)・瞳 (rx, ry)・波長 w）を入射の偏光 j で面ごとに追う（[`PolRayTrace`] の表）。
/// 光線が像面まで届かなければ誤り
pub(super) fn chain(
    s: &System,
    co: &Coatings,
    w: usize,
    (hx, hy): (f64, f64),
    (rx, ry): (f64, f64),
    j: [C64; 2],
    global: bool,
) -> Result<Vec<PrtSurface>> {
    let lam = s.wavelengths[w] * 1e-3;
    let spec = s.object_spec(hx, hy)?;
    let vig = s.vig_factors(hx, hy)?;
    let one = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let t = s.trace_pol_spec(
        spec,
        &[rx],
        &[ry],
        w,
        TraceOpts::new().vig(vig).hxy((hx, hy)).record(),
        PolIn::new(&[one], co),
    )?;
    let tr = &t.trace;
    if !tr.ok(0) {
        return Err(Error::Invalid(format!(
            "the ray (hx {}, hy {}, px {}, py {}) does not reach the image",
            hx, hy, rx, ry
        )));
    }
    let ps = s.pol_surfaces(w, co)?;
    let (keys, before) = media_keys(s);
    let fr = s.frames();
    // 入射の場（物体の座標系 → 大域）
    let k0 = tr.k0[0];
    let n = (j[0].norm_sqr() + j[1].norm_sqr()).sqrt();
    let mut kg = normalize(k0);
    let mut eg = PolBasis::Orthonormal.field([j[0] / n, j[1] / n], &fr.obj.r, kg);
    let mut pg = tr.p0[0];
    let inf = s.surfaces[0].t.is_infinite();
    let mut surfs = Vec::new();
    let mut first = true;
    for rec in &tr.rec {
        let k = rec.surf;
        let d = &s.surfaces[k];
        if d.is_coord_break() {
            continue;
        }
        let Some(f) = fr.surf[k].as_ref() else {
            continue;
        };
        if ps[k].cry.is_some() || ps[k].user_jones.is_some() {
            return Err(Error::Invalid(format!(
                "{}: pol-ray-trace does not support birefringent or user-defined Jones surfaces",
                s.surf_label(k)
            )));
        }
        let xyz = rec.xyz[0];
        let kin = mtv(&f.r, kg);
        let kout = rec.lmn[0];
        let tau = if first && inf {
            if kin[2].abs() > ALONG {
                xyz[2] / kin[2]
            } else {
                dot(xyz, kin)
            }
        } else {
            norm(sub(rec.p[0], pg))
        };
        first = false;
        let n1 = s.index_before(k, w);
        let ph = C64::from_polar(1.0, -std::f64::consts::TAU * n1 * tau / lam);
        let (alpha, it) = match ps[k].it {
            Some(i) => (-i.ln(), i.powf(tau)),
            None => (0.0, 1.0),
        };
        let eb: [C64; 3] = cmtv(&f.r, eg).map(|z| z * ph * it.sqrt());
        // 法線（z が負）と S・P
        let (_, zx, zy) = d.shape().sag(xyz[0], xyz[1]);
        let nv = normalize([zx, zy, -1.0]);
        let mut sv = cross(nv, kin);
        if !(norm(sv) > 1e-12) {
            sv = cross([1.0, 0.0, 0.0], kin);
            if !(norm(sv) > 1e-12) {
                sv = [0.0, 1.0, 0.0];
            }
        }
        let sv = normalize(sv);
        let pin = cross(kin, sv);
        let mirror = d.is_mirror();
        let mut pout = cross(kout, sv);
        if mirror {
            pout = scale(pout, -1.0);
        }
        let cos_in = dot(kin, nv).abs();
        let cos_out = dot(kout, nv).abs();
        let (es, ep) = (cdot(eb, sv), cdot(eb, pin));
        let z = C64::new(0.0, 0.0);
        let o1 = C64::new(1.0, 0.0);
        // 係数: 偏光追跡の Iface（透過、鏡は反射）と、反射の Iface
        let (mut ray_r, mut ray_t, mut field) = ([z; 2], [o1; 2], None);
        let mut coat = None;
        let mut ea = eb;
        match &ps[k].kind {
            PolKind::None => {}
            PolKind::Jones(m) => {
                lensbench_core::trace::apply_jones(std::slice::from_mut(&mut ea), kout, m);
                ray_t = [C64::new(f64::NAN, 0.0); 2];
                ray_r = ray_t;
            }
            PolKind::Iface(fi) => {
                if !d.coat.is_empty() {
                    coat = Some(d.coat.clone());
                }
                let tc = fi.eval_cos(cos_in.clamp(0.0, 1.0))?;
                let th = cos_in.clamp(0.0, 1.0).acos();
                field = fi.film(th, s.n(k)[w]);
                if mirror {
                    ray_r = tc;
                    ray_t = [z; 2];
                } else {
                    ray_t = tc;
                    ray_r = fi
                        .ray_reflect(cos_in)
                        .or_else(|| reflect(s, co, keys[k].as_deref(), k, w, th))
                        .unwrap_or([C64::new(f64::NAN, 0.0); 2]);
                }
                let (a, b) = if mirror {
                    (tc[0], tc[1])
                } else {
                    (ray_t[0], ray_t[1])
                };
                ea = comb(a * es, sv, b * ep, pout);
            }
        }
        // 半径で変わる光学濃度: 交点の半径の振幅の透過を、場と、光の進む側の係数（鏡は反射、ほかは透過）に掛ける
        if let Some(t) = ps[k].density.as_ref() {
            let a = t.amplitude(xyz[0], xyz[1]);
            ea = ea.map(|v| v * a);
            if mirror {
                ray_r = ray_r.map(|v| v * a);
            } else {
                ray_t = ray_t.map(|v| v * a);
            }
        }
        let (field_r, field_t) = match field {
            Some([rs, rp, ts, tp]) => ([rs, rp], [ts, tp]),
            None => (ray_r, ray_t),
        };
        let (es2, ep2) = (cdot(ea, sv), cdot(ea, pout));
        let rr = [ray_r[0].norm_sqr(), ray_r[1].norm_sqr()];
        let tt = if mirror {
            [1.0 - rr[0], 1.0 - rr[1]]
        } else {
            [ray_t[0].norm_sqr(), ray_t[1].norm_sqr()]
        };
        let g = |v: V3| if global { mv(&f.r, v) } else { v };
        let (sv2, pv2, kin2, kout2, nv2) = (g(sv), g(pout), g(kin), g(kout), g(nv));
        let xyz2 = if global { add(mv(&f.r, xyz), f.o) } else { xyz };
        let pin2 = g(pin);
        let (eb2, ea2) = if global {
            (cmv(&f.r, eb), cmv(&f.r, ea))
        } else {
            (eb, ea)
        };
        let (psi, ma, mi) = ellipse(ea2[0], ea2[1]);
        let pxy = {
            let a = ea2[0].arg() - ea2[1].arg();
            (a - std::f64::consts::TAU * (a / std::f64::consts::TAU).round()).to_degrees()
        };
        surfs.push(PrtSurface {
            surface: k,
            medium: before[k].clone(),
            tau,
            alpha,
            internal_t: it,
            phase_factor: c2(ph),
            xyz: xyz2,
            k_in: kin2,
            cos_in,
            cos_out,
            k_out: kout2,
            normal: nv2,
            s: sv2,
            p: pin2,
            e_before: cv2(eb2),
            e_before_sp: [c2(es), c2(ep)],
            i_before: isum(&eb),
            coating: coat,
            r: rr,
            t: tt,
            a: [1.0 - rr[0] - tt[0], 1.0 - rr[1] - tt[1]].map(|v| v.max(0.0)),
            diattenuation: (tt[0] - tt[1]).abs() / (tt[0] + tt[1]),
            field_r: field_r.map(c2),
            field_t: field_t.map(c2),
            ray_r: ray_r.map(c2),
            ray_t: ray_t.map(c2),
            e_after_sp: [c2(es2), c2(ep2)],
            i_after: isum(&ea),
            s_out: sv2,
            p_out: pv2,
            e_after: cv2(ea2),
            phase_xy: pxy,
            major: ma,
            minor: mi,
            angle: psi.to_degrees(),
        });
        eg = cmv(&f.r, ea);
        kg = mv(&f.r, kout);
        pg = rec.p[0];
    }
    Ok(surfs)
}

/// 屈折面の反射の振幅（s, p。偏光追跡の約束）。境界の鍵が無い・用意できない面は None
fn reflect(
    s: &System,
    co: &Coatings,
    key: Option<&str>,
    k: usize,
    w: usize,
    th: f64,
) -> Option<[C64; 2]> {
    let key = format!("{}|R", key?);
    let f: Iface = co
        .prepare(s, &key, s.wavelengths[w], s.index_before(k, w), s.n(k)[w])
        .ok()?;
    f.eval(th).ok()
}
