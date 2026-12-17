//! 境界の箱の木（BVH）: 平らな配列の節（ポインタの木にしない。GPU へ移せる形）

use lensbench_core::math::V3;

/// 節: 箱と、葉なら面の範囲（`items[first..first + count]`）、内の節なら子（左は次の節、右は `right`）
#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub lo: V3,
    pub hi: V3,
    /// 葉の面の数（0 なら内の節）
    pub count: u32,
    /// 葉: 最初の面の位置、内の節: 右の子の節の番号
    pub index: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Bvh {
    pub nodes: Vec<Node>,
    /// 葉が指す面の番号
    pub items: Vec<u32>,
}

const LEAF: usize = 2;
const BINS: usize = 12;
pub const MAX_DEPTH: usize = 60;

#[inline]
fn half_area(lo: V3, hi: V3) -> f64 {
    let dx = (hi[0] - lo[0]).max(0.0);
    let dy = (hi[1] - lo[1]).max(0.0);
    let dz = (hi[2] - lo[2]).max(0.0);
    dx * (dy + dz) + dy * dz
}

#[derive(Clone, Copy)]
struct Bin {
    lo: V3,
    hi: V3,
    count: usize,
}

impl Bin {
    const EMPTY: Bin = Bin {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
        count: 0,
    };

    #[inline]
    fn add_box(&mut self, bx: &[V3; 2]) {
        for a in 0..3 {
            self.lo[a] = self.lo[a].min(bx[0][a]);
            self.hi[a] = self.hi[a].max(bx[1][a]);
        }
        self.count += 1;
    }

    #[inline]
    fn merge(&self, o: &Bin) -> Bin {
        let mut out = *self;
        for a in 0..3 {
            out.lo[a] = out.lo[a].min(o.lo[a]);
            out.hi[a] = out.hi[a].max(o.hi[a]);
        }
        out.count += o.count;
        out
    }
}

impl Bvh {
    /// 箱（面の番号つき）から作る。12 分割の表面積発見法（SAH）で分け、中心が重なるときは番号の順で分ける
    pub fn build(boxes: &[(usize, [V3; 2])]) -> Bvh {
        let mut b = Bvh::default();
        if boxes.is_empty() {
            return b;
        }
        let mut v: Vec<(usize, [V3; 2])> = boxes.to_vec();
        b.split(&mut v, 0);
        b
    }

    fn split(&mut self, v: &mut [(usize, [V3; 2])], depth: usize) -> usize {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (_, bx) in v.iter() {
            for a in 0..3 {
                lo[a] = lo[a].min(bx[0][a]);
                hi[a] = hi[a].max(bx[1][a]);
            }
        }
        let me = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            count: 0,
            index: 0,
        });
        if v.len() <= LEAF || depth >= MAX_DEPTH {
            self.nodes[me].count = v.len() as u32;
            self.nodes[me].index = self.items.len() as u32;
            self.items.extend(v.iter().map(|(i, _)| *i as u32));
            return me;
        }
        let ctr = |bx: &[V3; 2], a: usize| bx[0][a] + bx[1][a];
        let (mut clo, mut chi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (_, bx) in v.iter() {
            for a in 0..3 {
                clo[a] = clo[a].min(ctr(bx, a));
                chi[a] = chi[a].max(ctr(bx, a));
            }
        }

        // 12 ビン SAH で最小コストの (軸, 分割ビン) を探す
        let mut best_cost = f64::INFINITY;
        let mut best_split: Option<(usize, usize, f64, f64)> = None;
        for a in 0..3 {
            let span = chi[a] - clo[a];
            if span <= 0.0 || span.is_nan() {
                continue;
            }
            let scale = BINS as f64 / span;
            let mut bins = [Bin::EMPTY; BINS];
            for (_, bx) in v.iter() {
                let idx = (((ctr(bx, a) - clo[a]) * scale) as usize).min(BINS - 1);
                bins[idx].add_box(bx);
            }
            let mut right_area = [0.0f64; BINS];
            let mut right_cnt = [0usize; BINS];
            let mut cur = Bin::EMPTY;
            for i in (1..BINS).rev() {
                cur = cur.merge(&bins[i]);
                right_area[i] = if cur.count > 0 {
                    half_area(cur.lo, cur.hi)
                } else {
                    0.0
                };
                right_cnt[i] = cur.count;
            }
            let mut left = Bin::EMPTY;
            for i in 0..BINS - 1 {
                left = left.merge(&bins[i]);
                let rc = right_cnt[i + 1];
                if left.count == 0 || rc == 0 {
                    continue;
                }
                let cost =
                    left.count as f64 * half_area(left.lo, left.hi) + rc as f64 * right_area[i + 1];
                if cost < best_cost {
                    best_cost = cost;
                    best_split = Some((a, i, clo[a], scale));
                }
            }
        }

        let mid = if let Some((axis, split_bin, c0, scale)) = best_split {
            let mut i = 0;
            let mut j = v.len();
            while i < j {
                let b = (((ctr(&v[i].1, axis) - c0) * scale) as usize).min(BINS - 1);
                if b <= split_bin {
                    i += 1;
                } else {
                    j -= 1;
                    v.swap(i, j);
                }
            }
            if i > 0 && i < v.len() {
                i
            } else {
                v.len() / 2
            }
        } else {
            let axis = (0..3)
                .max_by(|&a, &b| (chi[a] - clo[a]).total_cmp(&(chi[b] - clo[b])))
                .unwrap_or(0);
            // 同じ中心は番号の順（作り方を決めておく）
            v.sort_by(|x, y| {
                ctr(&x.1, axis)
                    .total_cmp(&ctr(&y.1, axis))
                    .then(x.0.cmp(&y.0))
            });
            v.len() / 2
        };

        let (l, r) = v.split_at_mut(mid);
        self.split(l, depth + 1);
        let right = self.split(r, depth + 1);
        self.nodes[me].index = right as u32;
        me
    }

    /// 光線 (p, 1/k) が箱に入る距離の範囲が [0, tmax + SELF_EPS] と重なる面を近い箱から順に f に渡す。
    /// f は今の最小の距離を返し、それより遠い箱は飛ばす
    pub fn visit(&self, p: V3, inv: V3, mut tmax: f64, mut f: impl FnMut(usize) -> f64) {
        if self.nodes.is_empty() {
            return;
        }
        let limit = tmax + crate::geom::SELF_EPS;
        let Some(t0) = slab_t(self.nodes[0].lo, self.nodes[0].hi, p, inv, limit) else {
            return;
        };
        let mut stack = [(0u32, 0.0f64); MAX_DEPTH + 4];
        let mut sp = 1;
        stack[0] = (0, t0);
        while sp > 0 {
            sp -= 1;
            let (id, t_box) = stack[sp];
            let limit = tmax + crate::geom::SELF_EPS;
            if t_box > limit {
                continue;
            }
            let n = &self.nodes[id as usize];
            if n.count > 0 {
                let s = n.index as usize;
                for &i in &self.items[s..s + n.count as usize] {
                    tmax = tmax.min(f(i as usize));
                }
            } else {
                let left = id as usize + 1;
                let right = n.index as usize;
                let tl = slab_t(self.nodes[left].lo, self.nodes[left].hi, p, inv, limit);
                let tr = slab_t(self.nodes[right].lo, self.nodes[right].hi, p, inv, limit);
                match (tl, tr) {
                    (Some(tl), Some(tr)) => {
                        if tl <= tr {
                            stack[sp] = (right as u32, tr);
                            stack[sp + 1] = (left as u32, tl);
                        } else {
                            stack[sp] = (left as u32, tl);
                            stack[sp + 1] = (right as u32, tr);
                        }
                        sp += 2;
                    }
                    (Some(tl), None) => {
                        stack[sp] = (left as u32, tl);
                        sp += 1;
                    }
                    (None, Some(tr)) => {
                        stack[sp] = (right as u32, tr);
                        sp += 1;
                    }
                    (None, None) => {}
                }
            }
        }
    }
}

/// 箱と光線の交わり（スラブ法）。交われば入る距離 t0 を返す
pub fn slab_t(lo: V3, hi: V3, p: V3, inv: V3, limit: f64) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, limit);
    for a in 0..3 {
        let (mut ta, mut tb) = ((lo[a] - p[a]) * inv[a], (hi[a] - p[a]) * inv[a]);
        if ta.is_nan() || tb.is_nan() {
            // 方向の成分 0 で面の上: 箱の中にいれば通す
            if p[a] < lo[a] || p[a] > hi[a] {
                return None;
            }
            continue;
        }
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    if !t0.is_finite() {
        return None;
    }
    Some(t0)
}
