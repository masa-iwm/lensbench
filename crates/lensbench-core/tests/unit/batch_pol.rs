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
