//! 熱の構成（OpticStudio の Make Thermal、serve の `thermal`）の設定

use lensbench_core::thermal::ThermalSpec;
use lensbench_gui_base::i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 設定の欄は書いたままの字で持つ（Web 版の別の窓との写しは serde で）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThermalSet {
    /// 足す構成の温度 [°C]（コンマ区切り）
    pub temps: String,
    /// 足す構成の気圧 [atm]（コンマ区切り、空なら今の気圧）
    pub pressures: String,
    /// 鏡筒の線膨張係数 [1e-6/°C]（空なら伸びない）
    pub housing_tce: String,
}

/// コンマ区切りの数（空は空の並び）
fn numbers(s: &str) -> Result<Vec<f64>, String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            (x.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| trf("{} is not a number", &[&x]))
        })
        .collect()
}

/// 数の並びを欄の文字に
fn joined(v: &[f64]) -> String {
    let v: Vec<String> = v.iter().map(f64::to_string).collect();
    v.join(", ")
}

impl ThermalSet {
    /// 何も書いていないか
    pub fn is_empty(&self) -> bool {
        [&self.temps, &self.pressures, &self.housing_tce]
            .iter()
            .all(|s| s.trim().is_empty())
    }

    /// serve の `thermal` の params（保存するファイル・プロジェクトの `design.thermal` と同じ形）
    pub fn params(&self) -> Result<Value, String> {
        let r = ThermalSpec {
            temps: numbers(&self.temps)?,
            pressures: numbers(&self.pressures)?,
            housing_tce: lensbench_gui_base::num::parse_num(
                &self.housing_tce,
                tr("Housing expansion [1e-6/°C]"),
            )?,
        };
        if r.temps.is_empty() {
            return Err(tr("Give one or more temperatures").into());
        }
        if !r.pressures.is_empty() && r.pressures.len() != r.temps.len() {
            return Err(trf(
                "{} pressures for {} temperatures",
                &[&r.pressures.len(), &r.temps.len()],
            ));
        }
        serde_json::to_value(r).map_err(|e| e.to_string())
    }

    /// [`ThermalSet::params`] の形から
    pub fn set_params(&mut self, v: &Value) -> Result<(), String> {
        let r: ThermalSpec = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        self.temps = joined(&r.temps);
        self.pressures = joined(&r.pressures);
        self.housing_tce = joined(r.housing_tce.as_slice());
        Ok(())
    }
}
