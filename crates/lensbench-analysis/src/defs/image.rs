//! RMS の掃引・PSF

use super::counts;
use crate::huygens::{self, HuygensDevice, HuygensOpts};
use crate::psf::{self, PsfOpts, PsfPlane};
use crate::sweep::{self, RmsOpts, RmsRef};
use lensbench_core::mem::{size, Load};
use lensbench_core::pupil::PupilAmp;
use lensbench_core::Waves;
use lensbench_core::{Error, FieldSel, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    coat_notes, field_notes, field_unit, fields, heavy_note, keep_vignetted, map_axes, map_widths,
    pol_amp, skip_vignetted, spot_unit, steps_total, wave, Axis,
};

/// FFT PSF の自動の瞳の格子がこれ以上なら重いと知らせる（[`heavy_note`]）
pub(super) const HEAVY_PSF_PUPIL: usize = 1024;
use super::{figs, figs_map, figure_fns};
use crate::registry::{Analysis, Cx, Meta};

// ----------------------------------------------------------------------------------------- rms

/// RMS の横軸
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Vs {
    /// 正規化視野 0〜1
    #[default]
    Field,
    /// 像面のずらし ±range
    Focus,
    /// 系の波長の最小〜最大（単色）
    Wavelength,
}

/// RMS の基準
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Reference {
    /// 重心
    #[default]
    Centroid,
    /// 主光線
    Chief,
}

/// RMS の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct RmsParams {
    /// Field number (from 1; all fields if omitted; not used with vs field)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted; not used with vs wavelength)
    pub wave: Option<usize>,
    /// Horizontal axis: field (normalized field 0 to 1), focus (image shift ±range), wavelength (system wavelength minimum to maximum, monochromatic)
    pub vs: Vs,
    /// Number of points on the horizontal axis
    #[schemars(extend("x-min" = 1))]
    pub points: usize,
    /// Shift range of focus ±range [lens units] (+ along the light)
    pub range: f64,
    /// Field direction for field (y, x, -y or -x)
    pub axis: Axis,
    /// Reference: centroid or chief (chief ray)
    pub reference: Reference,
    /// Number of rings of the Gaussian pupil quadrature
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// In monochromatic field and wavelength sweeps, solve fields given by real image height (and fields defined by conditions) with the chief ray of the analysis wavelength
    /// (Same as OpticStudio's monochromatic RMS vs Field and vs Wavelength; solved at the primary wavelength if omitted)
    pub field_wave: bool,
    /// Weight the rays by the coating transmission and Fresnel losses (with the system's input polarization, unpolarized by default, and coatings; like OpticStudio's Use Polarization): the spot by the transmitted intensity, the wavefront by the pupil amplitude, and each wavelength by its transmitted fraction
    pub polarization: bool,
}

impl Default for RmsParams {
    fn default() -> Self {
        RmsParams {
            field: None,
            wave: None,
            vs: Vs::Field,
            points: 11,
            range: 0.1,
            axis: Axis::Y,
            reference: Reference::Centroid,
            rings: 6,
            field_wave: false,
            polarization: false,
        }
    }
}

/// RMS の 1 点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RmsRow {
    /// スポット半径の RMS
    #[serde(deserialize_with = "crate::nan::f")]
    pub spot: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub spot_x: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub spot_y: f64,
    /// 波面収差の RMS [波]
    #[serde(deserialize_with = "crate::nan::f")]
    pub wfe: f64,
    /// ストレール比の近似
    #[serde(deserialize_with = "crate::nan::f")]
    pub strehl: f64,
    /// 正規化視野（vs field）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    /// 視野の値（vs field）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_value: Option<f64>,
    /// 像面のずらし（vs focus。光の進む向きに正）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dz: Option<f64>,
    /// 波長 [µm]（vs wavelength）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wavelength: Option<f64>,
    /// 視野の番号（vs focus・wavelength）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<usize>,
}

impl RmsRow {
    fn of(r: &sweep::Rms) -> RmsRow {
        RmsRow {
            spot: r.spot,
            spot_x: r.spot_x,
            spot_y: r.spot_y,
            wfe: r.wfe,
            strehl: r.strehl,
            h: None,
            field_value: None,
            dz: None,
            wavelength: None,
            field: None,
        }
    }
}

/// RMS の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RmsOut {
    pub unit: String,
    pub wfe_unit: String,
    pub vs: Vs,
    pub reference: Reference,
    pub rms: Vec<RmsRow>,
    pub warnings: Vec<String>,
}

pub(super) struct Rms;

impl Analysis for Rms {
    type Params = RmsParams;
    type Output = RmsOut;
    figure_fns!(RmsOut, figs::rms);
    fn meta(&self) -> Meta {
        Meta {
            name: "rms",
            about: "RMS (spot radius, x, y, wavefront, approximate Strehl ratio) against field, focus or wavelength",
            help: "",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &RmsParams) -> Vec<Load> {
        let (_, nw) = counts(cx, None, p.wave);
        vec![
            Load::new("pupil rings", &[p.rings, p.rings], 4 * nw * size::RAY),
            Load::new("points", &[p.points], 4 * nw * size::CELL),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &RmsParams) -> Result<RmsOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let o = RmsOpts {
            rings: p.rings,
            field_wave: p.field_wave,
            polarization: p.polarization,
            reference: match p.reference {
                Reference::Centroid => RmsRef::Centroid,
                Reference::Chief => RmsRef::Chief,
            },
        };
        let (mut v, mut warn) = (Vec::new(), Vec::new());
        match p.vs {
            Vs::Field => {
                if p.field.is_some() {
                    return Err(Error::Invalid("field is not used with vs field".into()));
                }
                let ax = p.axis.core();
                let r = sweep::rms_vs_field(s, ax, &sweep::steps01(p.points), Waves::all_or(w), o);
                for (x, q) in r.x.iter().zip(&r.rms) {
                    let mut e = RmsRow::of(q);
                    e.h = Some(*x);
                    e.field_value = Some(ax.value(s, *x));
                    v.push(e);
                }
                warn = r.warnings;
            }
            Vs::Focus => {
                for i in fields(s, p.field)? {
                    let r = sweep::rms_vs_focus(
                        s,
                        FieldSel::Index(i),
                        &sweep::steps_sym(p.range, p.points),
                        Waves::all_or(w),
                        o,
                    );
                    for (x, q) in r.x.iter().zip(&r.rms) {
                        let mut e = RmsRow::of(q);
                        e.dz = Some(*x);
                        e.field = Some(i + 1);
                        v.push(e);
                    }
                    warn.extend(
                        r.warnings
                            .iter()
                            .map(|x| format!("field {}: {e}", i + 1, e = x)),
                    );
                }
            }
            Vs::Wavelength => {
                if p.wave.is_some() {
                    return Err(Error::Invalid("wave is not used with vs wavelength".into()));
                }
                let lams = sweep::wavelength_steps(s, p.points);
                for i in fields(s, p.field)? {
                    let r = sweep::rms_vs_wavelength(s, FieldSel::Index(i), &lams, o);
                    for (x, q) in r.x.iter().zip(&r.rms) {
                        let mut e = RmsRow::of(q);
                        e.wavelength = Some(*x);
                        e.field = Some(i + 1);
                        v.push(e);
                    }
                    warn.extend(
                        r.warnings
                            .iter()
                            .map(|x| format!("field {}: {e}", i + 1, e = x)),
                    );
                }
            }
        }
        Ok(RmsOut {
            unit: spot_unit(s),
            wfe_unit: "waves".into(),
            vs: p.vs,
            reference: p.reference,
            rms: v,
            warnings: [warn, coat_notes(s, p.polarization)?].concat(),
        })
    }
}

// ------------------------------------------------------------------------------------- rms-map

/// RMS Field Map の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct RmsMapParams {
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Number of field points in x
    #[schemars(extend("x-min" = 1))]
    pub nx: usize,
    /// Number of field points in y
    #[schemars(extend("x-min" = 1))]
    pub ny: usize,
    /// Full width of the field grid in x [field units, degrees or lens units], centered on 0. √2 times the largest radial field if omitted (the square in the field circle, as OpticStudio's RMS Field Map)
    pub width_x: Option<f64>,
    /// Full width of the field grid in y [field units]. Same as width_x if omitted
    pub width_y: Option<f64>,
    /// Reference: centroid or chief (chief ray)
    pub reference: Reference,
    /// Number of rings of the Gaussian pupil quadrature
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// Monochromatic: solve fields given by real image height (and fields defined by conditions) with the chief ray of the analysis wavelength (as in rms)
    pub field_wave: bool,
    /// Weight the rays by the coating transmission and Fresnel losses (as in rms)
    pub polarization: bool,
}

impl Default for RmsMapParams {
    fn default() -> Self {
        RmsMapParams {
            wave: None,
            nx: 11,
            ny: 11,
            width_x: None,
            width_y: None,
            reference: Reference::Centroid,
            rings: 6,
            field_wave: false,
            polarization: false,
        }
    }
}

/// RMS Field Map の結果。地図は `spot[iy][ix]`（視野 y[iy]・x[ix]）、求まらない点は null
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RmsMapOut {
    pub unit: String,
    pub wfe_unit: String,
    /// 視野の単位（deg か長さ）
    pub field_unit: String,
    pub reference: Reference,
    /// 視野の x の値（列）
    pub x: Vec<f64>,
    /// 視野の y の値（行）
    pub y: Vec<f64>,
    /// スポット半径の RMS
    #[serde(deserialize_with = "crate::nan::vv")]
    pub spot: Vec<Vec<f64>>,
    /// 波面収差の RMS [波]
    #[serde(deserialize_with = "crate::nan::vv")]
    pub wfe: Vec<Vec<f64>>,
    /// ストレール比の近似
    #[serde(deserialize_with = "crate::nan::vv")]
    pub strehl: Vec<Vec<f64>>,
    pub warnings: Vec<String>,
}

pub(super) struct RmsMap;

impl Analysis for RmsMap {
    type Params = RmsMapParams;
    type Output = RmsMapOut;
    figure_fns!(RmsMapOut, figs_map::rms_map);
    fn meta(&self) -> Meta {
        Meta {
            name: "rms-map",
            about: "RMS field map: RMS spot radius, wavefront and approximate Strehl ratio on an nx × ny grid of fields (field values centered on 0)",
            help: "",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &RmsMapParams) -> Vec<Load> {
        let (_, nw) = counts(cx, None, p.wave);
        vec![
            Load::new("pupil rings", &[p.rings, p.rings], 4 * nw * size::RAY),
            Load::new("field grid", &[p.nx, p.ny], 4 * size::CELL),
        ]
    }
    fn field_sizes(&self) -> &'static [&'static str] {
        &["width_x", "width_y"]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &RmsMapParams) -> Result<RmsMapOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let o = RmsOpts {
            rings: p.rings,
            field_wave: p.field_wave,
            polarization: p.polarization,
            reference: match p.reference {
                Reference::Centroid => RmsRef::Centroid,
                Reference::Chief => RmsRef::Chief,
            },
        };
        let (wx, wy) = map_widths(s, p.width_x, p.width_y, std::f64::consts::SQRT_2)?;
        let (pts, cols) = sweep::field_grid(s, wx, wy, p.nx, p.ny);
        let r = sweep::rms_map(s, &pts, Waves::all_or(w), o);
        let (xs, ys) = map_axes(s, &pts, cols);
        let grid = |f: fn(&sweep::Rms) -> f64| -> Vec<Vec<f64>> {
            r.rms
                .chunks(cols)
                .map(|row| row.iter().map(f).collect())
                .collect()
        };
        Ok(RmsMapOut {
            unit: spot_unit(s),
            wfe_unit: "waves".into(),
            field_unit: field_unit(s),
            reference: p.reference,
            x: xs,
            y: ys,
            spot: grid(|q| q.spot),
            wfe: grid(|q| q.wfe),
            strehl: grid(|q| q.strehl),
            warnings: [r.warnings, coat_notes(s, p.polarization)?].concat(),
        })
    }
}

// ----------------------------------------------------------------------------------------- psf

/// PSF の像の面
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Plane {
    /// 像面の上（像面の局所座標）
    #[default]
    Image,
    /// 主光線に垂直な面（OpticStudio の FFT PSF と同じ）
    Chief,
}

/// PSF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PsfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Huygens PSF (on the image surface; for tilted image surfaces and strongly aberrated systems; slower than FFT)
    pub huygens: bool,
    /// Pupil grid side (automatic if omitted: large enough that neighboring samples differ by π/2 or less in phase)
    pub pupil: Option<usize>,
    /// Image grid side (up to twice the pupil grid at the default spacing)
    #[schemars(extend("x-min" = 1))]
    pub image: usize,
    /// Image grid spacing [lens units; angle units in afocal image space] (1 / (2 × cutoff) if omitted)
    pub pixel: Option<f64>,
    /// Huygens PSF only: sum every pupil sample exactly at every image point (several times slower). By default each pupil sample's phase and amplitude are approximated by a quadratic over small blocks of the image grid; the block size is chosen so that the phase differs from the exact value by at most 1e-6 rad, checked on the corner and center blocks of the grid (the intensity typically agrees with the exact sum to 1e-7 of the unaberrated peak)
    pub exact: bool,
    /// Huygens PSF only: where to compute the Huygens sum: auto (default; a GPU if one is present and either already started or the sum is large enough to pay for starting it, otherwise the CPU), cpu, or gpu (use the GPU path even on a software adapter; falls back to the CPU with a warning). The GPU sums in single precision (the intensity agrees with the exact sum to about 5e-7 of the unaberrated peak). Not used with exact
    pub device: HuygensDevice,
    /// Plane of the FFT PSF grid (image: the image surface; chief: perpendicular to the chief ray, as in OpticStudio's FFT PSF)
    pub plane: Plane,
    /// Include coating transmission and Fresnel losses in the pupil amplitude (with the system's input polarization, unpolarized by default, and coatings; like OpticStudio's Use Polarization). The system's pupil apodization is always included
    pub polarization: bool,
}

impl Default for PsfParams {
    fn default() -> Self {
        PsfParams {
            field: None,
            wave: None,
            huygens: false,
            pupil: None,
            image: 128,
            pixel: None,
            exact: false,
            device: HuygensDevice::Auto,
            plane: Plane::Image,
            polarization: false,
        }
    }
}

/// PSF の格子の 1 点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PsfPoint {
    pub field: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub x: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub y: f64,
    /// 強度（収差のない同じ瞳の中心の値を 1）
    #[serde(deserialize_with = "crate::nan::f")]
    pub i: f64,
}

/// PSF の格子の向き
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PsfAxes {
    pub field: usize,
    /// 主波長の主光線の像点（像面の局所座標）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub center: [f64; 2],
    /// 格子の面（image か chief）
    pub plane: Plane,
    /// 格子の x の向き（像空間の単位ベクトル）
    #[serde(deserialize_with = "crate::nan::a3")]
    pub e1: [f64; 3],
    /// 格子の y の向き
    #[serde(deserialize_with = "crate::nan::a3")]
    pub e2: [f64; 3],
}

/// PSF の標本化
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PsfSampling {
    pub field: usize,
    /// 使った瞳の格子の一辺
    pub pupil: usize,
    /// 瞳の隣り合う標本の位相差の最大 [rad]
    #[serde(deserialize_with = "crate::nan::f")]
    pub phase_step: f64,
    /// 像の格子に入った光量の割合
    #[serde(deserialize_with = "crate::nan::f")]
    pub enclosed: f64,
    /// 格子の最大値（ストレール比の目安）
    #[serde(deserialize_with = "crate::nan::f")]
    pub peak: f64,
    /// 像の格子の間隔（x, y）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub pixel: [f64; 2],
}

/// PSF の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PsfOut {
    pub unit: String,
    /// fft か huygens
    pub method: String,
    pub psf: Vec<PsfPoint>,
    pub axes: Vec<PsfAxes>,
    pub sampling: Vec<PsfSampling>,
    pub warnings: Vec<String>,
    /// huygens の和を計算した装置: cpu か「gpu: アダプタの名前」（視野で違えば , で並べる）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

pub(super) struct Psf;

/// PSF の点の表を JSON に写す塊の行の数（[`Analysis::to_json`]）
const PSF_JSON_CHUNK: usize = 1 << 14;

impl PsfOut {
    /// 点の表の無い写し（表は [`Analysis::to_json`] が並列に写す）
    fn clone_without_points(&self) -> PsfOut {
        PsfOut {
            unit: self.unit.clone(),
            method: self.method.clone(),
            psf: Vec::new(),
            axes: self.axes.clone(),
            sampling: self.sampling.clone(),
            warnings: self.warnings.clone(),
            device: self.device.clone(),
        }
    }
}

/// psf の結果の 1 点（[`PsfPoint`]）が使うメモリ [バイト]: 型の値と、それを JSON の値（4 つの欄のオブジェクト）に
/// したもの（O5 の像 1024² で 1 点あたり約 700 バイトを測った）
const PSF_ROW_BYTES: u64 = 720;

impl Analysis for Psf {
    type Params = PsfParams;
    type Output = PsfOut;
    figure_fns!(PsfOut, figs_map::psf);
    fn meta(&self) -> Meta {
        Meta {
            name: "psf",
            about: "Diffraction PSF (DFT of the pupil function). Intensity is 1 at the center of the same pupil without aberrations. Polychromatic if wave is omitted",
            help: "Diffraction PSF (DFT of the pupil function). Intensity is 1 at the center of the same pupil without aberrations. Polychromatic if wave is omitted. huygens gives the Huygens PSF (secondary waves from each point of the reference sphere summed on the image surface). x and y are local image surface coordinates relative to the chief ray; with plane chief, coordinates in the plane perpendicular to the chief ray (along e1 and e2, as in OpticStudio's FFT PSF)",
        }
    }
    /// 像の点の表（像 1024² で 1 視野 100 万行）は、1 スレッドで写すと計算より長くかかるので塊ごとに並列に写す
    fn to_json(&self, out: &PsfOut) -> Result<serde_json::Value> {
        let bad = |e: serde_json::Error| Error::Invalid(format!("results of psf: {e}"));
        let mut v = serde_json::to_value(out.clone_without_points()).map_err(bad)?;
        let chunks: Vec<&[PsfPoint]> = out.psf.chunks(PSF_JSON_CHUNK).collect();
        let rows = lensbench_core::par::map(&chunks, |c| {
            c.iter().map(serde_json::to_value).collect::<Vec<_>>()
        });
        let mut all = Vec::with_capacity(out.psf.len());
        for c in rows {
            for r in c {
                all.push(r.map_err(bad)?);
            }
        }
        v["psf"] = serde_json::Value::Array(all);
        Ok(v)
    }

    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &PsfParams) -> Result<PsfOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let (mut v, mut axes, mut warn, mut samp) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut dev: Vec<String> = Vec::new();
        if p.exact && !p.huygens {
            lensbench_core::invalid!("setting exact is for the Huygens PSF (give huygens too)");
        }
        if p.device != HuygensDevice::Auto && !p.huygens {
            lensbench_core::invalid!("setting device is for the Huygens PSF (give huygens too)");
        }
        // 視野ごとに独立なので FFT PSF は並列に（視野の中も行・列ごとに並列。値はスレッド数によらず同じ）。
        // Huygens は GPU で和を取ることがあるので視野の順に
        let one = |i: usize| -> Result<(usize, Result<(usize, psf::Psf)>)> {
            let pa = pol_amp(s, i, w, p.polarization)?;
            let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
            let r = if p.huygens {
                let o = HuygensOpts {
                    pupil: p.pupil,
                    image: p.image,
                    pixel: p.pixel,
                    exact: p.exact,
                    device: p.device,
                };
                huygens::huygens_psf_with(s, FieldSel::Index(i), Waves::all_or(w), o, pa)
            } else {
                let o = PsfOpts {
                    pupil: p.pupil,
                    image: p.image,
                    pixel: p.pixel,
                    plane: match p.plane {
                        Plane::Image => PsfPlane::Image,
                        Plane::Chief => PsfPlane::ChiefPerp,
                    },
                };
                psf::psf_with(s, FieldSel::Index(i), Waves::all_or(w), o, pa)
            };
            keep_vignetted(i, r.map(|r| (i, r)))
        };
        let fl = fields(s, p.field)?;
        // 結果の表は像の点ごとに 1 行（JSON にすると 1 行が数百バイト）。像の格子を大きく与えたときは計算の配列より
        // 大きくなるので、求める前にメモリの予算と比べる（1 視野の計算の分も足す。瞳の格子が自動なら最小の 64 で
        // 見積もる: 自動の格子は残りの予算に合わせて小さくなる）
        let rows_n = (fl.len() * p.image * p.image) as u64;
        let table = rows_n * PSF_ROW_BYTES;
        lensbench_core::mem::need(
            table + psf::psf_bytes(p.pupil.unwrap_or(64), p.image),
            &format!("PSF result table of {rows_n} points"),
        )?;
        // 計算（自動の瞳の格子・同時に求める視野の数）は表の分を引いた予算で
        let rest = lensbench_core::mem::budget().saturating_sub(table);
        // 進み具合は視野 × 波長ごと
        let rows = lensbench_core::mem::with_budget(Some(rest), || {
            lensbench_core::par::with_steps("psf", steps_total(s, fl.len(), w), || {
                if p.huygens {
                    fl.iter().map(|&i| one(i)).collect::<Result<Vec<_>>>()
                } else {
                    // 同時に求める視野の数はメモリの予算で抑える
                    let per = psf::field_bytes(p.pupil, p.image);
                    lensbench_core::par::try_map_within(&fl, per, |&i| one(i))
                }
            })
        })?;
        for (i, r) in skip_vignetted(rows, &mut warn)? {
            crate::huygens::push_device(&mut dev, r.device.as_deref());
            axes.push(PsfAxes {
                field: i + 1,
                center: [r.center.0, r.center.1],
                plane: match r.plane {
                    PsfPlane::Image => Plane::Image,
                    PsfPlane::ChiefPerp => Plane::Chief,
                },
                e1: r.axes[0],
                e2: r.axes[1],
            });
            for (iy, row) in r.i.rows().enumerate() {
                for (ix, val) in row.iter().enumerate() {
                    v.push(PsfPoint {
                        field: i + 1,
                        x: r.i.x()[ix],
                        y: r.i.y()[iy],
                        i: *val,
                    });
                }
            }
            warn.extend(field_notes(i, r.warnings));
            samp.push(PsfSampling {
                field: i + 1,
                pupil: r.pupil,
                phase_step: r.phase_step,
                enclosed: r.enclosed,
                peak: r.peak,
                pixel: [r.pixel.0, r.pixel.1],
            });
        }
        // 自動の格子が重いとき（FFT は 1024 以上、Huygens は上限に当たったとき）
        let used: Vec<(usize, usize)> = samp.iter().map(|x| (x.field - 1, x.pupil)).collect();
        let limit = if p.huygens {
            huygens::HUYGENS_PUPIL_CAP
        } else {
            HEAVY_PSF_PUPIL
        };
        warn.extend(heavy_note(p.pupil.is_none(), &used, limit, "pupil"));
        warn.extend(coat_notes(s, p.polarization)?);
        Ok(PsfOut {
            unit: spot_unit(s),
            method: if p.huygens { "huygens" } else { "fft" }.into(),
            psf: v,
            axes,
            sampling: samp,
            warnings: warn,
            device: (!dev.is_empty()).then(|| dev.join(", ")),
        })
    }
}

// ---------------------------------------------------------------------------------- surface-mtf

/// Surface MTF の値の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OtfType {
    /// 絶対値（MTF）
    #[default]
    Modulus,
    /// 実部
    Real,
    /// 虚部
    Imaginary,
    /// 位相（単位は [`PhaseUnit`]）
    Phase,
    /// 矩形波の MTF（mtf だけ。Coltman の級数）
    Square,
}

/// OTF の位相の単位
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PhaseUnit {
    /// 度（OpticStudio の MTF の Phase と同じ）
    #[default]
    Deg,
    /// ラジアン
    Rad,
}

impl OtfType {
    pub(super) fn core(self, u: PhaseUnit) -> psf::OtfPart {
        match (self, u) {
            (OtfType::Modulus, _) => psf::OtfPart::Modulus,
            (OtfType::Real, _) => psf::OtfPart::Real,
            (OtfType::Imaginary, _) => psf::OtfPart::Imaginary,
            (OtfType::Phase, PhaseUnit::Deg) => psf::OtfPart::PhaseDeg,
            (OtfType::Phase, PhaseUnit::Rad) => psf::OtfPart::Phase,
            // 矩形波は正弦波の MTF の絶対値から（呼ぶ側で級数にする）
            (OtfType::Square, _) => psf::OtfPart::Modulus,
        }
    }

    /// 出力に書く位相の単位（位相のときだけ）
    pub(super) fn unit_out(self, u: PhaseUnit) -> Option<PhaseUnit> {
        (self == OtfType::Phase).then_some(u)
    }

    /// 矩形波の MTF は mtf だけ（ほかの解析の part では誤り）
    pub(super) fn not_square(self) -> Result<()> {
        if self == OtfType::Square {
            return Err(lensbench_core::Error::Invalid(
                "part square is only for mtf".into(),
            ));
        }
        Ok(())
    }

    /// 既定（絶対値）なら出力に書かない
    pub(super) fn is_modulus(&self) -> bool {
        *self == OtfType::Modulus
    }
}

/// Surface MTF の PSF の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceMtfMethod {
    /// FFT PSF から（OpticStudio の FFT Surface MTF）
    #[default]
    Fft,
    /// Huygens PSF から（OpticStudio の Huygens Surface MTF）
    Huygens,
}

/// Surface MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SurfaceMtfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// PSF the OTF is taken from: fft (default; OpticStudio's FFT Surface MTF) or huygens (the Huygens PSF on the image surface; OpticStudio's Huygens Surface MTF)
    pub method: SurfaceMtfMethod,
    /// Pupil grid side. For fft the image grid is twice as large with the default spacing, so the OTF is the full pupil autocorrelation (as OpticStudio's FFT Surface MTF with the same sampling)
    #[schemars(extend("x-min" = 8))]
    pub pupil: usize,
    /// Method huygens only: image grid side (128 if omitted). The frequency step is 1 / (image × pixel)
    pub image: Option<usize>,
    /// Method huygens only: image grid spacing [lens units] (1 / (2 × cutoff) on the image surface if omitted, so the frequencies reach the cutoff)
    pub pixel: Option<f64>,
    /// Value: modulus (MTF), real, imaginary or phase of the OTF (OpticStudio's MTF type)
    pub part: OtfType,
    /// Unit of the phase (part phase): deg (default, as in OpticStudio) or rad
    pub phase_unit: PhaseUnit,
    /// Method fft only: plane of the PSF: image (on the image surface) or chief (perpendicular to the chief ray, as in OpticStudio)
    pub plane: Plane,
    /// Largest frequency kept in x and y [cycles/mm; cycles per angle unit in afocal image space] (all if omitted, up to the cutoff of the shortest wavelength)
    pub max_freq: Option<f64>,
    /// Include coating transmission and Fresnel losses in the pupil amplitude (as in psf)
    pub polarization: bool,
}

impl Default for SurfaceMtfParams {
    fn default() -> Self {
        SurfaceMtfParams {
            field: None,
            wave: None,
            method: SurfaceMtfMethod::Fft,
            pupil: 64,
            image: None,
            pixel: None,
            part: OtfType::Modulus,
            phase_unit: PhaseUnit::Deg,
            plane: Plane::Image,
            max_freq: None,
            polarization: false,
        }
    }
}

/// Surface MTF の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceMtfRow {
    pub field: usize,
    /// x の周波数（列）
    pub fx: Vec<f64>,
    /// y の周波数（行）
    pub fy: Vec<f64>,
    /// 値（`values[iy][ix]`）。0 周波数の絶対値が 1
    #[serde(deserialize_with = "crate::nan::vv")]
    pub values: Vec<Vec<f64>>,
}

/// Surface MTF の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceMtfOut {
    pub unit: String,
    /// fft か huygens
    #[serde(default)]
    pub method: SurfaceMtfMethod,
    pub part: OtfType,
    /// 位相の単位（part phase のときだけ。無ければ rad: 0.14.0 の出力）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_unit: Option<PhaseUnit>,
    pub surfaces: Vec<SurfaceMtfRow>,
    pub warnings: Vec<String>,
    /// method huygens の和を計算した装置: cpu か「gpu: アダプタの名前」
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

pub(super) struct SurfaceMtf;

impl Analysis for SurfaceMtf {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[
            crate::compare::AxisKey {
                key: "fx",
                rerun: crate::compare::Rerun::No,
            },
            crate::compare::AxisKey {
                key: "fy",
                rerun: crate::compare::Rerun::No,
            },
        ]
    }
    type Params = SurfaceMtfParams;
    type Output = SurfaceMtfOut;
    figure_fns!(SurfaceMtfOut, figs_map::surface_mtf);
    fn meta(&self) -> Meta {
        Meta {
            name: "surface-mtf",
            about: "Surface MTF: the two-dimensional OTF (modulus, real or imaginary part, or phase) from the FFT PSF or the Huygens PSF, against the frequencies in x and y. Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &SurfaceMtfParams) -> Result<SurfaceMtfOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        if p.pupil < 8 {
            lensbench_core::invalid!("pupil must be 8 or more ({})", p.pupil);
        }
        if let Some(m) = p.max_freq {
            if !(m > 0.0) {
                lensbench_core::invalid!("max_freq must be positive ({m})");
            }
        }
        p.part.not_square()?;
        let part = p.part.core(p.phase_unit);
        let huy = p.method == SurfaceMtfMethod::Huygens;
        if huy && p.plane != Plane::Image {
            lensbench_core::invalid!(
                "method huygens computes the PSF on the image surface (plane image only)"
            );
        }
        if !huy && (p.image.is_some() || p.pixel.is_some()) {
            lensbench_core::invalid!("image and pixel are for method huygens");
        }
        if let Some(d) = p.pixel {
            if !(d > 0.0) {
                lensbench_core::invalid!("pixel must be positive ({d})");
            }
        }
        if p.image.is_some_and(|n| n < 8) {
            lensbench_core::invalid!("image must be 8 or more");
        }
        let dev = std::sync::Mutex::new(Vec::<String>::new());
        /// 値と、Huygens なら元の PSF の注意
        type Row = (SurfaceMtfRow, Vec<String>);
        let one = |i: usize| -> Result<(usize, Result<Row>)> {
            let pa = pol_amp(s, i, w, p.polarization)?;
            let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
            let q = if huy {
                let o = HuygensOpts {
                    pupil: Some(p.pupil),
                    image: p.image.unwrap_or(128),
                    pixel: p.pixel,
                    ..Default::default()
                };
                huygens::huygens_psf_with(s, FieldSel::Index(i), Waves::all_or(w), o, pa)
            } else {
                let o = PsfOpts {
                    pupil: Some(p.pupil),
                    image: 2 * p.pupil,
                    pixel: None,
                    plane: match p.plane {
                        Plane::Image => PsfPlane::Image,
                        Plane::Chief => PsfPlane::ChiefPerp,
                    },
                };
                psf::psf_with(s, FieldSel::Index(i), Waves::all_or(w), o, pa)
            };
            if let Ok(Some(d)) = q.as_ref().map(|q| q.device.clone()) {
                let mut v = dev.lock().unwrap_or_else(|e| e.into_inner());
                if !v.contains(&d) {
                    v.push(d);
                }
            }
            let r = q.map(|q| {
                let o = psf::otf_2d(&q, part);
                let keep = |f: &[f64]| -> Vec<usize> {
                    (0..f.len())
                        .filter(|&k| p.max_freq.is_none_or(|m| f[k].abs() <= m * (1.0 + 1e-12)))
                        .collect()
                };
                let (kx, ky) = (keep(&o.fx), keep(&o.fy));
                let row = SurfaceMtfRow {
                    field: i + 1,
                    fx: kx.iter().map(|&k| o.fx[k]).collect(),
                    fy: ky.iter().map(|&k| o.fy[k]).collect(),
                    values: ky
                        .iter()
                        .map(|&j| kx.iter().map(|&k| o.v[j][k]).collect())
                        .collect(),
                };
                let notes = if huy { q.warnings } else { Vec::new() };
                (row, field_notes(i, notes).collect())
            });
            keep_vignetted(i, r)
        };
        let fl = fields(s, p.field)?;
        // Huygens は 1 視野の中で並列に和をとり GPU も使うので、視野は順に
        let rows =
            lensbench_core::par::with_steps("surface-mtf", steps_total(s, fl.len(), w), || {
                if huy {
                    fl.iter().map(|&i| one(i)).collect::<Result<Vec<_>>>()
                } else {
                    // 同時に求める視野の数はメモリの予算で抑える（PSF と、像 2·瞳 の格子の複素数の OTF）
                    let ni = 2 * p.pupil;
                    let otf =
                        2 * lensbench_core::mem::size::C64 * lensbench_core::mem::area(ni, ni);
                    let per = psf::field_bytes(Some(p.pupil), ni) + otf;
                    lensbench_core::par::try_map_within(&fl, per, |&i| one(i))
                }
            })?;
        let mut warn = Vec::new();
        let (surfaces, notes): (Vec<_>, Vec<Vec<String>>) =
            skip_vignetted(rows, &mut warn)?.into_iter().unzip();
        warn.extend(notes.into_iter().flatten());
        warn.extend(coat_notes(s, p.polarization)?);
        let dev = dev.into_inner().unwrap_or_else(|e| e.into_inner());
        Ok(SurfaceMtfOut {
            unit: super::freq_unit(s),
            method: p.method,
            part: p.part,
            phase_unit: p.part.unit_out(p.phase_unit),
            surfaces,
            warnings: warn,
            device: (!dev.is_empty()).then(|| dev.join(", ")),
        })
    }
}
