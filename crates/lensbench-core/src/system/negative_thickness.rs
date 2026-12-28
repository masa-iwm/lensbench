//! 厚みが負のガラスと、重なる玉・鏡を探す（計算は通るが、実際に作れる系の値ではない）

use super::System;
use crate::math::{col, dot, sub};
use crate::surface::{SurfType, Surface};

/// 数えない負の長さ [mm]（丸めの端）
const TOL: f64 = 1e-9;

/// 光の通る面（無視した面は無いのと同じで、厚みも材料も使わない）: (面の番号, 面, 前後で媒質が変わるか)
fn live(surfaces: &[Surface]) -> impl Iterator<Item = (usize, &Surface, bool)> {
    let of = || surfaces.iter().enumerate().filter(|(_, d)| !d.ignore);
    let edge = crate::surface::edges_of(of().map(|(_, d)| d));
    of().zip(edge).map(|((j, d), e)| (j, d, e))
}

impl System {
    /// 厚みが負のガラス: ガラスに入る面（中で反射するなら反射の面も）と、そこからガラスを出る（か反射する）面までの厚み
    /// （光の進む向きが正）。中に境でない面があれば足す。座標ブレークで折る中は、厚みだけでは決まらないので見ない。
    /// 無視した面は無いものとして見る
    pub fn negative_glass(&self) -> Vec<(usize, f64)> {
        let mut out = Vec::new();
        // 今いるガラスの (入った面, 厚みの和。座標ブレークがあれば NaN)
        let mut at: Option<(usize, f64)> = None;
        for (j, d, edge) in live(&self.surfaces) {
            if d.typ() == SurfType::CoordBrk {
                at = at.map(|(k, _)| (k, f64::NAN));
                continue;
            }
            let mirror = d.is_mirror();
            if edge || mirror {
                out.extend(at.filter(|x| x.1 < -TOL));
                let glass = match mirror {
                    true => at.is_some(),
                    false => !d.mat.is_air(),
                };
                at = glass.then_some((j, 0.0));
            }
            if let Some((_, t)) = &mut at {
                *t += d.t * self.light_after(j);
            }
        }
        out
    }

    /// 空気をはさんで続く 2 つの面（玉の面・鏡）のうち、後の面が光の進む向きで前の面より手前にあるもの: (前の面, 後の面,
    /// 間の長さ（負）)。間の仮の面・絞り・座標ブレークの厚みは負でもよく、頂点どうしの位置だけで見る。長さは前の面の
    /// 法線の向きに測り、傾いた面のずれで取り違えないように、後の面の法線の向きでも負のときだけ数える。物体と像面は
    /// 見ない（虚物体・虚像）。無視した面は無いものとして見る
    pub fn overlaps(&self) -> Vec<(usize, usize, f64)> {
        let frames = &self.frames().surf;
        let mut out = Vec::new();
        // 前の面と、その後が空気か
        let mut last: Option<(usize, bool)> = None;
        for (j, d, edge) in live(&self.surfaces) {
            let mirror = d.is_mirror();
            if !(edge || mirror) {
                continue;
            }
            if let Some((k, true)) = last {
                if let (Some(a), Some(b)) = (&frames[k], &frames[j]) {
                    let v = sub(b.o, a.o);
                    // 前の面を出る光の向きと、後の面に入る光の向き
                    let turn = if self.surfaces[k].is_mirror() {
                        -1.0
                    } else {
                        1.0
                    };
                    let t = turn * self.light_into(k) * dot(v, col(&a.r, 2));
                    let u = self.light_into(j) * dot(v, col(&b.r, 2));
                    if t < -TOL && u < -TOL {
                        out.push((k, j, t));
                    }
                }
            }
            let air = match mirror {
                true => last.is_none_or(|x| x.1),
                false => d.mat.is_air(),
            };
            last = Some((j, air));
        }
        out
    }
}
