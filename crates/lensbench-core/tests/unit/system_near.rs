//! `lensbench_core::system::near` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::system::near::*;

/// 細長い点の集まり、密度が桁で違う点の集まり、同じ距離の点が多い格子で、範囲の外の q も含めて最近接・半径の内の
/// 点が総当たりと同じ
#[test]
fn nearest_and_within_match_brute_force() {
    // 決まった擬似乱数（xorshift）
    let mut st = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        (st >> 11) as f64 / (1u64 << 53) as f64
    };
    let long: Vec<[f64; 2]> = (0..50_000).map(|_| [1000.0 * rnd(), rnd()]).collect();
    let mut mixed: Vec<[f64; 2]> = (0..20_000).map(|_| [rnd(), rnd()]).collect();
    mixed.extend((0..20_000).map(|_| [0.5 + 1e-3 * rnd(), 0.5 + 1e-3 * rnd()]));
    let lattice: Vec<[f64; 2]> = (0..4096)
        .map(|k| [(k % 64) as f64, (k / 64) as f64])
        .collect();
    for (pts, qs) in [
        (&long, [[0.0, -1.0], [1200.0, 2.0]]),
        (&mixed, [[0.5, 0.5], [3.0, -2.0]]),
        (&lattice, [[10.5, 10.5], [-5.0, 70.0]]),
    ] {
        let idx: Vec<usize> = (0..pts.len()).collect();
        let g = NearGrid::new(pts, &idx);
        let brute = |q: [f64; 2], except: Option<usize>| {
            pts.iter()
                .enumerate()
                .filter(|(j, _)| Some(*j) != except)
                .map(|(j, p)| (j, dist(*p, q)))
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        };
        let mut probe: Vec<([f64; 2], Option<usize>)> = qs.iter().map(|&q| (q, None)).collect();
        for _ in 0..300 {
            let k = (rnd() * pts.len() as f64) as usize;
            probe.push((pts[k], Some(k)));
            probe.push(([pts[k][0] + 1e-4 * rnd(), pts[k][1]], None));
        }
        for (q, ex) in probe {
            assert_eq!(g.nearest(pts, q, ex), brute(q, ex), "q {q:?}");
            let r = 2.0 * brute(q, ex).unwrap().1 + 1e-3;
            let mut got = Vec::new();
            g.within(pts, q, r, |j, _| got.push(j));
            got.sort_unstable();
            let want: Vec<usize> = (0..pts.len()).filter(|&j| dist(pts[j], q) <= r).collect();
            assert_eq!(got, want, "q {q:?}");
        }
    }
}
