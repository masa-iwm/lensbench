//! 理想レンズの方向と光路長（`lensbench_core::trace::paraxial`）

use lensbench_core::math::normalize;
use lensbench_core::trace::paraxial;

/// 遠い有限の物体の光路長は、無限遠の物体の値に近づく（凸・凹、斜めの視野、+z・−z へ進む光）。1e10〜1e12 mm でも桁落ちしない
#[test]
fn a_far_object_gives_the_path_of_an_object_at_infinity() {
    for f in [50.0, -50.0, 1000.0, -1000.0] {
        for k in [
            [0.1, 0.2, 1.0],
            [-0.3, 0.05, 1.0],
            [0.1, 0.2, -1.0],
            [0.0, 0.0, 1.0],
        ] {
            let k = normalize(k);
            for p in [[3.0, -2.0, 0.0], [-10.0, 7.0, 0.0], [0.0, 0.0, 0.0]] {
                let (k0, l0) = paraxial(f, p, k, f64::INFINITY);
                for z in [1e10, 3e10, 1e11, 9e11] {
                    let (k1, l1) = paraxial(f, p, k, -z);
                    assert!(
                        (l1 - l0).abs() < 1e-7,
                        "f {f} k {k:?} p {p:?} z {z}: {l1} {l0}"
                    );
                    for c in 0..3 {
                        assert!((k1[c] - k0[c]).abs() < 1e-14);
                    }
                }
            }
        }
    }
}
