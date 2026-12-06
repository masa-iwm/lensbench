//! `lensbench_analysis::defs::presc` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::defs::presc::*;

#[test]
fn tilts_of_rotations() {
    // Rx(10°)·Ry(20°)·Rz(30°)
    let (a, b, c) = (10f64.to_radians(), 20f64.to_radians(), 30f64.to_radians());
    let rx = [
        [1.0, 0.0, 0.0],
        [0.0, a.cos(), -a.sin()],
        [0.0, a.sin(), a.cos()],
    ];
    let ry = [
        [b.cos(), 0.0, b.sin()],
        [0.0, 1.0, 0.0],
        [-b.sin(), 0.0, b.cos()],
    ];
    let rz = [
        [c.cos(), -c.sin(), 0.0],
        [c.sin(), c.cos(), 0.0],
        [0.0, 0.0, 1.0],
    ];
    let mm = |p: [[f64; 3]; 3], q: [[f64; 3]; 3]| {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = (0..3).map(|k| p[i][k] * q[k][j]).sum();
            }
        }
        r
    };
    let t = tilts(&mm(mm(rx, ry), rz));
    for (got, want) in t.iter().zip([10.0, 20.0, 30.0]) {
        assert!((got - want).abs() < 1e-9, "{t:?}");
    }
}
