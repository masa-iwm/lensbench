//! 詳しい形（STEP の三角形化）が、truck の苦手な面で落ちたり止まったりしないこと
#![cfg(all(feature = "mesh", not(lensbench_no_mesh)))]

use truck_meshalgo::prelude::*;
use truck_stepio::r#in::Table;

/// 管（外の面が有理 B スプラインの円筒、内が円筒、両端が平面）と、半径 0.15 mm の半球
const TUBE_BALL: &str = include_str!("data/tube_ball.stp");

/// 三角形の細かさ（0.2 mm）より小さい球の面は、truck が「Tolerance is larger than the radius of sphere」で
/// panic していた。球の面を除いて、ほかの形は描く
#[test]
fn sphere_smaller_than_the_tolerance_is_left_out() {
    let d = lensbench_cad::detail::detail_of_step(TUBE_BALL, None).expect("三角形にできる");
    // 管は全部残る（外径 5 mm。軸の向きは管の高さ 3.5 mm から、半球の残った平らな面 z = 10 mm まで）
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in d.tris.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let ext: Vec<f64> = (0..3).map(|i| hi[i] - lo[i]).collect();
    let mut ext_sorted = ext.clone();
    ext_sorted.sort_by(f64::total_cmp);
    assert!((ext_sorted[0] - 5.0).abs() < 1e-6, "{ext:?}");
    assert!((ext_sorted[1] - 5.0).abs() < 1e-6, "{ext:?}");
    assert!((ext_sorted[2] - 10.0).abs() < 1e-6, "{ext:?}");
}

/// 有理 B スプラインの面の分割は、範囲がノットから大きく外れると（周期の面の境の逆写像を取り違えたとき、
/// 1e15 を超える範囲が来る）細かくなり続けて終わらなかった。分割の点の数に上限がある
#[test]
fn division_far_outside_the_knots_ends() {
    let table = Table::from_step(TUBE_BALL).expect("truck が読める");
    let mut n = 0;
    for sh in table.shell.values() {
        let cs = table.to_compressed_shell(sh).expect("殻");
        for f in &cs.faces {
            if !matches!(
                f.surface,
                truck_stepio::r#in::alias::Surface::NurbsSurface(_)
            ) {
                continue;
            }
            let (u, v) = f
                .surface
                .parameter_division(((-8.0, 2.75e15), (-1.0, 0.4)), 0.2);
            assert!(u.len() * v.len() <= 1 << 16, "{} × {}", u.len(), v.len());
            n += 1;
        }
    }
    assert_eq!(n, 1);
}
