//! レンズデータの表の、行の並び・打った字の変更・範囲のピックアップ・行の編集の試験

use lensbench_gui_model::lens_data::*;
use serde_json::{json, Map, Value};

/// 往復するブロックは、往路・復路でそれぞれ 1 行
#[test]
fn blocks_fold_to_one_line() {
    // 面 0..12、L1 = 2..5、G = 6..10（往路）と 12..13（復路のつもり）
    let block = |name: &str, surfs: Vec<usize>| Block {
        name: name.into(),
        surfs,
        parent: None,
    };
    let blocks = [
        block("L1", (2..=5).collect()),
        block("G", (6..=10).chain(12..=13).collect()),
    ];
    let surfs: Vec<usize> = (0..15).collect();
    let v = lines_of(&blocks, None, &surfs, &|_| false, 0);
    let v: Vec<_> = v.iter().map(|l| (l.key, l.fold)).collect();
    assert_eq!(
        v,
        vec![
            (0, None),
            (1, None),
            (5, Some((0, 2))),
            (10, Some((1, 6))),
            (11, None),
            (13, Some((1, 12))),
            (14, None),
        ]
    );
}

#[test]
fn open_blocks_show_their_surfaces_in_place() {
    // 面 0..12、L1 = 2..5（中に lens = 3..4）、G = 6..10
    let blocks = vec![
        Block {
            name: "L1".into(),
            surfs: (2..=5).collect(),
            parent: None,
        },
        Block {
            name: "lens".into(),
            surfs: vec![3, 4],
            parent: Some(0),
        },
        Block {
            name: "G".into(),
            surfs: (6..=10).collect(),
            parent: None,
        },
    ];
    let surfs: Vec<usize> = (0..12).collect();
    let keys = |v: &[Line]| {
        v.iter()
            .map(|l| (l.key, l.fold.map(|f| f.0)))
            .collect::<Vec<_>>()
    };
    // たたんだまま（階層の表示と同じ）
    let v = lines_of(&blocks, None, &surfs, &|_| false, 0);
    assert_eq!(
        keys(&v),
        [
            (0, None),
            (1, None),
            (5, Some(0)),
            (10, Some(2)),
            (11, None)
        ]
    );
    // L1 を開く: 中の lens はたたんだ 1 行
    let v = lines_of(&blocks, None, &surfs, &|i| i == 0, 0);
    assert_eq!(
        keys(&v),
        [
            (0, None),
            (1, None),
            (2, None),
            (4, Some(1)),
            (5, None),
            (10, Some(2)),
            (11, None)
        ]
    );
    assert_eq!(v[2].heads, [0]);
    assert_eq!((v[2].depth, v[2].blk), (1, Some(0)));
    assert_eq!((v[3].depth, v[3].blk), (1, Some(1)));
    // L1 と lens を開く: 面 3 から lens も始まる
    let v = lines_of(&blocks, None, &surfs, &|i| i <= 1, 0);
    let k: Vec<usize> = v.iter().map(|l| l.key).collect();
    assert_eq!(k, [0, 1, 2, 3, 4, 5, 10, 11]);
    assert_eq!(v[3].heads, [1]);
    assert_eq!((v[3].depth, v[3].blk), (2, Some(1)));
    assert_eq!((v[5].depth, v[5].blk), (1, Some(0)));
    // 先頭の面からいくつものブロックが始まる
    let b2 = vec![
        blocks[0].clone(),
        Block {
            name: "in".into(),
            surfs: vec![2, 3],
            parent: Some(0),
        },
    ];
    let v = lines_of(&b2, None, &surfs, &|_| true, 0);
    assert_eq!(v[2].heads, [0, 1]);
    assert_eq!(run_end(&blocks[2], 7), 10);
    // たたんだ中の面は、たたんだ行へ
    let v = lines_of(&blocks, None, &surfs, &|_| false, 0);
    assert_eq!(visible_key(&v, &blocks, 3), Some(5));
    assert_eq!(visible_key(&v, &blocks, 7), Some(10));
    assert_eq!(visible_key(&v, &blocks, 1), Some(1));
    assert_eq!(visible_key(&v[..2], &blocks, 7), None);
}

/// 機械半径のセルに書いた字: 自動の面は同じ数でも固定にし、auto は変えない。固定の面は auto で自動に戻す
#[test]
fn mech_and_chip_edits() {
    let auto = Row {
        mech: 12.5,
        mech_auto: true,
        chip: 0.5,
        ..Default::default()
    };
    // 自動の面に同じ数を書けば固定にする、auto は変えない
    assert_eq!(
        commit_act(&auto, 1, Col::Mech, "12.5"),
        Some(Act::Edit {
            j: 1,
            col: Col::Mech,
            value: json!(12.5)
        })
    );
    assert_eq!(commit_act(&auto, 1, Col::Mech, "auto"), None);
    assert_eq!(commit_act(&auto, 1, Col::Chip, "0.5"), None);
    let fixed = Row {
        mech_auto: false,
        ..auto
    };
    assert_eq!(
        commit_act(&fixed, 1, Col::Mech, "auto"),
        Some(Act::Edit {
            j: 1,
            col: Col::Mech,
            value: json!("auto")
        })
    );
}

#[test]
fn commit_only_changed_values() {
    let r = Row {
        typ: "STANDARD".into(),
        r: f64::INFINITY,
        t: 5.0,
        ..Default::default()
    };
    assert_eq!(commit_act(&r, 1, Col::T, "5"), None);
    assert_eq!(commit_act(&r, 1, Col::R, ""), None);
    assert_eq!(
        commit_act(&r, 1, Col::R, "-20"),
        Some(Act::Edit {
            j: 1,
            col: Col::R,
            value: json!(-20.0)
        })
    );
    assert_eq!(
        commit_act(&r, 1, Col::Type, "ev"),
        Some(Act::Edit {
            j: 1,
            col: Col::Type,
            value: json!("EVENASPH")
        })
    );
    assert!(matches!(
        commit_act(&r, 1, Col::T, "x"),
        Some(Act::Refused(_))
    ));
    let cb = Row {
        typ: "COORDBRK".into(),
        cb: vec![0.0; 5],
        ..Default::default()
    };
    assert!(matches!(
        commit_act(&cb, 2, Col::Par(4), "10"),
        Some(Act::Fields { j: 2, .. })
    ));
    // パラメータの列を空で決めても 0 を入れない
    let cb1 = Row {
        cb: vec![0.0, 0.0, 0.0, 3.0, 0.0],
        ..cb.clone()
    };
    assert_eq!(commit_act(&cb1, 2, Col::Par(4), ""), None);
    assert_eq!(commit_act(&cb1, 2, Col::Par(4), "  "), None);
}

/// 鏡の後の戻り（ダブルパス）: 面 4・5 を面 1・2 から逆の順に。曲率はそのまま、間のガラスは元の間、厚さは符号を変える
#[test]
fn range_pickup_return_and_flip() {
    use lensbench_core::pickup::pick_kind_parse;
    use lensbench_core::pickup::Pickup;
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0\n  CONI -0.5\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 10\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -10\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -1\n\
SURF 5\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -20\n\
SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let base = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let rows: Vec<Row> = base
        .surfaces
        .iter()
        .map(|d| Row {
            typ: "STANDARD".into(),
            material: d.mat.name(),
            ..Default::default()
        })
        .collect();
    let apply = |mode: RangePick, dst: &[usize]| {
        let mut s = base.clone();
        for op in range_pick_ops(&rows, dst, &[1, 2], mode).unwrap() {
            let w = pick_kind_parse(op["what"].as_str().unwrap()).unwrap();
            let p = Pickup::new(
                op["dst"].as_u64().unwrap() as usize,
                op["src"].as_u64().unwrap() as usize,
                w,
                op["scale"].as_f64().unwrap(),
                0.0,
            );
            s.add_pickup(p).unwrap();
        }
        s
    };
    let s = apply(RangePick::Return, &[4, 5]);
    let d = &s.surfaces;
    assert_eq!((d[4].c, d[5].c), (-0.01, 0.02));
    assert_eq!((d[4].k, d[5].k), (0.0, -0.5));
    assert_eq!(d[4].mat, d[1].mat);
    assert_eq!(s.n(4), s.n(1));
    assert_eq!(d[4].t, -4.0);
    // 戻りの最後の面の後（玉の外）は変えない
    assert_eq!(d[5].t, -20.0);
    // 元の値を変えると追従する
    let mut s2 = s.clone();
    s2.set_material(1, "1.7,30").unwrap();
    assert_eq!(s2.surfaces[4].mat, "1.7,30");
    // 反転: 曲率の符号が変わり、厚さはそのまま
    let s = apply(RangePick::Flip, &[4, 5]);
    assert_eq!((s.surfaces[4].c, s.surfaces[5].c), (0.01, -0.02));
    assert_eq!(s.surfaces[4].t, 4.0);
    // 数が合わない・重なりはエラー
    assert!(range_pick_ops(&rows, &[4], &[1, 2], RangePick::Same).is_err());
    assert!(range_pick_ops(&rows, &[2, 3], &[1, 2], RangePick::Same).is_err());
    let b = vec![Block {
        name: "L1".into(),
        surfs: vec![1, 2],
        parent: None,
    }];
    assert_eq!(range_src("L1", &b, 9).unwrap(), vec![1, 2]);
    assert_eq!(range_src("3-5", &b, 9).unwrap(), vec![3, 4, 5]);
    assert_eq!(range_src("3", &b, 2).unwrap(), vec![3, 4]);
    assert!(range_src("x", &b, 2).is_err());
}

/// 起点から今の行までの、表の並びの行
#[test]
fn selection_follows_the_table_order() {
    assert_eq!(selection(&[0, 1, 2, 3], Some(3), Some(1)), vec![1, 2, 3]);
    assert_eq!(selection(&[0, 1, 2, 3], None, Some(2)), vec![2]);
}

/// 選んだ行全部へ広げる: 今の行の値の変更だけを、変えられない行を飛ばして 1 つの操作に。選んだ行が 1 つ・今の行が
/// 範囲の外なら広げない。ほかの操作はそのまま
#[test]
fn fan_out_spreads_value_changes_over_the_selection() {
    let ro = |k: usize, _: Col| (k == 3).then(|| "locked".to_string());
    let edit = |j| Act::Edit {
        j,
        col: Col::Semi,
        value: json!(4.5),
    };
    let out = fan_out(vec![edit(2), Act::NeedGlasses], 2, &[1, 2, 3], &ro, &[]);
    assert_eq!(
        out,
        vec![Act::Batch(vec![edit(1), edit(2)]), Act::NeedGlasses]
    );
    let mut data = Map::new();
    data.insert("ap".into(), json!(null));
    let out = fan_out(
        vec![Act::Data {
            j: 1,
            data: data.clone(),
        }],
        1,
        &[1, 2, 4],
        &ro,
        &[],
    );
    let Act::Batch(v) = &out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(v.len(), 3);
    assert_eq!(fan_out(vec![edit(2)], 2, &[2], &ro, &[]), vec![edit(2)]);
    assert_eq!(fan_out(vec![edit(5)], 5, &[1, 2], &ro, &[]), vec![edit(5)]);
    // まとめるのは 2 つ以上のとき
    assert_eq!(batch(vec![edit(1)]), vec![edit(1)]);
    assert_eq!(
        batch(vec![Act::Refused("x".into()), edit(1), edit(2)]),
        vec![Act::Batch(vec![edit(1), edit(2)]), Act::Refused("x".into())]
    );
}

/// 行の挿入・削除・写し: たたんだ行は要素ごと、物体・像・絞り・ロックした面は断る。挿入は、足す所がロックした
/// ブロックの中のときだけ断る
#[test]
fn row_edits_act_on_surfaces_or_folded_elements() {
    let mut rows = vec![Row::default(); 7];
    rows[1].stop = true;
    let blocks = [Block {
        name: "L1".into(),
        surfs: vec![2, 3, 4],
        parent: None,
    }];
    let (none, held) = (Default::default(), ["L1".to_string()].into());
    let folded = |j: usize| (j == 4).then_some((0, 2));
    let go = |lock: bool, fold: bool, selected: &[usize], j: usize, e: RowEdit| {
        TableRows {
            rows: &rows,
            blocks: &blocks,
            locked: if lock { &held } else { &none },
            selected,
            fold: if fold { &folded } else { &|_| None },
        }
        .edit(j, e)
    };
    let refused = |r: &RowEdited| matches!(r.act, Act::Refused(_));
    let at = |r: &RowEdited| match &r.act {
        Act::Ops(v) => (v[0]["at"].as_u64(), v[0]["after"].as_bool(), r.added),
        a => panic!("{a:?}"),
    };
    let ins = go(false, false, &[], 3, RowEdit::InsertAfter);
    assert_eq!(at(&ins), (Some(4), Some(true), Some(4)));
    // たたんだ行の前は、ブロックの最初の面の前。像面の後は像面の前
    let ins = go(true, true, &[], 4, RowEdit::InsertBefore);
    assert_eq!(at(&ins), (Some(2), Some(false), Some(2)));
    let ins = go(false, false, &[], 6, RowEdit::InsertAfter);
    assert_eq!(at(&ins), (Some(6), Some(false), Some(6)));
    assert!(refused(&go(true, false, &[], 3, RowEdit::InsertBefore)));

    // 消す面は 1 つの操作に。物体・像は除き、絞り・ロックは文書に当てるときに見る
    let del = |lock, fold, selected: &[usize], j| go(lock, fold, selected, j, RowEdit::Delete);
    let faces = |r: &RowEdited| match &r.act {
        Act::Ops(v) => (v[0]["op"].clone(), v[0]["surfaces"].clone(), r.now),
        a => panic!("{a:?}"),
    };
    let want = |js: Value, now| (json!("delete_surfaces"), js, Some(now));
    assert_eq!(del(true, true, &[], 4).act, Act::Remove("L1".into()));
    for j in [0, 6] {
        assert!(refused(&del(false, false, &[], j)), "{j}");
    }
    assert_eq!(faces(&del(true, false, &[], 3)), want(json!([3]), 3));
    let r = del(false, false, &[0, 1, 2, 3], 3);
    assert_eq!(faces(&r), want(json!([1, 2, 3]), 1));
    // たたんだ行はブロックの面の全部
    let r = del(false, true, &[4, 5], 5);
    assert_eq!(faces(&r), want(json!([2, 3, 4, 5]), 2));

    let dup = go(false, false, &[], 3, RowEdit::Duplicate);
    assert_eq!(dup.added, Some(4));
    let dup = go(false, true, &[], 4, RowEdit::Duplicate);
    assert_eq!(dup.act, Act::Duplicate("L1".into()));
    assert!(refused(&go(false, false, &[], 6, RowEdit::Duplicate)));
}

/// セルの欄で打ったソルブ・ピックアップの操作: 書いたものだけを入れ、ガラスは dn・disp を組で写す
#[test]
fn typed_solves_and_pickups_become_operations() {
    let macros = ["EDGE".to_string()];
    let has = |what: &str, m: &[String], k: &str| solve_kinds(what, m).contains(&k);
    assert!(has("t", &[], "marginal_height") && !has("c", &[], "marginal_height"));
    assert!(has("t", &macros, "macro_thick") && !has("t", &[], "macro_thick"));
    let mut t = SolveText {
        kind: "edge",
        value: " 2 ",
        ..Default::default()
    };
    assert_eq!(
        solve_op(3, "t", &t, &macros).unwrap(),
        json!({"op": "add_solve", "surface": 3, "kind": "edge", "value": 2.0})
    );
    t.kind = "macro_thick";
    assert!(solve_op(3, "t", &t, &macros).is_err());
    t.macro_name = "edge";
    assert_eq!(solve_op(3, "t", &t, &macros).unwrap()["macro"], "EDGE");
    assert_eq!(
        macro_solve_op(3, "k", "edge", &macros).unwrap()["what"],
        "k"
    );

    let p = PickText {
        src: "1",
        scale: "-1",
        offset: "4",
    };
    let of = |col| pickup_ops(3, (col, "STANDARD"), &p).unwrap();
    let nums = |v: &serde_json::Value| (v["scale"].as_f64(), v["offset"].as_f64());
    assert_eq!(nums(&of(Col::T)[0]), (Some(-1.0), Some(4.0)));
    assert_eq!(nums(&of(Col::R)[0]), (Some(-1.0), Some(0.0)));
    let glass = of(Col::Material);
    assert_eq!((glass.len(), nums(&glass[1])), (2, (Some(1.0), Some(0.0))));
    assert!(pickup_ops(3, (Col::T, "STANDARD"), &PickText::default()).is_err());
    let r = Row {
        pickups: ["t", "dn", "disp"].map(|w| (w.into(), "1".into())).into(),
        ..Default::default()
    };
    assert_eq!(drop_pickup_ops(3, Col::Material, &r).len(), 2);
}

/// セルの欄で置いた・外したソルブ・ピックアップを選んだ行に広げる: 今あるものは外してから置き、変えられない行・自分を指す
/// ピックアップ・像面の厚みは飛ばして数える。外すのは同じ種類のものだけ
#[test]
fn solves_spread_over_the_selected_rows() {
    let mut rows = vec![Row::default(); 6];
    rows[2].links = vec![("t".into(), "pickup 1".into())];
    rows[3].links = vec![("t".into(), "marginal_height 0".into())];
    let ro = |k: usize, _: Col| (k == 4).then(|| "locked".to_string());
    let go = |targets: &[usize], j: usize, ops: Vec<Value>| {
        Paste {
            rows: &rows,
            targets,
            ranged: false,
            folded: &|_| false,
            cols: &[Col::T],
            all_cols: &[Col::T],
            ci: 0,
            clip: None,
            ro: &ro,
            derived: &|_, _, _| false,
            bare: &|_| false,
        }
        .fill_ops(j, ops)
    };
    let put = |j: usize| json!({"op": "add_solve", "surface": j, "kind": "chief_height"});
    let out = go(&[1, 2, 3, 4, 5], 1, vec![put(1)]);
    let Act::Ops(ops) = &out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(
        ops[..],
        [
            json!({"op": "remove_pickup", "dst": 2, "what": "t"}),
            json!({"op": "remove_solve", "surface": 3, "what": "t"}),
            put(1),
            put(2),
            put(3),
        ]
    );
    let Act::Refused(why) = &out[1] else {
        panic!("{out:?}")
    };
    assert!(why.contains('2') && why.contains("locked"), "{why}");
    // 元の面 2 を含む行にピックアップ
    let pick = |j: usize| json!({"op": "add_pickup", "dst": j, "src": 2, "what": "t"});
    let out = go(&[1, 2], 1, vec![pick(1)]);
    assert_eq!(out[0], Act::Ops(vec![pick(1)]));
    assert!(matches!(&out[1], Act::Refused(_)), "{out:?}");
    let off = |j: usize| json!({"op": "remove_solve", "surface": j, "what": "t"});
    assert_eq!(go(&[1, 2, 3], 3, vec![off(3)]), [Act::Ops(vec![off(3)])]);
}
