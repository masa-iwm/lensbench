//! `lensbench_core::shape` の試験

use lensbench_core::shape::sag;

/// 二次曲面の外（面の無い所）の矢高は NaN。縁ちょうどは丸めで外に出ても値がある（傾きは無限大なので NaN）
#[test]
fn the_sag_is_nan_outside_the_conic() {
    for (c, k) in [(0.05, 0.0), (-0.03, 0.0), (0.05, 1.5), (0.04, -0.5)] {
        let c: f64 = c;
        let rim = 1.0 / (c.abs() * (1.0f64 + k).sqrt());
        assert!(sag(c, k, &[1e-6], (rim * 1.001).powi(2)).0.is_nan());
        for r in [rim * (1.0 - 1e-15), rim, rim * (1.0 + 1e-15)] {
            let z = sag(c, k, &[], r * r).0;
            assert!((z * c * (1.0 + k) - 1.0).abs() < 1e-6, "{c} {k} {z}");
        }
    }
    // 放物面・双曲面・平面には縁が無い
    for (c, k) in [(0.05, -1.0), (0.05, -2.0), (0.0, 3.0)] {
        assert!(sag(c, k, &[], 1e6).0.is_finite());
    }
}
