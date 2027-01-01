//! 収差図: 横収差・OPD の扇、像面湾曲と歪曲、縦収差、倍率色収差、色の焦点ずれ、グリッド歪曲、ザイデル係数。
//!
//! 計算は評価関数の演算子と同じ（[`crate::aber`]・`lensbench_core::seidel`）。波長を省くと波長ごとに（重み付きの多色ではない）。

use super::counts;
use super::figs_pol;
use lensbench_core::mem::{size, Load};
use lensbench_core::projection::Projection;
use lensbench_core::seidel::{self, DistComp};
use lensbench_core::system::{FieldKind, FieldType};
use lensbench_core::{Error, FieldSel, Result, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{field_unit, fields, spot_unit, wave, Axis};
use super::{figs, figs_map, figure_fns};
use crate::aber;
use crate::registry::{Analysis, Cx, Meta};
use crate::sweep::steps01;

/// 波長の番号（None は全波長）の並び（0 始まり）
fn waves(s: &System, w: Option<usize>) -> Result<Vec<usize>> {
    Ok(match wave(s, w)? {
        Some(w) => vec![w],
        None => (0..s.wavelengths.len()).collect(),
    })
}

/// 注意の文の視野の値（小数 3 桁）
fn f3(x: f64) -> String {
    format!("{x:.3}")
}

/// 長さの単位（アフォーカル像空間の系の横の量は角度の単位。縦の量は長さのまま）
fn len_unit() -> String {
    "mm".into()
}

/// 焦点のずれの単位（アフォーカル像空間の系は視度。OpticStudio と同じ）
fn shift_unit(s: &System) -> String {
    if s.afocal { "diopters" } else { "mm" }.into()
}

// ------------------------------------------------------------------------------- ray-fan, opd-fan

/// 扇の設定（ray-fan・opd-fan）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FanParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; every wavelength if omitted)
    pub wave: Option<usize>,
    /// Number of rays on each side of the pupil center (2 rays + 1 points from -1 to 1, as OpticStudio's Number of Rays)
    #[schemars(extend("x-min" = 1))]
    pub rays: usize,
}

impl Default for FanParams {
    fn default() -> Self {
        FanParams {
            field: None,
            wave: None,
            rays: 20,
        }
    }
}

/// 扇の 1 本（1 視野・1 波長）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FanRow {
    /// Field number (from 1)
    pub field: usize,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 正規化瞳座標（子午は Py、球欠は Px）
    #[serde(deserialize_with = "crate::nan::v")]
    pub p: Vec<f64>,
    /// 子午の扇（瞳 (0, p)）。けられた光線は null
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    /// 球欠の扇（瞳 (p, 0)）。けられた光線は null
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
}

/// 扇の結果（ray-fan・opd-fan）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FanOut {
    /// 値の単位（ray-fan は像面の点の単位、opd-fan は waves）
    pub unit: String,
    pub fans: Vec<FanRow>,
    /// 求められなかった視野・波長
    pub warnings: Vec<String>,
}

fn fans(
    s: &System,
    p: &FanParams,
    unit: String,
    f: fn(&System, FieldSel, usize, &[f64]) -> Result<aber::Fan>,
) -> Result<FanOut> {
    let pts = aber::fan_points(p.rays);
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for i in fields(s, p.field)? {
        for w in waves(s, p.wave)? {
            match f(s, FieldSel::Index(i), w, &pts) {
                Ok(v) => out.push(FanRow {
                    field: i + 1,
                    wave: w + 1,
                    p: v.p,
                    tangential: v.tan,
                    sagittal: v.sag,
                }),
                Err(e) => warnings.push(format!(
                    "field {}, wavelength {}: {e}",
                    i + 1,
                    w + 1,
                    e = e.warning_text()
                )),
            }
        }
    }
    if out.is_empty() {
        return Err(Error::Invalid(warnings.join("; ")));
    }
    Ok(FanOut {
        unit,
        fans: out,
        warnings,
    })
}

pub(super) struct RayFan;

impl Analysis for RayFan {
    type Params = FanParams;
    type Output = FanOut;
    figure_fns!(FanOut, |o, fx| figs::fans("ray-fan", o, fx));
    fn meta(&self) -> Meta {
        Meta {
            name: "ray-fan",
            about: "Ray aberration fans: transverse ray error versus pupil coordinate (tangential ey vs Py, sagittal ex vs Px)",
            help: "Ray aberration fans (OpticStudio's Ray Fan): for each field and wavelength, the image position of the rays along the pupil y axis (tangential) and x axis (sagittal), relative to the chief ray of the primary wavelength (the TRAY and TRAX operands). Vignetted rays are null. In afocal image space the values are direction angles",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &FanParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, p.wave);
        // 2 方向の −1〜1 の 2 rays + 1 点
        vec![Load::new("rays", &[p.rays], 4 * nf * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &FanParams) -> Result<FanOut> {
        let s = cx.system;
        fans(s, p, spot_unit(s), aber::ray_fan)
    }
}

pub(super) struct OpdFan;

impl Analysis for OpdFan {
    type Params = FanParams;
    type Output = FanOut;
    figure_fns!(FanOut, |o, fx| figs::fans("opd-fan", o, fx));
    fn meta(&self) -> Meta {
        Meta {
            name: "opd-fan",
            about: "OPD fans: optical path difference [waves] versus pupil coordinate (tangential and sagittal)",
            help: "OPD fans (OpticStudio's OPD Fan): for each field and wavelength, the optical path difference in waves along the pupil y axis (tangential) and x axis (sagittal). The reference sphere is centered on the chief ray of the primary wavelength and the path is referenced to the chief ray of each wavelength (the OPDC operand). Vignetted rays are null",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &FanParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, p.wave);
        // 2 方向の −1〜1 の 2 rays + 1 点
        vec![Load::new("rays", &[p.rays], 4 * nf * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &FanParams) -> Result<FanOut> {
        fans(cx.system, p, "waves".into(), aber::opd_fan)
    }
}

pub(super) struct PupilFan;

impl Analysis for PupilFan {
    type Params = FanParams;
    type Output = FanOut;
    figure_fns!(FanOut, |o, fx| figs::fans("pupil-fan", o, fx));
    fn meta(&self) -> Meta {
        Meta {
            name: "pupil-fan",
            about: "Pupil aberration fans: where real rays cross the stop against the paraxial point [% of the stop radius]",
            help: "Pupil aberration fans (OpticStudio's Pupil Aberration Fan): for each field and wavelength, real rays aimed at the paraxial entrance pupil coordinates along the pupil y axis (tangential) and x axis (sagittal) without ray aiming, and the y (tangential) or x (sagittal) of the point where they cross the stop surface, as the paraxial point (pupil coordinate × paraxial stop radius of the primary wavelength) minus the real point in percent of the stop radius. Rays vignetted before the stop are null",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &FanParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, p.wave);
        // 2 方向の −1〜1 の 2 rays + 1 点
        vec![Load::new("rays", &[p.rays], 4 * nf * nw * size::CELL)]
    }
    fn run(&self, cx: &Cx<'_>, p: &FanParams) -> Result<FanOut> {
        // エイミングをすると実光線が絞りの近軸の点を通るので、エイミングを外して追う（OpticStudio と同じ）
        let mut s = cx.system.clone();
        if s.aiming != lensbench_core::system::Aiming::Off {
            s.edit(|q| {
                q.aiming = lensbench_core::system::Aiming::Off;
                Ok(())
            })?;
        }
        fans(&s, p, "%".into(), aber::pupil_fan)
    }
}

// ---------------------------------------------------------------------------- field-curvature

/// 像面湾曲・歪曲の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FieldCurvParams {
    /// Wavelength number (from 1; every wavelength if omitted)
    pub wave: Option<usize>,
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Field direction (y, x, -y or -x)
    pub axis: Axis,
    /// Projection of the ideal image height of the distortion: tan (f tan θ), theta (f θ), sin (f sin θ), equisolid (2f sin(θ/2)) or stereographic (2f tan(θ/2)). The projection of the system if omitted
    pub projection: Option<Projection>,
}

impl Default for FieldCurvParams {
    fn default() -> Self {
        FieldCurvParams {
            wave: None,
            points: 21,
            axis: Axis::Y,
            projection: None,
        }
    }
}

/// 像面湾曲・歪曲の 1 波長
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CurvWave {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 子午の焦点の像面からの z [mm]（演算子 FCGT）
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    /// 球欠の焦点の像面からの z [mm]（演算子 FCGS）
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
    /// 歪曲 [%]（求められなければ null）
    #[serde(deserialize_with = "crate::nan::v")]
    pub distortion: Vec<f64>,
}

/// 歪曲の基準の倍率。像面が近軸の焦点に無いと、焦点距離と違う
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DistScale {
    /// 今の像面での、軸の近くの像高 / θ（rad）[mm]。どの射影方式でも、焦点距離の代わりに使う
    pub used: f64,
    /// 物体空間の焦点距離 [mm]（近軸の焦点に像面を置いたときの値）
    pub focal_length: f64,
}

impl DistScale {
    /// 主光線の倍率 r が焦点距離と 0.1 % より違うとき。物体が無限遠で、像高を長さで測る系だけ
    fn off_focus(s: &System, w: usize, r: &seidel::DistRef) -> Option<DistScale> {
        if s.field_type != FieldType::Angle || !s.infinite() || s.afocal {
            return None;
        }
        let used = r.j[0][0].abs();
        let focal_length = s.n(0)[w].abs() * s.paraxial().efl.abs();
        let off = (used - focal_length).abs() > 1e-3 * focal_length;
        (w == s.primary && off && used.is_finite() && focal_length.is_finite())
            .then_some(DistScale { used, focal_length })
    }

    pub(super) fn note(&self) -> crate::figure::Text {
        let n = |x| crate::figure::sig(x, 5);
        crate::figure::Text::with(
            "The image surface is not at the paraxial focus: the distortion is measured with a scale of {} mm instead of the focal length {} mm",
            &[&n(self.used), &n(self.focal_length)],
        )
    }
}

/// 像面湾曲・歪曲の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FieldCurvOut {
    /// 焦点のずれの単位
    pub unit: String,
    /// 正規化視野
    #[serde(deserialize_with = "crate::nan::v")]
    pub h: Vec<f64>,
    /// 視野の値（系の視野の単位）
    #[serde(deserialize_with = "crate::nan::v")]
    pub field_value: Vec<f64>,
    /// 視野の値の単位（角度は deg、条件で定める視野は空）
    pub field_unit: String,
    /// 視野の種類（物体高と像高はどちらも mm）
    pub field_kind: FieldKind,
    /// 歪曲の理想の像高の射影方式
    pub projection: Projection,
    pub waves: Vec<CurvWave>,
    /// 主波長の歪曲のうち、絶対値が最大の値 [%]（符号つき）
    #[serde(deserialize_with = "crate::nan::f")]
    pub max_distortion: f64,
    /// 歪曲の基準の倍率が焦点距離と違うとき、その値（主波長）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<DistScale>,
    pub warnings: Vec<String>,
}

pub(super) struct FieldCurv;

impl Analysis for FieldCurv {
    type Params = FieldCurvParams;
    type Output = FieldCurvOut;
    figure_fns!(FieldCurvOut, figs::field_curvature);
    fn meta(&self) -> Meta {
        Meta {
            name: "field-curvature",
            about: "Field curvature and distortion versus field (tangential and sagittal focus, distortion %)",
            help: "Field curvature and distortion (OpticStudio's Field Curvature/Distortion): for points steps of the normalized field 0 to 1, the z of the tangential and sagittal focus of the rays near the chief ray measured from the image surface (the FCGT and FCGS operands), and the distortion of the real chief ray against the ideal height of the projection (f tan θ unless the system or projection sets another one), with f the paraxial magnification. Every wavelength if wave is omitted. Vignetting factors are not used, as in OpticStudio. In afocal image space the focus is in diopters (the inverse of the distance in meters along the chief ray, negative for a virtual focus before the image surface) and the distortion compares the direction tangents of the chief ray with the paraxial angular magnification, as in OpticStudio",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &FieldCurvParams) -> Vec<Load> {
        let nw = cx.system.wavelengths.len() as u64;
        vec![Load::new("points", &[p.points], 4 * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &FieldCurvParams) -> Result<FieldCurvOut> {
        let (s, vig) = crate::sweep::without_vig(cx.system);
        let s = &*s;
        let proj = p.projection.as_ref().unwrap_or(&s.projection);
        let ax = p.axis.core();
        let h = steps01(p.points.max(2));
        let mut warnings: Vec<String> = vig.into_iter().collect();
        let mut out = Vec::new();
        let mut max_distortion = f64::NAN;
        let mut scale = None;
        for w in waves(s, p.wave)? {
            let (mut tan, mut sag, mut dist) = (Vec::new(), Vec::new(), Vec::new());
            let r = match seidel::distortion_ref(s, proj, w, None) {
                Ok(r) => Some(r),
                Err(e) => {
                    warnings.push(format!(
                        "wavelength {}: distortion: {e}",
                        w + 1,
                        e = e.warning_text()
                    ));
                    None
                }
            };
            scale = scale.or_else(|| DistScale::off_focus(s, w, r.as_ref()?));
            for &hh in &h {
                let f = ax.sel(hh);
                let focus = if s.afocal {
                    aber::field_focus_diopters
                } else {
                    aber::field_focus
                };
                let mut get = |t: bool| match focus(s, f, w, s.image(), t) {
                    Ok(z) => z,
                    Err(e) => {
                        warnings.push(format!(
                            "wavelength {}, field {}: {e}",
                            w + 1,
                            f3(hh),
                            e = e.warning_text()
                        ));
                        f64::NAN
                    }
                };
                tan.push(get(true));
                sag.push(get(false));
                let d = match &r {
                    None => Ok(f64::NAN),
                    _ if hh == 0.0 => Ok(0.0),
                    Some(r) => (s.field_sel_norm(f, w))
                        .and_then(|h| seidel::distortion_against(s, w, h, r, DistComp::Radial))
                        .map(|d| d.1),
                };
                dist.push(d.unwrap_or_else(|e| {
                    warnings.push(format!(
                        "wavelength {}, field {}: {e}",
                        w + 1,
                        f3(hh),
                        e = e.warning_text()
                    ));
                    f64::NAN
                }));
            }
            if w == s.primary || p.wave.is_some() {
                max_distortion = dist
                    .iter()
                    .copied()
                    .filter(|d| d.is_finite())
                    .reduce(|a, b| if b.abs() > a.abs() { b } else { a })
                    .unwrap_or(f64::NAN);
            }
            out.push(CurvWave {
                wave: w + 1,
                tangential: tan,
                sagittal: sag,
                distortion: dist,
            });
        }
        warnings.dedup();
        Ok(FieldCurvOut {
            unit: shift_unit(s),
            field_value: h.iter().map(|&x| ax.value(s, x)).collect(),
            field_unit: field_unit(s),
            field_kind: FieldKind::of(s.field_type).0,
            h,
            projection: proj.clone(),
            waves: out,
            max_distortion,
            scale,
            warnings,
        })
    }
}

// ------------------------------------------------------------------------------- longitudinal

/// 縦収差の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct LongParams {
    /// Wavelength number (from 1; every wavelength if omitted)
    pub wave: Option<usize>,
    /// Number of pupil zones (normalized pupil height 0 to 1; zone 0 is paraxial)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
}

impl Default for LongParams {
    fn default() -> Self {
        LongParams {
            wave: None,
            points: 21,
        }
    }
}

/// 縦収差の 1 波長
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LongWave {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 軸上の光線が光軸を横切る点の、像面の頂点からの距離（演算子 LONA）
    #[serde(deserialize_with = "crate::nan::v")]
    pub z: Vec<f64>,
}

/// 縦収差の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LongOut {
    pub unit: String,
    /// 正規化瞳の高さ（0 は近軸）
    #[serde(deserialize_with = "crate::nan::v")]
    pub zones: Vec<f64>,
    pub waves: Vec<LongWave>,
    pub warnings: Vec<String>,
}

pub(super) struct Longitudinal;

impl Analysis for Longitudinal {
    type Params = LongParams;
    type Output = LongOut;
    figure_fns!(LongOut, figs::longitudinal);
    fn meta(&self) -> Meta {
        Meta {
            name: "longitudinal",
            about: "Longitudinal aberration versus pupil height (where on-axis rays cross the axis)",
            help: "Longitudinal aberration (OpticStudio's Longitudinal Aberration): for points zones of the normalized pupil height 0 to 1, the distance from the image surface vertex to where the on-axis ray crosses the optical axis (the LONA operand; zone 0 is the paraxial marginal ray). Every wavelength if wave is omitted. In afocal image space the value is in diopters (the inverse of that distance in meters, 0 for rays leaving parallel to the axis), the same convention as focal-shift and field-curvature",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &LongParams) -> Vec<Load> {
        let nw = cx.system.wavelengths.len() as u64;
        vec![Load::new("points", &[p.points], 2 * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &LongParams) -> Result<LongOut> {
        let s = cx.system;
        let zones = steps01(p.points.max(2));
        let mut warnings = Vec::new();
        let mut out = Vec::new();
        for w in waves(s, p.wave)? {
            let z = zones
                .iter()
                .map(|&z| {
                    let v = if s.afocal {
                        aber::longitudinal_diopters(s, w, z)
                    } else {
                        seidel::longitudinal(s, w, z)
                    };
                    v.unwrap_or_else(|e| {
                        warnings.push(format!("wavelength {}: {e}", w + 1, e = e.warning_text()));
                        f64::NAN
                    })
                })
                .collect();
            out.push(LongWave { wave: w + 1, z });
        }
        Ok(LongOut {
            unit: shift_unit(s),
            zones,
            waves: out,
            warnings,
        })
    }
}

// ------------------------------------------------------------------------------- lateral-color

/// 倍率色収差の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct LatParams {
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Field direction (y, x, -y or -x)
    pub axis: Axis,
}

impl Default for LatParams {
    fn default() -> Self {
        LatParams {
            points: 21,
            axis: Axis::Y,
        }
    }
}

/// 倍率色収差の 1 波長
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LatWave {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 実主光線の像高（像の上の視野の向きの成分）の、主波長の実主光線との差
    #[serde(deserialize_with = "crate::nan::v")]
    pub d: Vec<f64>,
}

/// 倍率色収差の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LatOut {
    pub unit: String,
    #[serde(deserialize_with = "crate::nan::v")]
    pub h: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub field_value: Vec<f64>,
    /// 視野の値の単位（角度は deg、条件で定める視野は空）
    pub field_unit: String,
    /// 視野の種類（物体高と像高はどちらも mm）
    pub field_kind: FieldKind,
    /// 主波長以外の波長
    pub waves: Vec<LatWave>,
    /// 主波長のエアリー半径 1.22 λ F/#（作動 F 値。アフォーカル像空間では null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub airy: f64,
    pub warnings: Vec<String>,
}

pub(super) struct LateralColor;

impl Analysis for LateralColor {
    type Params = LatParams;
    type Output = LatOut;
    figure_fns!(LatOut, figs::lateral_color);
    fn meta(&self) -> Meta {
        Meta {
            name: "lateral-color",
            about: "Lateral color versus field (real chief ray height of each wavelength minus the primary wavelength)",
            help: "Lateral color (OpticStudio's Lateral Color): for points steps of the normalized field 0 to 1, the difference of the real chief ray image height (the component along the field direction on the image, which turns with an image turned about the axis) of each wavelength from the primary wavelength, with the Airy radius of the primary wavelength. In afocal image space the values are direction angles",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &LatParams) -> Vec<Load> {
        let nw = cx.system.wavelengths.len() as u64;
        vec![Load::new("points", &[p.points], 2 * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &LatParams) -> Result<LatOut> {
        let s = cx.system;
        if s.wavelengths.len() < 2 {
            return Err(Error::Invalid(
                "lateral color needs two or more wavelengths".into(),
            ));
        }
        let ax = p.axis.core();
        let h = steps01(p.points.max(2));
        let mut warnings = Vec::new();
        let mut out = Vec::new();
        // 像が光軸まわりに回る系では、像の上の視野の向きに沿って測る
        let dirs = aber::field_dirs(s);
        for w in (0..s.wavelengths.len()).filter(|&w| w != s.primary) {
            let d = h
                .iter()
                .map(|&hh| match aber::lateral_color(s, ax.sel(hh), w) {
                    Ok((dx, dy)) => {
                        // 回っていない系では成分そのもの
                        let [x, y] = if p.axis.is_y() { dirs[1] } else { dirs[0] };
                        x * dx + y * dy
                    }
                    Err(e) => {
                        warnings.push(format!(
                            "wavelength {}, field {}: {e}",
                            w + 1,
                            f3(hh),
                            e = e.warning_text()
                        ));
                        f64::NAN
                    }
                })
                .collect();
            out.push(LatWave { wave: w + 1, d });
        }
        Ok(LatOut {
            unit: spot_unit(s),
            field_value: h.iter().map(|&x| ax.value(s, x)).collect(),
            field_unit: field_unit(s),
            field_kind: FieldKind::of(s.field_type).0,
            h,
            waves: out,
            airy: lensbench_core::report::airy_radius(s),
            warnings,
        })
    }
}

// --------------------------------------------------------------------------------- focal-shift

/// 色の焦点ずれの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ShiftParams {
    /// Shortest wavelength [µm] (the shortest system wavelength if omitted)
    pub min: Option<f64>,
    /// Longest wavelength [µm] (the longest system wavelength if omitted)
    pub max: Option<f64>,
    /// Number of wavelength points
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
}

impl Default for ShiftParams {
    fn default() -> Self {
        ShiftParams {
            min: None,
            max: None,
            points: 41,
        }
    }
}

/// 色の焦点ずれの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ShiftOut {
    pub unit: String,
    /// 波長 [µm]
    #[serde(deserialize_with = "crate::nan::v")]
    pub wavelengths: Vec<f64>,
    /// 近軸焦点の、主波長の近軸焦点からのずれ
    #[serde(deserialize_with = "crate::nan::v")]
    pub shift: Vec<f64>,
    /// ずれの最大と最小の差
    #[serde(deserialize_with = "crate::nan::f")]
    pub range: f64,
    /// 回折限界の焦点深度 4 n′ λ (F/#)²（主波長、作動 F 値、n′ は像空間の屈折率）
    #[serde(deserialize_with = "crate::nan::f")]
    pub diffraction_depth: f64,
    pub warnings: Vec<String>,
}

pub(super) struct FocalShift;

impl Analysis for FocalShift {
    type Params = ShiftParams;
    type Output = ShiftOut;
    figure_fns!(ShiftOut, figs::focal_shift);
    fn meta(&self) -> Meta {
        Meta {
            name: "focal-shift",
            about: "Chromatic focal shift versus wavelength (paraxial focus relative to the primary wavelength)",
            help: "Chromatic focal shift (OpticStudio's Chromatic Focal Shift): for points wavelengths from min to max, the shift of the paraxial focus from the paraxial focus of the primary wavelength (the difference of the LONA zone 0 operand, as AXCL), with the diffraction-limited depth 4 n λ (F/#)² (n: the image space index). In afocal image space the shift is in diopters (the difference of the inverse distances of the paraxial focus from the image surface in meters) and the depth is 0, as in OpticStudio",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &ShiftParams) -> Vec<Load> {
        let nw = cx.system.wavelengths.len() as u64;
        vec![Load::new("points", &[p.points], 2 * nw * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ShiftParams) -> Result<ShiftOut> {
        let s = cx.system;
        let lo = p
            .min
            .unwrap_or_else(|| s.wavelengths.iter().copied().fold(f64::INFINITY, f64::min));
        let hi = p
            .max
            .unwrap_or_else(|| s.wavelengths.iter().copied().fold(0.0, f64::max));
        if !(lo > 0.0 && hi >= lo) {
            return Err(Error::Invalid(format!("wavelength range {lo} to {hi} µm")));
        }
        let n = p.points.max(2);
        let wl: Vec<f64> = (0..n)
            .map(|k| lo + (hi - lo) * k as f64 / (n - 1) as f64)
            .collect();
        let mut warnings = Vec::new();
        let shift: Vec<f64> = wl
            .iter()
            .map(|&l| {
                let f = if s.afocal {
                    aber::focal_shift_diopters
                } else {
                    aber::focal_shift
                };
                f(s, l).unwrap_or_else(|e| {
                    warnings.push(format!("{l} µm: {e}", e = e.warning_text()));
                    f64::NAN
                })
            })
            .collect();
        let fin = shift.iter().filter(|v| v.is_finite());
        // 値の求まる波長が 1 つも無ければ NaN（-inf にしない）
        let range =
            fin.clone().fold(f64::NAN, |a, &b| a.max(b)) - fin.fold(f64::NAN, |a, &b| a.min(b));
        let f = lensbench_core::report::system_data(s).wfno;
        Ok(ShiftOut {
            unit: shift_unit(s),
            wavelengths: wl,
            shift,
            range,
            // アフォーカル像空間では 0（OpticStudio と同じ）
            diffraction_depth: if s.afocal {
                0.0
            } else {
                // 像空間の媒質の中の長さ: λ0 / (n′ sin²θ′) = 4 n′ λ0 (F/#)²（F/# = 1 / (2 n′ sin θ′)）
                4.0 * s.image_index(s.primary).abs() * s.wave(s.primary).mm() * f * f
            },
            warnings,
        })
    }
}

// ----------------------------------------------------------------------------- grid-distortion

/// グリッド歪曲の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct GridParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Grid size (points on a side of the square of normalized fields -1 to 1)
    #[schemars(extend("x-min" = 3))]
    pub grid: usize,
    /// Projection of the ideal image height of the distortion and the grid: tan (f tan θ), theta (f θ), sin (f sin θ), equisolid (2f sin(θ/2)) or stereographic (2f tan(θ/2)). The projection of the system if omitted
    pub projection: Option<Projection>,
}

impl Default for GridParams {
    fn default() -> Self {
        GridParams {
            wave: None,
            grid: 9,
            projection: None,
        }
    }
}

/// グリッド歪曲の 1 点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GridPoint {
    /// 正規化視野
    #[serde(deserialize_with = "crate::nan::f")]
    pub hx: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub hy: f64,
    /// 実主光線の像面の点 (x, y)
    #[serde(deserialize_with = "crate::nan::a2")]
    pub real: [f64; 2],
    /// 射影方式の理想の点 (x, y)
    #[serde(deserialize_with = "crate::nan::a2")]
    pub ideal: [f64; 2],
    /// 歪曲 [%]（動径、演算子 DISG の軸上の基準と同じ）
    #[serde(deserialize_with = "crate::nan::f")]
    pub distortion: f64,
}

/// グリッド歪曲の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GridOut {
    pub unit: String,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    pub grid: usize,
    /// 理想の像高の射影方式
    pub projection: Projection,
    pub points: Vec<GridPoint>,
    /// 歪曲のうち、絶対値が最大の値 [%]（符号つき）と、その点の正規化視野
    #[serde(deserialize_with = "crate::nan::f")]
    pub max_distortion: f64,
    #[serde(deserialize_with = "crate::nan::a2")]
    pub max_at: [f64; 2],
    /// 歪曲の基準の倍率が焦点距離と違うとき、その値
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<DistScale>,
    pub warnings: Vec<String>,
}

pub(super) struct GridDistortion;

impl Analysis for GridDistortion {
    type Params = GridParams;
    type Output = GridOut;
    figure_fns!(GridOut, figs_pol::grid_distortion);
    fn meta(&self) -> Meta {
        Meta {
            name: "grid-distortion",
            about: "Grid distortion: real chief ray image points of a square grid of fields against the ideal grid",
            help: "Grid distortion (OpticStudio's Grid Distortion): for a grid × grid square inscribed in the circle of the largest field (evenly spaced in the ideal image height of the projection, which is in tan θ for angle fields with f tan θ), the real chief ray image point and the ideal point from the paraxial magnification and the projection, with the distortion % (the DISG operand against the axis). In afocal image space the points are the direction tangents (l/n, m/n) of the image space ray and the ideal points come from the paraxial angular magnification, as in OpticStudio. Needs a rotationally symmetric system",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &GridParams) -> Vec<Load> {
        vec![Load::new("grid", &[p.grid, p.grid], 12 * size::CELL)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &GridParams) -> Result<GridOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        // 軸外の視野が無い系は、歪曲の基準を求める前に格子の視野の文で止める
        let proj = p.projection.as_ref().unwrap_or(&s.projection);
        seidel::grid_field(s, proj, 1.0, 1.0)?;
        let r = seidel::distortion_ref(s, proj, w, None)?;
        let n = p.grid.max(3);
        let mut points = Vec::with_capacity(n * n);
        let mut warnings = Vec::new();
        let (mut max_distortion, mut max_at) = (0.0_f64, [0.0, 0.0]);
        for j in 0..n {
            for i in 0..n {
                let u = -1.0 + 2.0 * i as f64 / (n - 1) as f64;
                let v = 1.0 - 2.0 * j as f64 / (n - 1) as f64;
                let (hx, hy) = seidel::grid_field(s, proj, u, v)?;
                let pt = seidel::distortion_points(s, w, (hx, hy), &r).and_then(|(re, id)| {
                    let d = if u == 0.0 && v == 0.0 {
                        0.0
                    } else {
                        seidel::distortion_against(s, w, (hx, hy), &r, DistComp::Radial)?.1
                    };
                    Ok((re, id, d))
                });
                match pt {
                    Ok((real, ideal, d)) => {
                        if d.abs() > max_distortion.abs() {
                            (max_distortion, max_at) = (d, [hx, hy]);
                        }
                        points.push(GridPoint {
                            hx,
                            hy,
                            real,
                            ideal,
                            distortion: d,
                        });
                    }
                    Err(e) => warnings.push(format!(
                        "field ({}, {}): {e}",
                        f3(hx),
                        f3(hy),
                        e = e.warning_text()
                    )),
                }
            }
        }
        Ok(GridOut {
            // アフォーカル像空間では像空間の向きの tan (l/n, m/n)
            unit: if s.afocal { "tan".into() } else { len_unit() },
            wave: w + 1,
            grid: n,
            projection: proj.clone(),
            points,
            max_distortion,
            max_at,
            scale: DistScale::off_focus(s, w, &r),
            warnings,
        })
    }
}

// -------------------------------------------------------------------------------------- seidel

/// ザイデル係数の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SeidelParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
}

/// ザイデル和の 1 面（レンズ単位）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SeidelRow {
    /// 面の番号（和の行は 0）
    pub surf: usize,
    /// S_I 球面収差
    #[serde(deserialize_with = "crate::nan::f")]
    pub spha: f64,
    /// S_II コマ収差
    #[serde(deserialize_with = "crate::nan::f")]
    pub coma: f64,
    /// S_III 非点収差
    #[serde(deserialize_with = "crate::nan::f")]
    pub asti: f64,
    /// S_IV ペッツバール像面湾曲
    #[serde(deserialize_with = "crate::nan::f")]
    pub fcur: f64,
    /// S_V 歪曲
    #[serde(deserialize_with = "crate::nan::f")]
    pub dist: f64,
    /// C_L 軸上色収差（最短と最長の波長。波長が 1 つなら 0）
    #[serde(deserialize_with = "crate::nan::f")]
    pub cla: f64,
    /// C_T 倍率色収差
    #[serde(deserialize_with = "crate::nan::f")]
    pub ctr: f64,
}

/// 波面収差の係数の 1 面 [波]
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SeidelWaves {
    pub surf: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w040: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w131: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w222: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w220: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w311: f64,
    /// 軸上色の焦点ずれ W020 = C_L/2
    #[serde(deserialize_with = "crate::nan::f")]
    pub w020: f64,
    /// 倍率色の傾き W111 = C_T
    #[serde(deserialize_with = "crate::nan::f")]
    pub w111: f64,
    /// 球欠・中間・子午の像面湾曲 W220S = (S_III + S_IV)/4、W220M = (2S_III + S_IV)/4、W220T = (3S_III + S_IV)/4
    #[serde(deserialize_with = "crate::nan::f")]
    pub w220s: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w220m: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub w220t: f64,
}

/// 横収差（T…）か縦収差（L…）の係数の 1 面 [レンズ単位]。横は −X/(2n′u′) など、縦は X/(2n′u′²) など（X は S_I〜S_V・C_L・C_T、
/// n′u′ は像空間。OpticStudio の Transverse・Longitudinal Aberration Coefficients）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SeidelRay {
    pub surf: usize,
    /// 球面収差
    #[serde(deserialize_with = "crate::nan::f")]
    pub sph: f64,
    /// 球欠・子午のコマ
    #[serde(deserialize_with = "crate::nan::f")]
    pub sco: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub tco: f64,
    /// 非点収差（子午と球欠の焦点の間）
    #[serde(deserialize_with = "crate::nan::f")]
    pub ast: f64,
    /// ガウス像面からペッツバール・球欠・子午の像面まで
    #[serde(deserialize_with = "crate::nan::f")]
    pub pfc: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub sfc: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub tfc: f64,
    /// 歪曲
    #[serde(deserialize_with = "crate::nan::f")]
    pub dis: f64,
    /// 軸上色・倍率色
    #[serde(deserialize_with = "crate::nan::f")]
    pub axc: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub lac: f64,
}

/// ザイデル係数の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SeidelOut {
    pub unit: String,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 面ごと（物体面・像面・無視する面・座標ブレークは除く）
    pub surfaces: Vec<SeidelRow>,
    /// 全部の面の和
    pub sum: SeidelRow,
    /// 波面収差の係数（面ごと、和は surf 0）。W040〜W311 は演算子 SPHA・COMA・ASTI・FCUR・DIST と同じ
    pub waves: Vec<SeidelWaves>,
    /// 横収差の係数（面ごと、和は surf 0）
    pub transverse: Vec<SeidelRay>,
    /// 縦収差の係数（面ごと、和は surf 0）
    pub longitudinal: Vec<SeidelRay>,
    /// 最大の視野へ合わせた近軸主光線の物体空間・像空間の傾き
    pub chief_slope: [f64; 2],
    /// 近軸周辺光線の物体空間・像空間の傾き
    pub marginal_slope: [f64; 2],
    /// ペッツバール半径（和が 0 なら null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub petzval_radius: f64,
    /// ラグランジュ不変量（物体空間の n (ū y − u ȳ)）
    #[serde(deserialize_with = "crate::nan::f")]
    pub invariant: f64,
}

pub(super) struct SeidelCoef;

impl Analysis for SeidelCoef {
    type Params = SeidelParams;
    type Output = SeidelOut;
    figure_fns!(SeidelOut, figs_map::seidel);
    fn meta(&self) -> Meta {
        Meta {
            name: "seidel",
            about: "Seidel coefficients per surface (S_I to S_V, axial and lateral color) and wavefront coefficients [waves]",
            help: "Seidel coefficients (OpticStudio's Seidel Coefficients and Seidel Diagram): the third-order sums S_I to S_V per surface in lens units (Welford), the first-order axial color C_L and lateral color C_T between the shortest and longest wavelengths, the wavefront coefficients W040, W131, W222, W220 (Petzval), W311, W020, W111 and W220 sagittal, medial and tangential in waves (W040 to W311 are the SPHA, COMA, ASTI, FCUR and DIST operands), the transverse and longitudinal aberration coefficients in lens units (from n'u' of image space), the Petzval radius and the Lagrange invariant. Needs a rotationally symmetric system; mirrors take a negative index after them",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &SeidelParams) -> Result<SeidelOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        if s.field_type == lensbench_core::system::FieldType::Angle
            && s.fields.iter().any(|f| f.x.hypot(f.y) >= 90.0)
        {
            return Err(Error::Invalid(
                "Seidel coefficients need field angles below 90 degrees".into(),
            ));
        }
        // 像高の視野で近軸の主光線が無い（射影方式で 90° 以上になる・表せない高さ）
        if !seidel::chief_scale(s).is_finite() {
            return Err(Error::Invalid(
                "Seidel coefficients need a paraxial chief ray: the largest field is at 90 degrees or more, or the projection does not reach its image height".into(),
            ));
        }
        let sd = seidel::seidel(s, w)?;
        let by = |f: fn(&f64, &f64) -> bool| {
            let mut k = 0;
            for (i, l) in s.wavelengths.iter().enumerate() {
                if f(l, &s.wavelengths[k]) {
                    k = i;
                }
            }
            k
        };
        let (short, long) = (by(|a, b| a < b), by(|a, b| a > b));
        let col = seidel::chromatic(s, w, short, long)?;
        let row = |j: usize, v: [f64; 5], c: [f64; 2]| SeidelRow {
            surf: j,
            spha: v[0],
            coma: v[1],
            asti: v[2],
            fcur: v[3],
            dist: v[4],
            cla: c[0],
            ctr: c[1],
        };
        let csum = col.iter().fold([0.0; 2], |a, c| [a[0] + c[0], a[1] + c[1]]);
        let cat = |j: usize| if j == 0 { csum } else { col[j] };
        let l = sd.wavelength;
        let wrow = |j: usize| {
            let v = sd.waves(j);
            let (x, c) = (sd.at(j), cat(j));
            SeidelWaves {
                surf: j,
                w040: v[0],
                w131: v[1],
                w222: v[2],
                w220: v[3],
                w311: v[4],
                w020: c[0] / (2.0 * l),
                w111: c[1] / l,
                w220s: (x[2] + x[3]) / (4.0 * l),
                w220m: (2.0 * x[2] + x[3]) / (4.0 * l),
                w220t: (3.0 * x[2] + x[3]) / (4.0 * l),
            }
        };
        let info = seidel::seidel_info(s, w);
        let nu = info.nu_image;
        let um = info.marginal_slope[1];
        // 横は −X/(2n′u′)、縦は X/(2n′u′²) = 横 × (−1/u′)
        let ray = |j: usize, f: f64| {
            let (x, c) = (sd.at(j), cat(j));
            let t = |v: f64| -v / (2.0 * nu) * f;
            SeidelRay {
                surf: j,
                sph: t(x[0]),
                sco: t(x[1]),
                tco: t(3.0 * x[1]),
                ast: t(2.0 * x[2]),
                pfc: t(x[3]),
                sfc: t(x[2] + x[3]),
                tfc: t(3.0 * x[2] + x[3]),
                dis: t(x[4]),
                axc: t(2.0 * c[0]),
                lac: t(2.0 * c[1]),
            }
        };
        let used = |j: usize| {
            let f = &s.surfaces[j];
            !(f.ignore || f.is_coord_break())
        };
        let js: Vec<usize> = (1..s.image()).filter(|&j| used(j)).collect();
        let all: Vec<usize> = std::iter::once(0).chain(js.iter().copied()).collect();
        Ok(SeidelOut {
            unit: len_unit(),
            wave: w + 1,
            surfaces: js.iter().map(|&j| row(j, sd.at(j), col[j])).collect(),
            sum: row(0, sd.at(0), csum),
            waves: all.iter().map(|&j| wrow(j)).collect(),
            transverse: all.iter().map(|&j| ray(j, 1.0)).collect(),
            longitudinal: all.iter().map(|&j| ray(j, -1.0 / um)).collect(),
            chief_slope: info.chief_slope,
            marginal_slope: info.marginal_slope,
            petzval_radius: info.petzval_radius,
            invariant: info.invariant,
        })
    }
}
