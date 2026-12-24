//! `lensbench_core::batch::pol` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::batch::kernel::{get, VL};
use lensbench_core::batch::lanes::{Lanes, Mask};
use lensbench_core::surface::Aperture;
use lensbench_core::trace::{self};

use lensbench_core::batch::lanes::Wide;
use lensbench_core::batch::pol::*;

/// まとめた開口の判定は、光線ごとの判定（trace::aperture_out）と同じ（境界のすぐ内外・NaN・無限大も）
#[test]
fn lane_aperture_matches_scalar_for_floating_and_circular() {
    let semi = 3.7;
    let edge = semi + lensbench_core::tol::aperture_edge(semi);
    let rs = [
        0.0,
        1.0,
        edge * (1.0 - 1e-15),
        edge,
        edge * (1.0 + 1e-15),
        edge * (1.0 + 1e-12),
        edge * (1.0 + 1e-9),
        10.0,
        f64::NAN,
        f64::INFINITY,
        -edge,
        edge * 0.999_999_999_999,
    ];
    let aps = [
        Aperture::Floating { semi },
        Aperture::Circular {
            min: 0.0,
            max: semi,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        },
    ];
    for a in aps {
        for ang in [0.0f64, 0.3, 1.1, 2.5] {
            let mut pl: VL<Wide> = [Wide::splat(0.0); 3];
            for i in 0..Wide::N {
                let r = rs[i % rs.len()];
                let t = ang + i as f64 * 0.7;
                pl[0][i] = r * t.cos();
                pl[1][i] = r * t.sin();
            }
            let out = aperture_out_l(a, &pl);
            for i in 0..Wide::N {
                assert_eq!(out.at(i), trace::aperture_out(a, get(&pl, i)), "{a:?} {i}");
            }
        }
    }
}

/// 軸外の穴のまとめた判定は光線ごとの判定と同じ（穴の縁・外の縁のすぐ内外、NaN・無限大も）
#[test]
fn lane_aperture_matches_scalar_for_an_off_center_hole() {
    let a = Aperture::Circular {
        min: 1.5,
        max: 12.7,
        dx: 0.3,
        dy: 0.0,
        hdx: -0.2,
        hdy: 7.0,
    };
    let (lo, hi) = (
        1.5 - lensbench_core::tol::aperture_edge(1.5),
        12.7 + lensbench_core::tol::aperture_edge(12.7),
    );
    let rs = [
        0.0,
        lo * (1.0 - 1e-15),
        lo,
        lo * (1.0 + 1e-15),
        1.0,
        3.0,
        hi * (1.0 - 1e-15),
        hi,
        hi * (1.0 + 1e-12),
        f64::NAN,
        f64::INFINITY,
    ];
    // 穴の中心のまわりと外の円の中心のまわり
    for (cx, cy, list) in [(0.1, 7.0, &rs[..5]), (0.3, 0.0, &rs[5..])] {
        for ang in [0.0f64, 0.4, 1.3, 2.9] {
            let mut pl: VL<Wide> = [Wide::splat(0.0); 3];
            for i in 0..Wide::N {
                let r = list[i % list.len()];
                let t = ang + i as f64 * 0.7;
                pl[0][i] = cx + r * t.cos();
                pl[1][i] = cy + r * t.sin();
            }
            let out = aperture_out_l(a, &pl);
            for i in 0..Wide::N {
                assert_eq!(out.at(i), trace::aperture_out(a, get(&pl, i)), "{i}");
            }
        }
    }
}

/// 垂直なベクトルは、x の向きの光線でも長さが 0 にならない
#[test]
fn perpendicular_is_defined_along_x() {
    use lensbench_core::math::{dot, norm, normalize, perpendicular};
    for k in [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [1.0, 6e-17, 0.0],
        [0.0, 0.0, 1.0],
        normalize([0.3, -0.4, 0.5]),
    ] {
        let u = normalize(perpendicular(k));
        assert!(
            (norm(u) - 1.0).abs() < 1e-15 && dot(u, k).abs() < 1e-15,
            "{k:?} {u:?}"
        );
    }
}

/// Jones 面を、面の中を進む光線（z の成分 0）でも電場の大きさを変えずに通す（単位行列）
#[test]
fn jones_basis_is_unitary_for_a_ray_in_the_surface() {
    use lensbench_core::coating::C64;
    let (o, i) = (C64::new(0.0, 0.0), C64::new(1.0, 0.0));
    let r = std::f64::consts::FRAC_1_SQRT_2;
    for (kl, e) in [
        ([1.0, 0.0, 0.0], [o, C64::new(0.6, 0.0), C64::new(0.0, 0.8)]),
        ([r, r, 0.0], [C64::new(r, 0.0), C64::new(-r, 0.0), o]),
        ([0.0, 0.6, 0.8], [i, o, o]),
    ] {
        let mut x = [e];
        trace::apply_jones(&mut x, kl, &[i, o, o, i]);
        for c in 0..3 {
            assert!((x[0][c] - e[c]).norm() < 1e-15, "{kl:?} {:?}", x[0]);
        }
    }
}

/// まとめた追跡の Jones 面の基底は、光線ごとの追跡と同じ（z の成分が 0 の光線も）
#[test]
fn lane_jones_basis_matches_scalar() {
    use lensbench_core::coating::C64;
    use lensbench_core::math::{dot, normalize};
    let (o, i) = (C64::new(0.0, 0.0), C64::new(1.0, 0.0));
    let ks = [
        [1.0, 0.0, 0.0],
        [0.6, -0.8, 0.0],
        [0.0, 1.0, -0.0],
        [0.0, 0.6, 0.8],
        [0.3, 0.4, -1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ]
    .map(normalize);
    for k in ks {
        let (u, v) = jones_basis_l(&k.map(Wide::splat));
        for l in 0..Wide::N {
            let (u, v) = (get(&u, l), get(&v, l));
            assert!(dot(u, k).abs() < 1e-15 && dot(v, k).abs() < 1e-15, "{k:?}");
            // 基底の片方だけを通す行列で、その基底の電場は変わらない
            for (b, m) in [(u, [i, o, o, o]), (v, [o, o, o, i])] {
                let e = b.map(|x| C64::new(x, 0.0));
                let mut x = [e];
                trace::apply_jones(&mut x, k, &m);
                for c in 0..3 {
                    assert!((x[0][c] - e[c]).norm() < 1e-15, "{k:?} {b:?} {:?}", x[0]);
                }
            }
        }
    }
}
