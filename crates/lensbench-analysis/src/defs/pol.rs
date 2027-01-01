//! 偏光の解析: 瞳の偏光の図（OpticStudio の Polarization Pupil Map）・透過率（Transmission）・透過の扇
//! （Transmission Fan）・偏光による位相収差（Phase Aberration）
//!
//! 光線ごとに入射の x・y の偏光で偏光追跡し（[`System::trace_pol_spec`]）、入射の偏光 (Jx, Jy) の場はその重ね合わせ
//! （[`PolBasis::Orthonormal`]、OpticStudio の系の偏光と同じ基底）。強度は |E|²（OpticStudio の偏光追跡と同じ約束で、入射の
//! |J|² = 1 に対する比）。膜は系の膜（[`Coatings::for_system`]）。

use super::{figs_pol, figure_fns};
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::system::{FieldSel, InputPolarization, PolBasis, PolIn, TraceOpts};
use lensbench_core::{Error, Result, SurfSel, System};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::registry::{Analysis, Cx, Meta};

/// 1 本の光線の、入射の x・y の偏光ごとの電場（面の局所座標）
#[derive(Debug, Clone, Copy)]
struct RayE {
    ex: [C64; 3],
    ey: [C64; 3],
}

impl RayE {
    /// 入射の偏光 j の電場（|j| = 1 に規格化した入射に対して）
    fn field(&self, j: [C64; 2]) -> [C64; 3] {
        let n = (j[0].norm_sqr() + j[1].norm_sqr()).sqrt();
        let c = [j[0] / n, j[1] / n];
        [0, 1, 2].map(|a| self.ex[a] * c[0] + self.ey[a] * c[1])
    }

    /// 入射の偏光 j（None で偏光なし = x・y の平均）の強度 |Ex|² + |Ey|² + |Ez|²
    fn intensity(&self, j: Option<[C64; 2]>) -> f64 {
        let i = |e: [C64; 3]| e.iter().map(|c| c.norm_sqr()).sum::<f64>();
        match j {
            Some(j) => i(self.field(j)),
            None => {
                let (x, y) = (C64::new(1.0, 0.0), C64::new(0.0, 0.0));
                0.5 * (i(self.field([x, y])) + i(self.field([y, x])))
            }
        }
    }
}

/// 正規化視野 (hx, hy)・波長 w の瞳の点 (px, py) を面 upto（None で像面）まで偏光追跡する。phase で伝搬の位相を
/// かける。通らない光線は None
#[allow(clippy::too_many_arguments)]
fn trace(
    s: &System,
    co: &Coatings,
    (hx, hy): (f64, f64),
    w: usize,
    px: &[f64],
    py: &[f64],
    upto: Option<usize>,
    phase: bool,
) -> Result<Vec<Option<RayE>>> {
    let spec = s.object_spec(hx, hy)?;
    let vig = s.vig_factors(hx, hy)?;
    let x = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let y = [C64::new(0.0, 0.0), C64::new(1.0, 0.0)];
    let o = TraceOpts::new().vig(vig).hxy((hx, hy)).upto_opt(upto);
    let pol = [x, y];
    let pol = PolIn::new(&pol, co)
        .phase(phase)
        .basis(PolBasis::Orthonormal);
    let p = s.trace_pol_spec(spec, px, py, w, o, pol)?;
    Ok((0..px.len())
        .map(|k| {
            let e = &p.e[k];
            let r = RayE { ex: e[0], ey: e[1] };
            let fin =
                r.ex.iter()
                    .chain(&r.ey)
                    .all(|c| c.re.is_finite() && c.im.is_finite());
            (p.trace.ok(k) && fin).then_some(r)
        })
        .collect())
}

/// 視野の番号（1 始まり）の正規化座標
fn field_norm(s: &System, field: usize, w: usize) -> Result<(f64, f64)> {
    if field < 1 || field > s.fields.len() {
        return Err(Error::Invalid(format!(
            "no field {field} (1 to {})",
            s.fields.len()
        )));
    }
    s.field_sel_norm(FieldSel::Index(field - 1), w)
}

/// 波長の番号（1 始まり、None で主波長）を 0 始まりに
pub(super) fn wave_one(s: &System, w: Option<usize>) -> Result<usize> {
    Ok(super::wave(s, w)?.unwrap_or(s.primary))
}

/// 入射の偏光の設定（各解析に共通）。どれも書かなければ系の入射偏光（`input_pol`）、1 つでも書けばその解析だけの偏光
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PolInput {
    /// Electric field amplitude in x of the input polarization (Jones vector; normalized with jy). The system's input polarization if jx, jy, phase_x and phase_y are all omitted; otherwise 0 if omitted
    pub jx: Option<f64>,
    /// Electric field amplitude in y of the input polarization (1 if only some of jx, jy, phase_x and phase_y are given)
    pub jy: Option<f64>,
    /// Phase of the x component of the input polarization
    #[schemars(extend("x-unit" = "deg"))]
    pub phase_x: Option<f64>,
    /// Phase of the y component of the input polarization
    #[schemars(extend("x-unit" = "deg"))]
    pub phase_y: Option<f64>,
}

/// 解析に使った入射の偏光と、その出どころ
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PolUsed {
    #[serde(flatten)]
    pub pol: InputPolarization,
    pub from: PolFrom,
}

/// 入射の偏光の出どころ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PolFrom {
    /// 系の入射偏光（`input_pol`）
    System,
    /// 解析の設定
    Settings,
    /// 系は偏光なしだが、1 つの偏光でしか求まらない解析なので y の直線偏光にした
    Assumed,
}

impl PolInput {
    /// 使う偏光（設定に書いた物が先、無ければ系の入射偏光）
    pub(super) fn used(&self, s: &System) -> Result<PolUsed> {
        let given = [self.jx, self.jy, self.phase_x, self.phase_y];
        let (pol, from) = if given.iter().all(Option::is_none) {
            (s.input_pol, PolFrom::System)
        } else {
            let pol = InputPolarization {
                unpolarized: false,
                jx: self.jx.unwrap_or(0.0),
                jy: self.jy.unwrap_or(1.0),
                phase_x: self.phase_x.unwrap_or(0.0),
                phase_y: self.phase_y.unwrap_or(0.0),
            };
            (pol, PolFrom::Settings)
        };
        let (jx, jy) = (pol.jx, pol.jy);
        let ok = jx * jx + jy * jy > 0.0 && pol.phase_x.is_finite() && pol.phase_y.is_finite();
        if !pol.unpolarized && !ok {
            return Err(Error::Invalid(format!(
                "the input polarization (jx {jx}, jy {jy}) must not be zero"
            )));
        }
        Ok(PolUsed { pol, from })
    }

    /// 偏光なしも選べる解析の、使う偏光
    fn used_or(&self, s: &System, unpolarized: bool) -> Result<PolUsed> {
        if !unpolarized {
            return self.used(s);
        }
        let given = [self.jx, self.jy, self.phase_x, self.phase_y];
        if given.iter().any(Option::is_some) {
            return Err(Error::Invalid(
                "unpolarized light has no jx, jy, phase_x or phase_y; give one or the other".into(),
            ));
        }
        Ok(PolUsed {
            pol: InputPolarization::default(),
            from: PolFrom::Settings,
        })
    }

    /// 1 つの偏光でしか求まらない解析の、使う偏光と (Ex, Ey)。系が偏光なしなら y の直線偏光
    pub(super) fn one(&self, s: &System) -> Result<(PolUsed, [C64; 2])> {
        let mut u = self.used(s)?;
        if u.pol.unpolarized {
            u = PolUsed {
                pol: InputPolarization {
                    unpolarized: false,
                    ..Default::default()
                },
                from: PolFrom::Assumed,
            };
        }
        let j = u.pol.jones().expect("polarized");
        Ok((u, j))
    }
}

// --------------------------------------------------------------------------------------- pol-pupil-map

/// 瞳の偏光の図の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PolPupilMapParams {
    /// Field number (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Surface after which the field is shown (number or comment; the image surface if omitted)
    pub surface: Option<SurfSel>,
    /// Points across the pupil diameter (odd, up to 1025; the points inside the pupil are traced)
    #[schemars(extend("x-min" = 3))]
    pub sampling: usize,
    #[serde(flatten)]
    pub pol: PolInput,
}

impl Default for PolPupilMapParams {
    fn default() -> Self {
        PolPupilMapParams {
            field: 1,
            wave: None,
            surface: None,
            sampling: 17,
            pol: PolInput::default(),
        }
    }
}

/// 瞳の偏光の図の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PolPupilMapOut {
    pub field: usize,
    pub wave: usize,
    /// 電場を出す面
    pub surface: usize,
    /// 瞳の点（瞳の中、Px の小さい順・同じ Px では Py の小さい順。OpticStudio の表と同じ）
    pub px: Vec<f64>,
    pub py: Vec<f64>,
    /// 面の局所座標の電場の x・y の振幅 |Ex|・|Ey|（通らない光線は null）
    #[serde(deserialize_with = "crate::nan::v")]
    pub ex: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub ey: Vec<f64>,
    /// 強度 |Ex|² + |Ey|²（Ez を入れない。OpticStudio の表と同じ）
    #[serde(deserialize_with = "crate::nan::v")]
    pub intensity: Vec<f64>,
    /// Ex の位相 − Ey の位相 [deg]（成分が 0 ならその位相は 0。−360〜360）
    #[serde(deserialize_with = "crate::nan::v")]
    pub phase: Vec<f64>,
    /// 偏光の楕円の長軸の向き [deg]（x 軸から、0〜180）と、長軸・短軸の半径（電場の振幅の単位）
    #[serde(deserialize_with = "crate::nan::v")]
    pub orientation: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub major: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub minor: Vec<f64>,
    /// 透過率: 瞳の中の点の |Ex|² + |Ey|² + |Ez|² の平均（通らない光線は 0）
    pub transmission: f64,
    /// 使った入射の偏光
    pub input: PolUsed,
    pub warnings: Vec<String>,
}

/// 電場の x・y 成分の偏光の楕円: 長軸の向き [rad]（0〜π）、長軸・短軸の半径
pub(super) fn ellipse(ex: C64, ey: C64) -> (f64, f64, f64) {
    let (a, b) = (ex.norm_sqr(), ey.norm_sqr());
    let c = (ex * ey.conj()).re;
    let mut psi = 0.5 * (2.0 * c).atan2(a - b);
    if psi < 0.0 {
        psi += std::f64::consts::PI;
    }
    let d = ((a - b) * (a - b) + 4.0 * c * c).sqrt();
    let major = (0.5 * (a + b + d)).max(0.0).sqrt();
    // 短軸は長軸 × 短軸 = |Im(Ex Ey*)| から（a + b − d の桁落ちを避けて、直線偏光で 0 になるように）
    let minor = if major > 0.0 {
        (ex * ey.conj()).im.abs() / major
    } else {
        0.0
    };
    (psi, major, minor)
}

/// 位相 [deg]（成分が 0 なら 0）
fn arg_deg(c: C64) -> f64 {
    if c.norm_sqr() == 0.0 {
        0.0
    } else {
        c.im.atan2(c.re).to_degrees()
    }
}

pub(super) struct PolPupilMap;

impl Analysis for PolPupilMap {
    type Params = PolPupilMapParams;
    type Output = PolPupilMapOut;
    figure_fns!(PolPupilMapOut, figs_pol::pol_pupil_map);
    fn meta(&self) -> Meta {
        Meta {
            name: "pol-pupil-map",
            about: "Polarization pupil map: the polarization ellipse of the field after a surface across the pupil",
            help: "Electric field after a surface (the image if omitted) for an input polarization (the system's, or jx, jy, phase_x and phase_y; y if the system is unpolarized) on a grid of pupil points (OpticStudio's Polarization Pupil Map): the x and y amplitudes in the surface's local coordinates, the intensity |Ex|² + |Ey|², the phase of Ex minus the phase of Ey, and the orientation and semi-axes of the polarization ellipse. The transmission is the mean of |Ex|² + |Ey|² + |Ez|² over the pupil points (vignetted rays count 0). The coatings are the system's",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &PolPupilMapParams) -> Result<PolPupilMapOut> {
        let s = cx.system;
        let w = wave_one(s, p.wave)?;
        let hxy = field_norm(s, p.field, w)?;
        let (input, j) = p.pol.one(s)?;
        let n = p.sampling;
        if !(3..=1025).contains(&n) || n.is_multiple_of(2) {
            return Err(Error::Invalid(format!(
                "sampling {n} must be odd, from 3 to 1025"
            )));
        }
        let last = s.surfaces.len() - 1;
        let surf = match &p.surface {
            Some(t) => t.index(s)?,
            None => last,
        };
        if surf == 0 {
            return Err(Error::Invalid(
                "the surface must be after the object".into(),
            ));
        }
        let h = 2.0 / (n - 1) as f64;
        let (mut px, mut py) = (Vec::new(), Vec::new());
        for i in 0..n {
            for k in 0..n {
                let (x, y) = (-1.0 + i as f64 * h, -1.0 + k as f64 * h);
                if x * x + y * y <= 1.0 + 1e-12 {
                    px.push(x);
                    py.push(y);
                }
            }
        }
        let co = Coatings::for_system(s)?;
        let rays = trace(s, &co, hxy, w, &px, &py, Some(surf), true)?;
        let m = px.len();
        let nan = vec![f64::NAN; m];
        let mut o = PolPupilMapOut {
            field: p.field,
            wave: w + 1,
            surface: surf,
            px: px.clone(),
            py: py.clone(),
            ex: nan.clone(),
            ey: nan.clone(),
            intensity: nan.clone(),
            phase: nan.clone(),
            orientation: nan.clone(),
            major: nan.clone(),
            minor: nan,
            transmission: 0.0,
            input,
            warnings: super::coat_notes(s, true)?,
        };
        let mut sum = 0.0;
        for (i, r) in rays.iter().enumerate() {
            let Some(r) = r else { continue };
            let e = r.field(j);
            o.ex[i] = e[0].norm();
            o.ey[i] = e[1].norm();
            o.intensity[i] = e[0].norm_sqr() + e[1].norm_sqr();
            o.phase[i] = arg_deg(e[0]) - arg_deg(e[1]);
            let (psi, a, b) = ellipse(e[0], e[1]);
            o.orientation[i] = psi.to_degrees();
            o.major[i] = a;
            o.minor[i] = b;
            sum += o.intensity[i] + e[2].norm_sqr();
        }
        if rays.iter().all(Option::is_none) {
            return Err(Error::Invalid(
                "no ray of the pupil map reaches the surface".into(),
            ));
        }
        o.transmission = sum / m as f64;
        Ok(o)
    }
}

// ------------------------------------------------------------------------------------------ transmission

/// 透過率の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct TransmissionParams {
    /// Pupil grid side, up to 1024 (the points of an n × n grid inside the pupil are traced)
    #[schemars(extend("x-min" = 2))]
    pub sampling: usize,
    /// Unpolarized light (the mean of x and y input polarizations) whatever the system's input polarization; not with jx, jy, phase_x or phase_y
    pub unpolarized: bool,
    #[serde(flatten)]
    pub pol: PolInput,
}

impl Default for TransmissionParams {
    fn default() -> Self {
        TransmissionParams {
            sampling: 32,
            unpolarized: false,
            pol: PolInput::default(),
        }
    }
}

/// 1 視野の透過率
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TransField {
    /// Field number (from 1)
    pub field: usize,
    /// 波長ごとの透過率（瞳の格子の点の強度の平均。けられた光線は 0）
    pub waves: Vec<f64>,
    /// 波長の重みで平均した透過率
    pub total: f64,
    /// 主光線の面ごとの透過率（[波長][面 1..=像面]）: 面までの累積と、その面だけ（前の媒質の内部透過率とその面の境界）
    pub chief_total: Vec<Vec<f64>>,
    pub chief_relative: Vec<Vec<f64>>,
}

/// 透過率の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TransmissionOut {
    /// 波長 [µm]
    pub wavelengths: Vec<f64>,
    pub fields: Vec<TransField>,
    /// 使った入射の偏光
    pub input: PolUsed,
    pub warnings: Vec<String>,
}

/// 一辺 n の瞳の格子の瞳の中の点（OpticStudio の Transmission と同じ点）
fn pupil_grid(n: usize) -> (Vec<f64>, Vec<f64>) {
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for k in 0..n {
        for i in 0..n {
            // OpticStudio の格子は −1 + 2i/n（i = 0…n − 1、+1 側の端を含まない）
            let (x, y) = (
                -1.0 + 2.0 * i as f64 / n as f64,
                -1.0 + 2.0 * k as f64 / n as f64,
            );
            if x * x + y * y <= 1.0 {
                px.push(x);
                py.push(y);
            }
        }
    }
    (px, py)
}

pub(super) struct Transmission;

impl Analysis for Transmission {
    type Params = TransmissionParams;
    type Output = TransmissionOut;
    figure_fns!(TransmissionOut, figs_pol::transmission);
    fn meta(&self) -> Meta {
        Meta {
            name: "transmission",
            about: "Transmission: integrated transmission of each field and wavelength, and the chief ray's surface by surface",
            help: "Transmission of the system considering the coatings, Fresnel losses, internal transmittance, apertures and vignetting (OpticStudio's polarization Transmission): for each field and wavelength the mean intensity |E|² of the rays of an n × n pupil grid (vignetted rays count 0), the mean over the wavelengths with their weights, and for the chief ray the cumulative transmission after each surface and the relative transmission of each surface (the internal transmittance of the medium before it and its boundary). The input polarization is the system's unless set here; unpolarized light is the mean of x and y input polarizations",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &TransmissionParams) -> Result<TransmissionOut> {
        let s = cx.system;
        if p.sampling < 2 || p.sampling > 1024 {
            return Err(Error::Invalid(format!(
                "sampling {} must be 2 to 1024",
                p.sampling
            )));
        }
        let input = p.pol.used_or(s, p.unpolarized)?;
        let j = input.pol.jones();
        let co = Coatings::for_system(s)?;
        let (px, py) = pupil_grid(p.sampling);
        let nw = s.wavelengths.len();
        let last = s.surfaces.len() - 1;
        let wsum: f64 = s.weights.iter().sum();
        let mut fields = Vec::new();
        let mut warnings = super::coat_notes(s, true)?;
        for f in 0..s.fields.len() {
            let mut tw = Vec::with_capacity(nw);
            let (mut ct, mut cr) = (Vec::new(), Vec::new());
            for w in 0..nw {
                let hxy = s.field_sel_norm(FieldSel::Index(f), w)?;
                let rays = trace(s, &co, hxy, w, &px, &py, None, false)?;
                let t: f64 = rays.iter().flatten().map(|r| r.intensity(j)).sum();
                tw.push(t / px.len() as f64);
                // 主光線が像面まで届いたか（透過率が小さすぎて 0 になったのとは分ける）
                let mut reached = true;
                let tot = match chief_table(s, &co, w, hxy, j, last) {
                    Some(t) => t,
                    // 面ごとに追えない光線（像面まで届かない・複屈折材など）は、面ごとに止めた偏光追跡で
                    None => (1..=last)
                        .map(|k| {
                            let c = trace(s, &co, hxy, w, &[0.0], &[0.0], Some(k), false)?;
                            reached = c[0].is_some();
                            Ok(c[0].map_or(0.0, |r| r.intensity(j)))
                        })
                        .collect::<Result<Vec<f64>>>()?,
                };
                let mut rel = Vec::with_capacity(last);
                let mut prev = 1.0;
                for &v in &tot {
                    rel.push(if prev > 0.0 { v / prev } else { 0.0 });
                    prev = v;
                }
                if !reached && c_missing(&tot) {
                    warnings.push(format!(
                        "field {}, wavelength {}: the chief ray doesn't reach the image",
                        f + 1,
                        w + 1
                    ));
                }
                ct.push(tot);
                cr.push(rel);
            }
            let total = if wsum > 0.0 {
                tw.iter().zip(&s.weights).map(|(t, w)| t * w).sum::<f64>() / wsum
            } else {
                f64::NAN
            };
            fields.push(TransField {
                field: f + 1,
                waves: tw,
                total,
                chief_total: ct,
                chief_relative: cr,
            });
        }
        Ok(TransmissionOut {
            input,
            wavelengths: s.wavelengths.clone(),
            fields,
            warnings,
        })
    }
}

/// 主光線の面 1〜last の後の強度（入射の偏光 j、None で x・y の平均）を、1 本の光線を面ごとに追って
/// （[`super::pol_prt::chain`]）。追えなければ None
fn chief_table(
    s: &System,
    co: &Coatings,
    w: usize,
    hxy: (f64, f64),
    j: Option<[C64; 2]>,
    last: usize,
) -> Option<Vec<f64>> {
    let one = |j: [C64; 2]| -> Option<Vec<f64>> {
        let c = super::pol_prt::chain(s, co, w, hxy, (0.0, 0.0), j, false).ok()?;
        let mut v = 1.0;
        let mut it = c.iter().peekable();
        Some(
            (1..=last)
                .map(|k| {
                    while let Some(r) = it.next_if(|r| r.surface <= k) {
                        v = r.i_after;
                    }
                    v
                })
                .collect(),
        )
    };
    let (x, y) = (C64::new(1.0, 0.0), C64::new(0.0, 0.0));
    match j {
        Some(j) => one(j),
        None => {
            let (a, b) = (one([x, y])?, one([y, x])?);
            Some(a.iter().zip(&b).map(|(a, b)| 0.5 * (a + b)).collect())
        }
    }
}

/// 最後の面の透過率が 0（面ごとに止めた追跡で、主光線が像面まで届かなかったときの値）
fn c_missing(tot: &[f64]) -> bool {
    tot.last().is_some_and(|&v| v == 0.0)
}

// -------------------------------------------------------------------------------------- transmission-fan

/// 透過の扇の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct TransFanParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; every wavelength if omitted)
    pub wave: Option<usize>,
    /// Number of points on each side of the pupil center (2 n + 1 points from -1 to 1)
    #[schemars(extend("x-min" = 1))]
    pub points: usize,
    /// Unpolarized light (the mean of x and y input polarizations) whatever the system's input polarization; not with jx, jy, phase_x or phase_y
    pub unpolarized: bool,
    #[serde(flatten)]
    pub pol: PolInput,
}

impl Default for TransFanParams {
    fn default() -> Self {
        TransFanParams {
            field: None,
            wave: None,
            points: 100,
            unpolarized: false,
            pol: PolInput::default(),
        }
    }
}

/// 透過の扇の 1 本（1 視野・1 波長）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TransFanRow {
    pub field: usize,
    pub wave: usize,
    /// 子午の扇（瞳 (0, p)）と球欠の扇（瞳 (p, 0)）の透過した強度。けられた光線は null
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
}

/// 透過の扇の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TransFanOut {
    /// 正規化瞳座標
    pub p: Vec<f64>,
    pub fans: Vec<TransFanRow>,
    /// 使った入射の偏光
    pub input: PolUsed,
    pub warnings: Vec<String>,
}

pub(super) struct TransmissionFan;

impl Analysis for TransmissionFan {
    type Params = TransFanParams;
    type Output = TransFanOut;
    figure_fns!(TransFanOut, figs_pol::transmission_fan);
    fn meta(&self) -> Meta {
        Meta {
            name: "transmission-fan",
            about: "Transmission fans: transmitted intensity across the tangential and sagittal pupil fans",
            help: "Transmitted intensity |E|² at the image of the rays along the pupil y axis (tangential) and x axis (sagittal) for each field and wavelength (OpticStudio's Transmission Fan), considering the coatings, Fresnel losses and internal transmittance. Vignetted rays are null. The input polarization is the system's unless set here; unpolarized light is the mean of x and y input polarizations",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &TransFanParams) -> Result<TransFanOut> {
        let s = cx.system;
        if !(1..=10000).contains(&p.points) {
            return Err(Error::Invalid(format!(
                "points {} must be 1 to 10000",
                p.points
            )));
        }
        let input = p.pol.used_or(s, p.unpolarized)?;
        let j = input.pol.jones();
        let co = Coatings::for_system(s)?;
        let n = p.points;
        let pts: Vec<f64> = (0..=2 * n).map(|i| -1.0 + i as f64 / n as f64).collect();
        let zero = vec![0.0; pts.len()];
        let waves: Vec<usize> = match super::wave(s, p.wave)? {
            Some(w) => vec![w],
            None => (0..s.wavelengths.len()).collect(),
        };
        let mut fans = Vec::new();
        let mut warnings = super::coat_notes(s, true)?;
        for f in super::fields(s, p.field)? {
            for &w in &waves {
                let hxy = match s.field_sel_norm(FieldSel::Index(f), w) {
                    Ok(h) => h,
                    Err(e) => {
                        warnings.push(format!(
                            "field {}, wavelength {}: {e}",
                            f + 1,
                            w + 1,
                            e = e.warning_text()
                        ));
                        continue;
                    }
                };
                let v = |r: Vec<Option<RayE>>| -> Vec<f64> {
                    r.iter()
                        .map(|r| r.map_or(f64::NAN, |r| r.intensity(j)))
                        .collect()
                };
                let t = v(trace(s, &co, hxy, w, &zero, &pts, None, false)?);
                let sg = v(trace(s, &co, hxy, w, &pts, &zero, None, false)?);
                fans.push(TransFanRow {
                    field: f + 1,
                    wave: w + 1,
                    tangential: t,
                    sagittal: sg,
                });
            }
        }
        if fans.is_empty() {
            return Err(Error::Invalid(warnings.join("; ")));
        }
        Ok(TransFanOut {
            input,
            p: pts,
            fans,
            warnings,
        })
    }
}

// --------------------------------------------------------------------------------------------- pol-phase

/// 偏光による位相収差の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PolPhaseParams {
    /// Field number (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Number of points on each side of the pupil center (2 n + 1 points from -1 to 1)
    #[schemars(extend("x-min" = 1))]
    pub points: usize,
    #[serde(flatten)]
    pub pol: PolInput,
}

impl Default for PolPhaseParams {
    fn default() -> Self {
        PolPhaseParams {
            field: 1,
            wave: None,
            points: 200,
            pol: PolInput::default(),
        }
    }
}

/// 偏光による位相収差の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PolPhaseOut {
    pub field: usize,
    pub wave: usize,
    /// 正規化瞳座標（球欠は瞳 (p, 0)、子午は瞳 (0, p)）
    pub p: Vec<f64>,
    /// 像面の局所座標の Ex・Ey の位相の、主光線の位相からの差 [waves]（−0.5〜0.5。けられた光線と、電場が 0 の点は null）
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal_x: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal_y: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential_x: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential_y: Vec<f64>,
    /// 使った入射の偏光
    pub input: PolUsed,
    pub warnings: Vec<String>,
}

use lensbench_core::phase::wrap_rad as wrap;

pub(super) struct PolPhase;

impl Analysis for PolPhase {
    type Params = PolPhaseParams;
    type Output = PolPhaseOut;
    figure_fns!(PolPhaseOut, figs_pol::pol_phase);
    fn meta(&self) -> Meta {
        Meta {
            name: "pol-phase",
            about: "Polarization phase aberration: phase of Ex and Ey at the image across the pupil fans, relative to the chief ray",
            help: "Polarization-induced phase aberration (OpticStudio's Phase Aberration): the phase of the x and y components of the electric field at the image (local coordinates; coatings, Fresnel and mirror phases only, without the optical path) along the sagittal (Px) and tangential (Py) pupil fans, relative to the chief ray, in waves. As in OpticStudio the chief ray's phase is the mean of the phases of the two neighbouring rays of each fan, so that a component that is zero on the chief ray still has a reference; the chief ray itself is 0 (null when it is blocked). The input polarization is the system's, or jx, jy, phase_x and phase_y (y if the system is unpolarized)",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &PolPhaseParams) -> Result<PolPhaseOut> {
        let s = cx.system;
        let w = wave_one(s, p.wave)?;
        let hxy = field_norm(s, p.field, w)?;
        let (input, j) = p.pol.one(s)?;
        if !(1..=10000).contains(&p.points) {
            return Err(Error::Invalid(format!(
                "points {} must be 1 to 10000",
                p.points
            )));
        }
        let n = p.points;
        let pts: Vec<f64> = (0..=2 * n).map(|i| -1.0 + i as f64 / n as f64).collect();
        let zero = vec![0.0; pts.len()];
        let co = Coatings::for_system(s)?;
        let d = 1.0 / n as f64;
        // 扇ごとに: 点の位相と、主光線の両隣の光線の位相の平均を基準に
        let fan = |px: &[f64], py: &[f64], nx: [f64; 2], ny: [f64; 2]| -> Result<[Vec<f64>; 2]> {
            let r = trace(s, &co, hxy, w, px, py, None, false)?;
            let nb = trace(s, &co, hxy, w, &nx, &ny, None, false)?;
            let mut out = [Vec::new(), Vec::new()];
            for (c, o) in out.iter_mut().enumerate() {
                let ph = |r: &Option<RayE>| -> Option<f64> {
                    let e = r.as_ref()?.field(j)[c];
                    // 位相の遅れを正（OpticStudio の約束。電場の複素数の偏角の符号を反対に）
                    (e.norm_sqr() > 0.0).then(|| -e.im.atan2(e.re))
                };
                // 両隣の位相（−π〜π）の単純な平均（OpticStudio と同じ。位相が π ずれた両隣では ±π/2 の基準になる）
                let reference = match (ph(&nb[0]), ph(&nb[1])) {
                    (Some(a), Some(b)) => 0.5 * (a + b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => f64::NAN,
                };
                *o = r
                    .iter()
                    .map(|r| {
                        ph(r).map_or(f64::NAN, |a| wrap(a - reference) / std::f64::consts::TAU)
                    })
                    .collect();
                // 主光線は基準そのもの（場の成分が 0 でも 0）。けられて届かなければ値は無い
                if reference.is_finite() && r[n].is_some() {
                    o[n] = 0.0;
                }
            }
            Ok(out)
        };
        let [sx, sy] = fan(&pts, &zero, [-d, d], [0.0, 0.0])?;
        let [tx, ty] = fan(&zero, &pts, [0.0, 0.0], [-d, d])?;
        Ok(PolPhaseOut {
            field: p.field,
            wave: w + 1,
            p: pts,
            sagittal_x: sx,
            sagittal_y: sy,
            tangential_x: tx,
            tangential_y: ty,
            input,
            warnings: super::coat_notes(s, true)?,
        })
    }
}
