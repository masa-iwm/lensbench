//! `lensbench_core::newton2` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::newton2::*;

#[test]
fn solves_a_smooth_system_and_reports_why_it_stops() {
    let n = Newton2 {
        tol: 1e-13,
        max_it: 40,
        diff: Diff::fwd(1e-7),
        line: Line::Full,
    };
    // (x² − 2, x y − 1) の根 (√2, 1/√2)
    let f = |v: [f64; 2]| [v[0] * v[0] - 2.0, v[0] * v[1] - 1.0];
    let s = n.solve(f, [1.0, 1.0], [0.0; 2]);
    assert!(s.ok(), "{s:?}");
    assert!((s.v[0] - 2f64.sqrt()).abs() < 1e-12);
    assert!((s.v[1] - 0.5f64.sqrt()).abs() < 1e-12);
    // 残差が有限でない
    let s = n.solve(|_| [f64::NAN, 0.0], [0.0, 0.0], [0.0; 2]);
    assert_eq!(s.end, End::NotFinite);
    // ヤコビアンが解けない（残差が v によらない）
    let s = n.solve(|_| [1.0, 1.0], [0.0, 0.0], [0.0; 2]);
    assert_eq!(s.end, End::Singular);
    // まとめて解いても 1 本ずつと同じビット
    let v0 = [[1.0, 1.0], [2.0, 0.3], [0.5, 3.0]];
    let fl = |v: &[[f64; 2]; 3]| v.map(f);
    let all = n.solve_lanes(fl, v0, [[0.0; 2]; 3], [n.tol; 3]);
    for l in 0..3 {
        let one = n.solve(f, v0[l], [0.0; 2]);
        assert_eq!(all[l].v.map(f64::to_bits), one.v.map(f64::to_bits));
        assert_eq!(all[l].it, one.it);
    }
}

#[test]
fn known_start_value_and_per_lane_iteration_limits() {
    let n = Newton2 {
        tol: 1e-13,
        max_it: 40,
        diff: Diff::fwd(1e-7),
        line: Line::Full,
    };
    let f = |v: [f64; 2]| [v[0] * v[0] - 2.0, v[0] * v[1] - 1.0];
    let fl = |v: &[[f64; 2]; 2]| v.map(f);
    let v0 = [[1.0, 1.0], [2.0, 0.3]];
    let tgt = [[0.0; 2]; 2];
    // 初めの値を渡しても同じビット
    let a = n.solve_lanes(fl, v0, tgt, [n.tol; 2]);
    let b = n.solve_lanes_from(fl, v0, Some(v0.map(f)), tgt, [n.tol; 2], [40; 2]);
    for l in 0..2 {
        assert_eq!(a[l].v.map(f64::to_bits), b[l].v.map(f64::to_bits));
    }
    // 光線ごとの上限: 2 回で止めた光線は、上限 2 の 1 本と同じ点で MaxIter、もう一方は収束する
    let c = n.solve_lanes_from(fl, v0, None, tgt, [n.tol; 2], [2, 40]);
    let two = Newton2 { max_it: 2, ..n }.solve(f, v0[0], [0.0; 2]);
    assert_eq!(c[0].end, End::MaxIter);
    assert_eq!((c[0].it, two.it), (2, 2));
    assert_eq!(c[0].v.map(f64::to_bits), two.v.map(f64::to_bits));
    assert!(c[1].ok(), "{:?}", c[1]);
    // 上限 0 は初めの点のまま
    let z = n.solve_lanes_from(fl, v0, None, tgt, [n.tol; 2], [0; 2]);
    assert_eq!(z[0].v, v0[0]);
    assert_eq!(z[0].end, End::MaxIter);
}

#[test]
fn line_search_halves_until_the_residual_is_finite() {
    let n = Newton2 {
        tol: 1e-12,
        max_it: 60,
        diff: Diff::fwd(1e-7),
        line: Line::Finite { min: 1e-6 },
    };
    // x > 3 で光線が届かない（NaN）。根は x = 2、y = 1
    let f = |v: [f64; 2]| {
        if v[0] > 3.0 {
            [f64::NAN; 2]
        } else {
            [(v[0] - 2.0).atan(), v[1] - 1.0]
        }
    };
    // 初めの一歩は x = 3.69（届かない）なので半分に縮める
    let s = n.solve(f, [0.5, 0.0], [0.0; 2]);
    assert!(s.ok(), "{s:?}");
    assert!((s.v[0] - 2.0).abs() < 1e-12);
}
