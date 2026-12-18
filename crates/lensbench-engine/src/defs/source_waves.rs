//! 光源から波長と重み: 光束の光源のスペクトル（× 経路の終わりの検出器の量子効率）から系の波長と重みを作る。
//! 解析 `source-waves`（CLI・Python・serve の analyze）と、serve の `waves_from_source`（GUI の系の設定の「光源から」。
//! 結果を当てる文書の操作を足す）は、どちらも [`compute`] を呼ぶ

use lensbench_analysis::{Analysis, Cx, Meta, Source, Variant};
use lensbench_core::{Error, Result};
use lensbench_project::light::Channel;
use lensbench_project::source_waves::{source_waves, MAX_WAVES};
use lensbench_project::{Sensor, Wave};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 既定の波長の数
pub const DEFAULT_COUNT: usize = 5;

/// 光源から波長と重みの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SourceWavesParams {
    /// Beam whose light source to use (the loaded beam, or the project's only source, if omitted)
    pub beam: Option<String>,
    /// Number of wavelengths
    #[schemars(extend("x-min" = 1, "x-max" = 24))]
    pub count: usize,
    /// Multiply the spectrum by the quantum efficiency of the detector at the end of the beam's path (weights in proportion to the electrons). false: the weights are the source power
    pub qe: bool,
    /// Color of a color sensor whose pixels to use (r, g or b; all the pixels of the color grid, their QE averaged by pixel count, if omitted)
    pub channel: Option<Channel>,
}

impl Default for SourceWavesParams {
    fn default() -> Self {
        SourceWavesParams {
            beam: None,
            count: DEFAULT_COUNT,
            qe: true,
            channel: None,
        }
    }
}

/// 光源から波長と重みの結果
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SourceWavesOut {
    /// 使った光束（光束を選ばずに読んだ系は None）
    pub beam: Option<String>,
    /// 光源の id
    pub source: String,
    /// QE を掛けた検出器のブロックの id（QE を掛けなかったときは None）
    pub detector: Option<String>,
    /// 波長と重み（波長の順、重みの最大は 1。プロジェクトの `wavelengths` と同じ形）
    pub wavelengths: Vec<Wave>,
    /// 主波長の番号（1 始まり。重みの最も大きい波長）
    pub primary: usize,
    /// 注意
    pub notes: Vec<String>,
}

pub(super) struct SourceWaves;

impl Analysis for SourceWaves {
    type Params = SourceWavesParams;
    type Output = SourceWavesOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "source-waves",
            about: "Wavelengths and weights from the spectrum of a beam's light source times the quantum efficiency of its detector",
            help: "Wavelengths and weights from a project's light source, the same as the GUI's \"From the light source\" in the system settings: the spectrum of the beam's light source (sources, a catalog light source or a spectrum written in place) times the quantum efficiency of the detector with a sensor at the end of the beam's path, without 0.1 % at each end, is split into count intervals of equal width; each gives a wavelength at its weighted mean with its integral as the weight, in proportion to the electrons (without a detector, or with qe false, to the source power). Intervals with almost no light are left out. The primary wavelength is the one with the largest weight. The result has the same form as the project's wavelengths and primary; it does not change the project",
        }
    }
    fn run(&self, cx: &Cx<'_>, a: &SourceWavesParams) -> Result<SourceWavesOut> {
        compute(cx.source()?, a)
    }
}

/// 光源から波長と重み（[`SourceWaves`] の解析と serve の `waves_from_source`）。光束は a.beam、無ければ読み込んだ状態が
/// 光束ならその光束
pub fn compute(src: &dyn Source, a: &SourceWavesParams) -> Result<SourceWavesOut> {
    let count = a.count;
    if !(1..=MAX_WAVES).contains(&count) {
        return Err(Error::Invalid(format!("count {count} (1 to {MAX_WAVES})")));
    }
    if !src.is_project() {
        return Err(Error::Invalid(
            "the wavelengths from the light source need a project (with sources)".into(),
        ));
    }
    let beams = src.beams()?;
    if let Some(b) = &a.beam {
        if !beams.contains(b) {
            return Err(Error::Invalid(format!("no beam {b}")));
        }
    }
    let beam = a
        .beam
        .clone()
        .or_else(|| src.state().filter(|s| beams.contains(s)));
    if a.channel.is_some() && !a.qe {
        return Err(Error::Invalid(
            "channel picks the QE of a color: it needs qe".into(),
        ));
    }
    let mut notes = Vec::new();
    let (light, _, _) = super::beam_source(Some(src), beam.as_deref(), None, &mut notes)?
        .ok_or_else(|| Error::Invalid("the project has no sources".into()))?;
    let spectrum = light.spectrum.as_ref().ok_or_else(|| {
        let id = &light.id;
        Error::Invalid(format!(
            "source {id} has no spectrum (give it spectrum or a catalog light source)"
        ))
    })?;
    // 経路の終わりの検出器のセンサ（無ければ光源のパワーのまま）
    let mut detector = None;
    let sensor = if a.qe {
        let v = Variant {
            beam: beam.clone(),
            ..Default::default()
        };
        match src.detector_block(&v)?.and_then(|(det, det_notes)| {
            let d = det?;
            let s = d.get("sensor")?.clone();
            Some((d, s, det_notes))
        }) {
            Some((d, s, n)) => {
                notes.extend(n);
                detector = d.get("id").and_then(|x| x.as_str()).map(str::to_string);
                let s: Sensor = serde_json::from_value(s)
                    .map_err(|e| Error::Invalid(format!("detector sensor: {e}")))?;
                s.check().map_err(Error::Invalid)?;
                Some(match a.channel {
                    Some(ch) => s.channel_sensor(ch).map_err(Error::Invalid)?,
                    None => s,
                })
            }
            None if a.channel.is_some() => {
                return Err(Error::Invalid(
                    "channel needs a detector with a color sensor at the end of the path".into(),
                ))
            }
            None => {
                notes.push(
                    "no detector with a sensor at the end of the path: the weights are the source power"
                        .into(),
                );
                None
            }
        }
    } else {
        None
    };
    let r = source_waves(spectrum, sensor.as_ref(), count).map_err(Error::Invalid)?;
    notes.extend(r.notes);
    Ok(SourceWavesOut {
        beam,
        source: light.id,
        detector,
        wavelengths: r.waves,
        primary: r.primary,
        notes,
    })
}
