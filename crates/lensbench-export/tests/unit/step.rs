//! `lensbench_export::step` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_export::step::*;

#[test]
fn reals_have_a_decimal_point() {
    assert_eq!(real(0.0), "0.");
    assert_eq!(real(1.0), "1.");
    assert_eq!(real(-2.5), "-2.5");
    assert_eq!(real(1e-7), "1.E-7");
    assert_eq!(real(12345.678), "1.2345678E4");
}

#[test]
fn strings_are_escaped() {
    assert_eq!(text("a'b"), "a''b");
    assert_eq!(text("膜"), "\\X2\\819C\\X0\\");
}

#[test]
fn spline_interpolates_and_reproduces_cubics() {
    let f = |r: f64| 0.3 * r * r - 0.01 * r * r * r;
    let q: Vec<[f64; 2]> = (0..=10).map(|k| [k as f64, f(k as f64)]).collect();
    let (c, k) = interpolate(&q);
    for (i, p) in q.iter().enumerate() {
        let v = bspline_eval(&c, &k, i as f64 / 10.0);
        assert!((v[0] - p[0]).abs() < 1e-12 && (v[1] - p[1]).abs() < 1e-12);
    }
    // 3 次以下の多項式はそのまま（間の点でも一致）
    for i in 0..100 {
        let u = i as f64 / 99.0;
        let v = bspline_eval(&c, &k, u);
        assert!((v[0] - 10.0 * u).abs() < 1e-12, "{u}");
        assert!((v[1] - f(10.0 * u)).abs() < 1e-11, "{u}");
    }
}
