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

/// 差し替え探索の間隔の変数（`dK.t`）の名前を空気に付ける。最上位の並びで、前の絞り（先頭の id の無い絞りと空気）の
/// 後の空気を `d0`、k 番目の要素の後の空気を `dk` と呼ぶ（GUI の組合せの並び: 要素と後の空気が交互）。id のある空気は
/// その id のまま、名前がほかのブロックと重なる空気には付けない。付けた（か元の）名前と k の組を返す
pub fn swap_gaps(p: &mut Value) -> Vec<(usize, String)> {
    let used = p.to_string();
    let Some(bs) = p["blocks"].as_array_mut() else {
        return Vec::new();
    };
    let no_id = |b: &Value| b["id"].as_str().unwrap_or_default().is_empty();
    let lead = bs.first().is_some_and(|b| b["type"] == "stop" && no_id(b))
        && bs.get(1).is_some_and(|b| b["type"] == "air");
    let off = if lead { 2 } else { 0 };
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    if lead {
        gaps.push((1, 0));
    }
    gaps.extend(
        (1..)
            .map(|k| (off + 2 * k - 1, k))
            .take_while(|(at, _)| *at < bs.len()),
    );
    let mut out = Vec::new();
    for (at, k) in gaps {
        let b = &mut bs[at];
        if b["type"] != "air" {
            continue;
        }
        if !no_id(b) {
            out.push((k, b["id"].as_str().unwrap_or_default().to_string()));
            continue;
        }
        let id = format!("d{k}");
        // 文書のどこかに同じ名前の文字があれば付けない（id・参照と重ねない）
        if !used.contains(&format!("\"{id}\"")) {
            b["id"] = Value::from(id.as_str());
            out.push((k, id));
        }
    }
    out
}
