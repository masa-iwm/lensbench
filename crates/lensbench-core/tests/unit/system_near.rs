//! `lensbench_core::system::near` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::system::near::*;

/// 細長い点の集まり（x の箱の数が頭打ち）でも、範囲の外・最後の箱に詰められた所の q の最近接が総当たりと同じ
#[test]
fn nearest_matches_brute_force_on_a_capped_grid() {
    // 決まった擬似乱数（xorshift）
    let mut st = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        (st >> 11) as f64 / (1u64 << 53) as f64
    };
    let pts: Vec<[f64; 2]> = (0..100_000).map(|_| [1000.0 * rnd(), rnd()]).collect();
    let idx: Vec<usize> = (0..pts.len()).collect();
    let g = NearGrid::new(&pts, &idx);
    assert_eq!(g.nx, MAX_CELLS);
    for _ in 0..2000 {
        let q = [600.0 + 400.0 * rnd(), 1.0 + 0.3 * rnd()];
        let brute = pts
            .iter()
            .enumerate()
            .map(|(j, p)| (j, ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .unwrap();
        assert_eq!(g.nearest(&pts, q, None), Some(brute), "q {q:?}");
    }
}
