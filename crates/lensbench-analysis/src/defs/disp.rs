//! 分散の表: 1 本の光線の位相の光路長・群路長・群遅延・GDD・TOD と、区間ごとの内訳、別の光束との差
//! （計算は [`lensbench_core::dispersion`]）

use lensbench_core::dispersion::{focus, path_gdd, Disp, Segment};
use lensbench_core::jet::{Jet3, Re};
use lensbench_core::{Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::pol::wave_one;
use crate::registry::{Analysis, Cx, Meta};

/// 分散の表の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct DispersionParams {
    /// Normalized field x coordinate
    pub hx: f64,
    /// Normalized field y coordinate
    pub hy: f64,
    /// Normalized pupil x coordinate
    pub px: f64,
    /// Normalized pupil y coordinate
    pub py: f64,
    /// Wavelength number of the centre wavelength (from 1; the primary wavelength if omitted)
    #[schemars(extend("x-min" = 1))]
    pub wave: Option<usize>,
    /// Another beam to compare (a configuration number for .zmx, a beam or state name for a project); the difference is this − other
    pub other: Option<String>,
}

/// 群路長・分散の量
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct DispQty {
    /// 位相の光路長 [mm]（真空の長さ）
    #[serde(deserialize_with = "crate::nan::f")]
    pub phase_path: f64,
    /// 群路長 P − λ dP/dλ [mm]
    #[serde(deserialize_with = "crate::nan::f")]
    pub group_path: f64,
    /// 群遅延 [fs]
    #[serde(deserialize_with = "crate::nan::f")]
    pub group_delay: f64,
    /// 群遅延分散 GDD [fs²]
    #[serde(deserialize_with = "crate::nan::f")]
    pub gdd: f64,
    /// 3 次分散 TOD [fs³]
    #[serde(deserialize_with = "crate::nan::f")]
    pub tod: f64,
}

impl From<Disp> for DispQty {
    fn from(d: Disp) -> DispQty {
        DispQty {
            phase_path: d.phase_path,
            group_path: d.group_path,
            group_delay: d.group_delay,
            gdd: d.gdd,
            tod: d.tod,
        }
    }
}

/// 光線の 1 つの区間（前の面から面 surface まで）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DispSegment {
    /// 区間の終わりの面
    pub surface: usize,
    /// 区間の媒質を決める面
    pub medium_surface: usize,
    /// 媒質（空気は AIR）
    pub medium: String,
    /// 幾何の長さ [mm]
    pub length: f64,
    /// 真空に対する屈折率
    pub index: f64,
    /// 群屈折率 n − λ dn/dλ
    pub group_index: f64,
    /// 区間の寄与（和が total）
    #[serde(flatten)]
    pub qty: DispQty,
}

/// 別の光束との比べ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DispOther {
    /// 比べた光束
    pub beam: String,
    pub total: DispQty,
    /// この光束 − 比べた光束
    pub difference: DispQty,
}

/// 分散の表の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DispersionOut {
    /// 中心波長 [µm]
    pub wavelength: f64,
    pub hx: f64,
    pub hy: f64,
    pub px: f64,
    pub py: f64,
    pub total: DispQty,
    pub segments: Vec<DispSegment>,
    /// 道が波長で変わる分（角度分散）の GDD の見積り [fs²]（total に入っていない）。近い波長で光線が通らないか別の面を通るなら null
    pub path_gdd: Option<f64>,
    pub other: Option<DispOther>,
    pub warnings: Vec<String>,
}

pub(super) struct Dispersion;

impl Analysis for Dispersion {
    type Params = DispersionParams;
    type Output = DispersionOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "dispersion",
            about: "Dispersion of one ray: phase and group path, group delay, GDD and TOD, by segment and against another beam",
            help: "Dispersion along one ray (normalized field hx, hy and pupil px, py) at the centre wavelength: the phase optical path P, the group path P − λ dP/dλ, the group delay, the group delay dispersion GDD = λ³/(2πc²) d²P/dλ² [fs²] and the third-order dispersion TOD = −λ⁴/(4π²c³) (3 d²P/dλ² + λ d³P/dλ³) [fs³], from the object (surface 1 at z = 0 for an object at infinity) to the image surface, with each segment's share. Indices are relative to vacuum (the system's relative index times the air index at the system temperature and pressure), so the air paths count too. The wavelength derivatives come exactly from the dispersion formulas along the path traced at the centre wavelength (material dispersion); the change of the path itself with wavelength (angular dispersion of prism or grating pairs) is not included, and its GDD is given separately as path_gdd (exact from the Hessian of the optical path over the surface intersections; estimated by differencing nearby wavelengths for rays through phase surfaces, ideal lenses, user surfaces or birefringent media). With other, the same quantities of another beam (a configuration for .zmx, a beam or state of a project) and the difference this − other. GRIN and birefringent media are not supported",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &DispersionParams) -> Result<DispersionOut> {
        let s = cx.system;
        let w = wave_one(s, p.wave)?;
        let lam = s.wavelengths[w];
        let (hxy, pxy) = ((p.hx, p.hy), (p.px, p.py));
        let mut warnings = Vec::new();
        let (total, segments, path_gdd) = beam_disp(s, w, hxy, pxy, &mut warnings)?;
        let other = match &p.other {
            None => None,
            Some(b) => {
                let mut notes = Vec::new();
                let o = cx.source()?.variant(b, &mut notes)?;
                warnings.extend(notes);
                // 相手の波長は同じ値を書いても丸めで最後の桁が違いうる（単位の換算・別のファイル）ので、相対 1e-9 で探す
                let wo = o
                    .wavelengths
                    .iter()
                    .position(|&x| (x - lam).abs() <= 1e-9 * lam)
                    .ok_or_else(|| {
                        lensbench_core::Error::Invalid(format!(
                            "beam {b} has no wavelength {lam} µm"
                        ))
                    })?;
                let mut wo_notes = Vec::new();
                let (t, _, _) = beam_disp(&o, wo, hxy, pxy, &mut wo_notes)
                    .map_err(|e| lensbench_core::Error::Invalid(format!("beam {b}: {e}")))?;
                warnings.extend(wo_notes.into_iter().map(|x| format!("beam {b}: {x}")));
                Some(DispOther {
                    beam: b.clone(),
                    total: t.into(),
                    difference: total.minus(&t).into(),
                })
            }
        };
        Ok(DispersionOut {
            wavelength: lam,
            hx: p.hx,
            hy: p.hy,
            px: p.px,
            py: p.py,
            total: total.into(),
            segments,
            path_gdd,
            other,
            warnings,
        })
    }
}

/// 1 本の光線の量、区間の表、角度分散の GDD の見積り
fn beam_disp(
    s: &System,
    w: usize,
    hxy: (f64, f64),
    pxy: (f64, f64),
    warnings: &mut Vec<String>,
) -> Result<(Disp, Vec<DispSegment>, Option<f64>)> {
    let lam = s.wavelengths[w];
    let segs = s.ray_segments(w, hxy, pxy)?;
    let total = Disp::of_segments(&segs, lam);
    let mut users = Vec::new();
    let rows = segs
        .iter()
        .map(|g: &Segment| {
            if s.medium_is_user_material(g.medium_surf) && !users.contains(&g.medium_surf) {
                users.push(g.medium_surf);
            }
            let name = s.surfaces[g.medium_surf].mat.name();
            let [d1, _, _] = g.n.d();
            DispSegment {
                surface: g.surf,
                medium_surface: g.medium_surf,
                medium: if name.is_empty() { "AIR".into() } else { name },
                length: g.length,
                index: g.n.v(),
                group_index: g.n.v() - lam * d1,
                qty: Disp::of(Jet3::k(g.length) * g.n, lam).into(),
            }
        })
        .collect();
    for m in users {
        warnings.push(format!(
            "{}: the wavelength derivatives of a user material are by finite differences",
            s.surf_label(m)
        ));
    }
    let near = focus(s, w, hxy, pxy)?.filter(|f| f.near());
    // 0 を足して -0.0 を 0.0 にする（JSON に -0.0 と出ない）
    let pg = path_gdd(s, w, hxy, pxy)?.map(|v| v + 0.0);
    // 注意の線: 合計の GDD の 0.1 % か 1 fs²
    let line = 1e-3 * total.gdd.abs().max(1.0);
    // 焦点の近く: 曲率を回折で頭打ちにした（ガウスビームで近似した）分が線を超えれば、その大きさを書く
    if let Some(f) = near {
        match f.correction_fs2 {
            Some(c) if c.abs() > line => warnings.push(format!(
                "the ray lands {} mm from the focus of the beam, within its Rayleigh range (about {} mm): the angular dispersion uses the wavefront curvature limited by diffraction (a Gaussian beam approximation), which changes it by about {} fs²",
                num(f.distance_mm),
                num(f.rayleigh_mm),
                num(c)
            )),
            Some(_) => {}
            None => warnings.push(format!(
                "the ray lands {} mm from the focus of the beam, within its Rayleigh range (about {} mm), and the rays at nearby wavelengths fail: the angular dispersion was not estimated",
                num(f.distance_mm),
                num(f.rayleigh_mm)
            )),
        }
    }
    match pg {
        Some(g) if g.abs() > line => warnings.push(format!(
            "the ray path changes with wavelength (angular dispersion): about {g:.3} fs² of GDD is not included"
        )),
        None if near.is_none() => warnings.push(
            "the ray fails or passes other surfaces at nearby wavelengths: the angular dispersion was not estimated"
                .into(),
        ),
        _ => {}
    }
    Ok((total, rows, pg))
}

/// 注意の数: 0.001〜1000 は有効 4 桁のふつうの小数、外は指数（1.234e-5）
fn num(x: f64) -> String {
    let a = x.abs();
    if !(a.is_finite() && (1e-3..1e3).contains(&a)) {
        return format!("{x:.3e}");
    }
    let dec = (3 - a.log10().floor() as i32).max(0) as usize;
    let t = format!("{x:.dec$}");
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        t
    }
}
