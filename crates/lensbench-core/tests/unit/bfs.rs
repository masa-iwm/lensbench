//! `lensbench_core::bfs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::bfs::*;

#[test]
fn a_sphere_fits_itself() {
    let r: Vec<f64> = (0..=100).map(|i| 5.0 * i as f64 / 100.0).collect();
    let s = Bfs { c: 0.02, d: 0.0 };
    let z: Vec<f64> = r.iter().map(|&y| s.sag(y)).collect();
    for m in [
        BfsMethod::MinVolume,
        BfsMethod::MinRms,
        BfsMethod::MinRmsOffset,
    ] {
        let f = fit(&r, &z, true, m, 0.0);
        assert!((f.c - 0.02).abs() < 1e-10, "{m:?} {}", f.c);
        assert!(f.d.abs() < 1e-12, "{m:?} {}", f.d);
    }
}
