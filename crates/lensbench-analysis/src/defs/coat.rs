//! 膜の角度・波長特性（OpticStudio の Coating の Reflection・Transmission・Absorption・Diattenuation・Phase・
//! Retardance vs Angle・vs Wavelength）
//!
//! 係数は偏光追跡と同じ境界の係数（[`Coatings::prepare`]・[`lensbench_core::coating::Iface`]）。屈折面の反射は
//! ゴーストの経路と同じ鍵（`膜|入射側|反対側|R`）で求める。

use std::path::PathBuf;

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::{Error, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{figs, figure_fns};
use crate::registry::{Analysis, Cx, Meta};

/// 膜の特性の横軸
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CoatVs {
    /// 入射角（入射側の媒質の中）
    #[default]
    Angle,
    /// 波長
    Wavelength,
}

/// 膜の特性の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CoatCurveParams {
    /// Surface (number or comment; the first surface with a coating if omitted, else the first boundary)
    #[serde(deserialize_with = "num_or_str")]
    pub surface: Option<String>,
    /// Horizontal axis: angle (incidence angle in the medium the light comes from) or wavelength
    pub vs: CoatVs,
    /// Wavelength for vs angle (the primary wavelength if omitted)
    #[schemars(extend("x-unit" = "µm"))]
    pub wavelength: Option<f64>,
    /// Incidence angle for vs wavelength
    #[schemars(extend("x-unit" = "deg"))]
    pub angle: f64,
    /// Smallest incidence angle for vs angle
    #[schemars(extend("x-unit" = "deg"))]
    pub min_angle: f64,
    /// Largest incidence angle for vs angle
    #[schemars(extend("x-unit" = "deg"))]
    pub max_angle: f64,
    /// Shortest wavelength for vs wavelength (the shortest system wavelength if omitted)
    #[schemars(extend("x-unit" = "µm"))]
    pub min_wavelength: Option<f64>,
    /// Longest wavelength for vs wavelength (the longest system wavelength if omitted)
    #[schemars(extend("x-unit" = "µm"))]
    pub max_wavelength: Option<f64>,
    /// Number of points on the horizontal axis
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Light comes from the back (from the medium after the surface); not for mirrors
    pub reverse: bool,
    /// Measured coating tables (LBCT) and models (LBCM) (more than one allowed)
    #[schemars(extend("x-kind" = "path"))]
    pub coatings: Vec<PathBuf>,
}

impl Default for CoatCurveParams {
    fn default() -> Self {
        CoatCurveParams {
            surface: None,
            vs: CoatVs::Angle,
            wavelength: None,
            angle: 0.0,
            min_angle: 0.0,
            max_angle: 90.0,
            min_wavelength: None,
            max_wavelength: None,
            points: 91,
            reverse: false,
            coatings: Vec::new(),
        }
    }
}

/// 膜の特性の結果。強度は s・p・平均（(s + p) / 2）、求められない点は null
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CoatCurveOut {
    /// 面の番号
    pub surface: usize,
    /// 膜の名前（膜なしは空）
    pub coating: String,
    /// 境界の鍵（`膜|入射側の媒質|反対側の媒質`、鏡は反対側が MIRROR）
    pub key: String,
    /// 鏡の面か（T は鏡に入る分 1 − R、吸収は 0。OpticStudio と同じ）
    pub mirror: bool,
    /// 光が面の後ろの媒質から入る（reverse）
    pub reverse: bool,
    pub vs: CoatVs,
    /// 横軸: 入射角 [deg]（入射側の媒質の中）か波長 [µm]
    #[serde(deserialize_with = "crate::nan::v")]
    pub x: Vec<f64>,
    /// vs angle の波長 [µm]（vs wavelength なら null）
    pub wavelength: Option<f64>,
    /// vs wavelength の入射角 [deg]（vs angle なら null）
    pub angle: Option<f64>,
    /// 入射側・反対側の媒質の屈折率（vs angle の波長、vs wavelength は横軸の点ごと）
    #[serde(deserialize_with = "crate::nan::v")]
    pub n_in: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub n_out: Vec<f64>,
    /// 反射率 Rs・Rp・平均
    #[serde(deserialize_with = "crate::nan::v")]
    pub r_s: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub r_p: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub r_avg: Vec<f64>,
    /// 透過率 Ts・Tp・平均（パワーで規格化、|t|²）
    #[serde(deserialize_with = "crate::nan::v")]
    pub t_s: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub t_p: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub t_avg: Vec<f64>,
    /// 吸収 A = 1 − R − T（s・p・平均）
    #[serde(deserialize_with = "crate::nan::v")]
    pub a_s: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub a_p: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub a_avg: Vec<f64>,
    /// 二色性（Diattenuation）: |Rs − Rp| / (Rs + Rp)、|Ts − Tp| / (Ts + Tp)
    #[serde(deserialize_with = "crate::nan::v")]
    pub d_r: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub d_t: Vec<f64>,
    /// 振幅係数の位相 [deg]（−180〜180）。薄膜の特性行列の r = (η₀B − C)/(η₀B + C)・t = 2η₀/(η₀B + C)（η_s = N cosθ、
    /// η_p = N / cosθ）で、基準は膜の外側（入射側）の面。層の分からない膜は偏光追跡の係数の位相（warnings に注意）
    #[serde(deserialize_with = "crate::nan::v")]
    pub phase_r_s: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub phase_r_p: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub phase_t_s: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub phase_t_p: Vec<f64>,
    /// リタデーション [deg]（−180〜180）: 反射は p − s + 180（垂直入射で 180）、透過は p − s
    #[serde(deserialize_with = "crate::nan::v")]
    pub ret_r: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub ret_t: Vec<f64>,
    pub warnings: Vec<String>,
}

/// 面は番号（数）でも文字列でもよい（Python・serve から数で渡せる）
pub(super) fn num_or_str<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(match Option::<serde_json::Value>::deserialize(d)? {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(t)) => Some(t),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(v) => {
            return Err(serde::de::Error::custom(format!(
                "surface: expected a number or a name, not {v}"
            )))
        }
    })
}

pub(super) struct CoatCurve;

/// 位相 [deg] を −180〜180 に
fn wrap_deg(d: f64) -> f64 {
    let x = (d + 180.0).rem_euclid(360.0) - 180.0;
    if x == -180.0 {
        180.0
    } else {
        x
    }
}

/// 解析する面（番号かコメント。省けば膜のある最初の面、無ければ最初の境界）
fn pick_surface(s: &System, keys: &[Option<String>], sel: Option<&str>) -> Result<usize> {
    match sel {
        Some(t) => {
            let k = s.find_surface(t)?;
            let d = &s.surfaces[k];
            if k == 0 || d.ignore || d.is_coord_break() || keys[k].is_none() {
                return Err(Error::Invalid(format!(
                    "{} is not a boundary (no coating and the same medium on both sides)",
                    s.surf_label(k)
                )));
            }
            Ok(k)
        }
        None => {
            // ゴーストの経路の、屈折面での反射（run が断る面）は選ばない
            let b = |k: &usize| {
                let d = &s.surfaces[*k];
                keys[*k].is_some() && !(d.is_mirror() && d.reflect.is_some())
            };
            (1..s.surfaces.len())
                .filter(b)
                .find(|&k| !s.surfaces[k].coat.is_empty())
                .or_else(|| (1..s.surfaces.len()).find(b))
                .ok_or_else(|| Error::Invalid("the system has no boundary between media".into()))
        }
    }
}

/// 二色性 |s − p|/(s + p)。s = p = 0（理想の AR の反射など）は 0
fn diatt(s: f64, p: f64) -> f64 {
    if s + p == 0.0 {
        0.0
    } else {
        (s - p).abs() / (s + p)
    }
}

/// 横軸の点
fn axis(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t = i as f64 / (n - 1) as f64;
            lo * (1.0 - t) + hi * t
        })
        .collect()
}

impl Analysis for CoatCurve {
    type Params = CoatCurveParams;
    type Output = CoatCurveOut;
    figure_fns!(CoatCurveOut, figs::coat_curve);
    fn meta(&self) -> Meta {
        Meta {
            name: "coating-curve",
            about: "Coating curves: reflectance, transmittance, absorption, diattenuation, phase and retardance of a surface versus angle or wavelength",
            help: "Coating curves of one surface (OpticStudio's Reflection, Transmission, Absorption, Diattenuation, Phase and Retardance vs Angle and vs Wavelength): s, p and their average versus the incidence angle (in the medium the light comes from) at one wavelength, or versus the wavelength at one angle. The coefficients are those of the polarization ray trace (COATING.DAT layers, TABLE, ideal I.xx coatings, measured tables and models); the reflection of a refracting surface is the one ghost paths use. The phases are those of the thin-film characteristic matrix, referred to the outer face of the coating (as in OpticStudio's coating analyses; coatings whose layers are not known use the ray trace's). Absorption is 1 − R − T, diattenuation |Rs − Rp|/(Rs + Rp) and |Ts − Tp|/(Ts + Tp), retardance the phase of p minus the phase of s (plus 180° in reflection, the thin-film convention). On a mirror T is the light that enters the mirror, 1 − R. Points that can't be computed (outside a table or a model) are null with a warning",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &CoatCurveParams) -> Result<CoatCurveOut> {
        let s = cx.system;
        if p.points < 2 {
            return Err(Error::Invalid("points must be 2 or more".into()));
        }
        let mut co = Coatings::for_system(s)?;
        for f in &p.coatings {
            co.load_file(f)?;
        }
        let (keys, before) = lensbench_core::coating::media_keys(s);
        let k = pick_surface(s, &keys, p.surface.as_deref())?;
        let d = &s.surfaces[k];
        let mirror = d.is_mirror();
        if mirror && d.reflect.is_some() {
            return Err(Error::Invalid(format!(
                "{}: a reflection of a refracting surface on a ghost path; analyze the refracting surface instead",
                s.surf_label(k)
            )));
        }
        if mirror && p.reverse {
            return Err(Error::Invalid(format!(
                "{}: reverse is not for mirrors",
                s.surf_label(k)
            )));
        }
        let coat = if d.coat.is_empty() { "-" } else { &d.coat };
        let (m_in, m_out) = if mirror {
            (before[k].clone(), "MIRROR".to_string())
        } else if p.reverse {
            (d.mat.label(), before[k].clone())
        } else {
            (before[k].clone(), d.mat.label())
        };
        let key_t = format!("{coat}|{m_in}|{m_out}");
        let key_r = format!("{key_t}|R");

        // 横軸と波長・角度
        let (x, wls, angs): (Vec<f64>, Vec<f64>, Vec<f64>) = match p.vs {
            CoatVs::Angle => {
                let wl = p.wavelength.unwrap_or(s.wavelengths[s.primary]);
                if !(wl > 0.0) {
                    return Err(Error::Invalid(format!(
                        "wavelength {wl} µm must be positive"
                    )));
                }
                if !(0.0 <= p.min_angle && p.min_angle < p.max_angle && p.max_angle <= 90.0) {
                    return Err(Error::Invalid(format!(
                        "angle range {} to {} deg (0 ≤ min < max ≤ 90)",
                        p.min_angle, p.max_angle
                    )));
                }
                let x = axis(p.min_angle, p.max_angle, p.points);
                (x.clone(), vec![wl; p.points], x)
            }
            CoatVs::Wavelength => {
                let lo = p
                    .min_wavelength
                    .unwrap_or_else(|| s.wavelengths.iter().copied().fold(f64::INFINITY, f64::min));
                let hi = p.max_wavelength.unwrap_or_else(|| {
                    s.wavelengths
                        .iter()
                        .copied()
                        .fold(f64::NEG_INFINITY, f64::max)
                });
                if !(lo > 0.0 && lo < hi) {
                    return Err(Error::Invalid(format!(
                        "wavelength range {lo} to {hi} µm (set min_wavelength and max_wavelength; the system wavelengths give no range)"
                    )));
                }
                if !(0.0..90.0).contains(&p.angle) {
                    return Err(Error::Invalid(format!(
                        "angle {} deg (0 ≤ angle < 90)",
                        p.angle
                    )));
                }
                let x = axis(lo, hi, p.points);
                (x.clone(), x, vec![p.angle; p.points])
            }
        };

        // 媒質の屈折率（波長ごと）。同じ波長は 1 回だけ
        let uniq: Vec<f64> = if p.vs == CoatVs::Angle {
            vec![wls[0]]
        } else {
            wls.clone()
        };
        let nt = s.n_at(&uniq)?;
        let n_before = |w: usize| {
            let mut n = nt[0][w];
            for (j, dj) in s.surfaces.iter().enumerate().take(k).skip(1) {
                if !dj.ignore && !dj.is_coord_break() {
                    n = nt[j][w];
                }
            }
            n
        };
        let mut warnings = co.notes.clone();
        let mut warn = |e: &Error| {
            let m = format!("{}: {}", s.surf_label(k), e.warning_text());
            if !warnings.contains(&m) {
                warnings.push(m);
            }
        };
        let np = p.points;
        let nan = || vec![f64::NAN; np];
        let mut o = CoatCurveOut {
            surface: k,
            coating: d.coat.clone(),
            key: key_t.clone(),
            mirror,
            reverse: p.reverse,
            vs: p.vs,
            x,
            wavelength: (p.vs == CoatVs::Angle).then_some(wls[0]),
            angle: (p.vs == CoatVs::Wavelength).then_some(p.angle),
            n_in: Vec::new(),
            n_out: Vec::new(),
            r_s: nan(),
            r_p: nan(),
            r_avg: nan(),
            t_s: nan(),
            t_p: nan(),
            t_avg: nan(),
            a_s: nan(),
            a_p: nan(),
            a_avg: nan(),
            d_r: nan(),
            d_t: nan(),
            phase_r_s: nan(),
            phase_r_p: nan(),
            phase_t_s: nan(),
            phase_t_p: nan(),
            ret_r: nan(),
            ret_t: nan(),
            warnings: Vec::new(),
        };
        // 用意した境界（波長ごと）: (反射, 透過)
        type Pair = (
            Option<lensbench_core::coating::Iface>,
            Option<lensbench_core::coating::Iface>,
        );
        let mut prep: Vec<Pair> = Vec::with_capacity(uniq.len());
        for (w, &wl) in uniq.iter().enumerate() {
            let (nb, na) = (n_before(w), nt[k][w]);
            let (n1, n2) = if p.reverse { (na, nb) } else { (nb, na) };
            o.n_in.push(n1);
            o.n_out.push(if mirror { f64::NAN } else { n2 });
            let mut get = |key: &str| match co.prepare(s, key, wl, n1, n2) {
                Ok(f) => Some(f),
                Err(e) => {
                    warn(&e);
                    None
                }
            };
            if mirror {
                prep.push((get(&key_t), None));
            } else {
                let r = get(&key_r);
                let t = get(&key_t);
                prep.push((r, t));
            }
        }
        // 係数が 0（全反射の透過など）なら位相は無い
        let deg = |z: C64| {
            if z.norm_sqr() > 0.0 {
                wrap_deg(z.arg().to_degrees())
            } else {
                f64::NAN
            }
        };
        let mut any = false;
        // 層の分からない膜は偏光追跡の係数の位相（膜の解析の約束と s・p に共通の位相だけ違いうる）
        let mut trace_phase = false;
        for i in 0..np {
            let w = if p.vs == CoatVs::Angle { 0 } else { i };
            let th = angs[i].to_radians();
            let (fr, ft) = &prep[w];
            let mut eval = |f: &Option<lensbench_core::coating::Iface>| -> Option<[C64; 2]> {
                let f = f.as_ref()?;
                match f.eval(th) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        warn(&e);
                        None
                    }
                }
            };
            // (r, t)。鏡の境界は反射の Iface、屈折面は透過の Iface が両方を持つ（層の分かる膜）
            let main = if mirror { fr } else { ft };
            let film = main.as_ref().and_then(|f| f.film(th, o.n_out[w]));
            let (r, t) = match film {
                Some([rs, rp, ts, tp]) => (Some([rs, rp]), Some([ts, tp])),
                None => {
                    trace_phase = true;
                    let r = eval(fr);
                    let t = if mirror {
                        None
                    } else {
                        // 全反射（入射側の β が反対側の屈折率より大きい）では透過しない
                        let tir = o.n_in[w] * th.sin() > o.n_out[w];
                        match ft {
                            Some(f) if tir => Some(
                                f.eval(th)
                                    .ok()
                                    .filter(|v| v.iter().all(|z| z.is_finite()))
                                    .unwrap_or([C64::new(0.0, 0.0); 2]),
                            ),
                            _ => eval(ft),
                        }
                    };
                    (r, t)
                }
            };
            if let Some([a, b]) = r {
                let (rs, rp) = (a.norm_sqr(), b.norm_sqr());
                o.r_s[i] = rs;
                o.r_p[i] = rp;
                o.r_avg[i] = 0.5 * (rs + rp);
                o.d_r[i] = diatt(rs, rp);
                o.phase_r_s[i] = deg(a);
                o.phase_r_p[i] = deg(b);
                // 反射は p − s + π（薄膜の慣習。OpticStudio と同じ）: 垂直入射で 180°
                o.ret_r[i] = wrap_deg(o.phase_r_p[i] - o.phase_r_s[i] + 180.0);
                any = true;
                if mirror {
                    // 鏡の T は鏡（最後の層・金属の基板）に入る分 1 − R（透過して出る光ではない）
                    o.t_s[i] = 1.0 - rs;
                    o.t_p[i] = 1.0 - rp;
                    o.t_avg[i] = 0.5 * (o.t_s[i] + o.t_p[i]);
                    o.d_t[i] = diatt(o.t_s[i], o.t_p[i]);
                }
            }
            if let Some([a, b]) = t {
                if !mirror {
                    let (ts, tp) = (a.norm_sqr(), b.norm_sqr());
                    o.t_s[i] = ts;
                    o.t_p[i] = tp;
                    o.t_avg[i] = 0.5 * (ts + tp);
                    o.d_t[i] = diatt(ts, tp);
                    any = true;
                }
                o.phase_t_s[i] = deg(a);
                o.phase_t_p[i] = deg(b);
                o.ret_t[i] = wrap_deg(o.phase_t_p[i] - o.phase_t_s[i]);
            }
            o.a_s[i] = 1.0 - o.r_s[i] - o.t_s[i];
            o.a_p[i] = 1.0 - o.r_p[i] - o.t_p[i];
            o.a_avg[i] = 0.5 * (o.a_s[i] + o.a_p[i]);
        }
        if trace_phase {
            warnings.push(format!(
                "{}: the coating's layers are not known (table, measured table or model), so the phases are those of the polarization ray trace, which can differ from the thin-film phases by a phase common to s and p (the retardance is not affected)",
                s.surf_label(k)
            ));
        }
        if !any {
            return Err(Error::Invalid(format!(
                "{}: the coefficients can't be computed at any point ({})",
                s.surf_label(k),
                warnings.join("; ")
            )));
        }
        o.warnings = warnings;
        Ok(o)
    }
}
