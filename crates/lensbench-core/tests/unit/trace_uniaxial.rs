//! `lensbench_core::trace::uniaxial` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::math::*;

use lensbench_core::trace::uniaxial::*;

const NO: f64 = 1.544;
const NE: f64 = 1.553;

fn n_theta(k: V3, a: V3) -> f64 {
    let c = dot(normalize(k), normalize(a));
    1.0 / (c * c / (NO * NO) + (1.0 - c * c) / (NE * NE)).sqrt()
}

/// 垂直に入る光線: 波面法線は法線のまま（接線の成分 0）、屈折率は n(θ)、光線は walk-off の角だけ傾く
/// （tan ρ = (ne² − no²) sin θ cos θ / (no² sin²θ + ne² cos²θ)、正の一軸結晶では軸に寄る）
#[test]
fn normal_incidence_walk_off() {
    let th = 30f64.to_radians();
    let a = [th.sin(), 0.0, th.cos()];
    let (m, s) = refract_in([0.0, 0.0, 1.0], 1.0, [0.0, 0.0, 1.0], a, NO, NE).unwrap();
    assert!(m[0].abs() < 1e-15 && m[1].abs() < 1e-15);
    assert!((m[2] - n_theta([0.0, 0.0, 1.0], a)).abs() < 1e-13);
    let (sn, cs) = th.sin_cos();
    let tan = (NE * NE - NO * NO) * sn * cs / (NO * NO * sn * sn + NE * NE * cs * cs);
    // 正の一軸結晶（ne > no）では光線は軸の側（x の正）へ寄る
    assert!((s[0] / s[2] - tan).abs() < 1e-13, "{s:?} {tan}");
    assert!(s[1].abs() < 1e-15);
}

/// 軸が面に垂直・平行なときは walk-off なし。軸に沿う光線の屈折率は no
#[test]
fn axis_along_or_across_has_no_walk_off() {
    let u = normalize([0.2, 0.1, 1.0]);
    for (a, n_axis) in [([0.0, 0.0, 1.0], NO), ([1.0, 0.0, 0.0], NE)] {
        let (m, s) = refract_in([0.0, 0.0, 1.0], 1.0, [0.0, 0.0, 1.0], a, NO, NE).unwrap();
        assert!((m[2] - n_axis).abs() < 1e-14);
        assert!((s[2] - 1.0).abs() < 1e-15);
        // 斜めの光線でも接線の成分は続き、m は式を満たす
        let (m, _) = refract_in(u, 1.2, [0.0, 0.0, 1.0], a, NO, NE).unwrap();
        assert!((m[0] - 1.2 * u[0]).abs() < 1e-15 && (m[1] - 1.2 * u[1]).abs() < 1e-15);
        assert!((norm(m) - n_theta(m, a)).abs() < 1e-13);
    }
}

/// no = ne なら等方な屈折（Snell）と同じ
#[test]
fn isotropic_limit_is_snell() {
    let u = normalize([0.3, -0.2, 1.0]);
    let nv = normalize([0.1, 0.05, 1.0]);
    let a = normalize([0.3, 0.4, 0.5]);
    let (m, s) = refract_in(u, 1.0, nv, a, 1.5, 1.5).unwrap();
    let k = refract_out(scale(u, 1.0), u, nv, 1.5).unwrap();
    for c in 0..3 {
        assert!((s[c] - k[c]).abs() < 1e-14, "{s:?} {k:?}");
        assert!((m[c] - 1.5 * k[c]).abs() < 1e-14);
    }
}

/// 平行な板を通ると向きは元に戻る（接線の成分が続く）
#[test]
fn parallel_plate_restores_direction() {
    let u = normalize([0.25, -0.1, 1.0]);
    let a = normalize([0.6, 0.2, 0.7]);
    let nv = [0.0, 0.0, 1.0];
    let (m, s) = refract_in(u, 1.0, nv, a, NO, NE).unwrap();
    let k = refract_out(m, s, nv, 1.0).unwrap();
    for c in 0..3 {
        assert!((k[c] - u[c]).abs() < 1e-15, "{k:?} {u:?}");
    }
}

/// 向こう側から入る光線（u·nv < 0）も、面の向こうへ進む解を選ぶ
#[test]
fn backward_side() {
    let a = normalize([0.5, 0.0, 1.0]);
    let (_, s) = refract_in([0.0, 0.0, -1.0], 1.0, [0.0, 0.0, 1.0], a, NO, NE).unwrap();
    assert!(s[2] < 0.0);
}
