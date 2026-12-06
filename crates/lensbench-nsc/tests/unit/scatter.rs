//! `lensbench_nsc::scatter` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;
use lensbench_core::math::{normalize, V3};
use lensbench_nsc::*;

use lensbench_nsc::scatter::*;

fn dotc(e: &CV3, d: V3) -> C64 {
    e[0] * d[0] + e[1] * d[1] + e[2] * d[2]
}

#[test]
fn kept_polarization_follows_the_specular_field() {
    // 鏡面の方向 +z、電場は x の直線偏光と、x・y の円偏光
    let lin: CV3 = [C64::new(1.0, 0.0), C64::new(0.0, 0.0), C64::new(0.0, 0.0)];
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let circ: CV3 = [C64::new(h, 0.0), C64::new(0.0, h), C64::new(0.0, 0.0)];
    let d = normalize([0.3, -0.2, 1.0]);
    for e in [lin, circ] {
        let q = scattered_field(&e, d, 0.25, 1.0, false);
        assert!((power_of(&q) - 0.25).abs() < 1e-15);
        assert!(dotc(&q, d).norm() < 1e-15);
        // 散乱した方向に垂直な面への射影と平行（偏光の形を保つ）
        let ed = dotc(&e, d);
        let p: CV3 = [0, 1, 2].map(|i| e[i] - ed * d[i]);
        let k = 0.5 / power_of(&p).sqrt();
        for i in 0..3 {
            assert!((q[i] - p[i] * k).norm() < 1e-15, "{q:?} {p:?}");
        }
    }
    // 散乱しない向き（d = +z）では電場はそのまま
    let q = scattered_field(&lin, [0.0, 0.0, 1.0], 1.0, 2.0, false);
    assert!((q[0] - lin[0]).norm() < 1e-15 && q[1].norm() < 1e-15);
    // 電場と平行な向きへの散乱は、向きが角度 a の直線偏光に
    let q = scattered_field(&lin, [1.0, 0.0, 0.0], 1.0, 0.0, false);
    assert!(q[0].norm() < 1e-15 && (power_of(&q) - 1.0).abs() < 1e-15);
}

#[test]
fn lost_polarization_is_linear_at_the_angle() {
    let lin: CV3 = [C64::new(1.0, 0.0), C64::new(0.0, 0.0), C64::new(0.0, 0.0)];
    let d = normalize([0.3, -0.2, 1.0]);
    let (p1, p2) = basis(d);
    let a = 0.7f64;
    let q = scattered_field(&lin, d, 2.0, a, true);
    assert!((power_of(&q) - 2.0).abs() < 1e-14);
    for i in 0..3 {
        let want = (a.cos() * p1[i] + a.sin() * p2[i]) * 2f64.sqrt();
        assert!((q[i] - C64::new(want, 0.0)).norm() < 1e-14);
    }
}
