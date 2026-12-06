//! `lensbench_verify::mtf_refs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_verify::mtf_refs::natural_spline;

#[test]
fn natural_spline_reproduces_a_line_and_its_nodes() {
    let x = [0.0, 0.3, 0.5, 1.0];
    let y: Vec<f64> = x.iter().map(|v| 2.0 * v + 1.0).collect();
    assert!((natural_spline(&x, &y, 0.77) - 2.54).abs() < 1e-12);
    let y2 = [0.0, 1.0, -1.0, 0.5];
    for (xi, yi) in x.iter().zip(y2) {
        assert!((natural_spline(&x, &y2, *xi) - yi).abs() < 1e-12);
    }
}
