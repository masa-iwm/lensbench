//! カメラの中の補正の後の性能（camera-correction）。計算は [`crate::correction`]

use super::color::positive;
use super::figs::micro;
use super::illum::{f3, RelIllum, RelIllumParams};
use super::mtf_loads;
use super::{figure_fns, freq_unit, spot_unit, Axis};
use crate::correction::{Corrected, Correction, Corrector, Stretch};
use crate::figure::{
    sig, Axis as PlotAxis, Figure, FigureCx, Panel, Series, Stroke, Text, Tone, View,
};
use crate::registry::{Analysis, Cx, Meta};
use crate::sweep;
use lensbench_core::mem::{size, Load};
use lensbench_core::par;
use lensbench_core::projection::Projection;
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 補正の後の性能の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CameraCorrectionParams {
    /// Correct the distortion
    pub distortion: bool,
    /// Correct the lateral color (each color channel is stretched to the height of the primary wavelength)
    pub lateral_color: bool,
    /// Correct the light falloff
    pub vignetting: bool,
    /// How far to correct, from 0 (not at all) to 1 (completely)
    pub amount: f64,
    /// Stretch the green channel by a polynomial instead of undoing the computed distortion and lateral color: k1,k2,... of r (1 + k1 ρ² + k2 ρ⁴ + ...), with ρ the image height over the largest one
    pub green: Option<Vec<f64>>,
    /// Polynomial of the red channel (that of green if omitted)
    pub red: Option<Vec<f64>>,
    /// Polynomial of the blue channel (that of green if omitted)
    pub blue: Option<Vec<f64>>,
    /// Wavelengths [µm] between the blue and green, and the green and red channels
    pub split: Vec<f64>,
    /// Frequencies of the MTF in the corrected image [cycles/mm]
    pub freqs: Vec<f64>,
    /// Number of field points (normalized field 0 to 1)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Field direction (y, x, -y or -x)
    pub axis: Axis,
    /// Approximate number of quadrature points of the MTF for the pupil overlap (as in mtf-field; automatic if omitted)
    pub n: Option<usize>,
    /// Projection of the image without distortion: tan (f tan θ), theta (f θ), sin (f sin θ), equisolid (2f sin(θ/2)) or stereographic (2f tan(θ/2)). The projection of the system if omitted
    pub projection: Option<Projection>,
}

impl Default for CameraCorrectionParams {
    fn default() -> Self {
        CameraCorrectionParams {
            distortion: true,
            lateral_color: true,
            vignetting: true,
            amount: 1.0,
            green: None,
            red: None,
            blue: None,
            split: vec![0.5, 0.6],
            freqs: vec![10.0, 30.0],
            points: 11,
            axis: Axis::Y,
            n: None,
            projection: None,
        }
    }
}

impl CameraCorrectionParams {
    fn setting(&self) -> Result<Correction> {
        let &[a, b] = &self.split[..] else {
            return Err(Error::Invalid(
                "split needs 2 wavelengths (blue to green, green to red)".into(),
            ));
        };
        let by_hand = self.green.is_some() || self.red.is_some() || self.blue.is_some();
        let stretch = if by_hand {
            let one =
                |k: &Option<Vec<f64>>| k.clone().or_else(|| self.green.clone()).unwrap_or_default();
            Stretch::Polynomial([one(&self.red), one(&self.green), one(&self.blue)])
        } else {
            Stretch::Ideal {
                distortion: self.distortion,
                lateral: self.lateral_color,
            }
        };
        Ok(Correction {
            stretch,
            amount: self.amount,
            projection: self.projection.clone(),
            split: [a, b],
        })
    }
}

/// 補正の前と後の値
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BeforeAfter {
    #[serde(deserialize_with = "crate::nan::v")]
    pub before: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub after: Vec<f64>,
}

impl BeforeAfter {
    fn push(&mut self, before: f64, after: f64) {
        self.before.push(before);
        self.after.push(after);
    }
}

/// 1 つの周波数の MTF（像高ごと）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CorrectedMtf {
    pub freq: f64,
    pub tangential: BeforeAfter,
    pub sagittal: BeforeAfter,
}

/// 1 つの波長の倍率色収差（主波長の主光線からのずれ、像高ごと）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CorrectedColor {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    pub lateral: BeforeAfter,
}

/// 補正の後の性能の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CameraCorrectionOut {
    pub unit: String,
    pub freq_unit: String,
    /// 正規化視野
    pub h: Vec<f64>,
    /// 主波長の主光線の像の高さ
    pub height: BeforeAfter,
    /// 歪曲の無いときの像高の射影方式
    pub projection: Projection,
    /// 歪曲 [%]
    pub distortion: BeforeAfter,
    /// 補正した画像の、像面に対する引き伸ばし（半径の向き、円周の向き）。主波長のチャンネル
    #[serde(deserialize_with = "crate::nan::v")]
    pub stretch_radial: Vec<f64>,
    #[serde(deserialize_with = "crate::nan::v")]
    pub stretch_around: Vec<f64>,
    pub mtf: Vec<CorrectedMtf>,
    pub lateral_color: Vec<CorrectedColor>,
    /// 相対照度（中心が 1）
    pub illumination: BeforeAfter,
    /// 周辺光量の補正のゲイン
    #[serde(deserialize_with = "crate::nan::v")]
    pub gain: Vec<f64>,
    /// ゲインを感度の段数で表した値
    #[serde(deserialize_with = "crate::nan::v")]
    pub gain_stops: Vec<f64>,
    /// 補正した画像の、光のゆらぎの雑音の中心に対する倍率（同じ明るさの被写体。撮像素子の読み出しの雑音は gain 倍）
    #[serde(deserialize_with = "crate::nan::v")]
    pub noise: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct CameraCorrection;

impl Analysis for CameraCorrection {
    type Params = CameraCorrectionParams;
    type Output = CameraCorrectionOut;
    figure_fns!(CameraCorrectionOut, camera_correction);
    fn meta(&self) -> Meta {
        Meta {
            name: "camera-correction",
            about: "Performance after in-camera correction of distortion, lateral color and light falloff, versus field",
            help: "Performance after in-camera correction: the image of each color channel is stretched so that the distortion and the lateral color computed for the system are undone (or by the given polynomials), and the light falloff is divided out. The MTF after the correction is polychromatic and uses the local stretch: where the image is stretched, a frequency of the corrected image was a higher frequency on the sensor. The lateral color between the wavelengths of one channel remains. noise is the photon noise of the corrected image relative to the center. The blur of pixel interpolation, demosaicing and sharpening are not included. Needs a rotationally symmetric system",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &CameraCorrectionParams) -> Vec<Load> {
        let mut v = mtf_loads(p.n, None, 0);
        v.push(Load::new("points", &[p.points], 64 * size::CELL));
        v
    }
    fn run(&self, cx: &Cx<'_>, p: &CameraCorrectionParams) -> Result<CameraCorrectionOut> {
        // 視野の掃引なので、ケラレ係数は使わない（mtf-field と同じ）
        let (s, vig) = sweep::without_vig(cx.system);
        let s = &*s;
        for &f in &p.freqs {
            positive("freqs", Some(f))?;
        }
        let k = Corrector::new(s, p.axis.core(), p.setting()?)?;
        let h = sweep::steps01(p.points);
        let rows = par::try_map(&h, |&h| match k.at(h, &p.freqs, p.n) {
            Err(e) if super::field_skipped(&e) => Ok(Corrected::none(
                s.wavelengths.len(),
                p.freqs.len(),
                e.warning_text().to_string(),
            )),
            r => r,
        })?;
        let lit = RelIllum.run(
            cx,
            &RelIllumParams {
                points: p.points,
                axis: p.axis,
                ..RelIllumParams::default()
            },
        )?;
        let mut warnings: Vec<String> = vig.into_iter().collect();
        for (h, r) in h.iter().zip(&rows) {
            warnings.extend((r.missing.iter()).map(|e| format!("field {}: {e}", f3(*h))));
        }
        for w in lit.warnings {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        let mut out = CameraCorrectionOut {
            unit: spot_unit(s),
            freq_unit: freq_unit(s),
            h,
            height: BeforeAfter::default(),
            projection: p.projection.clone().unwrap_or_else(|| s.projection.clone()),
            distortion: BeforeAfter::default(),
            stretch_radial: rows.iter().map(|r| r.stretch[0]).collect(),
            stretch_around: rows.iter().map(|r| r.stretch[1]).collect(),
            mtf: (p.freqs.iter().enumerate())
                .map(|(i, &freq)| {
                    let get = |g: &dyn Fn(usize) -> [f64; 2]| {
                        let mut v = BeforeAfter::default();
                        for j in 0..rows.len() {
                            let [a, b] = g(j);
                            v.push(a, b);
                        }
                        v
                    };
                    CorrectedMtf {
                        freq,
                        tangential: get(&|j| [rows[j].before.tan[i], rows[j].after.tan[i]]),
                        sagittal: get(&|j| [rows[j].before.sag[i], rows[j].after.sag[i]]),
                    }
                })
                .collect(),
            lateral_color: Vec::new(),
            illumination: BeforeAfter::default(),
            gain: Vec::new(),
            gain_stops: Vec::new(),
            noise: Vec::new(),
            warnings,
        };
        for r in &rows {
            out.height.push(r.height, r.corrected);
            let pct = |r: f64, ideal: f64| {
                if ideal == 0.0 {
                    0.0
                } else {
                    100.0 * (r / ideal - 1.0)
                }
            };
            out.distortion
                .push(pct(r.height, r.ideal), pct(r.corrected, r.ideal));
        }
        for w in (0..s.wavelengths.len()).filter(|&w| s.weights[w] > 0.0) {
            let mut lateral = BeforeAfter::default();
            for r in &rows {
                lateral.push(r.lateral[w][0], r.lateral[w][1]);
            }
            out.lateral_color.push(CorrectedColor {
                wave: w + 1,
                lateral,
            });
        }
        let amount = if p.vignetting { p.amount } else { 0.0 };
        for &e in &lit.relative {
            // 光の来ない視野は、持ち上げようがない
            let gain = if amount == 0.0 || e > 0.0 {
                e.powf(-amount)
            } else {
                f64::NAN
            };
            out.illumination.push(e, e * gain);
            out.gain.push(gain);
            out.gain_stops.push(gain.log2());
            out.noise.push(gain * e.sqrt());
        }
        Ok(out)
    }
}

/// 補正の後の性能の図: MTF・倍率色収差は前と後を左右に、歪曲と周辺光量は 1 枚に前（破線）と後（実線）
fn camera_correction(v: &CameraCorrectionOut, fx: &FigureCx) -> Option<Figure> {
    let field = || PlotAxis::new(Text::new("Field (normalized)"));
    let (k, unit) = micro(&v.unit);
    let mut panels = Vec::new();
    for after in [false, true] {
        let mut p = Panel::new(
            field(),
            PlotAxis::new(Text::raw("MTF")).include(&[0.0, 1.0]),
        );
        p.title = Some(if after {
            Text::new("MTF after the correction")
        } else {
            Text::new("MTF before the correction")
        });
        for (i, m) in v.mtf.iter().enumerate() {
            let pick = |b: &BeforeAfter| {
                if after {
                    b.after.clone()
                } else {
                    b.before.clone()
                }
            };
            let f = sig(m.freq, 3);
            let tone = Tone::Index(i);
            p.series.extend([
                Series::xy(
                    Text::with("{} {} tangential", &[&f, &v.freq_unit]),
                    tone,
                    &v.h,
                    &pick(&m.tangential),
                ),
                Series::xy(
                    Text::with("{} {} sagittal", &[&f, &v.freq_unit]),
                    tone,
                    &v.h,
                    &pick(&m.sagittal),
                )
                .stroke(Stroke::Dashed),
            ]);
        }
        panels.push(p);
    }
    let ends: Vec<f64> = (v.lateral_color.iter())
        .flat_map(|c| c.lateral.before.iter().chain(&c.lateral.after))
        .map(|y| y * k)
        .collect();
    for after in [false, true] {
        // 前と後を同じ縦の範囲で
        let mut p = Panel::new(
            field(),
            PlotAxis::new(Text::of("Lateral color [{}]", vec![unit.clone().into()]))
                .unit(unit.clone())
                .include(&ends),
        );
        p.title = Some(if after {
            Text::new("Lateral color after the correction")
        } else {
            Text::new("Lateral color before the correction")
        });
        for c in &v.lateral_color {
            let y = if after {
                &c.lateral.after
            } else {
                &c.lateral.before
            };
            let y: Vec<f64> = y.iter().map(|y| y * k).collect();
            p.series.push(Series::xy(
                fx.wave_name(c.wave),
                Tone::Wave(c.wave),
                &v.h,
                &y,
            ));
        }
        panels.push(p);
    }
    let pair = |p: &mut Panel, tone: Tone, b: &BeforeAfter| {
        p.series
            .push(Series::xy(Text::new("after"), tone, &v.h, &b.after));
        p.series
            .push(Series::xy(Text::new("before"), tone, &v.h, &b.before).stroke(Stroke::Dashed));
    };
    let mut p = Panel::new(
        field(),
        PlotAxis::new(Text::new("Distortion [%]"))
            .unit("%")
            .include(&[0.0]),
    );
    pair(&mut p, Tone::Index(0), &v.distortion);
    panels.push(p);
    let mut p = Panel::new(
        field(),
        PlotAxis::new(Text::new("Relative to the center")).include(&[0.0, 1.0]),
    );
    pair(&mut p, Tone::Index(0), &v.illumination);
    p.series.push(Series::xy(
        Text::new("noise after the correction"),
        Tone::Index(1),
        &v.h,
        &v.noise,
    ));
    p.title = Some(Text::new("Light and noise"));
    panels.push(p);
    let view = View {
        columns: 2,
        panels,
        ..Default::default()
    };
    Some(
        Figure::new(
            Text::new("Performance after in-camera correction"),
            fx,
            vec![view],
        )
        .warnings(&v.warnings)
        .note(Text::new(
            "The blur of pixel interpolation, demosaicing and sharpening are not included",
        )),
    )
}
