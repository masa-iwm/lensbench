//! `lensbench_core::mech` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::mech::*;

#[test]
fn segment_clipped_checks_the_ends_inside_the_range() {
    let b = Bore {
        z0: 0.0,
        z1: 10.0,
        radius: 5.0,
    };
    let wall = Outline {
        half: f64::INFINITY,
        square: false,
    };
    let segment_clipped = |a, b, bore: &Bore| segment_clipped(a, b, bore, &wall);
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

/// 外形の外を通る光線は壁に当たらない（折った光路のほかの腕）。外形を横切れば当たる
#[test]
fn segment_clipped_ignores_light_outside_the_outline() {
    let b = Bore {
        z0: 0.0,
        z1: 10.0,
        radius: 5.0,
    };
    let round = Outline {
        half: 8.0,
        square: false,
    };
    let square = Outline {
        half: 8.0,
        square: true,
    };
    for o in [round, square] {
        // 軸に平行: 外形の外は通り、壁の中は切れ、穴の中は通る
        assert!(!segment_clipped(
            [0.0, 60.0, -5.0],
            [0.0, 60.0, 15.0],
            &b,
            &o
        ));
        assert!(!segment_clipped([0.0, 8.0, -5.0], [0.0, 8.0, 15.0], &b, &o));
        assert!(segment_clipped([0.0, 7.0, -5.0], [0.0, 7.0, 15.0], &b, &o));
        assert!(!segment_clipped([0.0, 4.0, -5.0], [0.0, 4.0, 15.0], &b, &o));
        // 軸に直交: 部品を横切れば切れ、手前で終わる・横を素通りする・端より先なら通る
        assert!(segment_clipped([0.0, -60.0, 5.0], [0.0, 60.0, 5.0], &b, &o));
        assert!(!segment_clipped([0.0, 60.0, 5.0], [0.0, 9.0, 5.0], &b, &o));
        assert!(!segment_clipped(
            [9.0, -60.0, 5.0],
            [9.0, 60.0, 5.0],
            &b,
            &o
        ));
        assert!(!segment_clipped(
            [0.0, -60.0, 11.0],
            [0.0, 60.0, 11.0],
            &b,
            &o
        ));
        // 穴から外形の外まで抜ける線分・外から穴へ入る線分は壁を通る
        assert!(segment_clipped([0.0, 0.0, 5.0], [0.0, 60.0, 5.0], &b, &o));
        assert!(segment_clipped([0.0, 60.0, 5.0], [0.0, 0.0, 5.0], &b, &o));
        // 斜め: z の範囲の中では外形の外
        assert!(!segment_clipped([0.0, 60.0, 0.0], [0.0, 0.0, 60.0], &b, &o));
    }
    // 角の外形の隅（丸の外形なら外）
    let c = 7.0;
    assert!(segment_clipped([c, c, -5.0], [c, c, 15.0], &b, &square));
    assert!(!segment_clipped([c, c, -5.0], [c, c, 15.0], &b, &round));
    // 外形が穴より細く書かれていても、穴の縁を横切る光は切れる
    let thin = Outline {
        half: 3.0,
        square: false,
    };
    assert!(segment_clipped([0.0, 0.0, 5.0], [0.0, 9.0, 5.0], &b, &thin));
    assert!(!segment_clipped(
        [0.0, 4.0, -5.0],
        [0.0, 4.0, 15.0],
        &b,
        &thin
    ));
}

/// 外から部品の横に当たる光線の、切れる点は外形の上
#[test]
fn clip_point_from_outside_is_on_the_outline() {
    let p: MechPart = serde_json::from_str(
        r#"{"name": "T", "surface": 1, "bores": [{"z0": 0, "z1": 10, "radius": 5}], "length": 10, "outer_radius": 8}"#,
    )
    .unwrap();
    let f = (
        [0.0; 3],
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    );
    let pts = [(1, [0.0, 60.0, 5.0]), (2, [0.0, -60.0, 5.0])];
    let c = clip_point(&pts, &[p], &[f], &[]).unwrap();
    assert_eq!((c.part, c.surface, c.index), (0, 2, 1));
    assert!((c.point[1] - 8.0).abs() < 1e-9, "{c:?}");
}

/// 閉じた壁（穴の無い z の範囲）: 軸の上の光線も切り、面に触れるだけ・外形の外なら切らない。長さのある穴の端に触れるだけでも
/// 切らず、長さ 0 の穴（薄い開口）は切る
#[test]
fn closed_walls_and_touching_ends() {
    let p: MechPart = serde_json::from_str(
        r#"{"name": "T", "surface": 1, "bores": [{"z0": 4, "z1": 10, "radius": 5}], "length": 12, "outer_radius": 8}"#,
    )
    .unwrap();
    assert_eq!(p.closed(), [[0.0, 4.0], [10.0, 12.0]]);
    let hit = |p: &MechPart, a, b| {
        p.walls()
            .iter()
            .any(|w| segment_clipped(a, b, w, &p.outline()))
    };
    assert!(hit(&p, [0.0, 0.0, -5.0], [0.0, 0.0, 5.0]));
    assert!(!hit(&p, [0.0, 0.0, -5.0], [0.0, 0.0, 0.0]));
    assert!(!hit(&p, [0.0, 0.0, 4.0], [0.0, 0.0, 10.0]));
    assert!(!hit(&p, [0.0, 9.0, -5.0], [0.0, 9.0, 20.0]));
    let c = clip_point(
        &[(1, [0.0, 0.0, -5.0]), (2, [0.0, 0.0, 5.0])],
        std::slice::from_ref(&p),
        &[(
            [0.0; 3],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        )],
        &[],
    )
    .unwrap();
    assert!(c.point[2].abs() < 1e-5, "{c:?}");
    // 穴の端の面で終わる光線（端に当てたミラー）
    let lip = MechPart {
        bores: vec![Bore {
            z0: 0.0,
            z1: 4.0,
            radius: 5.0,
        }],
        length: 4.0,
        ..p.clone()
    };
    assert!(!hit(&lip, [0.0, 6.0, -5.0], [0.0, 6.0, 0.0]));
    assert!(hit(&lip, [0.0, 6.0, -5.0], [0.0, 6.0, 0.1]));
    let thin = Bore {
        z0: 0.0,
        z1: 0.0,
        radius: 5.0,
    };
    assert!(segment_clipped(
        [0.0, 6.0, -5.0],
        [0.0, 6.0, 0.0],
        &thin,
        &p.outline()
    ));
    // 光軸を折る部品の枝と、形の分からない部品には閉じた壁が無い
    let fold = MechPart {
        fold_with: "X".into(),
        ..p.clone()
    };
    let unknown = MechPart {
        bores: vec![],
        outer_radius: 0.0,
        ..p
    };
    assert!(fold.closed().is_empty() && unknown.closed().is_empty());
}

/// 長さの外へ続く穴（口から外へ出たセル）は、部品の z の範囲・非順次の壁に入る
#[test]
fn bores_beyond_the_length_extend_the_part() {
    let part = |length: f64, bores: Vec<Bore>| MechPart {
        length,
        bores,
        ..serde_json::from_str(r#"{"name": "T", "surface": 1, "bores": [], "outer_radius": 15}"#)
            .unwrap()
    };
    let bore = |z0: f64, z1: f64| Bore {
        z0,
        z1,
        radius: 5.0,
    };
    let p = part(10.0, vec![bore(-3.0, 4.0), bore(4.0, 12.0)]);
    assert_eq!(p.z_range(), [-3.0, 12.0]);
    let q = p.opaque();
    assert!(q[0][0] < -2.9 && q[q.len() - 1][1] > 11.9, "{q:?}");
    assert_eq!(part(10.0, vec![bore(2.0, 4.0)]).z_range(), [0.0, 10.0]);
    assert_eq!(part(0.0, vec![bore(2.0, 4.0)]).z_range(), [2.0, 4.0]);
}
