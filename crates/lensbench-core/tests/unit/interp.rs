//! `lensbench_core::interp` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::interp::*;

#[test]
fn lagrange_weights_reproduce_polynomials() {
    // K 点の重みは K−1 次までの多項式をそのまま再現する（節点の外でも）
    let p = |x: f64| 0.5 - 1.5 * x + 0.25 * x * x * x - 0.01 * x.powi(5);
    for &u in &[0.0, 0.3, 2.5, 4.99, -0.4] {
        let w = lagrange::<6>(u);
        let v: f64 = (0..6).map(|j| w[j] * p(j as f64)).sum();
        assert!((v - p(u)).abs() < 1e-12, "{u}: {v} {}", p(u));
        let w4 = lagrange::<4>(u);
        let c = |x: f64| 1.0 + x - 2.0 * x * x + 0.5 * x * x * x;
        let v4: f64 = (0..4).map(|j| w4[j] * c(j as f64)).sum();
        assert!((v4 - c(u)).abs() < 1e-12);
    }
    // 節点では 1 か 0
    assert_eq!(
        lagrange::<6>(2.0),
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0].map(|x: f64| x * 1.0)
    );
}
