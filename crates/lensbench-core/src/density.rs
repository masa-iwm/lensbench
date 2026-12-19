//! 半径で変わる透過（アポダイズ ND・逆アポダイズ ND など）: 面の局所座標の頂点からの半径 r での光学濃度 OD(r) の表。
//!
//! 光学濃度は強度の透過 T = 10^(−OD) で、光線の振幅には 10^(−OD/2) を掛ける。膜と同じく、透過を数える追跡
//! （偏光追跡、OpticStudio の「Use Polarization」）でだけ効き、波長によらない。透過しなかった光（反射型の ND では
//! 反射、吸収型では吸収）は追わない。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 光学濃度の半径の表: 点 [r [mm], OD] の並び（r は 0 以上で増える順）。点の間は r について線形に補間し、
/// 最初の点より内・最後の点より外は端の値
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct RadialOd(pub Vec<[f64; 2]>);

impl RadialOd {
    /// 表の確かめ（点が 1 つ以上、r は有限で 0 以上の増える順、OD は有限で 0 以上）
    pub fn check(&self) -> Result<(), String> {
        let p = &self.0;
        if p.is_empty() {
            return Err("the optical density table has no points".into());
        }
        for (i, &[r, od]) in p.iter().enumerate() {
            if !(r >= 0.0 && r.is_finite()) {
                return Err(format!(
                    "optical density table: radius {r} (point {})",
                    i + 1
                ));
            }
            if !(od >= 0.0 && od.is_finite()) {
                return Err(format!(
                    "optical density table: optical density {od} (point {})",
                    i + 1
                ));
            }
            if i > 0 && !(r > p[i - 1][0]) {
                return Err(format!(
                    "optical density table: radii must increase (point {})",
                    i + 1
                ));
            }
        }
        Ok(())
    }

    /// 半径 r [mm] での光学濃度
    pub fn od(&self, r: f64) -> f64 {
        let p = &self.0;
        let k = p.partition_point(|q| q[0] <= r);
        if k == 0 {
            return p[0][1];
        }
        if k == p.len() {
            return p[k - 1][1];
        }
        let ([r0, a], [r1, b]) = (p[k - 1], p[k]);
        a + (b - a) * (r - r0) / (r1 - r0)
    }

    /// 局所座標 (x, y) での強度の透過 10^(−OD)
    pub fn transmittance(&self, x: f64, y: f64) -> f64 {
        10f64.powf(-self.od(x.hypot(y)))
    }

    /// 局所座標 (x, y) での振幅の透過 10^(−OD/2)
    pub fn amplitude(&self, x: f64, y: f64) -> f64 {
        10f64.powf(-0.5 * self.od(x.hypot(y)))
    }
}
