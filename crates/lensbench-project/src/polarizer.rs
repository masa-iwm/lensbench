//! 偏光子と波長板のブロックの書き方と、面の偏光の要素への直し方

use crate::defaults::one_f64;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

fn inf_f64() -> f64 {
    f64::INFINITY
}

fn is_inf(x: &f64) -> bool {
    x.is_infinite()
}

/// 直線偏光子（理想）: 透過軸の向きの強度透過率 `transmittance`、直交する向きは `transmittance / extinction_ratio`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PolarizerSpec {
    /// 透過軸の向き [deg]（x から y へ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub axis_deg: f64,
    /// 消光比（1000 は 1000:1。省略は無限 = 直交の向きを通さない）
    #[serde(default = "inf_f64", skip_serializing_if = "is_inf")]
    pub extinction_ratio: f64,
    /// 透過軸の向きの強度透過率
    #[serde(default = "one_f64", skip_serializing_if = "crate::defaults::is_one")]
    pub transmittance: f64,
}

/// 波長板: 速い軸 `axis_deg` に対する遅い軸の遅延。理想（材料なし）は (order + retardance)·wavelength_um/λ 波長。
/// `material`（複屈折材、常光はガラス material、異常光は material-E）か `plates`（2 材の組など）があれば
/// 遅延は板ごとの Δn(λ)·d/λ。`material` で厚さを省くと、設計波長の遅延 order + retardance から決める
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WaveplateSpec {
    /// 設計波長での遅延 [波長]（λ/4 板は 0.25、λ/2 板は 0.5）。厚さを書いた板では使わない
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub retardance: f64,
    /// 設計波長 [µm]
    pub wavelength_um: f64,
    /// 速い軸の向き [deg]（x から y へ）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub axis_deg: f64,
    /// 多次の波長板の整数の次数（ゼロ次は 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub order: u32,
    /// 強度透過率
    #[serde(default = "one_f64", skip_serializing_if = "crate::defaults::is_one")]
    pub transmittance: f64,
    /// 複屈折材（1 枚の板。速い軸が `axis_deg`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// `material` の板の厚さ [mm]（省略なら設計波長の遅延から）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
    /// 複屈折材の板の組（光の通る順。アクロマティック波長板は速い軸を直交させた 2 材など）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plates: Vec<PlateSpec>,
}

/// 波長板の複屈折材の板 1 枚
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlateSpec {
    /// 複屈折材（常光はガラス material、異常光は material-E）
    pub material: String,
    /// 厚さ [mm]
    pub thickness_mm: f64,
    /// 速い軸の向き [deg]（波長板の `axis_deg` から）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub axis_deg: f64,
}

impl PolarizerSpec {
    pub fn retarder(&self) -> lensbench_core::Result<lensbench_core::surface::Retarder> {
        if !(self.transmittance >= 0.0 && self.transmittance <= 1.0) {
            return Err(format!("polarizer transmittance {} (0 to 1)", self.transmittance).into());
        }
        if self.extinction_ratio.is_nan() || self.extinction_ratio < 1.0 {
            return Err(format!(
                "polarizer extinction ratio {} (1 or more)",
                self.extinction_ratio
            )
            .into());
        }
        Ok(lensbench_core::surface::Retarder {
            axis_deg: self.axis_deg,
            tx: self.transmittance.sqrt(),
            ty: (self.transmittance / self.extinction_ratio).sqrt(),
            retardance: 0.0,
            order: 0,
            wl0: 1.0,
            plates: Vec::new(),
        })
    }
}

impl WaveplateSpec {
    pub fn retarder(&self) -> lensbench_core::Result<lensbench_core::surface::Retarder> {
        if !(self.wavelength_um > 0.0 && self.wavelength_um.is_finite()) {
            return Err(format!("waveplate design wavelength {} µm", self.wavelength_um).into());
        }
        if !(self.transmittance >= 0.0 && self.transmittance <= 1.0) {
            return Err(format!("waveplate transmittance {} (0 to 1)", self.transmittance).into());
        }
        if !self.retardance.is_finite() {
            return Err("the waveplate retardance is not a number".into());
        }
        use lensbench_core::surface::Plate;
        let plate = |m: &str, d: f64, a: f64| Plate {
            material: m.trim().to_string(),
            thickness: d,
            axis_deg: a,
            o: None,
            e: None,
        };
        let plates = match (&self.material, self.plates.is_empty()) {
            (Some(_), false) => {
                return Err("a waveplate can't have both material and plates".into())
            }
            (Some(m), true) => {
                let d = self.thickness_mm.unwrap_or(0.0);
                if self.thickness_mm.is_some() && !(d > 0.0 && d.is_finite()) {
                    return Err(format!("waveplate thickness {d} mm").into());
                }
                let total = self.order as f64 + self.retardance;
                if self.thickness_mm.is_none() && !(total > 0.0 && total.is_finite()) {
                    return Err("a waveplate without a thickness needs a positive retardance order + retardance".into());
                }
                vec![plate(m, d, 0.0)]
            }
            (None, false) => {
                if self.thickness_mm.is_some() {
                    return Err("a waveplate with plates takes a thickness for each plate".into());
                }
                let mut v = Vec::new();
                for p in &self.plates {
                    if !(p.thickness_mm > 0.0 && p.thickness_mm.is_finite()) {
                        return Err(format!(
                            "waveplate plate {} thickness {} mm",
                            p.material, p.thickness_mm
                        )
                        .into());
                    }
                    if !p.axis_deg.is_finite() {
                        return Err("the waveplate plate axis is not a number".into());
                    }
                    v.push(plate(&p.material, p.thickness_mm, p.axis_deg));
                }
                v
            }
            (None, true) => {
                if self.thickness_mm.is_some() {
                    return Err("write the waveplate thickness together with material".into());
                }
                Vec::new()
            }
        };
        if plates.iter().any(|p| p.material.is_empty()) {
            return Err("empty birefringent material name of the waveplate".into());
        }
        let t = self.transmittance.sqrt();
        Ok(lensbench_core::surface::Retarder {
            axis_deg: self.axis_deg,
            tx: t,
            ty: t,
            retardance: self.retardance,
            order: self.order,
            wl0: self.wavelength_um,
            plates,
        })
    }
}
