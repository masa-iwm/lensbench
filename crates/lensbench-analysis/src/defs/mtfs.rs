//! 回折 MTF・スルーフォーカス・フィールド MTF・幾何 MTF・Huygens MTF

use crate::analysis::{self, MtfMethod};
use crate::huygens::{self, HuygensDevice, HuygensOpts};
use crate::{psf, sweep};
use lensbench_core::Waves;
use lensbench_core::{Error, FieldSel, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::image::{OtfType, PhaseUnit};
use super::{
    coat_notes, field_unit, fields, freq_unit, freqs_for, heavy_note, keep_vignetted, map_axes,
    map_widths, pol_amp, pol_amp_at, skip_vignetted, steps_total, wave, Axis, MtfDirs, MtfRow,
    WaveMtf,
};

/// 回折 MTF の自動の点数 n がこれ以上なら重いと知らせる（[`heavy_note`]。FFT の標本は直径に 2n 点）
const HEAVY_MTF_N: usize = 512;
/// 自動の点数を上限で止めたとき、半分の点数との MTF の差がこれより小さければ値はほぼ正しいとみる（例題の E0・E1 を
/// 上限 1024 で止めると差は 0.02〜0.03 で、本当の誤差は 0.01 未満。図では見分けられない）
const CAPPED_MTF_OK: f64 = 0.03;
use super::mtf_pixel::{pixel_mtf_of, with_pixel};
use super::{figs, figs_map, figure_fns};
use crate::registry::{Analysis, Cx, Meta};
use lensbench_core::pupil::PupilAmp;

// ----------------------------------------------------------------------------------------- mtf

/// 回折 MTF の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum MtfHow {
    /// 瞳の格子を 1 度追跡して補間の求積。求積点が 1024 を超え周波数が 8 個以上なら FFT（n を省いたとき）
    #[default]
    Auto,
    /// 求積点の数が多い系でも FFT に切り替えず、補間の求積で求める
    Interp,
    /// 求積点の OPD をすべて直接追跡する（遅い、確かめ用）
    Direct,
    /// 瞳関数の自己相関を FFT で全周波数まとめて求める（既定との差は 1e-4 程度）
    Fft,
}

/// 回折 MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MtfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequencies [cycles/mm; cycles per angle unit in afocal image space]. If omitted, freq_steps equal steps from 0 to the limit (max_freq, 0.95 times the cutoff by default)
    pub freqs: Option<Vec<f64>>,
    /// Upper limit when frequencies are omitted [cycles/mm; cycles per angle unit in afocal image space]. 0.95 times the cutoff if omitted
    pub max_freq: Option<f64>,
    /// Number of steps when frequencies are omitted (equal steps from 0 to the limit; steps + 1 points)
    #[schemars(extend("x-min" = 1))]
    pub freq_steps: usize,
    /// Approximate number of quadrature points for the pupil overlap (about n² points). Chosen automatically from the OPD slope if omitted
    pub n: Option<usize>,
    /// Method: auto, interp, direct or fft
    pub method: MtfHow,
    /// Also output the MTF of each wavelength besides the polychromatic one ("waves"; faster than separate runs because the per-wavelength computation is reused). Can't be used with wave
    pub each_wave: bool,
    /// Include coating transmission and Fresnel losses in the pupil amplitude (with the system's input polarization, unpolarized by default, and coatings; like OpticStudio's Use Polarization). The system's pupil apodization is always included
    pub polarization: bool,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Value: modulus (MTF, default), real, imaginary or phase of the OTF (OpticStudio's MTF type). The phase is relative to the chief ray image point of each wavelength. square: the square-wave MTF (response to a bar target, from the series 4/π Σ (−1)^((k−1)/2) MTF(k f)/k over odd k up to the cutoff, as in OpticStudio's Square Wave type)
    pub part: OtfType,
    /// Unit of the phase (part phase): deg (default, as in OpticStudio) or rad
    pub phase_unit: PhaseUnit,
    /// Also output the diffraction-limited MTF ("diffraction_limit": an aberration-free circular pupil with the on-axis cutoff of each wavelength, weighted by the wavelength weights when polychromatic; the square-wave MTF of it with part square), as OpticStudio's Show Diffraction Limit. Only with part modulus or square
    pub show_diff_limit: bool,
    /// Upper limit of the automatic n (when n is omitted). If the OPD slope of a field asks for more, that field uses n_max and a warning says the wavefront phase is undersampled (the GUI sets 1024 so that a strongly aberrated system opens quickly). The warning also gives how much the MTF changes from half that sampling
    #[schemars(extend("x-min" = 16))]
    pub n_max: Option<usize>,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor): a full-fill rectangular pixel a × b along the image surface x and y gives sinc(f·dx·a)·sinc(f·dy·b) for the frequency direction (dx, dy) of each curve (sinc x = sin πx / πx). The modulus gets its magnitude, the complex OTF (part real, imaginary, phase) the signed value. Not applied to the diffraction limit curve
    pub pixel_mtf: bool,
}

impl Default for MtfParams {
    fn default() -> Self {
        MtfParams {
            field: None,
            wave: None,
            freqs: None,
            max_freq: None,
            freq_steps: 20,
            n: None,
            n_max: None,
            method: MtfHow::Auto,
            each_wave: false,
            polarization: false,
            axes: MtfDirs::Field,
            part: OtfType::Modulus,
            phase_unit: PhaseUnit::Deg,
            show_diff_limit: false,
            pixel_mtf: false,
        }
    }
}

/// 回折限界の MTF（mtf の show_diff_limit）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfDiffLimit {
    /// 周波数（最初の視野の周波数）
    #[serde(deserialize_with = "crate::nan::v")]
    pub freqs: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub tangential: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub sagittal: Vec<f64>,
}

/// MTF の結果（mtf・huygens-mtf）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MtfOut {
    pub unit: String,
    /// 求め方（huygens-mtf は huygens）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// 値の種類（絶対値なら省く）
    #[serde(default, skip_serializing_if = "OtfType::is_modulus")]
    pub part: OtfType,
    /// 位相の単位（part phase のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_unit: Option<PhaseUnit>,
    pub mtf: Vec<MtfRow>,
    /// 注意（polarization のときの系の膜の注意など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// huygens-mtf の和を計算した装置: cpu か「gpu: アダプタの名前」（視野で違えば , で並べる）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// 回折限界の MTF（mtf の show_diff_limit のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffraction_limit: Option<MtfDiffLimit>,
    /// 像面の検出器のセンサのナイキスト周波数 1 / (2 × 画素) [cycles/mm]（x, y）。センサのある検出器を置いたプロジェクトだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nyquist: Option<[f64; 2]>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
}

/// 像面の検出器のセンサのナイキスト周波数 [cycles/mm]（アフォーカル像空間・検出器なしは None。読めなければ注意へ）
fn detector_nyquist(cx: &Cx<'_>, warnings: &mut Vec<String>) -> Option<[f64; 2]> {
    if cx.system.afocal {
        return None;
    }
    crate::detector::DetectorPixels::of(cx, warnings).map(|d| d.nyquist_cycles_mm())
}

/// 矩形波の MTF の級数の奇数 k の k f（f > 0、k f ≤ top）を fs に足した周波数の並び（重なりは除く）
fn square_freqs(fs: &[f64], top: f64) -> Vec<f64> {
    let mut out: Vec<f64> = fs.to_vec();
    let mut seen: std::collections::HashSet<u64> = fs.iter().map(|f| f.to_bits()).collect();
    for &f in fs {
        if !(f > 0.0) {
            continue;
        }
        let mut k = 3.0;
        while k * f <= top {
            if seen.insert((k * f).to_bits()) {
                out.push(k * f);
            }
            k += 2.0;
        }
    }
    out
}

/// 矩形波の MTF（Coltman の級数）: S(f) = 4/π Σ_{k 奇数} (−1)^((k−1)/2) M(k f) / k。M は ext の周波数での正弦波の
/// MTF（[`square_freqs`] の並び）。top を超える k f の項は 0（遮断周波数の外）。f = 0 は 1
fn square_from(fs: &[f64], ext: &[f64], m: &[f64], top: f64) -> Vec<f64> {
    let at: std::collections::HashMap<u64, f64> =
        ext.iter().zip(m).map(|(f, v)| (f.to_bits(), *v)).collect();
    fs.iter()
        .map(|&f| {
            if f == 0.0 {
                return 1.0;
            }
            let f = f.abs();
            let mut sum = 0.0;
            let mut k = 1.0;
            let mut sign = 1.0;
            while k * f <= top {
                let kf = if k == 1.0 { f } else { k * f };
                sum += sign * at.get(&kf.to_bits()).copied().unwrap_or(f64::NAN) / k;
                k += 2.0;
                sign = -sign;
            }
            4.0 / std::f64::consts::PI * sum
        })
        .collect()
}

/// [`analysis::Mtf`]（ext の周波数）を周波数 fs の矩形波の MTF に
fn square_mtf(m: analysis::Mtf, fs: &[f64], top: f64) -> analysis::Mtf {
    analysis::Mtf {
        tan: square_from(fs, &m.freqs, &m.tan, top),
        sag: square_from(fs, &m.freqs, &m.sag, top),
        freqs: fs.to_vec(),
        otf: None,
        ..m
    }
}

/// 波長 w（None なら重みのある全波長）の視野 f の遮断周波数の最大（矩形波の級数の打ち切り）
fn top_cutoff(
    s: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    axes: MtfDirs,
) -> Result<f64> {
    let ws: Vec<usize> = match w {
        Some(w) => vec![w],
        None => (0..s.wavelengths.len())
            .filter(|&k| s.weights[k] > 0.0)
            .collect(),
    };
    let mut top: f64 = 0.0;
    for k in ws {
        let c = analysis::mtf_cutoff_axes(s, f, k, axes.core())?;
        top = top.max(c.tan).max(c.sag);
    }
    Ok(top)
}

/// 回折限界の MTF（円形の瞳、軸上の遮断周波数）。多色は波長の重みで平均。square なら矩形波の MTF
fn diff_limit_curve(
    s: &lensbench_core::System,
    freqs: &[f64],
    w: Option<usize>,
    axes: MtfDirs,
    square: bool,
) -> Result<MtfDiffLimit> {
    let ws: Vec<usize> = match w {
        Some(w) => vec![w],
        None => (0..s.wavelengths.len())
            .filter(|&k| s.weights[k] > 0.0)
            .collect(),
    };
    let axis = FieldSel::Norm(0.0, 0.0);
    let cuts = ws
        .iter()
        .map(|&k| Ok((k, analysis::mtf_cutoff_axes(s, axis, k, axes.core())?)))
        .collect::<Result<Vec<_>>>()?;
    let wsum: f64 = ws
        .iter()
        .map(|&k| if w.is_some() { 1.0 } else { s.weights[k] })
        .sum();
    let dl = |f: f64, tan: bool| -> f64 {
        cuts.iter()
            .map(|(k, c)| {
                let wt = if w.is_some() { 1.0 } else { s.weights[*k] };
                wt * psf::diffraction_limit(f / if tan { c.tan } else { c.sag })
            })
            .sum::<f64>()
            / wsum
    };
    let top = cuts
        .iter()
        .fold(0.0f64, |t, (_, c)| t.max(c.tan).max(c.sag));
    let curve = |tan: bool| -> Vec<f64> {
        if !square {
            return freqs.iter().map(|&f| dl(f, tan)).collect();
        }
        let ext = square_freqs(freqs, top);
        let m: Vec<f64> = ext.iter().map(|&f| dl(f, tan)).collect();
        square_from(freqs, &ext, &m, top)
    };
    Ok(MtfDiffLimit {
        freqs: freqs.to_vec(),
        tangential: curve(true),
        sagittal: curve(false),
    })
}

pub(super) struct Mtf;

impl Analysis for Mtf {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "freqs",
            rerun: crate::compare::Rerun::Points("freqs"),
        }]
    }
    type Params = MtfParams;
    type Output = MtfOut;
    figure_fns!(MtfOut, |o: &MtfOut, fx| figs::mtf(
        crate::figure::Text::new("FFT MTF"),
        &o.mtf,
        &o.unit,
        o.part,
        o.phase_unit,
        o.diffraction_limit.as_ref(),
        o.nyquist,
        &o.warnings,
        fx
    ));
    fn meta(&self) -> Meta {
        Meta {
            name: "mtf",
            about: "Diffraction MTF (modulation, tangential and sagittal). Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &MtfParams) -> Result<MtfOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        if p.each_wave && w.is_some() {
            return Err(Error::Invalid("each_wave can't be used with wave".into()));
        }
        let method = match p.method {
            MtfHow::Auto => MtfMethod::Auto,
            MtfHow::Interp => MtfMethod::Interp,
            MtfHow::Direct => MtfMethod::Direct,
            MtfHow::Fft => MtfMethod::Fft,
        };
        // 視野ごとに独立なので並列に（視野の中も波長・周波数ごとに並列。値はスレッド数によらず同じ）
        if p.show_diff_limit && !matches!(p.part, OtfType::Modulus | OtfType::Square) {
            return Err(Error::Invalid(
                "show_diff_limit is for part modulus and square".into(),
            ));
        }
        if p.n_max.is_some_and(|m| m < 16) {
            return Err(Error::Invalid("n_max must be 16 or more".into()));
        }
        let square = p.part == OtfType::Square;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let fl = fields(s, p.field)?;
        // 視野 i の点数: n か、自動（n_max があれば、波長ごとの自動の点数の最大が n_max を超えるとき n_max）と、上限で
        // 止めたときの自動の点数
        let points = |f: FieldSel| -> Result<(Option<usize>, Option<usize>)> {
            let (None, Some(m)) = (p.n, p.n_max) else {
                return Ok((p.n, None));
            };
            let ws: Vec<usize> = match w {
                Some(w) => vec![w],
                None => (0..s.wavelengths.len())
                    .filter(|&k| s.weights[k] > 0.0)
                    .collect(),
            };
            let mut want = 0;
            for k in ws {
                want = want.max(analysis::mtf_points(analysis::opd_slope_max(s, f, k)?));
            }
            Ok(if want > m {
                (Some(m), Some(want))
            } else {
                (None, None)
            })
        };
        let mtf_row = |i: usize| -> Result<(MtfRow, Option<(usize, f64)>)> {
            let fs0 = freqs_for(s, i, w, &p.freqs, p.max_freq, p.freq_steps, p.axes)?;
            let f = FieldSel::Index(i);
            let (n, capped) = points(f)?;
            // 矩形波は級数の k f の正弦波の MTF も求める（遮断周波数まで）
            let top = if square {
                top_cutoff(s, f, w, p.axes)?
            } else {
                0.0
            };
            let fs = if square {
                square_freqs(&fs0, top)
            } else {
                fs0.clone()
            };
            let fin = |m: analysis::Mtf| -> Result<analysis::Mtf> {
                let m = with_pixel(s, i, w, p.axes, pixel, m)?;
                if square {
                    Ok(square_mtf(m, &fs0, top))
                } else {
                    m.part(p.part.core(p.phase_unit))
                }
            };
            let pa = pol_amp(s, i, w, p.polarization)?;
            let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
            let calc = |n: Option<usize>| -> Result<MtfRow> {
                Ok(if p.each_wave {
                    let mw = analysis::mtf_waves_amp(s, f, n, &fs, method, pa, p.axes.core())?;
                    let mut r = MtfRow::of(i, fin(mw.poly)?);
                    let waves = mw
                        .waves
                        .into_iter()
                        .enumerate()
                        .map(|(k, m)| {
                            let m = fin(m)?;
                            Ok(WaveMtf {
                                wave: k + 1,
                                tangential: m.tan,
                                sagittal: m.sag,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    r.waves = Some(waves);
                    r
                } else {
                    MtfRow::of(
                        i,
                        analysis::mtf_amp(
                            s,
                            f,
                            Waves::all_or(w),
                            n,
                            &fs,
                            method,
                            None,
                            pa,
                            p.axes.core(),
                        )
                        .and_then(fin)?,
                    )
                })
            };
            let row = calc(n)?;
            // 上限で止めたとき: 半分の点数との差（誤差のおおよその上限の目安）
            let capped = match capped {
                Some(want) => {
                    let h = calc(n.map(|m| m / 2))?;
                    let d = row
                        .tangential
                        .iter()
                        .chain(&row.sagittal)
                        .zip(h.tangential.iter().chain(&h.sagittal))
                        .map(|(a, b)| (a - b).abs())
                        .filter(|d| d.is_finite())
                        .fold(0.0, f64::max);
                    Some((want, d))
                }
                None => None,
            };
            Ok((row, capped))
        };
        // 進み具合は視野 × 波長ごと（each_wave も波長ごと）
        let rows = lensbench_core::par::with_steps("mtf", steps_total(s, fl.len(), w), || {
            lensbench_core::par::try_map(&fl, |&i| keep_vignetted(i, mtf_row(i)))
        })?;
        let mut warnings = coat_notes(s, p.polarization)?;
        let v = skip_vignetted(rows, &mut warnings)?;
        // 上限で止めた視野（自動の点数のいちばん大きい視野、同じなら番号の小さい方）
        // 半分の点数との差は止めた視野の最大。差が小さければ値はほぼ正しいので「誤りかもしれない」とは言わない
        if let Some((r, (want, _))) = v
            .iter()
            .rev()
            .filter_map(|(r, c)| Some((r, (*c)?)))
            .max_by_key(|x| x.1 .0)
        {
            let d = v
                .iter()
                .filter_map(|x| x.1.map(|c| c.1))
                .fold(0.0, f64::max);
            let field = r.field;
            let cap = p.n_max.unwrap_or(0);
            let dd = format!("{d:.3}");
            warnings.push(if d < CAPPED_MTF_OK {
                format!(
                    "the automatic pupil sampling was capped at n_max {cap} (the wavefront slope asks for {want} at field {field}); the MTF changes by at most {dd} from half that sampling, so it is close to the fully sampled one; omit n_max or give n to sample it fully"
                )
            } else {
                format!(
                    "the automatic pupil sampling was capped at n_max {cap} (the wavefront slope asks for {want} at field {field}): the wavefront phase is undersampled and the MTF may be wrong (it changes by up to {dd} from half that sampling); omit n_max or give n to sample it fully"
                )
            });
        }
        let v: Vec<MtfRow> = v.into_iter().map(|x| x.0).collect();
        let used: Vec<(usize, usize)> = v
            .iter()
            .filter_map(|r| Some((r.field - 1, r.pupil?)))
            .collect();
        warnings.extend(heavy_note(p.n.is_none(), &used, HEAVY_MTF_N, "n"));
        let diffraction_limit = match (p.show_diff_limit, v.first()) {
            (true, Some(r)) => Some(diff_limit_curve(s, &r.freqs, w, p.axes, square)?),
            _ => None,
        };
        let nyquist = detector_nyquist(cx, &mut warnings);
        Ok(MtfOut {
            unit: freq_unit(s),
            method: None,
            part: p.part,
            phase_unit: p.part.unit_out(p.phase_unit),
            mtf: v,
            warnings,
            device: None,
            diffraction_limit,
            nyquist,
            pixel_mtf_um: pixel,
        })
    }
}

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
        match self.method {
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
        }
    }
}

/// 回折 MTF の 1 点の値 part（pol なら膜・偏光の振幅を瞳に入れる。mtf の polarization と同じで、視野・系ごとに振幅を作る）
#[allow(clippy::too_many_arguments)]
fn fft_mtf_part(
    d: &lensbench_core::System,
    f: FieldSel,
    w: Option<usize>,
    n: Option<usize>,
    freqs: &[f64],
    axes: MtfDirs,
    pol: bool,
    part: psf::OtfPart,
) -> Result<analysis::Mtf> {
    let pa = pol_amp_at(d, f, w, pol)?;
    analysis::mtf_amp(
        d,
        f,
        Waves::all_or(w),
        n,
        freqs,
        Default::default(),
        None,
        pa.as_ref().map(|a| a as &dyn PupilAmp),
        axes.core(),
    )?
    .part(part)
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
    /// Image shift range ±range [lens units]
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
    fn run(&self, cx: &Cx<'_>, p: &MtfFocusParams) -> Result<MtfFocusOut> {
        if p.freqs.is_empty() {
            return Err(Error::Invalid("freqs (frequencies) are needed".into()));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        Waves::all_or(w).weighted(s)?;
        check_source(p.method, p.diff_limit, p.pupil, p.pixel)?;
        check_part(p.method, p.part)?;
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
                                p.part.core(p.phase_unit),
                            )
                        },
                    )
                }
                MtfSource::Fft => sweep::through_focus_mtf(
                    s,
                    f,
                    Waves::all_or(w),
                    p.n,
                    &p.freqs,
                    &dz,
                    p.axes.core(),
                ),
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
                    );
                    sweep::through_focus_with(s, f, &p.freqs, &dz, one.bytes(), |d, f| {
                        one.mtf(d, f)
                    })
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
                        p.part.core(p.phase_unit),
                    )
                },
            ),
            MtfSource::Fft => sweep::field_mtf(s, ax, &h, ws, p.n, &p.freqs, p.axes.core()),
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
    fn run(&self, cx: &Cx<'_>, p: &MtfMapParams) -> Result<MtfMapOut> {
        if p.freqs.is_empty() {
            return Err(Error::Invalid("freqs (frequencies) are needed".into()));
        }
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let ws = Waves::all_or(w).weighted(s)?;
        check_source(p.method, p.diff_limit, p.pupil, p.pixel)?;
        let (wx, wy) = map_widths(s, p.width_x, p.width_y, 0.7)?;
        let (pts, cols) = sweep::field_grid(s, wx, wy, p.nx, p.ny);
        let m = match p.method {
            MtfSource::Fft if p.polarization => sweep::map_mtf_with(
                s,
                &pts,
                &p.freqs,
                |d, f| analysis::point_bytes(d, f, w, p.n, p.freqs.len()),
                |d, f| fft_mtf_part(d, f, w, p.n, &p.freqs, p.axes, true, psf::OtfPart::Modulus),
            ),
            MtfSource::Fft => sweep::map_mtf(s, &pts, ws, p.n, &p.freqs, p.axes.core()),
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
        })
    }
}

// ------------------------------------------------------------------------------------- geo-mtf

/// 幾何 MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct GeoMtfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequencies [cycles/mm; cycles per angle unit in afocal image space]. If omitted, freq_steps equal steps from 0 to the limit (max_freq, 0.95 times the cutoff by default)
    pub freqs: Option<Vec<f64>>,
    /// Upper limit when frequencies are omitted. 0.95 times the cutoff if omitted
    pub max_freq: Option<f64>,
    /// Number of steps when frequencies are omitted (equal steps from 0 to the limit; steps + 1 points)
    #[schemars(extend("x-min" = 1))]
    pub freq_steps: usize,
    /// Approximate number of pupil quadrature points (about n² points)
    #[schemars(extend("x-min" = 4))]
    pub n: usize,
    /// Multiply by the diffraction-limited MTF
    pub diff_limit: bool,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Weight the rays by the coating transmission and Fresnel losses (with the system's input polarization, unpolarized by default, and coatings; like OpticStudio's Use Polarization): each ray by its transmitted intensity and each wavelength by its transmitted fraction
    pub polarization: bool,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor): a full-fill rectangular pixel a × b along the image surface x and y gives sinc(f·dx·a)·sinc(f·dy·b) for the frequency direction (dx, dy) of each curve (sinc x = sin πx / πx). The modulus gets its magnitude, the complex OTF (part real, imaginary, phase) the signed value. Not applied to the diffraction limit curve
    pub pixel_mtf: bool,
}

impl Default for GeoMtfParams {
    fn default() -> Self {
        GeoMtfParams {
            field: None,
            wave: None,
            freqs: None,
            max_freq: None,
            freq_steps: 20,
            n: 128,
            diff_limit: false,
            axes: MtfDirs::Field,
            polarization: false,
            pixel_mtf: false,
        }
    }
}

/// 幾何 MTF の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GeoMtfOut {
    pub unit: String,
    pub geometric_mtf: Vec<MtfRow>,
    /// 注意（全部けられて飛ばした視野など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// 像面の検出器のセンサのナイキスト周波数 1 / (2 × 画素) [cycles/mm]（x, y）。センサのある検出器を置いたプロジェクトだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nyquist: Option<[f64; 2]>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
}

pub(super) struct GeoMtf;

impl Analysis for GeoMtf {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "freqs",
            rerun: crate::compare::Rerun::Points("freqs"),
        }]
    }
    type Params = GeoMtfParams;
    type Output = GeoMtfOut;
    figure_fns!(GeoMtfOut, |o: &GeoMtfOut, fx| figs::mtf(
        crate::figure::Text::new("Geometric MTF"),
        &o.geometric_mtf,
        &o.unit,
        OtfType::Modulus,
        None,
        None,
        o.nyquist,
        &o.warnings,
        fx
    ));
    fn meta(&self) -> Meta {
        Meta {
            name: "geo-mtf",
            about: "Geometric MTF (from the distribution of ray positions). Polychromatic if wave is omitted",
            help: "",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &GeoMtfParams) -> Result<GeoMtfOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let mut rows = Vec::new();
        for i in fields(s, p.field)? {
            let pa = pol_amp(s, i, w, p.polarization)?;
            let r = freqs_for(s, i, w, &p.freqs, p.max_freq, p.freq_steps, p.axes).and_then(|fs| {
                psf::geometric_mtf_amp(
                    s,
                    FieldSel::Index(i),
                    Waves::all_or(w),
                    p.n,
                    &fs,
                    p.diff_limit,
                    p.axes.core(),
                    pa.as_ref().map(|a| a as &dyn PupilAmp),
                )
            });
            let r = r.and_then(|m| with_pixel(s, i, w, p.axes, pixel, m));
            rows.push(keep_vignetted(i, r.map(|m| MtfRow::of(i, m)))?);
        }
        let mut warnings = coat_notes(s, p.polarization)?;
        let v = skip_vignetted(rows, &mut warnings)?;
        let nyquist = detector_nyquist(cx, &mut warnings);
        Ok(GeoMtfOut {
            unit: freq_unit(s),
            geometric_mtf: v,
            warnings,
            nyquist,
            pixel_mtf_um: pixel,
        })
    }
}

// --------------------------------------------------------------------------------- huygens-mtf

/// Huygens MTF の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct HuygensMtfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Frequencies [cycles/mm]. If omitted, freq_steps equal steps from 0 to the limit (max_freq, 0.95 times the cutoff by default)
    pub freqs: Option<Vec<f64>>,
    /// Upper limit when frequencies are omitted [cycles/mm]. 0.95 times the cutoff if omitted
    pub max_freq: Option<f64>,
    /// Number of steps when frequencies are omitted (equal steps from 0 to the limit; steps + 1 points)
    #[schemars(extend("x-min" = 1))]
    pub freq_steps: usize,
    /// Pupil grid side (automatic if omitted: large enough that neighboring samples differ by π/2 or less in phase)
    pub pupil: Option<usize>,
    /// Image grid side (up to twice the pupil grid at the default spacing). If it doesn't cover the PSF, the low-frequency MTF drops
    #[schemars(extend("x-min" = 1))]
    pub image: usize,
    /// Image grid spacing [mm] (1 / (2 × cutoff) if omitted)
    pub pixel: Option<f64>,
    /// Sum every pupil sample exactly at every image point (several times slower). By default each pupil sample's phase and amplitude are approximated by a quadratic over small blocks of the image grid; the block size is chosen so that the phase differs from the exact value by at most 1e-6 rad, checked on the corner and center blocks of the grid (the intensity typically agrees with the exact sum to 1e-7 of the unaberrated peak)
    pub exact: bool,
    /// Where to compute the Huygens sum: auto (default; a GPU if one is present and either already started or the sum is large enough to pay for starting it, otherwise the CPU), cpu, or gpu (use the GPU path even on a software adapter; falls back to the CPU with a warning). The GPU sums in single precision (the intensity agrees with the exact sum to about 5e-7 of the unaberrated peak). Not used with exact
    pub device: HuygensDevice,
    /// Include coating transmission and Fresnel losses in the pupil amplitude (with the system's input polarization, unpolarized by default, and coatings; like OpticStudio's Use Polarization). The system's pupil apodization is always included
    pub polarization: bool,
    /// Tangential and sagittal directions: field (default; tangential along the field direction, the physical tangential plane) or pupil (tangential along the pupil y and sagittal along x, as in OpticStudio's FFT MTF). They differ only for fields with an x component
    pub axes: MtfDirs,
    /// Value: modulus (MTF, default), real, imaginary or phase of the OTF of the Huygens PSF (OpticStudio's Huygens MTF type). The phase is relative to the chief ray image point of the primary wavelength (the center of the image grid)
    pub part: OtfType,
    /// Unit of the phase (part phase): deg (default, as in OpticStudio) or rad
    pub phase_unit: PhaseUnit,
    /// Multiply by the pixel MTF of the detector sensor at the image (projects with a detector with a sensor): a full-fill rectangular pixel a × b along the image surface x and y gives sinc(f·dx·a)·sinc(f·dy·b) for the frequency direction (dx, dy) of each curve (sinc x = sin πx / πx). The modulus gets its magnitude, the complex OTF (part real, imaginary, phase) the signed value. Not applied to the diffraction limit curve
    pub pixel_mtf: bool,
}

impl Default for HuygensMtfParams {
    fn default() -> Self {
        HuygensMtfParams {
            field: None,
            wave: None,
            freqs: None,
            max_freq: None,
            freq_steps: 20,
            pupil: None,
            image: 128,
            pixel: None,
            exact: false,
            device: HuygensDevice::Auto,
            polarization: false,
            axes: MtfDirs::Field,
            part: OtfType::Modulus,
            phase_unit: PhaseUnit::Deg,
            pixel_mtf: false,
        }
    }
}

pub(super) struct HuygensMtf;

impl Analysis for HuygensMtf {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "freqs",
            rerun: crate::compare::Rerun::Points("freqs"),
        }]
    }
    type Params = HuygensMtfParams;
    type Output = MtfOut;
    figure_fns!(MtfOut, |o: &MtfOut, fx| figs::mtf(
        crate::figure::Text::new("Huygens MTF"),
        &o.mtf,
        &o.unit,
        o.part,
        o.phase_unit,
        o.diffraction_limit.as_ref(),
        o.nyquist,
        &o.warnings,
        fx
    ));
    fn meta(&self) -> Meta {
        Meta {
            name: "huygens-mtf",
            about: "Huygens MTF (Fourier transform of the Huygens PSF, frequencies on the image surface). Polychromatic if wave is omitted. The output has the same form as mtf",
            help: "",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &HuygensMtfParams) -> Result<MtfOut> {
        let s = cx.system;
        p.part.not_square()?;
        let w = wave(s, p.wave)?;
        let pixel = pixel_mtf_of(cx, p.pixel_mtf)?;
        let o = HuygensOpts {
            pupil: p.pupil,
            image: p.image,
            pixel: p.pixel,
            exact: p.exact,
            device: p.device,
        };
        let (mut rows, mut dev) = (Vec::new(), Vec::new());
        let fl = fields(s, p.field)?;
        // 進み具合は視野 × 波長ごと（Huygens PSF の波長ごと）
        lensbench_core::par::with_steps("huygens-mtf", steps_total(s, fl.len(), w), || {
            for &i in &fl {
                let r = (|| {
                    let fs = freqs_for(s, i, w, &p.freqs, p.max_freq, p.freq_steps, p.axes)?;
                    let pa = pol_amp(s, i, w, p.polarization)?;
                    let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
                    let f = FieldSel::Index(i);
                    let (m, d) = huygens::huygens_mtf_device(
                        s,
                        f,
                        Waves::all_or(w),
                        o,
                        &fs,
                        pa,
                        p.axes.core(),
                    )?;
                    huygens::push_device(&mut dev, Some(&d));
                    let m = with_pixel(s, i, w, p.axes, pixel, m)?;
                    Ok(MtfRow::of(i, m.part(p.part.core(p.phase_unit))?))
                })();
                rows.push(keep_vignetted(i, r)?);
            }
            Ok::<(), Error>(())
        })?;
        let mut warnings = coat_notes(s, p.polarization)?;
        let v = skip_vignetted(rows, &mut warnings)?;
        let used: Vec<(usize, usize)> = v
            .iter()
            .filter_map(|r| Some((r.field - 1, r.pupil?)))
            .collect();
        warnings.extend(heavy_note(
            p.pupil.is_none(),
            &used,
            crate::huygens::HUYGENS_PUPIL_CAP,
            "pupil",
        ));
        let nyquist = detector_nyquist(cx, &mut warnings);
        Ok(MtfOut {
            unit: freq_unit(s),
            method: Some("huygens".into()),
            part: p.part,
            phase_unit: p.part.unit_out(p.phase_unit),
            mtf: v,
            warnings,
            device: Some(dev.join(", ")),
            diffraction_limit: None,
            nyquist,
            pixel_mtf_um: pixel,
        })
    }
}
