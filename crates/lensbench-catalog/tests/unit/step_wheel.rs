//! フィルタホイールの STEP を部品の座標に置く（`step_shell_poses`）。光軸はフィルタの穴を通る

use super::step_fold::apply;
use super::step_geom::{solids, Face};
use lensbench_catalog::step::{read_step, step_shell_poses};

/// ホイールの中心から穴の中心まで [mm]
const RHO: f64 = 34.79;

/// ホイールの中心 `c` から角 `deg` の穴の中心
fn hole(c: (f64, f64), deg: f64) -> (f64, f64) {
    let t = deg.to_radians();
    (c.0 + RHO * t.cos(), c.1 + RHO * t.sin())
}

/// 60° おきの 6 つの穴（縁 Ø24.13 と素子の入る穴 Ø26）と、回転の軸の穴 Ø6 のホイール。`deg` は 1 つ目の穴の角、`z0` は前の面
fn wheel(c: (f64, f64), deg: f64, z0: f64) -> Vec<Face> {
    let mut v = vec![
        (c.0, c.1, z0, z0 + 9.7, 49.0, false),
        (c.0, c.1, z0, z0 + 9.7, 3.0, true),
    ];
    for i in 0..6 {
        let (x, y) = hole(c, deg + 60.0 * f64::from(i));
        v.push((x, y, z0, z0 + 1.1, 12.065, true));
        v.push((x, y, z0 + 1.1, z0 + 9.7, 13.0, true));
    }
    v
}

/// 光軸（部品の座標の z 軸）から、写した点までの距離
fn off_axis(m: &[[f64; 4]; 3], p: [f64; 3]) -> f64 {
    let q = apply(m, p);
    q[0].hypot(q[1])
}

/// ホイールだけの STEP: 品の寸法はフィルタの穴の軸で測り、形もその穴を光軸に置く（ホイールの中心に置かない）。
/// 穴の位置は端数のある座標にする（穴ごとに測った寸法が計算の誤差だけ違う）
#[test]
fn the_wheel_is_placed_with_a_filter_hole_on_the_axis() {
    let mut on_centre = Vec::new();
    for (c, z0) in [
        ((50.2281, 34.9473), 13.9713),
        ((-7.4301, 3.0177), -4.4447),
        ((0.1234, -61.8033), 101.6003),
    ] {
        let text = solids(&[&wheel(c, 23.7, z0)]);
        let f = read_step(&text, Some(25.4)).unwrap().frame.unwrap();
        assert_eq!(f.bores.first().unwrap().diameter, 24.13, "{f:?}");
        let p = step_shell_poses(&text, Some(25.4)).unwrap();
        let near = (0..6)
            .map(|i| {
                let (x, y) = hole(c, 23.7 + 60.0 * f64::from(i));
                off_axis(&p[0].1, [x, y, z0])
            })
            .fold(f64::INFINITY, f64::min);
        if near > 1e-6 {
            on_centre.push((c, near));
        }
    }
    assert!(on_centre.is_empty(), "{on_centre:?}");
}

/// ハウジングと組んだ STEP で、ホイールの穴がハウジングの穴から 7° ずれて描かれているとき: 光軸はハウジングの穴で、
/// 形も測ったときと同じだけホイールを回して置く（回さないとホイールの板が光軸にかかる）。ハウジングは回さない
#[test]
fn the_wheel_is_turned_onto_the_housing_hole_when_placed() {
    let c = (3.1, -2.7);
    let (wx, wy) = hole(c, -90.0);
    let housing: Vec<Face> = vec![
        (c.0, c.1, -10.0, 20.0, 60.0, false),
        (wx, wy, -10.0, -6.0, 13.1, true),
        (wx, wy, 16.0, 20.0, 13.1, true),
    ];
    let text = solids(&[&housing, &wheel(c, -97.0, 0.0)]);
    let note = read_step(&text, Some(25.4)).unwrap().note;
    assert!(note.contains("turned by up to 7°"), "{note}");
    let p = step_shell_poses(&text, Some(25.4)).unwrap();
    assert_eq!(p.len(), 2);
    assert!(off_axis(&p[0].1, [wx, wy, 0.0]) < 1e-6, "{p:?}");
    let (x, y) = hole(c, -97.0);
    assert!(off_axis(&p[1].1, [x, y, 0.0]) < 1e-6, "{p:?}");
    // 回しても光軸に沿った位置は変わらない（ホイールの前の面はハウジングの前の端から 10 mm）
    assert!(
        (apply(&p[1].1, [x, y, 0.0])[2] - 10.0).abs() < 1e-6,
        "{p:?}"
    );
}
