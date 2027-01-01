//! 絞りごとの性能の表（iris-table）: F 値 × 像高の MTF・RMS スポット・周辺光量を 1 枚に並べる。
//!
//! 1 つの列は、絞りの位置（[`lensbench_core::iris`]）を当てた系の mtf-field・rms・relative-illumination の値そのもの。
//! 絞るとピントの位置が動く（焦点移動）ので、像面をどこに置いて比べたかを必ず結果に残す。

use super::mtf_loads;
use crate::registry::{Analysis, Cx, Meta};
use crate::sweep::{self, RmsOpts};
use lensbench_core::iris::{self, Stopped};
use lensbench_core::mem::{size, Load};
use lensbench_core::{Error, FieldSel, Result, System, Waves};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::illum::{RelIllum, RelIllumParams};
use super::image::{Rms, RmsParams};
use super::mtf_sweeps::{MtfField, MtfFieldParams};
use super::{field_unit, figs_map, figure_fns, freq_unit, spot_unit, wave, Axis, MtfDirs};

/// 表にする量
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum IrisQty {
    /// 回折 MTF（子午と球欠の低い方）
    #[default]
    Mtf,
    /// RMS スポット半径（重心基準）
    Spot,
    /// 周辺光量（軸上に対する比）
    Illumination,
}

/// ピントの決め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum IrisFocus {
    /// 像面そのまま
    #[default]
    Image,
    /// 開放で中心がいちばん良くなる位置に合わせ、絞っても動かさない
    Open,
    /// F 値ごとに中心がいちばん良くなる位置
    Each,
}

/// 絞りごとの性能の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct IrisTableParams {
    /// F-numbers of the columns (fully open and the next five full stops if omitted). An F-number brighter than fully open becomes fully open
    pub f_numbers: Option<Vec<f64>>,
    /// Value of the cells: mtf (default; the diffraction MTF of mtf-field, the lower of tangential and sagittal), spot (the RMS spot radius of rms) or illumination (the relative illumination of relative-illumination)
    pub quantity: IrisQty,
    /// Frequency of mtf [cycles/mm]. If omitted, nyquist times the Nyquist frequency of the detector sensor at the image, or without a sensor a tenth of the diffraction cutoff fully open (2 digits)
    pub freq: Option<f64>,
    /// Frequency of mtf as a fraction of the Nyquist frequency of the detector sensor at the image (instead of freq; 0.5 if omitted)
    pub nyquist: Option<f64>,
    /// Image surface: image (default; where it is), open (moved to the best position of the center with the iris fully open and kept there) or each (moved to the best position of the center for each F-number). The best position has the highest MTF (mean of tangential and sagittal) for mtf and the smallest RMS spot for spot and illumination
    pub focus: IrisFocus,
    /// Limit of the usable field: the field from the center out to where the value stays at the limit or better (mtf and illumination: at least, spot: at most). mtf 0.5 if omitted; spot and illumination have no usable field if omitted
    pub threshold: Option<f64>,
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Field direction (y, x, -y or -x)
    pub axis: Axis,
    /// Wavelength number (from 1; polychromatic if omitted, and the primary wavelength for illumination)
    pub wave: Option<usize>,
    /// Approximate number of quadrature points of mtf for the pupil overlap (as in mtf-field; automatic if omitted)
    pub n: Option<usize>,
    /// Tangential and sagittal directions of mtf: field (default) or pupil, as in mtf-field
    pub axes: MtfDirs,
    /// Multiply mtf by the pixel MTF of the detector sensor at the image, as in mtf-field (the best position is that of the lens alone)
    pub pixel_mtf: bool,
}

impl Default for IrisTableParams {
    fn default() -> Self {
        IrisTableParams {
            f_numbers: None,
            quantity: IrisQty::Mtf,
            freq: None,
            nyquist: None,
            focus: IrisFocus::Image,
            threshold: None,
            points: 11,
            axis: Axis::Y,
            wave: None,
            n: None,
            axes: MtfDirs::Field,
            pixel_mtf: false,
        }
    }
}

/// 1 つの F 値の列
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IrisColumn {
    #[serde(deserialize_with = "crate::nan::f")]
    pub f_number: f64,
    /// 像高ごとの値（mtf は子午と球欠の低い方）。求まらない所は null
    #[serde(deserialize_with = "crate::nan::v")]
    pub values: Vec<f64>,
    /// 子午の MTF（mtf のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangential: Option<Vec<Option<f64>>>,
    /// 球欠の MTF（mtf のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sagittal: Option<Vec<Option<f64>>>,
    /// 値がしきい値を満たす像高の範囲（中心から、最大の像高に対する %）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usable_percent: Option<f64>,
    /// この列の計算での像面のずらし（光の進む向きに正）
    #[serde(deserialize_with = "crate::nan::f")]
    pub shift: f64,
    /// この F 値で中心がいちばん良くなる像面のずらし（今の像面から）。周波数が高すぎて MTF に山が無ければ null
    #[serde(deserialize_with = "crate::nan::f")]
    pub best_shift: f64,
    /// 焦点移動: 開放の best_shift からの差
    #[serde(deserialize_with = "crate::nan::f")]
    pub focus_movement: f64,
}

/// 絞りごとの性能の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct IrisTableOut {
    pub quantity: IrisQty,
    /// 値の単位（比なら空）
    pub unit: String,
    /// MTF の周波数（mtf のときだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freq: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub freq_unit: String,
    pub focus: IrisFocus,
    /// ずらしの単位
    pub shift_unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// 開放の F 値
    pub open: f64,
    /// 選んだ状態の開口を開放とみなしたとき、その状態の名前
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// state のとき、状態を当てない系の F 値
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_without_state: Option<f64>,
    /// 正規化視野
    pub h: Vec<f64>,
    /// 視野の値
    pub field_value: Vec<f64>,
    pub field_unit: String,
    pub columns: Vec<IrisColumn>,
    /// 掛けた画素の MTF の画素の大きさ [µm]（x, y）。pixel_mtf のときだけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_mtf_um: Option<[f64; 2]>,
    pub warnings: Vec<String>,
}

/// 整数段の F 値（レンズの表記）
const FULL_STOPS: [f64; 15] = [
    0.7, 1.0, 1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.0, 16.0, 22.0, 32.0, 45.0, 64.0, 90.0,
];
/// 省いたときに開放の後へ並べる段の数
const AUTO_STOPS: usize = 5;

/// 列にする F 値: 頼まれた値を暗くなる順に、開放より明るいものは開放に。同じ値は 1 列
fn columns(open: f64, asked: &[f64]) -> Result<Vec<f64>> {
    if let Some(f) = asked.iter().find(|f| !(f.is_finite() && **f > 0.0)) {
        return Err(Error::Invalid(format!("F-number {f} must be more than 0")));
    }
    let mut v: Vec<f64> = if asked.is_empty() {
        // 開放とほとんど同じ段（F/1.85 の F2 は残し、F/1.95 の F2 は除く）
        let next = FULL_STOPS.iter().copied().filter(|f| *f > open * 1.05);
        std::iter::once(open).chain(next.take(AUTO_STOPS)).collect()
    } else {
        asked
            .iter()
            .map(|&f| Stopped::of(open, f).f_number)
            .collect()
    };
    v.sort_by(f64::total_cmp);
    v.dedup();
    Ok(v)
}

/// 1 つの F 値で、中心がいちばん良くなる像面のずらし（光の進む向きに正）
struct Focusing {
    w: Option<usize>,
    /// MTF の求積の点数の目安（None なら自動）
    n: Option<usize>,
    /// MTF の最大で決めるときの周波数と向き（None なら RMS スポットの最小）
    mtf: Option<(f64, MtfDirs)>,
}

/// [`Focusing::best`] の結果
#[derive(Clone, Copy)]
struct Best {
    /// 中心がいちばん良くなる位置。MTF に山が無ければ NaN
    at: f64,
    /// 像面を置く位置。at が無ければ RMS スポットの最小の位置
    place: f64,
}

impl Best {
    const NONE: Best = Best {
        at: f64::NAN,
        place: f64::NAN,
    };
}

/// 中心の MTF の最大がこれ以下なら、遮断周波数を超えて像が出ていないとみなす
const NO_MTF: f64 = 1e-6;

/// ピントを探せる周波数の下限（回折の遮断周波数との比）。MTF の山の幅は 1 / 周波数なので、これより低いと、探す範囲の端の
/// ぼけに要る瞳の点が上限（[`crate::analysis::mtf::T`] の `points_max`）に届く
const LOWEST_FREQ: f64 = 1.0 / 3000.0;

impl Focusing {
    fn best(&self, s: &System) -> Result<Best> {
        let center = FieldSel::Norm(0.0, 0.0);
        let ws = Waves::all_or(self.w);
        let spot = sweep::best_spot_focus_at(s, &[(1.0, center)], ws, RmsOpts::default().rings)?;
        let Some((freq, axes)) = self.mtf else {
            return Ok(Best {
                at: spot.shift,
                place: spot.shift,
            });
        };
        let f = s.paraxial().wfno.abs();
        let lowest = LOWEST_FREQ * cutoff(s);
        if freq < lowest {
            return Err(Error::Invalid(format!(
                "best focus: the frequency {freq} is too low to find the peak of the MTF through focus (at least {lowest:.3} at this F-number)"
            )));
        }
        // MTF の山の幅はおよそ F 値 / 周波数、スポットの最小からの離れは収差の大きさまで
        let range = 1.5 * f / freq + 6.0 * spot.rms * f;
        let mut at = spot.shift;
        // 山をまたぐ粗い刻みで場所を決め、その両どなりの間を細かく見る
        for (half, points) in [(range, 31), (range / 15.0, 11)] {
            let step = 2.0 * half / (points - 1) as f64;
            let dz: Vec<f64> = sweep::steps_sym(half, points)
                .iter()
                .map(|z| at + z)
                .collect();
            let m = sweep::through_focus_mtf(s, center, ws, self.n, &[freq], &dz, axes.core());
            let v: Vec<f64> = (m.tan[0].iter().zip(&m.sag[0]))
                .map(|(t, s)| 0.5 * (t + s))
                .collect();
            let Some(k) = (0..v.len())
                .filter(|&k| v[k].is_finite())
                .max_by(|&a, &b| v[a].total_cmp(&v[b]))
            else {
                return Err(Error::Invalid(m.warnings.first().map_or_else(
                    || "best focus: no rays reach the image".into(),
                    |why| format!("best focus: {why}"),
                )));
            };
            // 遮断周波数の近くや先では、MTF は 0 か、像面をレンズに寄せるほど上がるだけで、山が無い
            if v[k] <= NO_MTF || points == 31 && (k == 0 || k + 1 == v.len()) {
                return Ok(Best {
                    at: f64::NAN,
                    place: spot.shift,
                });
            }
            at = dz[k];
            // 山の頂は 3 点の放物線で
            if points == 11 && k > 0 && k + 1 < v.len() {
                let (a, b, c) = (v[k - 1], v[k], v[k + 1]);
                let bend = a - 2.0 * b + c;
                if bend < 0.0 {
                    at += 0.5 * step * (a - c) / bend;
                }
            }
        }
        Ok(Best { at, place: at })
    }
}

/// 中心から、値がしきい値を満たし続ける像高の範囲 [%]。境目は隣の点との間を直線でつなぐ。求まらない点の手前で止める
fn usable(h: &[f64], v: &[f64], limit: f64, at_most: bool) -> f64 {
    let sign = if at_most { -1.0 } else { 1.0 };
    let over = |x: f64| sign * (x - limit);
    let mut last = None;
    for (&x, &y) in h.iter().zip(v) {
        let d = over(y);
        if d >= 0.0 {
            last = Some((x, d));
            continue;
        }
        return match last {
            Some((x0, d0)) if d.is_finite() => 100.0 * (x0 + (x - x0) * d0 / (d0 - d)),
            Some((x0, _)) => 100.0 * x0,
            None => 0.0,
        };
    }
    last.map_or(0.0, |(x, _)| 100.0 * x)
}

/// 1 列の値
struct Cells {
    values: Vec<f64>,
    ts: Option<[Vec<f64>; 2]>,
    warnings: Vec<String>,
    pixel: Option<[f64; 2]>,
}

/// 系 cx の像高ごとの値（同じ設定の mtf-field・rms・relative-illumination の結果）
fn cells(cx: &Cx<'_>, p: &IrisTableParams, freq: Option<f64>) -> Result<Cells> {
    Ok(match p.quantity {
        IrisQty::Mtf => {
            let o = MtfField.run(
                cx,
                &MtfFieldParams {
                    wave: p.wave,
                    freqs: freq.into_iter().collect(),
                    points: p.points,
                    axis: p.axis,
                    n: p.n,
                    axes: p.axes,
                    pixel_mtf: p.pixel_mtf,
                    ..MtfFieldParams::default()
                },
            )?;
            let t: Vec<f64> = o.field_mtf.iter().map(|r| r.tangential).collect();
            let s: Vec<f64> = o.field_mtf.iter().map(|r| r.sagittal).collect();
            Cells {
                // 片方でも求まらなければ求まらない（f64::min は NaN を捨てる）
                values: (t.iter().zip(&s))
                    .map(|(a, b)| if a.is_nan() || a < b { *a } else { *b })
                    .collect(),
                ts: Some([t, s]),
                warnings: o.warnings,
                pixel: o.pixel_mtf_um,
            }
        }
        IrisQty::Spot => {
            let o = Rms.run(
                cx,
                &RmsParams {
                    wave: p.wave,
                    points: p.points,
                    axis: p.axis,
                    ..RmsParams::default()
                },
            )?;
            Cells {
                values: o.rms.iter().map(|r| r.spot).collect(),
                ts: None,
                warnings: o.warnings,
                pixel: None,
            }
        }
        IrisQty::Illumination => {
            let o = RelIllum.run(
                cx,
                &RelIllumParams {
                    wave: p.wave,
                    points: p.points,
                    axis: p.axis,
                    ..RelIllumParams::default()
                },
            )?;
            Cells {
                values: o.relative,
                ts: None,
                warnings: o.warnings,
                pixel: None,
            }
        }
    })
}

/// 回折の遮断周波数 1 / (λ F)（主波長）
fn cutoff(s: &System) -> f64 {
    1e3 / (s.wavelengths[s.primary] * s.paraxial().wfno.abs())
}

/// MTF の周波数: freq、無ければ検出器のセンサのナイキスト周波数 × nyquist、センサも無ければ開放の回折の遮断周波数の 1/10
fn frequency(cx: &Cx<'_>, p: &IrisTableParams) -> Result<Option<f64>> {
    let positive = |name: &str, x: f64| {
        if x.is_finite() && x > 0.0 {
            Ok(x)
        } else {
            Err(Error::Invalid(format!("{name} must be more than 0 ({x})")))
        }
    };
    if p.quantity != IrisQty::Mtf {
        if p.freq.is_some() || p.nyquist.is_some() || p.n.is_some() || p.pixel_mtf {
            return Err(Error::Invalid(
                "freq, nyquist, n and pixel_mtf are for quantity mtf".into(),
            ));
        }
        return Ok(None);
    }
    if let Some(f) = p.freq {
        if p.nyquist.is_some() {
            return Err(Error::Invalid(
                "freq and nyquist can't be used together".into(),
            ));
        }
        return positive("freq", f).map(Some);
    }
    let k = p.nyquist.map(|k| positive("nyquist", k)).transpose()?;
    auto_mtf_freq(cx, p.axis.is_y(), k).map(Some)
}

/// 設定で決めていないときの MTF の周波数: 像面の検出器のセンサの（y が真なら y の向きの）ナイキスト周波数 × nyquist
/// （省くと 0.5）。センサが無ければ回折の遮断周波数の 1/10（2 桁）で、nyquist があれば誤り
pub fn auto_mtf_freq(cx: &Cx<'_>, y: bool, nyquist: Option<f64>) -> Result<f64> {
    if let Some(d) = crate::detector::DetectorPixels::try_of(cx)? {
        return Ok(nyquist.unwrap_or(0.5) * d.nyquist_cycles_mm()[usize::from(y)]);
    }
    if nyquist.is_some() {
        return Err(Error::Invalid(
            "nyquist needs a project with a detector with a sensor at the image".into(),
        ));
    }
    let s = cx.system;
    let cutoff = cutoff(s);
    let digit = 10f64.powf((0.1 * cutoff).log10().floor() - 1.0);
    let f = (0.1 * cutoff / digit).round() * digit;
    if f.is_finite() && f > 0.0 {
        Ok(f)
    } else {
        Err(Error::Invalid(format!("freq must be more than 0 ({f})")))
    }
}

pub(super) struct IrisTable;

impl Analysis for IrisTable {
    type Params = IrisTableParams;
    type Output = IrisTableOut;
    figure_fns!(IrisTableOut, figs_map::iris_table);
    fn meta(&self) -> Meta {
        Meta {
            name: "iris-table",
            about: "MTF, RMS spot or relative illumination for each F-number and field in one table, with the usable field and the focus movement",
            help: "Performance for each F-number: the system is stopped down to each of f_numbers (as with --at iris=, the lenses keep the size they have fully open), and the value at points steps of the normalized field 0 to 1 is put in one table. The cells are the values of mtf-field, rms or relative-illumination for the system stopped down. Stopping down a lens with spherical aberration moves its best focus, so the values depend on where the image surface is: focus chooses it, and shift, best_shift and focus_movement of each column show the image shift used, the best position at the center for that F-number, and how far it moved from fully open. usable_percent is the field, from the center, where the value stays at threshold or better",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &IrisTableParams) -> Vec<Load> {
        let mut v = mtf_loads(p.n, None, 0);
        v.push(Load::new("points", &[p.points], 64 * size::CELL));
        v
    }
    fn run(&self, cx: &Cx<'_>, p: &IrisTableParams) -> Result<IrisTableOut> {
        let s = cx.system;
        let Some(open) = iris::f_number(s) else {
            return Err(Error::Invalid(
                "the iris can't be set: this system has no F-number (afocal)".into(),
            ));
        };
        let freq = frequency(cx, p)?;
        if p.threshold.is_some_and(|t| !t.is_finite()) {
            return Err(Error::Invalid("threshold must be a number".into()));
        }
        let threshold = p.threshold.or((p.quantity == IrisQty::Mtf).then_some(0.5));
        let w = wave(s, p.wave)?;
        let how = Focusing {
            w: match p.quantity {
                IrisQty::Illumination => Some(w.unwrap_or(s.primary)),
                _ => w,
            },
            n: p.n,
            mtf: freq.map(|f| (f, p.axes)),
        };
        let mut warnings: Vec<String> = Vec::new();
        let mut warn = |f: f64, notes: &[String]| {
            for why in notes {
                let n = format!("F/{f:.2}: {why}");
                if !warnings.contains(&n) {
                    warnings.push(n);
                }
            }
        };
        let asked = p.f_numbers.as_deref().unwrap_or_default();
        let list = columns(open, asked)?;
        let mut without_state = None;
        if let Some(src) = cx.source {
            if src.iris()?.is_some() {
                warn(
                    open,
                    &["the iris position is set, so this F-number is taken as fully open; return the iris to fully open to start from there".into()],
                );
            } else if let Some(f) = src.f_number_without_state()? {
                without_state = (f < open * (1.0 - 1e-6)).then_some(f);
            }
        }
        let state = without_state.and_then(|_| cx.source?.state());
        for &f in asked {
            if Stopped::of(open, f).clamped {
                warn(f, &[format!("brighter than fully open at F/{open:.4}")]);
            }
        }
        // MTF に山の無い列の注意。moved は像面をその列の位置に動かすか
        let unit = freq_unit(s);
        let peak = |b: &Best, moved: bool| -> Option<String> {
            let q = freq.filter(|_| b.at.is_nan() && b.place.is_finite())?;
            Some(if moved {
                format!("the MTF at {q} {unit} has no peak through focus (the frequency is near or above the cutoff at this F-number), so the image surface is put at the smallest RMS spot")
            } else {
                format!("the MTF at {q} {unit} has no peak through focus (the frequency is near or above the cutoff at this F-number), so there is no best position")
            })
        };
        // ピントの位置を決められない系でも、像面そのままの表は出す
        let open_best = match how.best(s) {
            Ok(z) => z,
            Err(e) if p.focus == IrisFocus::Image => {
                warn(open, &[e.warning_text()]);
                Best::NONE
            }
            Err(e) => return Err(e),
        };
        if let Some(n) = peak(&open_best, p.focus != IrisFocus::Image) {
            warn(open, &[n]);
        }
        let ax = p.axis.core();
        let h = sweep::steps01(p.points.max(2));
        let mut pixel = None;
        let mut out = Vec::new();
        for f in list {
            let mut d = s.clone();
            let r = iris::stop_down(&mut d, f)?;
            warn(f, &r.notes);
            let best = if r.f_number == open {
                open_best
            } else {
                match how.best(&d) {
                    Ok(z) => z,
                    Err(e) if p.focus != IrisFocus::Each => {
                        warn(f, &[e.warning_text()]);
                        Best::NONE
                    }
                    Err(e) => return Err(e),
                }
            };
            if r.f_number != open {
                if let Some(n) = peak(&best, p.focus == IrisFocus::Each) {
                    warn(f, &[n]);
                }
            }
            let shift = match p.focus {
                IrisFocus::Image => 0.0,
                IrisFocus::Open => open_best.place,
                IrisFocus::Each => best.place,
            };
            let d = sweep::defocus(&d, shift)?;
            let c = cells(
                &Cx {
                    system: &d,
                    source: cx.source,
                },
                &IrisTableParams {
                    points: h.len(),
                    ..p.clone()
                },
                freq,
            )?;
            warn(f, &c.warnings);
            pixel = c.pixel;
            let some = |v: Vec<f64>| v.into_iter().map(|x| x.is_finite().then_some(x)).collect();
            let [t, sg] = c.ts.map_or([None, None], |v| v.map(|v| Some(some(v))));
            out.push(IrisColumn {
                f_number: r.f_number,
                usable_percent: threshold
                    .map(|t| usable(&h, &c.values, t, p.quantity == IrisQty::Spot)),
                values: c.values,
                tangential: t,
                sagittal: sg,
                shift,
                best_shift: best.at,
                focus_movement: best.at - open_best.at,
            });
        }
        Ok(IrisTableOut {
            quantity: p.quantity,
            unit: match p.quantity {
                IrisQty::Spot => spot_unit(s),
                _ => String::new(),
            },
            freq,
            freq_unit: freq.map_or_else(String::new, |_| freq_unit(s)),
            focus: p.focus,
            shift_unit: s.image_unit().to_string(),
            threshold,
            open,
            state,
            open_without_state: without_state,
            field_value: h.iter().map(|&x| ax.value(s, x)).collect(),
            field_unit: field_unit(s),
            h,
            columns: out,
            pixel_mtf_um: pixel,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_start_at_fully_open() {
        assert_eq!(columns(1.85, &[]).unwrap(), [1.85, 2.0, 2.8, 4.0, 5.6, 8.0]);
        assert_eq!(
            columns(1.95, &[]).unwrap(),
            [1.95, 2.8, 4.0, 5.6, 8.0, 11.0]
        );
        assert_eq!(
            columns(2.0, &[8.0, 1.4, 2.0, 4.0]).unwrap(),
            [2.0, 4.0, 8.0]
        );
        // 開放を丸めて書いた値は開放。別の F 値は残す
        assert_eq!(
            columns(5.25338, &[5.2534, 5.25, 8.0]).unwrap(),
            [5.25338, 8.0]
        );
        assert!(!Stopped::of(5.25338, 5.25).clamped);
        assert!(Stopped::of(1.814, 1.8).clamped);
        assert_eq!(columns(1.95, &[2.0]).unwrap(), [2.0]);
        assert!(columns(2.0, &[0.0]).is_err());
    }

    #[test]
    fn the_usable_field_ends_where_the_value_first_crosses_the_limit() {
        let h = [0.0, 0.5, 1.0];
        assert_eq!(usable(&h, &[0.8, 0.6, 0.55], 0.5, false), 100.0);
        assert!((usable(&h, &[0.8, 0.6, 0.4], 0.5, false) - 75.0).abs() < 1e-9);
        // 外側で戻っても数えない
        assert!((usable(&h, &[0.6, 0.4, 0.9], 0.5, false) - 25.0).abs() < 1e-9);
        assert_eq!(usable(&h, &[0.4, 0.9, 0.9], 0.5, false), 0.0);
        assert_eq!(usable(&h, &[0.8, f64::NAN, 0.9], 0.5, false), 0.0);
        assert!((usable(&h, &[1.0, 3.0, 5.0], 2.0, true) - 25.0).abs() < 1e-9);
    }
}
