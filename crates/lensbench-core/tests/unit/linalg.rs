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

/// ほぼ重なる列（差が丸めの大きさ）は階数が落ちた列とし、解をとても大きくしない。列の尺度が違うだけの列は落とさない
#[test]
fn qr_drops_a_column_that_repeats_another() {
    let n = 50;
    let x: Vec<f64> = (0..n).map(|i| (0.7 * i as f64).sin()).collect();
    let one = vec![1.0; n];
    let tiny: Vec<f64> = (0..n).map(|i| 1e-18 * (0.3 * i as f64).cos()).collect();
    // 1/3 を足して引いた、最後の桁だけ違う x
    let again: Vec<f64> = x.iter().map(|v| (v + 1.0 / 3.0) - 1.0 / 3.0).collect();
    assert_ne!(x, again);
    let b: Vec<f64> = (0..n)
        .map(|i| 2.0 + 3.0 * x[i] + 4e18 * tiny[i] + 0.1 * (2.9 * i as f64).sin())
        .collect();
    let qr = Qr::from_cols([one.clone(), x.clone(), tiny.clone(), again].concat(), n);
    let c = qr.solve(&b);
    let want = Qr::from_cols([one, x, tiny].concat(), n).solve(&b);
    assert_eq!(c[3], 0.0);
    for k in 0..3 {
        assert!((c[k] / want[k] - 1.0).abs() < 1e-10, "{c:?} {want:?}");
    }
    assert!((want[2] / 4e18 - 1.0).abs() < 0.1, "{want:?}");
}

/// 落とした列が途中にあっても、残りの列の解は最小二乗のまま（重なる列・0 の列の後ろに独立な列）
#[test]
fn qr_keeps_least_squares_after_a_dropped_column() {
    let n = 20;
    let col = |f: f64| -> Vec<f64> { (0..n).map(|i| (f * i as f64).sin()).collect() };
    let (x, y, z) = (col(0.7), col(1.3), col(2.1));
    let again: Vec<f64> = x.iter().map(|v| (v + 1.0 / 3.0) - 1.0 / 3.0).collect();
    assert_ne!(x, again);
    let b: Vec<f64> = (0..n)
        .map(|i| x[i] + 2.0 * y[i] - z[i] + 0.3 * (2.9 * i as f64).cos())
        .collect();
    let q0 = Qr::from_cols([x.clone(), y.clone(), z.clone()].concat(), n);
    let want = q0.solve(&b);
    for extra in [again, vec![0.0; n]] {
        let qr = Qr::from_cols([x.clone(), extra, y.clone(), z.clone()].concat(), n);
        let c = qr.solve(&b);
        assert_eq!(c[1], 0.0);
        for (got, w) in [c[0], c[2], c[3]].iter().zip(&want) {
            assert!((got - w).abs() < 1e-12, "{c:?} {want:?}");
        }
        assert!((qr.residual(&b) - q0.residual(&b)).abs() < 1e-12);
    }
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
