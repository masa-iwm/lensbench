//! Fresnel 面の光路長の積分（`lensbench_core::trace::fresnel_opl`）の試験

use lensbench_core::action::FresnelBend;
use lensbench_core::math::{normalize, V3};
use lensbench_core::trace::{bend, fresnel_opl};

/// 細かい固定の積分（5 点 Gauss を 256 区間）
fn fixed(
    fb: &FresnelBend,
    mirror: bool,
    k1: V3,
    n1: f64,
    n2: f64,
    a: [f64; 2],
    b: [f64; 2],
) -> Option<f64> {
    let n = 256;
    const X: [f64; 5] = [
        -0.906_179_845_938_664,
        -0.538_469_310_105_683,
        0.0,
        0.538_469_310_105_683,
        0.906_179_845_938_664,
    ];
    const W: [f64; 5] = [
        0.236_926_885_056_189,
        0.478_628_670_499_366,
        0.568_888_888_888_889,
        0.478_628_670_499_366,
        0.236_926_885_056_189,
    ];
    let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
    let mut t = 0.0;
    for i in 0..n {
        for g in 0..5 {
            let f = (i as f64 + 0.5 + 0.5 * X[g]) / n as f64;
            let nv = normalize(fb.normal(a[0] + ux * f, a[1] + uy * f));
            let k2 = bend(k1, nv, n1, n2, mirror)?;
            t += 0.5 * W[g] * ((n2 * k2[0] - n1 * k1[0]) * ux + (n2 * k2[1] - n1 * k1[1]) * uy);
        }
    }
    Some(t / n as f64)
}

#[test]
fn fresnel_opl_matches_a_fine_fixed_rule() {
    // 曲率の強い非球面（半径 20 mm、半径 15 mm まで）と弱い面、円柱
    let a_strong = [0.0, 2e-5, -1e-8];
    let cyl = lensbench_core::surface::CylFresnel {
        c: 1.0 / 25.0,
        k: -0.5,
        coef: vec![0.0, 1e-6],
    };
    let surfs = [
        FresnelBend::Radial {
            c: 1.0 / 20.0,
            k: -1.0,
            a: &a_strong,
        },
        FresnelBend::Radial {
            c: 5e-4,
            k: 0.0,
            a: &[0.0, 1e-8],
        },
        FresnelBend::Cyl(Some(&cyl)),
    ];
    let mut worst = 0.0f64;
    let mut seed = 1u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    for fb in &surfs {
        for _ in 0..300 {
            let a = [6.0 * rnd(), 6.0 * rnd()];
            let b = [12.0 * rnd(), 12.0 * rnd()];
            let k1 = normalize([0.2 * rnd(), 0.2 * rnd(), 1.0]);
            for (mirror, n1, n2) in [(false, 1.0, 1.5), (false, 1.5, 1.0), (true, 1.0, 1.0)] {
                let (Some(t), Some(r)) = (
                    fresnel_opl(fb, mirror, k1, n1, n2, a, b),
                    fixed(fb, mirror, k1, n1, n2, a, b),
                ) else {
                    continue;
                };
                worst = worst.max((t - r).abs() / r.abs().max(1.0));
            }
        }
    }
    // 光路長の比較は相対 1e-12 まで（数値の一致の許容差）
    assert!(worst < 1e-12, "worst {worst:e}");
}
