//! 設計の設定（プロジェクトの `design`）

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 設計の設定（[`crate::Project::design`]）。中身の形はそれぞれの設定（CLI の `optimize`・`tolerance`・`swap`、GUI のズームの
/// パネル）と同じで、使うときに読む
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Design {
    /// 最適化の変数と評価関数（[最適化](optimize.md) の設定）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimize: Option<Value>,
    /// 公差の設定（`tolerance.schema.json`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Value>,
    /// 差し替え探索の設定（`swap.schema.json`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<Value>,
    /// ズームの軌跡の設定
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<Value>,
}

impl Design {
    pub fn is_empty(&self) -> bool {
        *self == Design::default()
    }
}
