//! 動かす量の範囲（プロジェクトの `ranges`）: 状態が `set` する値（空気の厚み・群の移動・偏心・傾き、系の値）に、
//! 動かせる範囲（ステージのストローク・遅延の範囲・ズーム群の可動域）を書く。範囲の確かめ（解析 `range-check`）は
//! 全部の状態・光束を回して範囲の外の値を拾い、範囲を書いた量を最適化・ズームの変数にすると範囲が変数の既定になる

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::value_at::ValueAt;
use crate::Project;

/// 動かす量の範囲（[`Project::ranges`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Range {
    /// 量の住所: ブロックの項目 `ブロック.項目`（状態の `set` と同じ名前。並びの中は `/`: `L1.decenter/0`・
    /// `G1.shift`・`A3.t`）か、系の値（`object_distance` など）
    pub value: String,
    /// 下限（省略で下限なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// 上限（省略で上限なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

impl Range {
    /// 住所（面の欄は誤り）
    pub fn at(&self) -> lensbench_core::Result<ValueAt> {
        let r: ValueAt = self
            .value
            .parse()
            .map_err(|e: String| lensbench_core::Error::Invalid(format!("ranges: {e}")))?;
        if matches!(r, ValueAt::Face(_)) {
            return Err(format!(
                "ranges: {}: a range is for a block item or a system value (not a surface field)",
                self.value
            )
            .into());
        }
        Ok(r)
    }

    /// v が範囲に入るか
    pub fn contains(&self, v: f64) -> bool {
        self.min.is_none_or(|m| v >= m) && self.max.is_none_or(|m| v <= m)
    }
}

/// 範囲の確かめの 1 つの値
#[derive(Debug, Clone, PartialEq)]
pub struct RangeValue {
    /// 範囲の番号（[`Project::ranges`] の順）
    pub range: usize,
    /// 値（数でなければ None）
    pub value: Option<f64>,
    /// 範囲に入るか（数でなければ false）
    pub ok: bool,
}

impl Project {
    /// 範囲の誤り: 住所の書き方、無いブロック、無い項目、数でない値、下限が上限より大きい、同じ量を 2 回
    pub fn check_ranges(&self) -> lensbench_core::Result<()> {
        for (i, r) in self.ranges.iter().enumerate() {
            let at = r.at()?;
            if self.ranges[..i].iter().any(|x| x.value == r.value) {
                return Err(format!("ranges: two ranges for {}", r.value).into());
            }
            if let (Some(a), Some(b)) = (r.min, r.max) {
                if a > b {
                    return Err(
                        format!("ranges: {}: min {a} is larger than max {b}", r.value).into(),
                    );
                }
            }
            if [r.min, r.max].iter().flatten().any(|v| !v.is_finite()) {
                return Err(format!("ranges: {}: min and max must be finite", r.value).into());
            }
            if let Some(b) = at.block() {
                if crate::model::find_node_mut(&mut self.blocks.clone(), b).is_none() {
                    return Err(lensbench_core::Error::Invalid(format!(
                        "ranges: {}: no block {b}",
                        r.value
                    ))
                    .with_code(lensbench_core::error::code::BLOCK_NOT_FOUND));
                }
            }
            match crate::state_picks::value_of(self, &at)? {
                Some(Value::Number(_)) => {}
                Some(_) => {
                    return Err(format!("ranges: {}: the value is not a number", r.value).into())
                }
                None => return Err(format!("ranges: {}: no such value", r.value).into()),
            }
        }
        Ok(())
    }

    /// 範囲を書いた量の、このプロジェクト（状態を当てたもの）での値と範囲に入るか
    pub fn range_values(&self) -> lensbench_core::Result<Vec<RangeValue>> {
        self.ranges
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let v = crate::state_picks::value_of(self, &r.at()?)?.and_then(|v| v.as_f64());
                Ok(RangeValue {
                    range: i,
                    value: v,
                    ok: v.is_some_and(|x| r.contains(x)),
                })
            })
            .collect()
    }

    /// 最適化・ズームの変数 name（ブロックの住所の変数 `A3.t`・`G1.shift`・`L1.decenter/0`、`L1.dx` などの別名）の
    /// 既定の範囲（下限, 上限）。範囲を書いていなければ None。偏心・傾きの変数は今の置き方からの動きなので、範囲から
    /// 今の値を引く
    pub fn var_range(&self, name: &str) -> Option<(f64, f64)> {
        let (block, item) = name.trim().rsplit_once('.')?;
        if block.contains(':') {
            return None;
        }
        let item = match item {
            "dx" => "decenter/0",
            "dy" => "decenter/1",
            "tx" => "tilt/0",
            "ty" => "tilt/1",
            "tz" => "tilt/2",
            x => x,
        };
        let key = format!("{block}.{item}");
        let r = self.ranges.iter().find(|r| r.value == key)?;
        let relative = item.starts_with("decenter/") || item.starts_with("tilt/");
        let now = if relative {
            let at = r.at().ok()?;
            crate::state_picks::value_of(self, &at).ok()??.as_f64()?
        } else {
            0.0
        };
        Some((
            r.min.map_or(f64::NEG_INFINITY, |m| m - now),
            r.max.map_or(f64::INFINITY, |m| m - now),
        ))
    }
}
