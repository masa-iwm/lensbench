//! 場面の光軸: 面を出た後の向きと、間隔の向き（寸法線を光軸に沿って引くのに使う）

use lensbench_core::math::{mv, V3};
use lensbench_core::System;

use crate::scene::{Scene, Unfold};

/// 面を出た後、次の面までの光軸
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisStep {
    /// 光の進む向き（大域座標の単位ベクトル）
    pub dir: V3,
    /// 進む長さ（面の後の厚さの大きさ [mm]）
    pub len: f64,
}

/// 面ごとの光軸（maps は展開の写像、[`crate::scene::unfold_maps`]。無視する面は None）
pub(crate) fn steps(s: &System, maps: &[(Unfold, Unfold)]) -> Vec<Option<AxisStep>> {
    lensbench_core::system::axes(s)
        .into_iter()
        .enumerate()
        .map(|(j, dir)| {
            Some(AxisStep {
                dir: mv(&maps[j].1.a, dir?),
                len: s.surfaces[j].t.abs(),
            })
        })
        .collect()
}

impl Scene {
    /// 面 j から面 k までの間隔の光軸の向き（間でいちばん長く進む区間の向き。要素の置き方の偏心・傾きで傾かない）
    pub fn gap_axis(&self, j: usize, k: usize) -> Option<V3> {
        let steps = self.axes.get(j..k)?.iter().flatten();
        steps.max_by(|a, b| a.len.total_cmp(&b.len)).map(|x| x.dir)
    }
}
