//! `lensbench_analysis::polgrid` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;
use lensbench_core::grid::Grid2;

use lensbench_analysis::polgrid::*;

/// 3 次の多項式は not-a-knot のスプラインで厳密に再現する
#[test]
fn slope_exact_for_cubic() {
    let n = 7;
    let h = 2.0 / (n - 1) as f64;
    let op = SlopeOp::new(n, h);
    let xs = axis(n);
    let f = |x: f64| 0.3 - 1.2 * x + 0.7 * x * x + 2.1 * x * x * x;
    let df = |x: f64| -1.2 + 1.4 * x + 6.3 * x * x;
    for i in 0..n {
        let d: f64 = (0..n).map(|c| op.m[i * n + c] * f(xs[c])).sum();
        assert!((d - df(xs[i])).abs() < 1e-12, "{i}: {d} {}", df(xs[i]));
    }
}

/// 双 3 次の多項式は補間で厳密に再現する（格子点の間・格子の外の延長でも）
#[test]
fn eval_exact_for_bicubic() {
    let (nx, ny) = (6, 5);
    let g = |x: f64, y: f64| {
        C64::new(
            1.0 + x - 0.5 * y + 0.3 * x * y * y + 0.8 * x * x * x * y,
            0.2 * y * y * y - x * x,
        )
    };
    let (ax, ay) = (axis(nx), axis(ny));
    let mut f = Vec::new();
    for &y in &ay {
        for &x in &ax {
            f.push([g(x, y); NV]);
        }
    }
    let (hx, hy) = (2.0 / (nx - 1) as f64, 2.0 / (ny - 1) as f64);
    let (sx, sy) = (SlopeOp::new(nx, hx), SlopeOp::new(ny, hy));
    let fy = sy.along_y(&f, nx, ny);
    let pg = PolGrid {
        fx: sx.along_x(&f, nx, ny),
        fxy: sx.along_x(&fy, nx, ny),
        fy,
        f: Grid2::new(ax, ay, f),
        missing: vec![],
        bad: vec![false; nx * ny],
    };
    for &(x, y) in &[
        (0.13, -0.77),
        (-0.99, 0.5),
        (1.0, 1.0),
        (0.0, 0.0),
        (1.02, -1.01),
    ] {
        let v = pg.eval(x, y).unwrap()[3];
        assert!((v - g(x, y)).norm() < 1e-12, "({x}, {y}): {v} {}", g(x, y));
    }
}

#[test]
fn fill_nearest_picks_closest() {
    let (nx, ny) = (4, 4);
    let mut v = vec![[C64::new(0.0, 0.0); NV]; 16];
    let mut good = vec![false; 16];
    v[5][0] = C64::new(1.0, 0.0);
    good[5] = true;
    v[15][0] = C64::new(2.0, 0.0);
    good[15] = true;
    fill_nearest(&mut v, &good, nx, ny);
    assert_eq!(v[0][0].re, 1.0);
    assert_eq!(v[14][0].re, 2.0);
    assert_eq!(v[10][0].re, 1.0); // (2, 2) は 5 にも 15 にも距離² 2 → 添字の小さい 5
}
