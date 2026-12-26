//! 厚みが負のガラスを探す（計算は通るが、実際のレンズの値ではない）

use super::System;
use crate::surface::SurfType;

impl System {
    /// 厚みが負のガラス: ガラスに入る面（中で反射するなら反射の面も）と、そこからガラスを出る（か反射する）面までの厚み
    /// （光の進む向きが正）。中に境でない面があれば足す。座標ブレークで折る中は、厚みだけでは決まらないので見ない
    pub fn negative_glass(&self) -> Vec<(usize, f64)> {
        const TOL: f64 = 1e-9;
        let edge = crate::surface::medium_edges(&self.surfaces);
        let mut out = Vec::new();
        // 今いるガラスの (入った面, 厚みの和。座標ブレークがあれば NaN)
        let mut at: Option<(usize, f64)> = None;
        for (j, d) in self.surfaces.iter().enumerate() {
            if d.typ() == SurfType::CoordBrk {
                at = at.map(|(k, _)| (k, f64::NAN));
                continue;
            }
            let mirror = d.is_mirror() && !d.ignore;
            if edge[j] || mirror {
                out.extend(at.filter(|x| x.1 < -TOL));
                let glass = match mirror {
                    true => at.is_some(),
                    false => !d.mat.is_air(),
                };
                at = glass.then_some((j, 0.0));
            }
            if let Some((_, t)) = &mut at {
                *t += d.t * self.light_dir(j + 1);
            }
        }
        out
    }
}
