//! 要素の間の、縁まで見たいちばん狭い間隔

use super::System;
use crate::math::{col, dot, V3};

impl System {
    /// 面 k の後から面 j の前までの、縁（半径 semi）まで見たいちばん狭い間隔と、その高さ。面の法線が大きく傾き合う
    /// （折り返しなどの）所は光軸に平行に測れないので None。間隔は厚みと同じく設計の形で（面の誤差は入れない）
    pub fn clearance(&self, k: usize, j: usize, semi: f64) -> Option<(f64, f64)> {
        let fr = &self.frames().surf;
        let (a, b) = (fr.get(k)?.as_ref()?, fr.get(j)?.as_ref()?);
        let (sa, sb) = (self.surfaces[k].nominal(), self.surfaces[j].nominal());
        if dot(col(&a.r, 2), col(&b.r, 2)).abs() < 0.9 {
            return None;
        }
        let mut best: Option<(f64, f64)> = None;
        const RINGS: usize = 24;
        const ARMS: usize = 8;
        for i in 0..=RINGS {
            let h = semi * i as f64 / RINGS as f64;
            for q in 0..if i == 0 { 1 } else { ARMS } {
                let (y, x) = (std::f64::consts::TAU * q as f64 / ARMS as f64).sin_cos();
                let (x, y) = (h * x, h * y);
                let p = [x, y, sa.sag(x, y).0];
                // 前の面の点を、後の面の座標で見る
                let g: V3 = std::array::from_fn(|c| a.o[c] + dot(a.r[c], p) - b.o[c]);
                let [u, v, w] = [0, 1, 2].map(|c| dot(col(&b.r, c), g));
                let t = self.light_into(j) * (sb.sag(u, v).0 - w);
                if t.is_finite() && best.is_none_or(|b| t < b.0) {
                    best = Some((t, h));
                }
            }
        }
        best
    }

    /// 要素の間（[`System::air_gaps`] の (k, j)）の、縁（半径 semi）まで見たいちばん狭い間隔。縁まで測れない所
    /// （[`System::clearance`] が None）は光軸の上の厚みの和、無い間隔は NaN
    pub fn narrowest(&self, k: usize, j: usize, semi: f64) -> f64 {
        self.clearance(k, j, semi).map_or_else(
            || {
                let all = self.air_gaps();
                let own = all.iter().find(|g| (g.0, g.1) == (k, j));
                own.map_or(f64::NAN, |g| g.2)
            },
            |c| c.0,
        )
    }

    /// 系 moved で、長さがこの系と違う要素の間（[`System::air_gaps`] の (k, j)）
    pub fn changed_gaps(&self, moved: &[System]) -> Vec<(usize, usize)> {
        let now: Vec<_> = moved.iter().map(System::air_gaps).collect();
        let differs = |i: usize, t: f64| {
            (now.iter()).any(|m| m.get(i).is_some_and(|g| (g.2 - t).abs() > CHANGED))
        };
        (self.air_gaps().into_iter().enumerate())
            .filter(|(i, g)| differs(*i, g.2))
            .map(|(_, g)| (g.0, g.1))
            .collect()
    }
}

/// 動いたとみる間隔の変化 [mm]
const CHANGED: f64 = 1e-6;
