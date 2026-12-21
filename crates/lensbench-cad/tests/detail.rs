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
    let d = lensbench_cad::detail::detail_of_step(TUBE_BALL, None, None).expect("三角形にできる");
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

/// 壊れた STEP（ノットが並んでいない面・半径が桁外れの円）で truck が panic していた。panic した殻を除き、
/// ほかの殻（半球の残りの平らな面）は描く
#[test]
fn panics_in_truck_drop_the_shell() {
    let ball = |text: &str| {
        let d = lensbench_cad::detail::detail_of_step(text, None, None)
            .expect("半球の殻は三角形にできる");
        let z: Vec<f64> = d.tris.iter().flatten().map(|p| p[2]).collect();
        let (lo, hi) = (
            z.iter().copied().fold(f64::INFINITY, f64::min),
            z.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(lo > 9.0 && hi < 11.0, "管の殻が残った: z {lo}〜{hi}");
    };
    // 読み替えの unwrap（NotSortedVector）
    let knots = TUBE_BALL.replace("(0.,4.,8.,12.,16.)", "(0.,8.,4.,12.,16.)");
    assert_ne!(knots, TUBE_BALL);
    ball(&knots);
    // 円の分割の「tolerance must be no less than 1e-6」（許容差を半径で割る。rayon のスレッドで panic する）
    let circle = TUBE_BALL.replace("#10=CIRCLE('',#9,2.5);", "#10=CIRCLE('',#9,1.E300);");
    assert_ne!(circle, TUBE_BALL);
    ball(&circle);
}

/// 弦からの距離が有限でない曲線（座標が桁外れで 2 乗があふれる、NaN の点）は、曲線の分割が深さの上限（100）まで
/// 全区間を割り続けて終わらなかった（点が 2^100）。距離が有限でなければ割らず、割る回数にも上限がある
#[test]
fn curve_division_with_non_finite_distance_ends() {
    use truck_stepio::r#in::alias::{BSplineCurve, KnotVec};
    let line = BSplineCurve::new(
        KnotVec::bezier_knot(2),
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(0.0, 1e300, 0.0),
            Point3::new(1.0, 0.0, 0.0),
        ],
    );
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(line.parameter_division((0.0, 1.0), 0.2).0.len());
    });
    let n = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("60 秒で分割が終わる");
    assert!(n <= 1 << 12, "{n}");
}
