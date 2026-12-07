//! 平面の点の最近傍を引く格子（エイミングの継続法）

/// 葉の点の数の上限
const LEAF: usize = 8;

/// 平面の点の部分集合の最近傍を引く k-d 木（エイミングの継続法の、解けた光線の探索）。点の密度が場所で桁で違っても
/// （けられの縁の細かい点と粗い補間の格子の点）探索の手間が変わらない（以前の一様な格子は、密な所の箱に数千点が入った）
#[derive(Debug)]
#[doc(hidden)]
pub struct NearGrid {
    /// 点の番号。範囲 [lo, hi) の節は中央 mid の点で分け、左は分ける軸の座標が mid の点以下、右は以上
    idx: Vec<usize>,
    /// 節の分ける軸（mid の位置に）
    dim: Vec<u8>,
}

impl NearGrid {
    #[doc(hidden)]
    pub fn new(pts: &[[f64; 2]], idx: &[usize]) -> NearGrid {
        let mut g = NearGrid {
            idx: idx.to_vec(),
            dim: vec![0; idx.len()],
        };
        g.build(pts, 0, idx.len());
        g
    }

    fn build(&mut self, pts: &[[f64; 2]], lo: usize, hi: usize) {
        if hi - lo <= LEAF {
            return;
        }
        let mut b = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for &i in &self.idx[lo..hi] {
            for c in 0..2 {
                b[c][0] = b[c][0].min(pts[i][c]);
                b[c][1] = b[c][1].max(pts[i][c]);
            }
        }
        let c = usize::from(b[1][1] - b[1][0] > b[0][1] - b[0][0]);
        let mid = (lo + hi) / 2;
        self.idx[lo..hi].select_nth_unstable_by(mid - lo, |&i, &j| {
            pts[i][c].total_cmp(&pts[j][c]).then(i.cmp(&j))
        });
        self.dim[mid] = c as u8;
        self.build(pts, lo, mid);
        self.build(pts, mid + 1, hi);
    }

    /// q に最も近い点（except を除く）と距離。同じ距離なら番号の小さい方（結果は順によらない）
    #[doc(hidden)]
    pub fn nearest(
        &self,
        pts: &[[f64; 2]],
        q: [f64; 2],
        except: Option<usize>,
    ) -> Option<(usize, f64)> {
        self.nearest_beyond(pts, q, except, -1.0)
    }

    /// [`Self::nearest`] のうち、q からの距離が dmin を超える点だけから
    #[doc(hidden)]
    pub fn nearest_beyond(
        &self,
        pts: &[[f64; 2]],
        q: [f64; 2],
        except: Option<usize>,
        dmin: f64,
    ) -> Option<(usize, f64)> {
        let mut best = None;
        self.nearest_in(pts, q, (except, dmin), 0, self.idx.len(), &mut best);
        best
    }

    fn nearest_in(
        &self,
        pts: &[[f64; 2]],
        q: [f64; 2],
        (except, dmin): (Option<usize>, f64),
        lo: usize,
        hi: usize,
        best: &mut Option<(usize, f64)>,
    ) {
        let mut see = |j: usize| {
            if Some(j) == except {
                return;
            }
            let d = dist(pts[j], q);
            if d <= dmin {
                return;
            }
            if best.is_none_or(|(bj, bd)| d < bd || (d == bd && j < bj)) {
                *best = Some((j, d));
            }
        };
        if hi - lo <= LEAF {
            self.idx[lo..hi].iter().for_each(|&j| see(j));
            return;
        }
        let mid = (lo + hi) / 2;
        let m = self.idx[mid];
        see(m);
        let c = self.dim[mid] as usize;
        let off = q[c] - pts[m][c];
        let (near, far) = if off <= 0.0 {
            ((lo, mid), (mid + 1, hi))
        } else {
            ((mid + 1, hi), (lo, mid))
        };
        self.nearest_in(pts, q, (except, dmin), near.0, near.1, best);
        // 分ける線までの距離が今の最近接以下なら向こう側も（同じ距離の番号の小さい点を落とさない）
        if best.is_none_or(|(_, bd)| off.abs() <= bd) {
            self.nearest_in(pts, q, (except, dmin), far.0, far.1, best);
        }
    }

    /// q から距離 r 以内の点ごとに f(番号, 距離)（距離は [`Self::nearest`] と同じ式。順は決まっているが番号順ではない）
    #[doc(hidden)]
    pub fn within(&self, pts: &[[f64; 2]], q: [f64; 2], r: f64, mut f: impl FnMut(usize, f64)) {
        self.within_in(pts, q, r, 0, self.idx.len(), &mut f);
    }

    fn within_in(
        &self,
        pts: &[[f64; 2]],
        q: [f64; 2],
        r: f64,
        lo: usize,
        hi: usize,
        f: &mut impl FnMut(usize, f64),
    ) {
        let mut see = |j: usize| {
            let d = dist(pts[j], q);
            if d <= r {
                f(j, d);
            }
        };
        if hi - lo <= LEAF {
            self.idx[lo..hi].iter().for_each(|&j| see(j));
            return;
        }
        let mid = (lo + hi) / 2;
        let m = self.idx[mid];
        see(m);
        let c = self.dim[mid] as usize;
        if q[c] - r <= pts[m][c] {
            self.within_in(pts, q, r, lo, mid, f);
        }
        if q[c] + r >= pts[m][c] {
            self.within_in(pts, q, r, mid + 1, hi, f);
        }
    }
}

#[doc(hidden)]
pub fn dist(p: [f64; 2], q: [f64; 2]) -> f64 {
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
}

/// 点の集まりを、最近接の間隔（gap）の大きさで 2 倍ごとの組に分けた格子（[`Self::within_reach`]）。間隔が場所で
/// 桁で違う点の集まり（けられの縁の細かい点と粗い補間の格子の点など）で、全体の最大の間隔で探すと 1 回に数千点を見る
pub(super) struct GapGrids {
    /// 組ごとの、間隔の最大と格子
    grids: Vec<(f64, NearGrid)>,
}

impl GapGrids {
    pub(super) fn new(pts: &[[f64; 2]], idx: &[usize], gap: &[f64]) -> GapGrids {
        let g0 = idx
            .iter()
            .map(|&i| gap[i])
            .filter(|&g| g > 0.0)
            .fold(f64::INFINITY, f64::min);
        let class = |g: f64| -> usize {
            if g > 0.0 && g0.is_finite() {
                ((g / g0).log2().ceil().max(0.0) as usize).min(64)
            } else {
                0
            }
        };
        let mut by: Vec<Vec<usize>> = Vec::new();
        for &i in idx {
            let k = class(gap[i]);
            if by.len() <= k {
                by.resize(k + 1, Vec::new());
            }
            by[k].push(i);
        }
        let grids = by
            .into_iter()
            .filter(|v| !v.is_empty())
            .map(|v| {
                let m = v.iter().map(|&i| gap[i]).fold(0.0f64, f64::max);
                (m, NearGrid::new(pts, &v))
            })
            .collect();
        GapGrids { grids }
    }

    /// q（最近接の間隔 gq）との距離 d が 1.5 · max(gq, 点の間隔) 以内の点ごとに f(番号, 距離)（距離は
    /// [`NearGrid::nearest`] と同じ式）
    pub(super) fn within_reach(
        &self,
        pts: &[[f64; 2]],
        gap: &[f64],
        q: [f64; 2],
        gq: f64,
        mut f: impl FnMut(usize, f64),
    ) {
        for (m, g) in &self.grids {
            g.within(pts, q, 1.5 * gq.max(*m), |j, d| {
                if d <= 1.5 * gq.max(gap[j]) {
                    f(j, d)
                }
            });
        }
    }

    /// [`Self::within_reach`] の点のうち最も近いもの（同じ距離なら番号の小さい方）
    pub(super) fn nearest_reach(
        &self,
        pts: &[[f64; 2]],
        gap: &[f64],
        q: [f64; 2],
        gq: f64,
    ) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        self.within_reach(pts, gap, q, gq, |j, d| {
            if best.is_none_or(|(bj, bd)| d < bd || (d == bd && j < bj)) {
                best = Some((j, d));
            }
        });
        best
    }
}
