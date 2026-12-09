//! .zmx の玉・取り込みの欄（[`ZmxSrc`]）と、取り込みの中の群（[`ZGroup`]、プロジェクトの zmx の groups）

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// .zmx の取り込みだけが持つ欄（[`Pick::zmx`]）。ファイル・面の範囲・構成の番号はブロックに持つ
/// （[`Pick::source_file`]・[`Pick::range`]・[`Pick::zmx_config`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZmxSrc {
    /// 取り込み: 玉モードの群（面 from〜to、名前・役割）
    pub zgroups: Vec<ZGroup>,
    /// 取り込み: 状態ごとのマルチコンフィグの番号（状態の名前 → 番号。無ければ config）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state_config: BTreeMap<String, usize>,
}

impl ZmxSrc {
    pub const DEFAULT: ZmxSrc = ZmxSrc {
        zgroups: Vec::new(),
        state_config: BTreeMap::new(),
    };
}

impl Default for ZmxSrc {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// .zmx の取り込みの中の群（プロジェクトの zmx の groups）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ZGroup {
    pub from: usize,
    pub to: usize,
    pub name: String,
    pub role: String,
    /// 状態が指す id（開いたプロジェクトの id。空なら名前）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
}

impl ZGroup {
    /// 状態が指す id
    pub fn key(&self) -> &str {
        if self.id.is_empty() {
            self.name.trim()
        } else {
            &self.id
        }
    }

    /// プロジェクトの zmx の groups の項目（面の範囲が無ければ None）
    pub fn json(&self) -> Option<Value> {
        if self.from == 0 || self.to < self.from {
            return None;
        }
        let mut v = json!({ "from": self.from, "to": self.to });
        if !self.key().is_empty() {
            v["id"] = json!(self.key());
        }
        if !self.name.trim().is_empty() {
            v["name"] = json!(self.name.trim());
        }
        if !self.role.is_empty() {
            v["role"] = json!(self.role);
        }
        Some(v)
    }
}
