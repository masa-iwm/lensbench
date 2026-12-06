//! `lensbench_core::mech` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::mech::*;

#[test]
fn segment_clipped_checks_the_ends_inside_the_range() {
    let b = Bore {
        z0: 0.0,
        z1: 10.0,
        radius: 5.0,
    };
    // 範囲の中で半径 4 → 通る
    assert!(!segment_clipped([0.0, 4.0, -5.0], [0.0, 4.0, 15.0], &b));
    // 範囲の外では半径 6 でも、範囲の中では 4〜5 → 通る
    assert!(!segment_clipped([0.0, 6.0, -10.0], [0.0, 4.0, 10.0], &b));
    // 範囲の中で半径 5.5 → 切れる
    assert!(segment_clipped([0.0, 4.0, 0.0], [0.0, 5.5, 10.0], &b));
    // 範囲に入らない
    assert!(!segment_clipped([0.0, 9.0, 11.0], [0.0, 9.0, 20.0], &b));
    // 斜めに横切る（端の 2 点は範囲の外、範囲の端で半径 > 5）
    assert!(segment_clipped([0.0, -20.0, -10.0], [0.0, 20.0, 20.0], &b));
    assert!(!segment_clipped([0.0, -10.0, -10.0], [0.0, 10.0, 20.0], &b));
    // 軸に垂直な区間
    assert!(segment_clipped([0.0, 0.0, 5.0], [6.0, 0.0, 5.0], &b));
}
