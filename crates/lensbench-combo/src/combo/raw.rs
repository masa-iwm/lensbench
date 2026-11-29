//! 組合せの欄で書けないブロックをそのまま持つ要素（[`ElemKind::Raw`]）。開いたプロジェクトのブロックを失わない
//! ために使う（文書モデル 1 段目）。中身は [`Pick::extra`]（id を除くブロックの JSON）

use serde_json::{json, Value};

use super::{ElemKind, Pick};
use crate::i18n::trf;

impl Pick {
    /// ブロックの JSON をそのまま持つ要素
    pub fn raw(block: &Value) -> Pick {
        let mut extra = block.clone();
        if let Some(o) = extra.as_object_mut() {
            o.remove("id");
        }
        Pick {
            extra,
            ..Pick::new(ElemKind::Raw)
        }
    }

    /// そのまま持つブロック（id 付き）
    pub fn raw_block(&self, id: &str) -> Value {
        let mut b = self.extra.clone();
        if !b.is_object() {
            b = json!({});
        }
        b["id"] = json!(id);
        b
    }

    /// そのまま持つ合流のブロック（並びの最後に置き、後に空気を置かない）
    pub fn is_join(&self) -> bool {
        self.kind == ElemKind::Raw && self.extra["type"] == "join"
    }

    /// そのまま持つブロックが絞りか（絞りのブロック・前面を絞りにした玉・絞りを残す取り込み）
    pub fn raw_is_stop(&self) -> bool {
        let b = &self.extra;
        match b["type"].as_str() {
            Some("stop") => true,
            Some("lens") => b["stop"] == true,
            Some("zmx") => b["stop"] != false,
            _ => false,
        }
    }

    /// 一覧・図の名前（ブロックの種類）
    pub fn raw_label(&self) -> String {
        if self.is_join() {
            let bs = self.extra["splitter"].as_str().unwrap_or("?");
            let port = self.extra["port"].as_str().unwrap_or("?").to_uppercase();
            return trf("Join {} port {}", &[&bs, &port]);
        }
        trf("Block ({})", &[&self.extra["type"].as_str().unwrap_or("?")])
    }
}
