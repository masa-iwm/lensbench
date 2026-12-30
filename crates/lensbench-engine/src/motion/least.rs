//! 等式と不等式を満たす、一番短いベクトル（Goldfarb–Idnani の双対の有効制約法。Hessian は単位行列）

use lensbench_core::linalg::{dot4, Cholesky};

/// 満たしたとみなす残り（行の長さに対する比）
const TOL: f64 = 1e-12;

/// 1 つの行 a·x = b か a·x ≥ b
#[derive(Debug, Clone)]
pub(super) struct Row {
    pub a: Vec<f64>,
    pub b: f64,
}

impl Row {
    /// x での余り a·x − b
    pub(super) fn slack(&self, x: &[f64]) -> f64 {
        dot4(&self.a, x) - self.b
    }

    /// 変数を span を単位にしたもの（x = span·y）に直し、行の長さを 1 にそろえる。どの変数も効かない行は None
    fn unit(&self, span: &[f64]) -> Option<Row> {
        let a: Vec<f64> = self.a.iter().zip(span).map(|(a, s)| a * s).collect();
        let len = dot4(&a, &a).sqrt();
        (len > 0.0 && len.is_finite()).then(|| Row {
            a: a.iter().map(|x| x / len).collect(),
            b: self.b / len,
        })
    }
}

/// 有効な行 on の張る空間での g の係数 r（(N Nᵀ) r = N g）。行が互いに独立でなければ None
fn along(rows: &[Row], on: &[usize], g: &[f64]) -> Option<Vec<f64>> {
    if on.is_empty() {
        return Some(Vec::new());
    }
    let nn: Vec<f64> = (on.iter())
        .flat_map(|&i| on.iter().map(move |&j| dot4(&rows[i].a, &rows[j].a)))
        .collect();
    let ng: Vec<f64> = on.iter().map(|&i| dot4(&rows[i].a, g)).collect();
    Some(Cholesky::new(&nn, on.len())?.solve(&ng))
}

/// span を単位にした二乗和が一番小さい x で、same の行は等しく、least の行は以上になるもの。無ければ None
pub(super) fn shortest(same: &[Row], least: &[Row], span: &[f64]) -> Option<Vec<f64>> {
    let n = span.len();
    let mut rows = (same.iter())
        .map(|r| r.unit(span))
        .collect::<Option<Vec<_>>>()?;
    let eq = rows.len();
    for r in least {
        match r.unit(span) {
            Some(r) => rows.push(r),
            // 動かせない行は、初めから満たしているか
            None if r.b > 0.0 => return None,
            None => {}
        }
    }
    let mut on: Vec<usize> = (0..eq).collect();
    // 等しい行だけの答え: x = Nᵀ (N Nᵀ)⁻¹ b
    let mut y = vec![0.0; n];
    if eq > 0 {
        let nn: Vec<f64> = (0..eq)
            .flat_map(|i| (0..eq).map(move |j| (i, j)))
            .map(|(i, j)| dot4(&rows[i].a, &rows[j].a))
            .collect();
        let b: Vec<f64> = rows[..eq].iter().map(|r| r.b).collect();
        let w = Cholesky::new(&nn, eq)?.solve(&b);
        for (r, w) in rows.iter().zip(&w) {
            for (y, a) in y.iter_mut().zip(&r.a) {
                *y += w * a;
            }
        }
    }
    // 不等式の行の乗数（等しい行の分は使わない）
    let mut u = vec![0.0; eq];
    let miss = |y: &[f64], r: &Row| (r.b - dot4(&r.a, y)) / r.b.abs().max(1.0);
    // 外した行がまた要ることもあるが、同じ組には戻らない。丸めで回り続けないように、回数で切る
    for _ in 0..50 * (rows.len() + 1) {
        // 一番外れている行を足す
        let worst = (eq..rows.len())
            .filter(|i| !on.contains(i))
            .map(|i| (i, miss(&y, &rows[i])))
            .filter(|x| x.1 > TOL)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((p, _)) = worst else {
            return Some(y.iter().zip(span).map(|(y, s)| y * s).collect());
        };
        let g = rows[p].a.clone();
        let mut up = 0.0;
        loop {
            let r = along(&rows, &on, &g)?;
            let mut z = g.clone();
            for (&i, r) in on.iter().zip(&r) {
                for (z, a) in z.iter_mut().zip(&rows[i].a) {
                    *z -= r * a;
                }
            }
            // 乗数が負にならない所まで
            let stop = (eq..on.len())
                .filter(|&k| r[k] > TOL)
                .map(|k| (k, u[k] / r[k]))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            // 行 p を満たすまで。残りの向きが無ければ動けない
            let zz = dot4(&z, &z);
            let full = (zz > 1e-14).then(|| (rows[p].b - dot4(&g, &y)) / zz);
            let (t, drop) = match (stop, full) {
                (Some((k, a)), Some(b)) if a < b => (a, Some(k)),
                (Some((k, a)), None) => (a, Some(k)),
                (_, Some(b)) => (b, None),
                (None, None) => return None,
            };
            if full.is_some() {
                for (y, z) in y.iter_mut().zip(&z) {
                    *y += t * z;
                }
            }
            for (u, r) in u.iter_mut().zip(&r) {
                *u -= t * r;
            }
            up += t;
            match drop {
                Some(k) => {
                    on.remove(k);
                    u.remove(k);
                }
                None => {
                    on.push(p);
                    u.push(up);
                    break;
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(a: &[f64], b: f64) -> Row {
        Row { a: a.to_vec(), b }
    }

    /// 小さい問題を、有効な行の組を全部試した答えと比べる
    #[test]
    fn it_is_the_shortest_of_all_the_active_sets() {
        let mut seed = 7u64;
        let mut rnd = || {
            seed = (seed.wrapping_mul(6364136223846793005)).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 30) as f64 - 1.0
        };
        let (mut solved, mut none) = (0, 0);
        for _ in 0..2000 {
            let n = 3;
            let span: Vec<f64> = (0..n).map(|_| 1.5 + rnd()).collect();
            let mut make = |m: usize| -> Vec<Row> {
                (0..m).map(|_| row(&[rnd(), rnd(), rnd()], rnd())).collect()
            };
            let (same, least) = (make(1), make(5));
            let ok = |x: &[f64]| least.iter().all(|r| dot4(&r.a, x) >= r.b - 1e-9);
            let long = |x: &[f64]| {
                x.iter()
                    .zip(&span)
                    .map(|(x, s)| (x / s).powi(2))
                    .sum::<f64>()
            };
            // 組ごとの等式だけの答え（1〜3 行）
            let mut best: Option<f64> = None;
            for set in 0..1usize << least.len() {
                if set.count_ones() > 2 {
                    continue;
                }
                let mut all = same.clone();
                all.extend(
                    (0..least.len())
                        .filter(|i| set >> i & 1 == 1)
                        .map(|i| least[i].clone()),
                );
                if let Some(x) = shortest(&all, &[], &span).filter(|x| ok(x)) {
                    best = Some(best.map_or(long(&x), |b| b.min(long(&x))));
                }
            }
            let got = shortest(&same, &least, &span);
            assert_eq!(got.is_some(), best.is_some());
            match (got, best) {
                (Some(x), Some(b)) => {
                    assert!(ok(&x) && (dot4(&same[0].a, &x) - same[0].b).abs() < 1e-9);
                    assert!((long(&x) - b).abs() < 1e-7 * b.max(1.0), "{} {b}", long(&x));
                    solved += 1;
                }
                _ => none += 1,
            }
        }
        assert!(solved > 500 && none > 100, "{solved} {none}");
    }

    #[test]
    fn rows_that_nothing_moves() {
        let span = [1.0, 1.0];
        assert!(shortest(&[], &[row(&[0.0, 0.0], 1.0)], &span).is_none());
        assert_eq!(
            shortest(&[], &[row(&[0.0, 0.0], -1.0)], &span),
            Some(vec![0.0, 0.0])
        );
        assert!(shortest(&[row(&[1.0, 0.0], 1.0), row(&[2.0, 0.0], 2.0)], &[], &span).is_none());
    }
}
