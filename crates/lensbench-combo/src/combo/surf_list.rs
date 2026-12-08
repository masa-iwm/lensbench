//! 面の並びの要素（[`ElemKind::Surfaces`]）: surfaces のブロックをそのまま持つ（文書モデル 3 段目）。面の表の行は
//! ブロックの面から読み、変えたら面に書き戻す（ブロックのほかの項目は残す）

use serde_json::{json, Value};

use super::{ElemKind, Pick, SurfRow};

impl Pick {
    /// 面の並びの行（面の並びでなければ空）
    pub fn surf_rows(&self) -> Vec<SurfRow> {
        if self.kind != ElemKind::Surfaces {
            return Vec::new();
        }
        self.extra["surfaces"]
            .as_array()
            .into_iter()
            .flatten()
            .map(crate::combo_from::row)
            .collect()
    }

    /// 面の並びの行の数
    pub fn surf_count(&self) -> usize {
        self.extra["surfaces"].as_array().map_or(0, Vec::len)
    }

    /// 面の並びの行をブロックの面に書く
    pub fn set_surf_rows(&mut self, rows: &[SurfRow]) {
        if !self.extra.is_object() {
            self.extra = json!({ "type": "surfaces" });
        }
        self.extra["surfaces"] = Value::Array(rows.iter().map(compact).collect());
    }
}

/// 面の JSON（既定の値の項目は書かない。読んだプロジェクトの面と同じ形）
fn compact(r: &SurfRow) -> Value {
    let mut v = r.json();
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, x| match k.as_str() {
            "conic" => x.as_f64() != Some(0.0),
            "asph" => x.as_array().is_none_or(|a| !a.is_empty()),
            "glass" | "coat" | "comment" => !x.is_null() && x.as_str() != Some(""),
            _ => true,
        });
    }
    v
}
