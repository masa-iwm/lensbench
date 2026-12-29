//! ボタンで光源・カメラに合わせた印（[`crate::Project::fitted`]）

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// ボタンで合わせた印 1 つ（[`crate::Project::fitted`]）。光束ごと・種類ごとに 1 つ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "fit", rename_all = "snake_case", deny_unknown_fields)]
pub enum FitMark {
    /// 波長と重みを光源のスペクトル × 検出器の QE から（serve の `waves_from_source`）
    Waves {
        /// 光束（省略で光束を選ばない）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        beam: Option<String>,
        /// 波長の数
        count: usize,
        /// 検出器の QE を掛けたか
        qe: bool,
    },
    /// 物体側の NA とアポダイゼーションをファイバーの光源から（serve の `aperture_from_source`）
    Aperture {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        beam: Option<String>,
        /// 遠視野の 1/e² の NA の倍率
        scale: f64,
    },
    /// センサの前の板とフランジバックをカタログのカメラに（serve の `fit_camera`）
    Camera {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        beam: Option<String>,
        /// マウントの面にしたブロックの id（省略でフランジバックは合わせていない）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mount: Option<String>,
        /// 板を足したか
        window: bool,
    },
}

impl FitMark {
    /// 種類の名前（`fit` の値）
    pub fn kind(&self) -> &'static str {
        match self {
            FitMark::Waves { .. } => "waves",
            FitMark::Aperture { .. } => "aperture",
            FitMark::Camera { .. } => "camera",
        }
    }

    /// 光束
    pub fn beam(&self) -> Option<&str> {
        match self {
            FitMark::Waves { beam, .. }
            | FitMark::Aperture { beam, .. }
            | FitMark::Camera { beam, .. } => beam.as_deref(),
        }
    }
}

/// 「カメラに合わせる」で足す板の id の頭（カメラの id が無いとき）
pub const CAMERA: &str = "camera";

/// id が、カメラ camera に「カメラに合わせる」で足す板（`<カメラの id>_<種類>`。2 枚目からは番号つき）なら `lens`、その
/// 後ろの空気（`<板の id>_air`）なら `air`（ブロックの種類の名前）
pub fn plate_type(camera: &str, id: &str) -> Option<&'static str> {
    let rest = id.strip_prefix(camera)?.strip_prefix('_')?;
    let (rest, ty) = match rest.strip_suffix("_air") {
        Some(r) => (r, "air"),
        None => (rest, "lens"),
    };
    let kind = rest.trim_end_matches(|c: char| c.is_ascii_digit());
    ["cover", "ircf", "olpf", "protect"]
        .contains(&kind)
        .then_some(ty)
}
