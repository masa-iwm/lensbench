//! 系のまとめ（レポートと Excel のブック）の並び（[`ReportLayout`]）。プロジェクトの `design.report`、CLI の
//! `report --layout` のファイル、GUI の設定の既定の並びが同じ形

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 系のまとめに載せる節（Excel ではシート）の並び。注意の節は並びに書かず、いつも最後に付く
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportLayout {
    pub items: Vec<ReportItem>,
}

/// 並びの 1 項目
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReportItem {
    /// システムの要約（システムデータ・視野と波長、レイアウトの図）
    Summary,
    /// 状態（構成）ごとの値（Excel だけ。状態が 2 つ以上のとき）
    States,
    /// レイアウトの断面図（labels は品の名前の引き出し線、dims は間隔と全長の寸法）
    Layout {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        labels: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dims: bool,
    },
    /// 面の表
    Surfaces,
    /// レンズの表
    Lenses,
    /// 部品表（プロジェクトの品があるとき）
    Parts,
    /// 基点
    Cardinal,
    /// 解析（結果のボードのカードと同じ形）
    Analysis(AnalysisItem),
}

/// 設定つきの解析 1 つ。系のまとめの解析の節と、GUI の結果のボードのカード（`lensbench_docedit::board`）が同じ形で持つ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalysisItem {
    /// 解析の名前（CLI のサブコマンド・serve の `analyze` の `cmd`）
    pub name: String,
    /// 既定から変える設定（serve の `analyze` の引数と同じ名前）
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub params: Map<String, Value>,
    /// 見出し（空なら解析の見出し）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

impl AnalysisItem {
    /// 既定の設定の解析
    pub fn new(name: impl Into<String>) -> AnalysisItem {
        AnalysisItem {
            name: name.into(),
            params: Map::new(),
            title: String::new(),
        }
    }
}

/// 既定の並びの解析（スポットダイアグラム・多色の MTF・像面湾曲と歪曲）
pub const DEFAULT_ANALYSES: [&str; 3] = ["spot", "mtf", "field-curvature"];

impl ReportItem {
    /// 既定の設定の解析
    pub fn analysis(name: impl Into<String>) -> ReportItem {
        ReportItem::Analysis(AnalysisItem::new(name))
    }
}

impl ReportLayout {
    /// 既定の並び: 要約・状態・面・レンズ・部品表・基点と、解析 analyses（空なら [`DEFAULT_ANALYSES`]）。
    /// 同じ名前の解析は最初の 1 つだけ
    pub fn with_analyses(analyses: &[String]) -> ReportLayout {
        use ReportItem::*;
        let mut items = vec![Summary, States, Surfaces, Lenses, Parts, Cardinal];
        let names: Vec<String> = if analyses.is_empty() {
            DEFAULT_ANALYSES.iter().map(|s| s.to_string()).collect()
        } else {
            analyses.to_vec()
        };
        let mut seen: Vec<&str> = Vec::new();
        for n in &names {
            if !seen.contains(&n.as_str()) {
                seen.push(n);
                items.push(ReportItem::analysis(n.clone()));
            }
        }
        ReportLayout { items }
    }

    /// JSON から（知らないキー・種類は誤り。項目の番号を添える）
    pub fn from_value(v: &Value) -> Result<ReportLayout, String> {
        let items = v
            .get("items")
            .and_then(Value::as_array)
            .ok_or("the report layout needs items (a list)")?;
        if let Some(k) = v
            .as_object()
            .and_then(|o| o.keys().find(|k| *k != "items" && *k != "$schema"))
        {
            return Err(format!("the report layout has an unknown key {}", k));
        }
        let mut out = Vec::new();
        for (i, x) in items.iter().enumerate() {
            // 欄の無い種類は serde が知らないキーを見ないので、種類ごとの欄で確かめる
            let keys: &[&str] = match x.get("kind").and_then(Value::as_str) {
                Some("layout") => &["labels", "dims"],
                Some("analysis") => &["name", "params", "title"],
                _ => &[],
            };
            if let Some(k) = x.as_object().and_then(|o| {
                o.keys()
                    .find(|k| *k != "kind" && !keys.contains(&k.as_str()))
            }) {
                return Err(format!(
                    "report layout item {}: unknown field `{}`",
                    i + 1,
                    k
                ));
            }
            out.push(
                serde_json::from_value(x.clone())
                    .map_err(|e| format!("report layout item {}: {}", i + 1, e))?,
            );
        }
        Ok(ReportLayout { items: out })
    }

    /// JSON に
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// 解析の項目を外した並び（解析を省くとき）
    pub fn without_analyses(mut self) -> ReportLayout {
        self.items.retain(|x| !matches!(x, ReportItem::Analysis(_)));
        self
    }
}
