//! 掃引の MTF: スルーフォーカス（mtf-focus）・フィールド MTF（mtf-field）・MTF Map（mtf-map）。各点の求め方は回折・Huygens・幾何

use super::{counts, mtf_loads};
use crate::analysis;
use crate::huygens::{self, HuygensOpts};
use crate::{psf, sweep};
use lensbench_core::mem::{size, Load};
use lensbench_core::Waves;
use lensbench_core::{Error, FieldSel, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::image::{OtfType, PhaseUnit};
use super::mtf_pixel::{pixel_mtf_of, with_pixel, with_pixel_focus, with_pixel_sweep};
use super::{
    coat_notes, field_unit, fields, freq_unit, map_axes, map_widths, pol_amp_at, wave, Axis,
    MtfDirs,
};
use super::{figs, figs_map, figure_fns};
use crate::registry::{Analysis, Cx, Meta};
use lensbench_core::pupil::PupilAmp;

// ----------------------------------------------------------------------------------- mtf-focus

/// スルーフォーカス・フィールド MTF の各点の MTF の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum MtfSource {
    /// 回折 MTF（mtf と同じ、瞳の重なりの求積）
    #[default]
    Fft,
    /// Huygens MTF（huygens-mtf と同じ）
    Huygens,
    /// 幾何 MTF（geo-mtf と同じ）
    Geometric,
}

/// 求め方と合わない設定を誤りに
fn check_source(
    m: MtfSource,
    diff_limit: bool,
    pupil: Option<usize>,
    pixel: Option<f64>,
) -> Result<()> {
    if diff_limit && m != MtfSource::Geometric {
        return Err(Error::Invalid("diff_limit is for method geometric".into()));
    }
    if (pupil.is_some() || pixel.is_some()) && m != MtfSource::Huygens {
        return Err(Error::Invalid(
            "pupil and pixel are for method huygens".into(),
        ));
    }
    Ok(())
}

/// Huygens・幾何の 1 点の MTF
struct One<'a> {
    method: MtfSource,
    w: Option<usize>,
    n: usize,
    diff_limit: bool,
    huy: HuygensOpts,
    freqs: &'a [f64],
    axes: MtfDirs,
    /// 膜・偏光の振幅を入れる（点ごとに作る）
    pol: bool,
    /// 掛ける画素の MTF の画素 [µm]（pixel_mtf）
    pixel: Option<[f64; 2]>,
}

impl<'a> One<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        method: MtfSource,
        w: Option<usize>,
        n: Option<usize>,
        diff_limit: bool,
        huy: HuygensOpts,
        freqs: &'a [f64],
        axes: MtfDirs,
        pol: bool,
        pixel: Option<[f64; 2]>,
    ) -> Self {
        One {
            method,
            w,
            n: n.unwrap_or(128),
            diff_limit,
            huy,
            freqs,
            axes,
            pol,
            pixel,
        }
    }

    /// 掃引の 1 点のメモリの見積もり: Huygens は 1 点の中で並列に和をとり記憶も多いので、点を並列にしない。
    /// 幾何 MTF は小さい
    fn bytes(&self) -> u64 {
        if self.method == MtfSource::Huygens {
            sweep::ONE_AT_A_TIME
        } else {
            0
        }
    }

    fn mtf(&self, s: &lensbench_core::System, f: FieldSel) -> Result<analysis::Mtf> {
        let ws = Waves::all_or(self.w);
        let pa = pol_amp_at(s, f, self.w, self.pol)?;
        let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
        let m = match self.method {
            MtfSource::Huygens => {
                huygens::huygens_mtf_axes(s, f, ws, self.huy, self.freqs, pa, self.axes.core())
            }
            _ => psf::geometric_mtf_amp(
                s,
                f,
                ws,
                self.n,
                self.freqs,
                self.diff_limit,
                self.axes.core(),
                pa,
            ),
        }?;
        with_pixel(s, f, self.w, self.axes, false, self.pixel, m)
    }
}

/// 回折 MTF の 1 点の値 part（pol なら膜・偏光の振幅を瞳に入れる。mtf の polarization と同じで、視野・系ごとに振幅を作る。
/// pixel なら画素の MTF を part の前に掛ける）
#[allow(clippy::too_many_arguments)]
fn fft_mtf_part(
    d: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    n: Option<usize>,
    freqs: &[f64],
    axes: MtfDirs,
    pol: bool,
    pixel: Option<[f64; 2]>,
    part: psf::OtfPart,
) -> Result<analysis::Mtf> {
    let pa = pol_amp_at(d, f, w, pol)?;
    let m = analysis::mtf_amp(
        d,
        f,
        Waves::all_or(w),
        n,
        freqs,
        Default::default(),
        None,
        pa.as_ref().map(|a| a as &dyn PupilAmp),
        axes.core(),
    )?;
    with_pixel(d, f, w, axes, true, pixel, m)?.part(part)
}

/// 実部・虚部・位相は method fft だけ
fn check_part(method: MtfSource, part: OtfType) -> Result<()> {
    part.not_square()?;
    if !part.is_modulus() && method != MtfSource::Fft {
        return Err(Error::Invalid(
            "part real, imaginary and phase are for method fft".into(),
        ));
    }
    Ok(())
}

/// スルーフォーカス MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MtfFocusParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequency [cycles/mm; cycles per angle unit in afocal image space] (required)
    pub freqs: Vec<f64>,
    /// Image shift range ±range [lens units] (+ along the light)
    pub range: f64,
    /// Number of shift points (from −range to +range)
    #[schemars(extend("x-min" = 1))]
    pub points: usize,
    /// How the MTF at each point is computed: fft (default; the diffraction MTF of mtf), huygens (the Huygens MTF of huygens-mtf) or geometric (the geometric MTF of geo-mtf)
    pub method: MtfSource,
    /// Approximate number of quadrature points: fft, for the pupil overlap (as in mtf; automatic if omitted); geometric, for the pupil (about n² points; 128 if omitted)
    pub n: Option<usize>,
    /// geometric: multiply by the diffraction-limited MTF (as in geo-mtf)
    pub diff_limit: bool,
    /// huygens: pupil grid side (automatic if omitted, as in huygens-mtf)
    pub pupil: Option<usize>,
    /// huygens: image grid side (as in huygens-mtf)
    #[schemars(extend("x-min" = 1))]
    pub image: usize,
    /// huygens: image grid spacing [mm] (1 / (2 × cutoff) if omitted)
    pub pixel: Option<f64>,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Include coating transmission and Fresnel losses (as in mtf, huygens-mtf and geo-mtf for each method)
    pub polarization: bool,
    /// fft: value: modulus (MTF, default), real, imaginary or phase of the OTF (as in mtf)
    pub part: OtfType,
    /// Unit of the phase (part phase): deg (default, as in OpticStudio) or rad
    pub phase_unit: PhaseUnit,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor), as in mtf: sinc(f·dx·a)·sinc(f·dy·b) of a full-fill a × b pixel for the frequency direction (dx, dy) of each curve at each point. The modulus gets its magnitude, part real, imaginary and phase the signed value
    pub pixel_mtf: bool,
}

impl Default for MtfFocusParams {
    fn default() -> Self {
        MtfFocusParams {
            field: None,
            wave: None,
            freqs: Vec::new(),
            range: 0.1,
            points: 11,
            method: MtfSource::Fft,
            n: None,
            diff_limit: false,
            pupil: None,
            image: 128,
            pixel: None,
            axes: MtfDirs::Field,
            polarization: false,
            part: OtfType::Modulus,
            phase_unit: PhaseUnit::Deg,
            pixel_mtf: false,
        }
    }
}

/// スルーフォーカス MTF の 1 点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FocusRow {
    pub field: usize,
    #[serde(deserialize_with = "crate::nan::f")]
    pub freq: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub dz: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub tangential: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub sagittal: f64,
}

/// スルーフォーカス MTF の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfFocusOut {
    pub unit: String,
    /// 値の種類（絶対値なら省く）
    #[serde(default, skip_serializing_if = "OtfType::is_modulus")]
    pub part: OtfType,
    /// 位相の単位（part phase のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_unit: Option<PhaseUnit>,
    pub through_focus: Vec<FocusRow>,
    pub warnings: Vec<String>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
}

pub(super) struct MtfFocus;

impl Analysis for MtfFocus {
    type Params = MtfFocusParams;
    type Output = MtfFocusOut;
    figure_fns!(MtfFocusOut, figs::mtf_focus);
    fn meta(&self) -> Meta {
        Meta {
            name: "mtf-focus",
            about: "Through-focus MTF (diffraction, Huygens or geometric MTF with the image shifted over ±range in points steps). Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &MtfFocusParams) -> Vec<Load> {
        let mut v = mtf_loads(p.n, p.pupil, p.image);
        let (nf, _) = counts(cx, p.field, p.wave);
        let row = 2 * nf * p.freqs.len().max(1) as u64 * size::CELL;
        v.push(Load::new("points", &[p.points], row));
        v
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &MtfFocusParams) -> Result<MtfFocusOut> {
        if p.freqs.is_empty() {
            return Err(Error::Invalid("freqs (frequencies) are needed".into()));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        Waves::all_or(w).weighted(s)?;
        check_source(p.method, p.diff_limit, p.pupil, p.pixel)?;
        check_part(p.method, p.part)?;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let huy = HuygensOpts {
            pupil: p.pupil,
            image: p.image,
            pixel: p.pixel,
            ..HuygensOpts::default()
        };
        let dz = sweep::steps_sym(p.range, p.points);
        let (mut v, mut warn) = (Vec::new(), Vec::new());
        for i in fields(s, p.field)? {
            let f = FieldSel::Index(i);
            let m = match p.method {
                MtfSource::Fft if p.polarization || !p.part.is_modulus() => {
                    sweep::through_focus_with(
                        s,
                        f,
                        &p.freqs,
                        &dz,
                        // 見積もりは元の系で見る（像面をずらしても瞳の標本の数はほぼ同じ）
                        analysis::point_bytes(s, f, w, p.n, p.freqs.len()),
                        |d, f| {
                            fft_mtf_part(
                                d,
                                f,
                                w,
                                p.n,
                                &p.freqs,
                                p.axes,
                                p.polarization,
                                pixel,
                                p.part.core(p.phase_unit),
                            )
                        },
                    )
                }
                MtfSource::Fft => {
                    let mut m = sweep::through_focus_mtf(
                        s,
                        f,
                        Waves::all_or(w),
                        p.n,
                        &p.freqs,
                        &dz,
                        p.axes.core(),
                    );
                    with_pixel_focus(s, f, w, p.axes, true, pixel, &mut m)?;
                    m
                }
                _ => {
                    let one = One::new(
                        p.method,
                        w,
                        p.n,
                        p.diff_limit,
                        huy,
                        &p.freqs,
                        p.axes,
                        p.polarization,
                        None,
                    );
                    let mut m =
                        sweep::through_focus_with(s, f, &p.freqs, &dz, one.bytes(), |d, f| {
                            one.mtf(d, f)
                        });
                    with_pixel_focus(s, f, w, p.axes, false, pixel, &mut m)?;
                    m
                }
            };
            for (k, &f) in p.freqs.iter().enumerate() {
                for (j, &z) in dz.iter().enumerate() {
                    v.push(FocusRow {
                        field: i + 1,
                        freq: f,
                        dz: z,
                        tangential: m.tan[k][j],
                        sagittal: m.sag[k][j],
                    });
                }
            }
            warn.extend(
                m.warnings
                    .iter()
                    .map(|x| format!("field {}: {e}", i + 1, e = x)),
            );
        }
        Ok(MtfFocusOut {
            unit: freq_unit(s),
            part: p.part,
            phase_unit: p.part.unit_out(p.phase_unit),
            through_focus: v,
            warnings: [warn, coat_notes(s, p.polarization)?].concat(),
            pixel_mtf_um: pixel,
        })
    }
}

// ----------------------------------------------------------------------------------- mtf-field

/// フィールド MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MtfFieldParams {
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequency [cycles/mm; cycles per angle unit in afocal image space] (required)
    pub freqs: Vec<f64>,
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 1))]
    pub points: usize,
    /// Field direction (y, x, -y or -x)
    pub axis: Axis,
    /// How the MTF at each point is computed: fft (default; the diffraction MTF of mtf), huygens (the Huygens MTF of huygens-mtf) or geometric (the geometric MTF of geo-mtf)
    pub method: MtfSource,
    /// Approximate number of quadrature points: fft, for the pupil overlap (as in mtf; automatic if omitted); geometric, for the pupil (about n² points; 128 if omitted)
    pub n: Option<usize>,
    /// geometric: multiply by the diffraction-limited MTF (as in geo-mtf)
    pub diff_limit: bool,
    /// huygens: pupil grid side (automatic if omitted, as in huygens-mtf)
    pub pupil: Option<usize>,
    /// huygens: image grid side (as in huygens-mtf)
    #[schemars(extend("x-min" = 1))]
    pub image: usize,
    /// huygens: image grid spacing [mm] (1 / (2 × cutoff) if omitted)
    pub pixel: Option<f64>,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Include coating transmission and Fresnel losses (as in mtf, huygens-mtf and geo-mtf for each method)
    pub polarization: bool,
    /// fft: value: modulus (MTF, default), real, imaginary or phase of the OTF (as in mtf)
    pub part: OtfType,
    /// Unit of the phase (part phase): deg (default, as in OpticStudio) or rad
    pub phase_unit: PhaseUnit,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor), as in mtf: sinc(f·dx·a)·sinc(f·dy·b) of a full-fill a × b pixel for the frequency direction (dx, dy) of each curve at each point. The modulus gets its magnitude, part real, imaginary and phase the signed value
    pub pixel_mtf: bool,
}

impl Default for MtfFieldParams {
    fn default() -> Self {
        MtfFieldParams {
            wave: None,
            freqs: Vec::new(),
            points: 11,
            axis: Axis::Y,
            method: MtfSource::Fft,
            n: None,
            diff_limit: false,
            pupil: None,
            image: 128,
            pixel: None,
            axes: MtfDirs::Field,
            polarization: false,
            part: OtfType::Modulus,
            phase_unit: PhaseUnit::Deg,
            pixel_mtf: false,
        }
    }
}

/// フィールド MTF の 1 点
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FieldRow {
    #[serde(deserialize_with = "crate::nan::f")]
    pub freq: f64,
    /// 正規化視野
    #[serde(deserialize_with = "crate::nan::f")]
    pub h: f64,
    /// 視野の値（系の視野の単位）
    #[serde(deserialize_with = "crate::nan::f")]
    pub field_value: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub tangential: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub sagittal: f64,
}

/// フィールド MTF の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfFieldOut {
    pub unit: String,
    /// 値の種類（絶対値なら省く）
    #[serde(default, skip_serializing_if = "OtfType::is_modulus")]
    pub part: OtfType,
    /// 位相の単位（part phase のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_unit: Option<PhaseUnit>,
    pub field_mtf: Vec<FieldRow>,
    pub warnings: Vec<String>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
}

pub(super) struct MtfField;

impl Analysis for MtfField {
    type Params = MtfFieldParams;
    type Output = MtfFieldOut;
    figure_fns!(MtfFieldOut, figs::mtf_field);
    fn meta(&self) -> Meta {
        Meta {
            name: "mtf-field",
            about:
                "Field MTF (diffraction, Huygens or geometric MTF at points steps of the normalized field 0 to 1). Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &MtfFieldParams) -> Vec<Load> {
        let mut v = mtf_loads(p.n, p.pupil, p.image);
        let row = 4 * p.freqs.len().max(1) as u64 * size::CELL;
        v.push(Load::new("points", &[p.points], row));
        v
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &MtfFieldParams) -> Result<MtfFieldOut> {
        if p.freqs.is_empty() {
            return Err(Error::Invalid("freqs (frequencies) are needed".into()));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let ax = p.axis.core();
        let h = sweep::steps01(p.points);
        let ws = Waves::all_or(w).weighted(s)?;
        check_source(p.method, p.diff_limit, p.pupil, p.pixel)?;
        check_part(p.method, p.part)?;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let m = match p.method {
            MtfSource::Fft if p.polarization || !p.part.is_modulus() => sweep::field_mtf_with(
                s,
                ax,
                &h,
                &p.freqs,
                |d, f| analysis::point_bytes(d, f, w, p.n, p.freqs.len()),
                |d, f| {
                    fft_mtf_part(
                        d,
                        f,
                        w,
                        p.n,
                        &p.freqs,
                        p.axes,
                        p.polarization,
                        pixel,
                        p.part.core(p.phase_unit),
                    )
                },
            ),
            MtfSource::Fft => {
                let mut m = sweep::field_mtf(s, ax, &h, ws, p.n, &p.freqs, p.axes.core());
                with_pixel_sweep(s, w, p.axes, true, pixel, |h| ax.sel(h), &mut m)?;
                m
            }
            _ => {
                let huy = HuygensOpts {
                    pupil: p.pupil,
                    image: p.image,
                    pixel: p.pixel,
                    ..HuygensOpts::default()
                };
                let one = One::new(
                    p.method,
                    w,
                    p.n,
                    p.diff_limit,
                    huy,
                    &p.freqs,
                    p.axes,
                    p.polarization,
                    pixel,
                );
                sweep::field_mtf_with(
                    s,
                    ax,
                    &h,
                    &p.freqs,
                    |_, _| one.bytes(),
                    |d, f| one.mtf(d, f),
                )
            }
        };
        let mut v = Vec::new();
        for (k, &f) in p.freqs.iter().enumerate() {
            for (j, &hh) in h.iter().enumerate() {
                v.push(FieldRow {
                    freq: f,
                    h: hh,
                    field_value: ax.value(s, hh),
                    tangential: m.tan[k][j],
                    sagittal: m.sag[k][j],
                });
            }
        }
        Ok(MtfFieldOut {
            unit: freq_unit(s),
            part: p.part,
            phase_unit: p.part.unit_out(p.phase_unit),
            field_mtf: v,
            warnings: [m.warnings, coat_notes(s, p.polarization)?].concat(),
            pixel_mtf_um: pixel,
        })
    }
}

// ------------------------------------------------------------------------------------- mtf-map

/// MTF Map の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MtfMapParams {
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequency [cycles/mm; cycles per angle unit in afocal image space] (required)
    pub freqs: Vec<f64>,
    /// Number of field points in x
    #[schemars(extend("x-min" = 1))]
    pub nx: usize,
    /// Number of field points in y
    #[schemars(extend("x-min" = 1))]
    pub ny: usize,
    /// Full width of the field grid in x [field units, degrees or lens units], centered on 0. 0.7 times the largest radial field if omitted (as OpticStudio's MTF Map)
    pub width_x: Option<f64>,
    /// Full width of the field grid in y [field units]. Same as width_x if omitted
    pub width_y: Option<f64>,
    /// How the MTF at each point is computed: fft (default; the diffraction MTF of mtf), huygens (the Huygens MTF of huygens-mtf) or geometric (the geometric MTF of geo-mtf)
    pub method: MtfSource,
    /// Approximate number of quadrature points: fft, for the pupil overlap (as in mtf; automatic if omitted); geometric, for the pupil (about n² points; 128 if omitted)
    pub n: Option<usize>,
    /// geometric: multiply by the diffraction-limited MTF (as in geo-mtf)
    pub diff_limit: bool,
    /// huygens: pupil grid side (automatic if omitted, as in huygens-mtf)
    pub pupil: Option<usize>,
    /// huygens: image grid side (as in huygens-mtf)
    #[schemars(extend("x-min" = 1))]
    pub image: usize,
    /// huygens: image grid spacing [mm] (1 / (2 × cutoff) if omitted)
    pub pixel: Option<f64>,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Include coating transmission and Fresnel losses (as in mtf, huygens-mtf and geo-mtf for each method)
    pub polarization: bool,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor), as in mtf: sinc(f·dx·a)·sinc(f·dy·b) of a full-fill a × b pixel for the frequency direction (dx, dy) of each curve at each point. The modulus gets its magnitude, part real, imaginary and phase the signed value
    pub pixel_mtf: bool,
}

impl Default for MtfMapParams {
    fn default() -> Self {
        MtfMapParams {
            wave: None,
            freqs: Vec::new(),
            nx: 11,
            ny: 11,
            width_x: None,
            width_y: None,
            method: MtfSource::Fft,
            n: None,
            diff_limit: false,
            pupil: None,
            image: 128,
            pixel: None,
            axes: MtfDirs::Field,
            polarization: false,
            pixel_mtf: false,
        }
    }
}

/// MTF Map の 1 つの周波数の地図
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfMapGrid {
    #[serde(deserialize_with = "crate::nan::f")]
    pub freq: f64,
    /// 子午の MTF（`tangential[iy][ix]`、視野 y[iy]・x[ix]）。求まらない点は null
    #[serde(deserialize_with = "crate::nan::vv")]
    pub tangential: Vec<Vec<f64>>,
    /// 球欠の MTF
    #[serde(deserialize_with = "crate::nan::vv")]
    pub sagittal: Vec<Vec<f64>>,
}

/// MTF Map の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfMapOut {
    pub unit: String,
    /// 視野の単位（deg か長さ）
    pub field_unit: String,
    /// 視野の x の値（列）
    pub x: Vec<f64>,
    /// 視野の y の値（行）
    pub y: Vec<f64>,
    pub maps: Vec<MtfMapGrid>,
    pub warnings: Vec<String>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
}

pub(super) struct MtfMap;

impl Analysis for MtfMap {
    type Params = MtfMapParams;
    type Output = MtfMapOut;
    figure_fns!(MtfMapOut, figs_map::mtf_map);
    fn meta(&self) -> Meta {
        Meta {
            name: "mtf-map",
            about: "MTF map: diffraction, Huygens or geometric MTF on an nx × ny grid of fields (field values centered on 0). Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &MtfMapParams) -> Vec<Load> {
        let mut v = mtf_loads(p.n, p.pupil, p.image);
        let row = 2 * p.freqs.len().max(1) as u64 * size::CELL;
        v.push(Load::new("field grid", &[p.nx, p.ny], row));
        v
    }
    fn field_sizes(&self) -> &'static [&'static str] {
        &["width_x", "width_y"]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &MtfMapParams) -> Result<MtfMapOut> {
        if p.freqs.is_empty() {
            return Err(Error::Invalid("freqs (frequencies) are needed".into()));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let ws = Waves::all_or(w).weighted(s)?;
        check_source(p.method, p.diff_limit, p.pupil, p.pixel)?;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let (wx, wy) = map_widths(s, p.width_x, p.width_y, 0.7)?;
        let (pts, cols) = sweep::field_grid(s, wx, wy, p.nx, p.ny);
        let m = match p.method {
            MtfSource::Fft if p.polarization => sweep::map_mtf_with(
                s,
                &pts,
                &p.freqs,
                |d, f| analysis::point_bytes(d, f, w, p.n, p.freqs.len()),
                |d, f| {
                    fft_mtf_part(
                        d,
                        f,
                        w,
                        p.n,
                        &p.freqs,
                        p.axes,
                        true,
                        pixel,
                        psf::OtfPart::Modulus,
                    )
                },
            ),
            MtfSource::Fft => {
                let mut m = sweep::map_mtf(s, &pts, ws, p.n, &p.freqs, p.axes.core());
                let at = |k: f64| {
                    let (x, y) = pts[k as usize];
                    FieldSel::Norm(x, y)
                };
                with_pixel_sweep(s, w, p.axes, true, pixel, at, &mut m)?;
                m
            }
            _ => {
                let huy = HuygensOpts {
                    pupil: p.pupil,
                    image: p.image,
                    pixel: p.pixel,
                    ..HuygensOpts::default()
                };
                let one = One::new(
                    p.method,
                    w,
                    p.n,
                    p.diff_limit,
                    huy,
                    &p.freqs,
                    p.axes,
                    p.polarization,
                    pixel,
                );
                sweep::map_mtf_with(s, &pts, &p.freqs, |_, _| one.bytes(), |d, f| one.mtf(d, f))
            }
        };
        let (xs, ys) = map_axes(s, &pts, cols);
        let maps = p
            .freqs
            .iter()
            .enumerate()
            .map(|(k, &f)| MtfMapGrid {
                freq: f,
                tangential: m.tan[k].chunks(cols).map(|r| r.to_vec()).collect(),
                sagittal: m.sag[k].chunks(cols).map(|r| r.to_vec()).collect(),
            })
            .collect();
        Ok(MtfMapOut {
            unit: freq_unit(s),
            field_unit: field_unit(s),
            x: xs,
            y: ys,
            maps,
            warnings: [m.warnings, coat_notes(s, p.polarization)?].concat(),
            pixel_mtf_um: pixel,
        })
    }
}
