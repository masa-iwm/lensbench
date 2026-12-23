//! serve の結果のうち GUI が型で受けるもの（実行の結果の型は [`lensbench_design::views`]）。serve はこの型を JSON にし、GUI は同じ型で読む
//! （鍵の綴りをコンパイラが見る。JSON の鍵の並びはフィールドの並び）
use lensbench_design::views::ConfigRow;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON の値を型に読む（足りない鍵・型の違いは誤り）
pub fn read<T: serde::de::DeserializeOwned>(v: &Value) -> lensbench_core::Result<T> {
    Ok(T::deserialize(v).map_err(|e| e.to_string())?)
}

/// 元に戻せる段・やり直せる段の数と、その変更（`undo_list` は新しい順、`redo_list` は次にやり直す順）。
/// undo・redo・history の結果と、系を変える要求の結果に入る
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryView {
    pub undo: usize,
    pub redo: usize,
    /// 段の変更の短い記述（`{"set": [...]}`・`{"edit": [...]}`・`{"open": ...}` など）
    pub undo_list: Vec<Value>,
    pub redo_list: Vec<Value>,
}

/// マルチコンフィグの表（config_table の結果）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigTable {
    /// 構成の数（表が無ければ 1）
    pub n: usize,
    /// 今の構成（1 始まり）
    pub active: usize,
    pub rows: Vec<ConfigRow>,
    /// .zmx のマルチコンフィグの数（.zmx でなければ 1）と、読んだ構成
    pub zmx_cfgs: usize,
    pub zmx_cfg: usize,
}

impl Default for ConfigTable {
    fn default() -> Self {
        ConfigTable {
            n: 1,
            active: 1,
            rows: Vec::new(),
            zmx_cfgs: 1,
            zmx_cfg: 1,
        }
    }
}
