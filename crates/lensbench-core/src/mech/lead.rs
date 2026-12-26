//! 物体から最初の面までの区間（[`Lead`]）。先頭の素子を筒に入れると、筒の前の縁や押さえ環はこの区間に来る

use super::{MechPart, Outline};
use crate::math::{dot, norm, scale, sub, M3, V3};
use crate::system::System;

/// 物体から最初の面までの光線の区間の始まりを決める。有限の物体は光線の始点（物点）から。無限遠の物体と、最初の面の先の点へ
/// 集まる光（虚物体）は、光が来る向きのどの部品よりも手前から
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lead {
    /// 無限遠の物体
    far: bool,
    /// 大域の原点を中心に、どの部品も中に入る球の半径 [mm]
    reach: f64,
}

impl Lead {
    /// 部品 `parts`（座標系つき）に対する区間
    pub fn new<'a>(s: &System, parts: impl Iterator<Item = (&'a MechPart, &'a (V3, M3))>) -> Lead {
        let reach = parts
            .map(|(p, (o, _))| {
                let [z0, z1] = p.z_range();
                let bore = p.bores.iter().map(|b| b.radius).fold(0.0, f64::max);
                let Outline { half, .. } = p.outline();
                let r = if half.is_finite() {
                    half.max(bore)
                } else {
                    bore
                };
                norm(*o) + z0.abs().max(z1.abs()) + r * std::f64::consts::SQRT_2
            })
            .fold(0.0, f64::max);
        Lead {
            far: s.infinite(),
            reach,
        }
    }

    /// 始点 `p`・向き `k`（単位ベクトル）で来て最初の面の点 `b` に届く光線（大域座標）の、区間の始まり。遠い物点は、部品の手前
    /// までに詰める（部品の座標での丸めを小さくする）
    pub fn start(&self, p: V3, k: V3, b: V3) -> V3 {
        let d = norm(b) + self.reach + 1.0;
        let s = dot(sub(b, p), k);
        if !self.far && (0.0..=d).contains(&s) {
            p
        } else {
            sub(b, scale(k, d))
        }
    }
}
