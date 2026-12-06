//! `lensbench_core::linalg` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::linalg::*;

#[test]
fn qr_solves_least_squares_and_gives_the_residual() {
    // 直線 y = 1 + 2x の点に ±0.5 の誤差: 解は 1・2、残差は √(4 × 0.25) = 1
    let rows: Vec<f64> = (0..4).flat_map(|i| [1.0, i as f64]).collect();
    let b: Vec<f64> = (0..4)
        .map(|i| 1.0 + 2.0 * i as f64 + if i % 2 == 0 { 0.5 } else { -0.5 })
        .collect();
    let qr = Qr::from_rows(&rows, 4, 2);
    let x = qr.solve(&b);
    // 誤差 (+,−,+,−) は 1・x に直交しないので、最小二乗の解を正規方程式で確かめる
    let g = [4.0, 6.0, 6.0, 14.0];
    let atb = [
        b.iter().sum::<f64>(),
        b.iter().enumerate().map(|(i, v)| i as f64 * v).sum(),
    ];
    let want = Lu::new(g.to_vec(), 2).unwrap().solve(&atb);
    assert!((x[0] - want[0]).abs() < 1e-12 && (x[1] - want[1]).abs() < 1e-12);
    let r: f64 = (0..4)
        .map(|i| (x[0] + x[1] * i as f64 - b[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((qr.residual(&b) - r).abs() < 1e-12);
    // 0 の列の未知数は 0
    let z = lstsq(
        &[vec![1.0, 0.0], vec![1.0, 0.0], vec![1.0, 0.0]],
        &[1.0, 2.0, 3.0],
    );
    assert_eq!(z, vec![2.0, 0.0]);
}

#[test]
fn cholesky_and_tridiagonal_solve() {
    let g = [4.0, 2.0, 0.0, 2.0, 5.0, 1.0, 0.0, 1.0, 3.0];
    let x = Cholesky::new(&g, 3).unwrap().solve(&[2.0, 8.0, 4.0]);
    for i in 0..3 {
        let r: f64 = (0..3).map(|j| g[i * 3 + j] * x[j]).sum();
        assert!((r - [2.0, 8.0, 4.0][i]).abs() < 1e-12);
    }
    assert!(Cholesky::new(&[1.0, 2.0, 2.0, 1.0], 2).is_none());
    // 同じ行列を三重対角で
    let t = solve_tridiag(
        &[0.0, 2.0, 1.0],
        &[4.0, 5.0, 3.0],
        &[2.0, 1.0, 0.0],
        &[2.0, 8.0, 4.0],
    )
    .unwrap();
    for i in 0..3 {
        assert!((t[i] - x[i]).abs() < 1e-12);
    }
}
