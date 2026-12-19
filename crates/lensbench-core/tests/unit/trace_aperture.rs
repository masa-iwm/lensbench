//! `lensbench_core::trace::aperture` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::surface::Aperture;

use lensbench_core::trace::aperture::*;

#[test]
fn margin_sign_matches_aperture_out() {
    let aps = [
        Aperture::Circular {
            min: 0.3,
            max: 1.2,
            dx: 0.1,
            dy: -0.2,
            hdx: 0.0,
            hdy: 0.0,
        },
        Aperture::Floating { semi: 0.9 },
        // 軸外の穴（穴の中心は (0.1 + 0.5, −0.2 − 0.3)）
        Aperture::Circular {
            min: 0.25,
            max: 1.2,
            dx: 0.1,
            dy: -0.2,
            hdx: 0.5,
            hdy: -0.3,
        },
        Aperture::Obsc {
            min: 0.0,
            max: 0.4,
            dx: 0.0,
            dy: 0.1,
        },
        Aperture::Obsc {
            min: 0.2,
            max: 0.5,
            dx: 0.0,
            dy: 0.0,
        },
        Aperture::Rect {
            hx: 0.8,
            hy: 0.5,
            dx: 0.1,
            dy: 0.0,
        },
        Aperture::Ellipse {
            hx: 0.9,
            hy: 0.6,
            dx: 0.0,
            dy: 0.2,
        },
        Aperture::Spider {
            width: 0.1,
            arms: 3,
            dx: 0.05,
            dy: 0.0,
        },
    ];
    let mut seed = 12345u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 / (1u64 << 53) as f64) * 3.0 - 1.5
    };
    for a in aps {
        for _ in 0..20000 {
            let (x, y) = (rnd(), rnd());
            let m = aperture_margin(a, x, y);
            if m.abs() < 1e-6 {
                continue;
            }
            assert_eq!(m < 0.0, aperture_out(a, [x, y, 0.0]), "{a:?} {x} {y} {m}");
        }
    }
}

#[test]
fn margin_is_the_distance_for_circle_and_rect() {
    let c = Aperture::Circular {
        min: 0.0,
        max: 2.0,
        dx: 0.0,
        dy: 0.0,
        hdx: 0.0,
        hdy: 0.0,
    };
    assert!((aperture_margin(c, 1.5, 0.0) - 0.5).abs() < 1e-15);
    assert!((aperture_margin(c, 0.0, -2.5) + 0.5).abs() < 1e-15);
    let r = Aperture::Rect {
        hx: 1.0,
        hy: 2.0,
        dx: 0.0,
        dy: 0.0,
    };
    assert!((aperture_margin(r, 0.75, 0.0) - 0.25).abs() < 1e-15);
    assert!((aperture_margin(r, 0.0, 2.5) + 0.5).abs() < 1e-15);
}

/// 軸外の穴: 穴の中（中心 (dx + hdx, dy + hdy)）と外の円の外は外、穴の縁ちょうどと外の円の縁ちょうどは中
#[test]
fn off_center_hole() {
    let a = Aperture::Circular {
        min: 1.5,
        max: 12.7,
        dx: 0.0,
        dy: 0.0,
        hdx: 0.0,
        hdy: 7.0,
    };
    assert!(aperture_out(a, [0.0, 7.0, 0.0]));
    assert!(aperture_out(a, [1.0, 7.5, 0.0]));
    assert!(!aperture_out(a, [0.0, 0.0, 0.0]));
    assert!(!aperture_out(a, [0.0, 8.5, 0.0]));
    assert!(!aperture_out(a, [0.0, 5.5, 0.0]));
    assert!(!aperture_out(a, [0.0, -12.7, 0.0]));
    assert!(aperture_out(a, [0.0, -12.8, 0.0]));
    assert!((aperture_margin(a, 0.0, 7.0) + 1.5).abs() < 1e-15);
    assert!((aperture_margin(a, 0.0, 0.0) - 5.5).abs() < 1e-15);
}
