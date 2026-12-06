//! `lensbench_analysis::energy` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::energy::*;

#[test]
fn line_spread_edges_do_not_flip_on_rounding() {
    // 3 列の升（幅 1）: 端の位置が最後の桁で格子の外・内のどちらに転んでも同じ値
    let sp = Spots {
        pts: vec![[-1.0, 0.0, 1.0], [0.0, 0.0, 2.0], [1.0, 0.0, 1.0]],
        total: 4.0,
        chief: (0.0, 0.0),
        cell: Some((1.0, 1.0)),
    };
    let e = 1e-12;
    let pos = [-1.0 - e, -1.0 + e, 0.0, 1.0 - e, 1.0 + e];
    let (lsf, _) = sp.line_spread((0.0, 0.0), true, &pos);
    for (a, b) in [(lsf[0], lsf[1]), (lsf[3], lsf[4])] {
        assert!(
            (a - 0.25).abs() < 1e-9 && (b - 0.25).abs() < 1e-9,
            "{lsf:?}"
        );
    }
    assert!((lsf[2] - 0.5).abs() < 1e-12);
    // 升より外は 0
    let (lsf, _) = sp.line_spread((0.0, 0.0), true, &[-1.5, 1.5]);
    assert_eq!(lsf, vec![0.0, 0.0]);
}

#[test]
fn airy_energy_known_values() {
    // 暗輪（J1 の零点）では 1 − J0²: J0 = −0.402 759 395 702 553・0.300 115 752 526 133
    let ring = |j0: f64| 1.0 - j0 * j0;
    assert!((airy_energy(3.831_705_970_207_512) - ring(-0.402_759_395_702_553)).abs() < 1e-13);
    assert!((airy_energy(7.015_586_669_815_619) - ring(0.300_115_752_526_133)).abs() < 1e-13);
    assert!(airy_energy(0.0).abs() < 1e-15);
    let (j0, j1) = bessel01(10.0);
    assert!((j0 - (-0.245_935_764_451_348_3)).abs() < 1e-14);
    assert!((j1 - 0.043_472_746_168_861_44).abs() < 1e-14);
}

/// 帯の割合を周波数の側の式（1 次元の回折限界の MTF D(s) の sin 変換、(2/π) ∫₀¹ D(s) sin(2π s u) / s ds、u = r / λF）と比べる。
/// 正方形は帯より小さく円より大きい（正方形は内接円を含み、帯に含まれる）
#[test]
fn airy_fraction_slit_and_square() {
    let d = |s: f64| 2.0 / std::f64::consts::PI * (s.acos() - s * (1.0 - s * s).sqrt());
    let slit = |u: f64| {
        let m = 200_000;
        let h = 1.0 / m as f64;
        let sum: f64 = (0..m)
            .map(|k| {
                let s = (k as f64 + 0.5) * h;
                d(s) * (2.0 * std::f64::consts::PI * s * u).sin() / s
            })
            .sum();
        2.0 / std::f64::consts::PI * sum * h
    };
    for u in [0.1, 0.5, 1.0, 2.0, 5.0] {
        let a = airy_fraction(EnergyShape::X, u, 1.0);
        assert!((a - slit(u)).abs() < 2e-5, "{u}: {a} {}", slit(u));
        let q = airy_fraction(EnergyShape::Square, u, 1.0);
        let c = airy_fraction(EnergyShape::Circle, u, 1.0);
        assert!(c < q && q < a, "{u}: {c} {q} {a}");
    }
    assert!(
        (airy_fraction(EnergyShape::Y, 1.0, 1.0) - airy_fraction(EnergyShape::X, 1.0, 1.0)).abs()
            < 1e-15
    );
    assert!(airy_fraction(EnergyShape::Square, 0.0, 1.0).abs() < 1e-15);
}
