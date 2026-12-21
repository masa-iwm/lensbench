//! マルチコンフィグの表のピックアップとコメント行（状態はマルチコンフィグの構成に当たる）

use super::*;

/// マルチコンフィグのピックアップ: 状態 to の行 key の値を、状態 from（空なら基本）の行 row（空なら同じ行）の値 × scale ＋ offset
/// にする（数でない値は写すだけ。OpticStudio の構成のピックアップの構成と行）。key・row は行の持ち主（要素か組合せ）の中での
/// 名前（`face:面:欄[:番号]`・`air` など）で、row は同じ持ち主の行か組合せの行（系の値・絞り）。
/// 保存はプロジェクトの状態のピックアップ（`states[].picks`。書けない行はピックアップを持てない）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McPick {
    pub key: String,
    pub to: String,
    pub from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub row: String,
    pub scale: f64,
    pub offset: f64,
}

/// マルチコンフィグの表のコメント行（OpticStudio の MCOM）: 基本と状態ごとの文
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct McComment {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}
