//! スポット・波面・Zernike・ゴースト

use super::{counts, WAVE_POINT};
use lensbench_core::mem::{size, Load};
use lensbench_core::Waves;
use std::path::PathBuf;

use crate::analysis::{self, ZernKind};
use lensbench_core::coating::Coatings;
use lensbench_core::{FieldSel, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{fields, keep_vignetted, skip_vignetted, spot_unit, wave};
use super::{figs, figs_map, figure_fns};
use crate::registry::{Analysis, Cx, Meta};
use crate::sweep;

// ---------------------------------------------------------------------------------------- spot

/// スポットの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SpotParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Number of rings of the Gaussian quadrature (the values and the spot diagram; the diagram has at most 32 rings)
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// Also output the spot diagram ("points": per wavelength, the unvignetted rays of the quadrature, relative to the chief ray of the primary wavelength; the figure of --plot and the report)
    pub points: bool,
    /// Also output the position of the image surface with the smallest RMS spot ("best_focus": moved along the axis, over the fields of the result with the field and wavelength weights)
    pub best_focus: bool,
}

/// RMS スポットが最小になる像面の位置
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct BestFocusOut {
    /// Shift from the current image surface (lens units, positive along the light)
    pub shift: f64,
    /// Distance from the surface before the image (lens units, positive along the light)
    pub distance: f64,
    /// Thickness of the surface before the image in the lens data (lens units, along local z: negative after an odd number of mirrors)
    pub thickness: f64,
    /// RMS spot radius there (root of the weighted mean square over the fields, from the centroid of each field)
    pub rms: f64,
}

impl Default for SpotParams {
    fn default() -> Self {
        SpotParams {
            field: None,
            wave: None,
            rings: 6,
            points: false,
            best_focus: false,
        }
    }
}

/// スポットダイアグラムに描く輪の数の上限（1 視野・1 波長で 4160 点）。値は上限なしで求める
const DIAGRAM_MAX_RINGS: usize = 32;

/// スポットダイアグラムの 1 波長の点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpotPoints {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 点 [x, y]（主波長の主光線から、unit）
    pub points: Vec<[f64; 2]>,
}

/// スポットの 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpotRow {
    pub field: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms_centroid: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms_chief: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub geo: f64,
    #[serde(deserialize_with = "crate::nan::a2")]
    pub centroid: [f64; 2],
    #[serde(deserialize_with = "crate::nan::a2")]
    pub chief: [f64; 2],
    /// Traced rays and why the excluded ones were dropped (summed over wavelengths, chief ray not counted)
    pub rays: RayCountsOut,
    /// Spot diagram per wavelength (with points)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<SpotPoints>,
}

/// 追跡した光線の本数と、除いた光線の理由ごとの本数
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RayCountsOut {
    /// Traced rays
    pub total: usize,
    /// Rays clipped by a surface aperture
    pub vignetted: usize,
    /// Rays that missed a surface
    pub missed: usize,
    /// Rays stopped by total internal reflection
    pub tir: usize,
    /// Rays stopped because the diffraction order does not propagate
    pub evanescent: usize,
    /// Rays whose aiming failed
    pub aim_failed: usize,
}

impl From<lensbench_core::trace::RayCounts> for RayCountsOut {
    fn from(c: lensbench_core::trace::RayCounts) -> Self {
        RayCountsOut {
            total: c.total,
            vignetted: c.vignetted,
            missed: c.missed,
            tir: c.tir,
            evanescent: c.evanescent,
            aim_failed: c.aim_failed,
        }
    }
}

/// スポットの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpotOut {
    /// 位置の単位（lens、アフォーカル像空間では角度の単位）
    pub unit: String,
    pub spot: Vec<SpotRow>,
    /// Position of the image surface with the smallest RMS spot (with best_focus)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_focus: Option<BestFocusOut>,
    /// 像面の検出器のセンサの画素の大きさ [µm]（x, y）。センサのある検出器を置いたプロジェクトだけ（図に画素の升を描く）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_um: Option<[f64; 2]>,
    /// 注意（図の輪の数を上限で止めたなど）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct Spot;

impl Analysis for Spot {
    type Params = SpotParams;
    type Output = SpotOut;
    figure_fns!(SpotOut, figs::spot);
    fn figure_params(&self, p: &mut serde_json::Map<String, serde_json::Value>) {
        p.entry("points").or_insert(serde_json::Value::Bool(true));
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "spot",
            about: "Spot (RMS and GEO radius)",
            help: "",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &SpotParams) -> Vec<Load> {
        let (_, nw) = counts(cx, p.field, p.wave);
        // 腕は 4 rings + 2 本
        vec![Load::new(
            "pupil rings",
            &[p.rings, p.rings],
            4 * nw * size::RAY,
        )]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &SpotParams) -> Result<SpotOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let capped = p.points && p.rings > DIAGRAM_MAX_RINGS;
        let mut warnings = Vec::new();
        if capped {
            warnings.push(format!(
                "the spot diagram is drawn with {} rings (the most it draws); the values use {} rings",
                DIAGRAM_MAX_RINGS, p.rings
            ));
        }
        let mut v = Vec::new();
        for i in fields(s, p.field)? {
            let sp = analysis::spot(s, FieldSel::Index(i), Waves::all_or(w), p.rings)?;
            let points = if p.points {
                let ws: Vec<usize> = match w {
                    Some(w) => vec![w],
                    None => (0..s.wavelengths.len()).collect(),
                };
                // 値と同じ光線。輪の数が上限を超えるときだけ、図の分を上限の輪で追い直す
                let few = if capped {
                    let all = Waves::all_or(w);
                    Some(analysis::spot(
                        s,
                        FieldSel::Index(i),
                        all,
                        DIAGRAM_MAX_RINGS,
                    )?)
                } else {
                    None
                };
                analysis::spot_points(s, FieldSel::Index(i), few.as_ref().unwrap_or(&sp), &ws)?
                    .into_iter()
                    .map(|(w, points)| SpotPoints {
                        wave: w + 1,
                        points,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            // 1 本も届かない視野・主光線の届かない視野は値が空になるので、理由を言う
            let missing = if sp.x.is_empty() && sp.chief.0.is_finite() {
                // 主光線は届くのに標本が全部外れた（瞳に比べて開口が小さい）: 光が来ないのではない
                Some(crate::energy::THROUGH_THE_GAPS)
            } else if sp.x.is_empty() {
                Some("no ray of the field reaches the image")
            } else if sp.chief.0.is_nan() {
                Some("the chief ray doesn't reach the image, so the values relative to it aren't defined")
            } else {
                None
            };
            if let Some(m) = missing {
                let m = s.advise_aiming(m, sp.chief.0.is_nan());
                warnings.push(format!("field {}: {m}", i + 1));
            }
            v.push(SpotRow {
                field: i + 1,
                rms_centroid: sp.rms_centroid,
                rms_chief: sp.rms_chief,
                geo: sp.geo,
                centroid: [sp.centroid.0, sp.centroid.1],
                chief: [sp.chief.0, sp.chief.1],
                rays: sp.rays.into(),
                points,
            });
        }
        let pixel_um = if s.afocal {
            None
        } else {
            // 画素の升は図の添え物なので、読めなければ注意を出さずに描かない
            crate::detector::DetectorPixels::of(cx, &mut Vec::new()).map(|d| d.pixel_um)
        };
        let best_focus = if p.best_focus {
            let b = sweep::best_spot_focus(s, &fields(s, p.field)?, Waves::all_or(w), p.rings)?;
            Some(BestFocusOut {
                shift: b.shift,
                distance: b.distance,
                thickness: b.thickness,
                rms: b.rms,
            })
        } else {
            None
        };
        Ok(SpotOut {
            unit: spot_unit(s),
            spot: v,
            best_focus,
            pixel_um,
            warnings,
        })
    }
}

// ----------------------------------------------------------------------------------- wavefront

/// 波面収差の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct WavefrontParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Grid side
    #[schemars(extend("x-min" = 1))]
    pub n: usize,
    /// Also output the wavefront grid ("p": normalized pupil coordinates, "map": W[iy][ix], null outside the pupil or when vignetted; the GUI wavefront map)
    pub map: bool,
}

impl Default for WavefrontParams {
    fn default() -> Self {
        WavefrontParams {
            field: None,
            wave: None,
            n: 64,
            map: false,
        }
    }
}

/// 波面収差の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WavefrontRow {
    pub field: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub pv: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms: f64,
    /// 格子の正規化瞳座標（map のとき）
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::nan::ov",
        default
    )]
    pub p: Option<Vec<f64>>,
    /// OPD [波] W[iy][ix]（map のとき。瞳の外・けられは null）
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::nan::ovv",
        default
    )]
    pub map: Option<Vec<Vec<f64>>>,
}

/// 波面収差の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WavefrontOut {
    pub unit: String,
    pub wavefront: Vec<WavefrontRow>,
    /// 注意（全部けられて飛ばした視野など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct Wavefront;

impl Analysis for Wavefront {
    type Params = WavefrontParams;
    type Output = WavefrontOut;
    figure_fns!(WavefrontOut, figs_map::wavefront);
    fn figure_params(&self, p: &mut serde_json::Map<String, serde_json::Value>) {
        p.entry("map").or_insert(serde_json::Value::Bool(true));
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "wavefront",
            about: "Wavefront aberration (OPD relative to the chief ray, P-V and RMS [waves])",
            help: "",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &WavefrontParams) -> Vec<Load> {
        let (nf, _) = counts(cx, p.field, p.wave);
        let map = if p.map { 2 * nf * size::CELL } else { 0 };
        vec![Load::new("pupil grid", &[p.n, p.n], WAVE_POINT + map)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &WavefrontParams) -> Result<WavefrontOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let mut rows = Vec::new();
        for i in fields(s, p.field)? {
            // 基準はその波長の主光線（OpticStudio と同じ）
            let r =
                analysis::wavefront(s, FieldSel::Index(i), w, p.n, false).map(|wf| WavefrontRow {
                    field: i + 1,
                    pv: wf.pv,
                    rms: wf.rms,
                    p: p.map.then(|| wf.w.x().to_vec()),
                    map: p.map.then(|| wf.w.to_rows()),
                });
            rows.push(keep_vignetted(i, r)?);
        }
        let mut warnings = Vec::new();
        let v = skip_vignetted(rows, &mut warnings)?;
        Ok(WavefrontOut {
            unit: "waves".into(),
            wavefront: v,
            warnings,
        })
    }
}

// ------------------------------------------------------------------------------------- zernike

/// Zernike の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ZKind {
    /// Fringe（37 項まで。メリットファンクションの項の既定と同じ）
    #[default]
    Fringe,
    /// Standard（Noll の順）
    Standard,
    /// Annular（円環の上で直交、Standard の順と正規化。遮蔽比は obscuration）
    Annular,
}

impl ZKind {
    pub(super) fn core(self) -> ZernKind {
        match self {
            ZKind::Standard => ZernKind::Standard,
            ZKind::Fringe => ZernKind::Fringe,
            ZKind::Annular => ZernKind::Annular,
        }
    }
}

/// Zernike の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ZernikeParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// fringe, standard or annular
    pub kind: ZKind,
    /// Obscuration ratio of the annular pupil (annular only; 0 or more and below 1, rays inside it are not used)
    #[schemars(extend("x-min" = 0.0))]
    pub obscuration: f64,
    /// Number of terms
    #[schemars(extend("x-min" = 1))]
    pub terms: usize,
    /// Grid side
    #[schemars(extend("x-min" = 1))]
    pub n: usize,
    /// Subaperture [Sx, Sy, Sr]: fit only over the circle of normalized radius Sr centered at (Sx, Sy) of the normalized pupil, with the grid and terms in that circle's coordinates (OpticStudio's Sx, Sy, Sr). The OPD is referenced to the ray at the subaperture center
    pub subaperture: Option<[f64; 3]>,
    /// Reference the OPD to the image surface vertex instead of the chief ray: adds the tilt of the chief ray's offset from the vertex (OpticStudio's Ref OPD To Vertex)
    pub vertex: bool,
    /// Surface to evaluate at (number or name; the image if omitted): the surfaces after it are removed and a flat image is put at its paraxial focus (OpticStudio's Surface; for a surface before the stop, the stop is moved to the entrance pupil). Fields by angle or object height only
    pub surface: Option<lensbench_core::SurfSel>,
}

impl Default for ZernikeParams {
    fn default() -> Self {
        ZernikeParams {
            field: None,
            wave: None,
            kind: ZKind::default(),
            obscuration: 0.0,
            terms: 37,
            n: 64,
            subaperture: None,
            vertex: false,
            surface: None,
        }
    }
}

/// zernike・zernike-field・full-field-aberration の部分開口・頂点の基準・評価する面。評価する面が像面でなければ
/// その面で評価する系（[`analysis::at_surface`]）を 1 度だけ作って返す（視野ごとに作り直さない）
pub(super) fn zern_opts<'s>(
    s: &'s lensbench_core::System,
    sub: Option<[f64; 3]>,
    vertex: bool,
    surface: Option<&lensbench_core::SurfSel>,
) -> Result<(
    std::borrow::Cow<'s, lensbench_core::System>,
    analysis::ZernOpts,
)> {
    let o = analysis::ZernOpts {
        sub,
        vertex,
        surface: None,
    };
    let surface = surface.map(|x| x.index(s)).transpose()?;
    match surface {
        Some(k) if k == 0 || k > s.image() => Err(lensbench_core::Error::Invalid(format!(
            "surface {k} (1 to the image surface {})",
            s.image()
        ))),
        Some(k) if k != s.image() => Ok((std::borrow::Cow::Owned(analysis::at_surface(s, k)?), o)),
        _ => Ok((std::borrow::Cow::Borrowed(s), o)),
    }
}

/// Zernike の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZernikeRow {
    pub field: usize,
    /// 係数 [波]（1 項目から）
    #[serde(deserialize_with = "crate::nan::v")]
    pub coef: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::f")]
    pub pv: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms_chief: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms_centroid: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms_fit: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub strehl: f64,
}

/// Zernike の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZernikeOut {
    pub unit: String,
    pub kind: ZKind,
    pub zernike: Vec<ZernikeRow>,
    /// 注意（全部けられて飛ばした視野など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct Zernike;

// ------------------------------------------------------------------------------- zernike-field

/// Zernike 係数と視野の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ZernikeFieldParams {
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// fringe, standard or annular
    pub kind: ZKind,
    /// Obscuration ratio of the annular pupil (annular only)
    #[schemars(extend("x-min" = 0.0))]
    pub obscuration: f64,
    /// Number of terms of the fit
    #[schemars(extend("x-min" = 1))]
    pub terms: usize,
    /// Term numbers to show (from 1; every fitted term if empty)
    pub coefs: Vec<usize>,
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Field direction (y or x)
    pub axis: super::Axis,
    /// Grid side
    #[schemars(extend("x-min" = 1))]
    pub n: usize,
    /// Subaperture [Sx, Sy, Sr] (as zernike)
    pub subaperture: Option<[f64; 3]>,
    /// Reference the OPD to the image surface vertex (as zernike)
    pub vertex: bool,
    /// Surface to evaluate at (as zernike; the image if omitted)
    pub surface: Option<lensbench_core::SurfSel>,
}

impl Default for ZernikeFieldParams {
    fn default() -> Self {
        ZernikeFieldParams {
            wave: None,
            kind: ZKind::default(),
            obscuration: 0.0,
            terms: 37,
            coefs: (1..=11).collect(),
            points: 21,
            axis: super::Axis::Y,
            n: 64,
            subaperture: None,
            vertex: false,
            surface: None,
        }
    }
}

/// 1 つの項の視野ごとの係数
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZernikeTerm {
    /// 項の番号（1 始まり）
    pub term: usize,
    /// 係数 [波]（視野の点ごと、求められない点は null）
    #[serde(deserialize_with = "crate::nan::v")]
    pub coef: Vec<f64>,
}

/// Zernike 係数と視野の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ZernikeFieldOut {
    pub unit: String,
    pub kind: ZKind,
    /// 正規化視野
    #[serde(deserialize_with = "crate::nan::v")]
    pub h: Vec<f64>,
    /// 視野の値（系の視野の単位）
    #[serde(deserialize_with = "crate::nan::v")]
    pub field_value: Vec<f64>,
    pub terms: Vec<ZernikeTerm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct ZernikeField;

impl Analysis for ZernikeField {
    type Params = ZernikeFieldParams;
    type Output = ZernikeFieldOut;
    figure_fns!(ZernikeFieldOut, figs::zernike_field);
    fn meta(&self) -> Meta {
        Meta {
            name: "zernike-field",
            about: "Zernike coefficients versus field [waves]",
            help: "Zernike coefficients versus field (OpticStudio's Zernike Coefficients vs. Field): the Zernike fit of the wavefront (the same as zernike) at points steps of the normalized field 0 to 1 along axis, and the coefficients of the terms coefs. Polychromatic if wave is omitted. A point whose fit fails is null with a warning",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &ZernikeFieldParams) -> Vec<Load> {
        vec![
            Load::new("pupil grid", &[p.n, p.n], WAVE_POINT),
            Load::new(
                "points",
                &[p.points],
                p.coefs.len().max(p.terms) as u64 * size::CELL,
            ),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ZernikeFieldParams) -> Result<ZernikeFieldOut> {
        check_zernike(p.kind, p.terms, p.obscuration)?;
        let coefs: Vec<usize> = if p.coefs.is_empty() {
            (1..=p.terms).collect()
        } else if p.coefs == ZernikeFieldParams::default().coefs {
            // 既定の項（1〜11）のままで terms を減らしたときは、合わせた項までを出す
            p.coefs.iter().copied().filter(|&t| t <= p.terms).collect()
        } else {
            p.coefs.clone()
        };
        if let Some(&t) = coefs.iter().find(|&&t| t == 0 || t > p.terms) {
            return Err(lensbench_core::Error::Invalid(format!(
                "term {t} is not among the fitted terms 1 to {}",
                p.terms
            )));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let ax = p.axis.core();
        let h = crate::sweep::steps01(p.points.max(2));
        let mut terms: Vec<ZernikeTerm> = coefs
            .iter()
            .map(|&t| ZernikeTerm {
                term: t,
                coef: Vec::with_capacity(h.len()),
            })
            .collect();
        let mut warnings = Vec::new();
        let (t, o) = zern_opts(s, p.subaperture, p.vertex, p.surface.as_ref())?;
        for &hh in &h {
            let r = analysis::zernike_with(
                &t,
                ax.sel(hh),
                w,
                p.kind.core(),
                p.terms,
                p.n,
                false,
                p.obscuration,
                &o,
            );
            match r {
                Ok(z) => terms
                    .iter_mut()
                    .for_each(|t| t.coef.push(z.coef[t.term - 1])),
                Err(e) => {
                    warnings.push(format!("field {hh:.3}: {e}", e = e.warning_text()));
                    terms.iter_mut().for_each(|t| t.coef.push(f64::NAN));
                }
            }
        }
        if terms.iter().all(|t| t.coef.iter().all(|c| c.is_nan())) {
            return Err(lensbench_core::Error::Invalid(format!(
                "no field point could be fitted ({})",
                warnings.first().map_or("", |w| w.as_str())
            )));
        }
        Ok(ZernikeFieldOut {
            unit: "waves".into(),
            kind: p.kind,
            field_value: h.iter().map(|&x| ax.value(&t, x)).collect(),
            h,
            terms,
            warnings,
        })
    }
}

/// Zernike の種類・項の数・遮蔽比の確かめ
fn check_zernike(kind: ZKind, terms: usize, obscuration: f64) -> Result<()> {
    if kind == ZKind::Fringe && terms > 37 {
        return Err(lensbench_core::Error::Invalid(
            "Fringe has at most 37 terms; use kind standard for more".into(),
        ));
    }
    if kind != ZKind::Annular && obscuration != 0.0 {
        return Err(lensbench_core::Error::Invalid(
            "obscuration is only for kind annular".into(),
        ));
    }
    if !(0.0..1.0).contains(&obscuration) {
        return Err(lensbench_core::Error::Invalid(format!(
            "obscuration must be 0 or more and below 1 ({obscuration})"
        )));
    }
    Ok(())
}

impl Analysis for Zernike {
    type Params = ZernikeParams;
    type Output = ZernikeOut;
    figure_fns!(ZernikeOut, figs_map::zernike);
    fn meta(&self) -> Meta {
        Meta {
            name: "zernike",
            about: "Zernike coefficients [waves]",
            help: "",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &ZernikeParams) -> Vec<Load> {
        vec![Load::new("pupil grid", &[p.n, p.n], WAVE_POINT)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ZernikeParams) -> Result<ZernikeOut> {
        let k = p.kind.core();
        check_zernike(p.kind, p.terms, p.obscuration)?;
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let mut rows = Vec::new();
        let (t, o) = zern_opts(s, p.subaperture, p.vertex, p.surface.as_ref())?;
        for i in fields(s, p.field)? {
            let f = FieldSel::Index(i);
            let r = analysis::zernike_with(&t, f, w, k, p.terms, p.n, false, p.obscuration, &o)
                .map(|z| ZernikeRow {
                    field: i + 1,
                    coef: z.coef,
                    pv: z.pv,
                    rms_chief: z.rms_chief,
                    rms_centroid: z.rms_centroid,
                    rms_fit: z.rms_fit,
                    strehl: z.strehl,
                });
            rows.push(keep_vignetted(i, r)?);
        }
        let mut warnings = Vec::new();
        let v = skip_vignetted(rows, &mut warnings)?;
        Ok(ZernikeOut {
            unit: "waves".into(),
            kind: p.kind,
            zernike: v,
            warnings,
        })
    }
}

// --------------------------------------------------------------------------------------- ghost

/// ゴーストの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct GhostParams {
    /// First surface to reflect at (number or name)
    pub first: lensbench_core::SurfSel,
    /// Last surface to reflect at (number or name; the image surface if omitted; the image surface reflects only when it has a coating)
    pub last: Option<lensbench_core::SurfSel>,
    /// Measured coating tables (LBCT) and models (LBCM) (more than one allowed)
    #[schemars(extend("x-kind" = "path"))]
    pub coatings: Vec<PathBuf>,
    /// Folder to write the expanded ghost systems to (ghost_a_b.zmx)
    #[schemars(extend("x-kind" = "path", "x-write" = true))]
    pub out: Option<PathBuf>,
    /// Keep only the ghosts whose group path differs from the nominal one by at most this [mm] (for example the coherence length of a broadband source)
    #[schemars(extend("x-min" = 0))]
    pub within: Option<f64>,
}

impl Default for GhostParams {
    fn default() -> Self {
        GhostParams {
            first: 1.into(),
            last: None,
            coatings: Vec::new(),
            out: None,
            within: None,
        }
    }
}

/// ゴーストの 1 組
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GhostRow {
    /// 先に反射する面
    pub a: usize,
    /// 後で反射する面
    pub b: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub marginal_y: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub marginal_u: f64,
    /// ゴーストの焦点の位置（無限遠は null）
    pub focus: Option<f64>,
    #[serde(deserialize_with = "crate::nan::f")]
    pub wfno: f64,
    /// 軸上の主光線の強度の比（膜込み）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity: Option<f64>,
    /// 強度を求められなかった理由
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity_error: Option<String>,
    /// 軸上の主光線の位相の光路長の、元の経路との差 [mm]（主波長、真空の長さ。主光線が届かなければ null）
    pub path_difference: Option<f64>,
    /// 群路長の、元の経路との差 [mm]（[`crate::defs::DispersionOut`] と同じ量）
    pub group_difference: Option<f64>,
}

/// ゴーストの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GhostOut {
    pub first: usize,
    pub last: usize,
    pub ghosts: Vec<GhostRow>,
    /// 書いた .zmx
    pub written: Vec<String>,
    /// .zmx に書けなかったものなどの注意
    pub warnings: Vec<String>,
}

pub(super) struct Ghost;

impl Analysis for Ghost {
    type Params = GhostParams;
    type Output = GhostOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "ghost",
            about: "Ghosts (double reflections): focus position, blur at the image and intensity ratio",
            help: "List of ghosts (reflected at surface a then at surface b, the double bounce of OpticStudio's Ghost Focus Generator): paraxial ghost focus position, blur radius at the image, on-axis chief ray intensity ratio (with coatings), and the differences of the on-axis chief ray's phase and group paths from the nominal path at the primary wavelength (vacuum lengths, as in dispersion). A system that turns back (a mirror or a beam's turn) is listed the same way: its ghosts are the nominal path plus two reflections. within keeps only the ghosts whose group path difference is at most that [mm]. out writes the expanded systems to .zmx files in a folder",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &GhostParams) -> Result<GhostOut> {
        let s = cx.system;
        let first = p.first.index(s)?;
        let last = match &p.last {
            Some(x) => x.index(s)?,
            None => s.image(),
        };
        let mut co = Coatings::for_system(s)?;
        for f in &p.coatings {
            co.load_file(f)?;
        }
        if let Some(w) = p.within {
            if !(w >= 0.0) {
                return Err(lensbench_core::Error::Invalid(format!(
                    "within {w} (0 or more)"
                )));
            }
        }
        let v = crate::ghost::survey(s, first, last, &co)?;
        let ps: Vec<(usize, usize)> = v.iter().map(|g| (g.par.a, g.par.b)).collect();
        lensbench_core::par::check_cancel()?;
        let diffs = crate::ghost::path_differences(s, &ps)?;
        let (mut written, mut warnings) = (Vec::new(), co.notes.clone());
        if let Some(dir) = &p.out {
            lensbench_core::vfs::create_dir_all(dir)
                .map_err(|x| lensbench_core::Error::Io(format!("{}: {x}", dir.display())))?;
            for g in &v {
                let gs = crate::ghost::ghost_system(s, g.par.a, g.par.b)?;
                let f = dir.join(format!("ghost_{}_{}.zmx", g.par.a, g.par.b));
                warnings.extend(lensbench_formats::zmx_write::save(&f, &gs.sys)?);
                written.push(f.display().to_string());
            }
        }
        let mut ghosts = Vec::new();
        for (g, d) in v.iter().zip(diffs) {
            let q = &g.par;
            let (intensity, intensity_error) = match &g.intensity {
                Ok(x) => (Some(*x), None),
                Err(m) => (None, Some(m.to_string())),
            };
            if let (Some(w), Some(d)) = (p.within, d) {
                if d.group_path.abs() > w {
                    continue;
                }
            }
            ghosts.push(GhostRow {
                a: q.a,
                b: q.b,
                marginal_y: q.marginal_y,
                marginal_u: q.marginal_u,
                focus: q.focus.is_finite().then_some(q.focus),
                wfno: q.wfno,
                intensity,
                intensity_error,
                path_difference: d.map(|d| d.phase_path),
                group_difference: d.map(|d| d.group_path),
            });
        }
        Ok(GhostOut {
            first,
            last,
            ghosts,
            written,
            warnings,
        })
    }
}
