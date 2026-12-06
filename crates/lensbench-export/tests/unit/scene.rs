//! `lensbench_export::scene` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::math::*;

use lensbench_export::scene::drop_virtual_points;

/// 座標ブレークの点で、直線の上を前の点より後ろへ戻る点だけを除く
#[test]
fn drop_virtual_points_only_backward_coord_breaks() {
    // 板の裏面を出た点（z 15.9）の後の口の座標ブレーク（z 12.0）は除く
    let mut p = vec![
        [0.0, 3.8, 0.0],
        [0.0, 3.8, 14.8],
        [0.0, 3.5, 15.9],
        [0.0, 3.5, 12.0],
        [0.0, 3.5, 32.0],
    ];
    drop_virtual_points(&mut p, &[false, false, false, true, false]);
    assert_eq!(p.len(), 4);
    assert_eq!(p[2], [0.0, 3.5, 15.9]);
    assert_eq!(p[3], [0.0, 3.5, 32.0]);
    // 同じ点でも光の通る面（負の厚さで戻るダミー面）なら残す
    let mut q = vec![[0.0, 3.5, 15.9], [0.0, 3.5, 12.0], [0.0, 3.5, 32.0]];
    drop_virtual_points(&mut q, &[false, false, false]);
    assert_eq!(q.len(), 3);
    // 間にある座標ブレーク・直線から外れた座標ブレーク・先の点より先の座標ブレークは残す
    for (b, n) in [
        ([0.0, 3.5, 20.0], 3),
        ([0.0, 5.0, 12.0], 3),
        ([0.0, 3.5, 40.0], 3),
    ] {
        let mut r = vec![[0.0, 3.5, 15.9], b, [0.0, 3.5, 32.0]];
        drop_virtual_points(&mut r, &[false, true, false]);
        assert_eq!(r.len(), n, "{b:?}");
    }
    // 鏡で真後ろへ返る線の座標ブレークは、返った先が後ろなので t > 1 の側になり残る
    let mut m = vec![
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 10.0],
        [0.0, 0.0, 10.0],
        [0.0, 0.0, 2.0],
    ];
    drop_virtual_points(&mut m, &[false, false, true, false]);
    assert_eq!(m.len(), 4);
}

use lensbench_export::scene::*;

/// 鏡映: 鏡の面の点は動かず、法線の向きは裏返り、距離は変わらない。2 回の鏡映は回転（行列式 +1）
#[test]
fn unfold_mirror() {
    let det = |a: &M3| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    let o = [0.0, 1.0, 10.0];
    let n = [0.0, -1.0, 1.0];
    let m = Unfold::ID.then_mirror(o, n);
    let q = m.point(add(o, [3.0, 1.0, 1.0]));
    assert!(norm(sub(q, add(o, [3.0, 1.0, 1.0]))) < 1e-12);
    // 鏡で 90° 折れて +y へ進む光は、展開すると +z へ進む
    let p = m.point(add(o, [0.0, 5.0, 0.0]));
    assert!(norm(sub(p, add(o, [0.0, 0.0, 5.0]))) < 1e-12, "{p:?}");
    assert!((det(&m.a) + 1.0).abs() < 1e-12);
    let m2 = m.then_mirror([0.0, 6.0, 10.0], [0.0, 1.0, 1.0]);
    assert!((det(&m2.a) - 1.0).abs() < 1e-12);
}

#[test]
fn pupil_patterns() {
    let (x, y) = pupil(Fan::Y, 5);
    assert_eq!(x, vec![0.0; 5]);
    assert_eq!(y, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
    let (x, _) = pupil(Fan::Cross, 3);
    assert_eq!(x.len(), 5);
    let (x, y) = pupil(Fan::Grid, 3);
    // 角の 4 点は円の外
    assert_eq!(x.len(), 5);
    assert!(x.iter().zip(&y).all(|(a, b)| a * a + b * b <= 1.0));
    let (x, y) = pupil(Fan::Ring, 8);
    assert_eq!(x.len(), 9);
    assert_eq!((x[0], y[0]), (0.0, 0.0));
}
