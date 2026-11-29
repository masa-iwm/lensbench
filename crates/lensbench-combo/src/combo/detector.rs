//! 組合せの最後の検出器（[`DetectorPick`]）

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// 拡張の検出器の欄の文字列からブロックの項目を作る関数（種類 kind が登録されていなければ None）。GUI が
/// 拡張の検出器を足すときに [`install_detector_json`] で渡す
pub type DetectorJson = fn(&str, &BTreeMap<String, String>) -> Option<Result<Value, String>>;

static DETECTOR_JSON: OnceLock<DetectorJson> = OnceLock::new();

/// 拡張の検出器の欄を読む関数を決める（2 回目からは何もしない）
pub fn install_detector_json(f: DetectorJson) {
    let _ = DETECTOR_JSON.set(f);
}

/// 組合せの最後の検出器のブロック: 種類と、欄の文字列（項目の名前 → 欄に書いた文字列、空は既定）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetectorPick {
    pub kind: String,
    pub vals: BTreeMap<String, String>,
}

impl DetectorPick {
    /// プロジェクトのブロック（{"type": kind, 項目…}）。種類が登録されていなければ欄の値をそのまま入れ子に
    pub fn block(&self) -> Result<Value, String> {
        let known = DETECTOR_JSON.get().and_then(|f| f(&self.kind, &self.vals));
        let mut v = match known {
            Some(r) => r?,
            None => nest(
                &self
                    .vals
                    .iter()
                    .filter(|(_, t)| !t.trim().is_empty())
                    .map(|(k, t)| {
                        let x = serde_json::from_str(t).unwrap_or_else(|_| json!(t));
                        (k.clone(), x)
                    })
                    .collect(),
            ),
        };
        if !v.is_object() {
            v = json!({});
        }
        v["type"] = json!(self.kind);
        Ok(v)
    }
}

/// 「.」でつないだ名前を入れ子のオブジェクトに（`mla.pitch` → {"mla": {"pitch": …}}）
pub fn nest(m: &Map<String, Value>) -> Value {
    let mut root = Map::new();
    for (k, v) in m {
        let parts: Vec<&str> = k.split('.').collect();
        let mut cur = &mut root;
        for p in &parts[..parts.len() - 1] {
            cur = cur
                .entry(p.to_string())
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .expect("入れ子はオブジェクト");
        }
        cur.insert(parts[parts.len() - 1].to_string(), v.clone());
    }
    Value::Object(root)
}
