//! 解析の結果（JSON）の見せ方: 表の分け方と区切りの文字での書き出し（[`tables`]）、鍵の名前と単位（[`labels`]）、画面の表
//! （[`sheet`]）

pub mod labels;
pub mod sheet;
pub mod tables;

use serde_json::Value;

/// JSON の葉の数
pub fn leaves(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.iter().map(leaves).sum(),
        Value::Object(m) => m.values().map(leaves).sum(),
        _ => 1,
    }
}
