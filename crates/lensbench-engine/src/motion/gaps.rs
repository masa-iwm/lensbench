//! 動く要素の間の間隔（縁まで見たいちばん狭い所）と、状態の間でそれを保つための行

use lensbench_core::System;

use super::least::Row;
use super::Movers;

/// 下限を割ったとみない量 [mm]
const TOL: f64 = 1e-6;

/// 動きで変わる間隔 1 つ
struct Gap {
    from: usize,
    to: usize,
    /// 縁まで見る半径。像面の前は 0（像面は大きさが決まっていない）
    semi: f64,
    /// 状態ごとの間隔
    states: Vec<f64>,
}

impl Gap {
    /// 系 s での間隔
    fn of(&self, s: &System) -> f64 {
        s.narrowest(self.from, self.to, self.semi)
    }
}

/// 下限をいちばん割っている間隔
pub(super) struct Short {
    /// 前の面
    pub from: usize,
    pub gap: f64,
    /// 下限に足りない量（割らなければ 0 以下）
    pub miss: f64,
    /// 下限が状態の値で決まっているか（状態が下限を割っている所の近く）
    pub by_state: bool,
}

/// 解く量で変わる間隔と、その下限
pub(super) struct Gaps {
    all: Vec<Gap>,
    min: f64,
    /// 下限に足す余裕
    pub extra: f64,
}

impl Gaps {
    /// 量 vars で変わる間隔。states は状態の系、between は間の点の系（自動の半直径は位置で変わるので、一番大きい所まで見る）。
    /// 像面の前は、状態で像面が要素より手前にある（虚像の）系では見ない
    pub(super) fn new(
        states: &[System],
        between: &[&System],
        vars: &[String],
        min: f64,
    ) -> lensbench_core::Result<Gaps> {
        let first = &states[0];
        let movers = Movers::new(first, vars)?;
        let moved: Vec<System> = (0..vars.len())
            .filter_map(|i| {
                let mut add = vec![0.0; vars.len()];
                add[i] = 1e-3;
                movers.moved(&add).ok()
            })
            .collect();
        let semi = |j: usize| {
            (states.iter().chain(between.iter().copied()))
                .filter_map(|s| s.surfaces.get(j))
                .map(|d| d.semi)
                .fold(0.0_f64, f64::max)
        };
        let all = (first.changed_gaps(&moved).into_iter())
            .filter_map(|(from, to)| {
                let image = to == first.image();
                let mut g = Gap {
                    from,
                    to,
                    semi: if image { 0.0 } else { semi(from).min(semi(to)) },
                    states: Vec::new(),
                };
                g.states = states.iter().map(|s| g.of(s)).collect();
                let odd = |x: &f64| x.is_nan() || (image && *x < 0.0);
                (!g.states.iter().any(odd)).then_some(g)
            })
            .collect();
        Ok(Gaps {
            all,
            min,
            extra: 0.0,
        })
    }

    /// 状態 k と次の状態の間の、割合 f の所での下限。状態が下限を割っていれば、状態の値をつないだ所まで
    fn floor(&self, g: &Gap, min: f64, k: usize, f: f64) -> f64 {
        let (a, b) = (g.states[k], g.states[k + 1]);
        min.min(a + (b - a) * f)
    }

    /// 下限を付ける間隔が無いか
    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// 系 s で、下限（余裕は入れない）をいちばん割っている間隔。間隔が無ければ None
    pub(super) fn shortest(&self, s: &System, k: usize, f: f64) -> Option<Short> {
        (self.all.iter())
            .map(|g| {
                let (gap, floor) = (g.of(s), self.floor(g, self.min, k, f));
                Short {
                    from: g.from,
                    gap,
                    miss: floor - gap,
                    by_state: floor < self.min,
                }
            })
            .filter(|x| !x.miss.is_nan())
            .max_by(|a, b| a.miss.total_cmp(&b.miss))
    }

    /// 系 s からの直し x について、間隔が下限を割らない行（行·x ≥ 右辺）。長さの量では間隔は直しの 1 次式
    pub(super) fn rows(
        &self,
        s: &System,
        vars: &[String],
        k: usize,
        f: f64,
    ) -> lensbench_core::Result<Vec<Row>> {
        let movers = Movers::new(s, vars)?;
        let step = 1e-3;
        let moved = (0..vars.len())
            .map(|i| {
                let mut add = vec![0.0; vars.len()];
                add[i] = step;
                movers.moved(&add)
            })
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        Ok((self.all.iter())
            .map(|g| {
                let now = g.of(s);
                Row {
                    a: moved.iter().map(|m| (g.of(m) - now) / step).collect(),
                    b: self.floor(g, self.min + self.extra, k, f) - now,
                }
            })
            .collect())
    }

    /// 状態で下限を割っている間隔: (状態の番号, 前の面, 値)。いくつもあれば一番狭い所
    pub(super) fn short(&self) -> Option<(usize, usize, f64)> {
        (self.all.iter())
            .flat_map(|g| g.states.iter().enumerate().map(|(k, t)| (k, g.from, *t)))
            .filter(|x| x.2 < self.min - TOL)
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }
}
