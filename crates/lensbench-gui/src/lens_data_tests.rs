//! lens_data の試験（lens_data.rs から分けた）
use super::*;

#[test]
fn blocks_fold_to_one_line() {
    // 面 0..12、L1 = 2..5、G = 6..10（往路）と 12..13（復路のつもり）
    let blk = |j: usize| match j {
        2..=5 => Some(0),
        6..=10 | 12..=13 => Some(1),
        _ => None,
    };
    let surfs: Vec<usize> = (0..15).collect();
    let v = fold_lines(&surfs, blk);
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

/// [`Paste::acts`]
#[allow(clippy::too_many_arguments)]
fn paste_acts(
    rows: &[Row],
    targets: &[usize],
    all: &[usize],
    cols: &[Col],
    all_cols: &[Col],
    ci: usize,
    text: &str,
    ro: &dyn Fn(usize, Col) -> Option<String>,
) -> Vec<Act> {
    let p = Paste {
        rows,
        targets,
        all,
        cols,
        all_cols,
        ci,
        ro,
        derived: &|_, _, _| false,
    };
    let mut out = Vec::new();
    for a in p.acts(text) {
        match a {
            Act::Batch(v) => out.extend(v),
            a => out.push(a),
        }
    }
    out
}

#[test]
fn copy_and_paste_rows_as_tab_separated_text() {
    let rows = vec![
        Row {
            typ: "STANDARD".into(),
            r: f64::INFINITY,
            t: 10.0,
            ..Default::default()
        },
        Row {
            typ: "STANDARD".into(),
            r: 50.0,
            t: 5.0,
            material: "N-BK7".into(),
            semi: 5.0,
            ..Default::default()
        },
        Row {
            typ: "STANDARD".into(),
            r: -50.0,
            t: 40.0,
            semi: 5.0,
            ..Default::default()
        },
        Row {
            typ: "STANDARD".into(),
            r: f64::INFINITY,
            ..Default::default()
        },
    ];
    let cols = Col::all(8);
    let all = [0, 1, 2, 3];
    let t = copy_text(&rows, &[1, 2], &cols, false);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with("STANDARD\t\t50\t5\tN-BK7\t\t5\t0"),
        "{}",
        lines[0]
    );
    let ro = |_: usize, _: Col| None;
    // 1 行を別の行へ（Excel の \r\n も）: 違う値だけ変える
    let acts = paste_acts(
        &rows,
        &[2],
        &all,
        &cols,
        &cols,
        0,
        &format!("{}\r\n", lines[0]),
        &ro,
    );
    assert_eq!(acts.len(), 1);
    let Act::Fields { j: 2, fields } = &acts[0] else {
        panic!("{acts:?}")
    };
    assert_eq!(fields.len(), 3, "{fields:?}"); // r・t・material
    assert_eq!(fields["material"], json!("N-BK7"));
    // 1 つの値を選んだ範囲の行の今の列に
    let acts = paste_acts(&rows, &[1, 2], &all, &cols, &cols, 3, "7", &ro);
    assert_eq!(acts.len(), 2);
    // 種類を変えてからパラメータ（EVENASPH の r⁴）
    let acts = paste_acts(
        &rows,
        &[1],
        &all,
        &[Col::Type, Col::Par(1), Col::Par(2)],
        &cols,
        0,
        "EVENASPH\t0\t1e-5",
        &ro,
    );
    assert_eq!(
        acts[0],
        Act::Edit {
            j: 1,
            col: Col::Type,
            value: json!("EVENASPH")
        }
    );
    let Act::Fields { fields, .. } = &acts[1] else {
        panic!("{acts:?}")
    };
    assert_eq!(fields["asph"], json!([0.0, 1e-5]));
    // 変えられないセルは飛ばす
    let no = |_: usize, _: Col| Some(String::from("x"));
    assert!(matches!(
        paste_acts(&rows, &[1], &all, &cols, &cols, 3, "7", &no)[0],
        Act::Refused(_)
    ));
    // 全部の面を見出しつきで写して貼り戻すと何も変えない。列の並びを変えて一部の列だけ貼ると、名前の列に書く
    let t = copy_text(&rows, &all, &cols, true);
    assert!(t.starts_with(&format!("{}\t", tr("Type"))), "{t}");
    assert!(paste_acts(&rows, &all, &all, &cols, &cols, 0, &t, &ro).is_empty());
    // 見出しつきは今のセル（行 2）に依らず最初の面から当てる
    let edited = format!(
        "{}\t{}\n10\t\n5\t50\n40\t-60\n",
        tr("Thickness"),
        tr("Radius")
    );
    let acts = paste_acts(&rows, &[2], &all, &cols, &cols, 0, &edited, &ro);
    assert_eq!(acts.len(), 1, "{acts:?}");
    let Act::Fields { j: 2, fields } = &acts[0] else {
        panic!("{acts:?}")
    };
    assert_eq!(
        (fields.len(), &fields["r"]),
        (1, &json!(-60.0)),
        "{fields:?}"
    );
    // 選択の範囲
    assert_eq!(selection(&[0, 1, 2, 3], Some(3), Some(1)), vec![1, 2, 3]);
    assert_eq!(selection(&[0, 1, 2, 3], None, Some(2)), vec![2]);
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

/// 表を egui の画面で回す: 1 フレームずつ入力（events）を渡し、出た Act を集める（画面の振る舞いの試験）
fn drive(st: &mut LensData, rows: &[Row], frames: Vec<Vec<egui::Event>>) -> Vec<Act> {
    drive_with(st, rows, &[], &BTreeSet::new(), frames)
}

/// [`drive`]。ブロック（玉・群）とロックを渡す
fn drive_with(
    st: &mut LensData,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<Vec<egui::Event>>,
) -> Vec<Act> {
    let frames = frames.into_iter().map(|e| (e, &[][..])).collect();
    drive_glasses(st, rows, blocks, locked, frames)
}

/// [`drive_with`]。フレームごとにガラスカタログ（空なら読み込み中）を渡す
fn drive_glasses(
    st: &mut LensData,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<(Vec<egui::Event>, &[GlassChoice])>,
) -> Vec<Act> {
    let pf = &mut LensTable::default();
    drive_table(st, pf, rows, blocks, locked, frames)
}

/// [`drive_glasses`]。見せ方の好みも渡す
fn drive_table(
    st: &mut LensData,
    pf: &mut LensTable,
    rows: &[Row],
    blocks: &[Block],
    locked: &BTreeSet<String>,
    frames: Vec<(Vec<egui::Event>, &[GlassChoice])>,
) -> Vec<Act> {
    let ctx = egui::Context::default();
    let ro = |_: usize, _: Col| None;
    let mut acts = Vec::new();
    for (events, glasses) in frames {
        let c = Ctx {
            rows,
            blocks,
            locked,
            read_only: &ro,
            derived: &|_, _, _| false,
            overridden: &|_, _| false,
            note: None,
            glasses,
            glasses_loaded: true,
            coats: glasses,
            groups: &[],
            macros: &[],
        };
        // 修飾キーは押しているキーのもの（表は i.modifiers を見る）
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 700.0),
            )),
            // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |u| {
                acts.extend(super::ui(u, st, pf, &c));
            });
        });
    }
    acts
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn sample_rows() -> Vec<Row> {
    (0..5)
        .map(|j| Row {
            typ: "STANDARD".into(),
            stop: j == 1,
            t: 1.0 + j as f64,
            ..Default::default()
        })
        .collect()
}

#[test]
fn ui_typing_in_a_cell_then_enter_edits_it() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let mut frames = vec![vec![egui::Event::Text("7".into())]];
    frames.extend((0..3).map(|_| Vec::new()));
    frames.push(vec![key(egui::Key::Enter)]);
    frames.push(Vec::new());
    let acts = drive(&mut st, &rows, frames);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 2, col: Col::T, value } if value.as_f64() == Some(7.0))),
        "{acts:?}"
    );
    assert!(st.edit.is_none(), "書き換えを閉じる");
}

#[test]
fn ui_paste_and_delete_keys() {
    let rows = sample_rows();
    // 貼り付け: 今のセルから下へ
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![egui::Event::Paste("5\n6".into())]],
    );
    // 複数の行への貼り付けは 1 つの操作（元に戻すは 1 段）
    let [Act::Batch(inner)] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    let edits: Vec<(usize, Option<f64>)> = inner
        .iter()
        .filter_map(|a| match a {
            Act::Fields { j, fields } => Some((*j, fields.get("t").and_then(Value::as_f64))),
            _ => None,
        })
        .collect();
    assert_eq!(edits, [(2, Some(5.0)), (3, Some(6.0))], "{acts:?}");
    // 絞りの面だけを Delete で消すのは断る
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((1, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Delete)], Vec::new()],
    );
    assert!(
        acts.iter().any(|a| matches!(a, Act::Refused(_))),
        "{acts:?}"
    );
}

fn key_mod(k: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// 6 面（0〜5）の表と、面 2〜3 の玉 L1
fn rows_and_lens() -> (Vec<Row>, Vec<Block>) {
    let rows: Vec<Row> = (0..6)
        .map(|j| Row {
            typ: "STANDARD".into(),
            stop: j == 1,
            t: 1.0 + j as f64,
            ..Default::default()
        })
        .collect();
    let blocks = vec![Block {
        name: "L1".into(),
        surfs: vec![2, 3],
        parent: None,
    }];
    (rows, blocks)
}

#[test]
fn ui_arrow_keys_move_the_cell_and_select_the_block() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((3, Col::T)));
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::ArrowLeft)], Vec::new()],
    );
    assert_eq!(st.cur, Some((3, Col::R)), "厚さの左は曲率半径");
    drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Escape)], Vec::new()],
    );
    assert_eq!(st.cur, None, "Esc で選びをやめる");
    // ブロックの中の面へ動くと、ブロックを選ぶ
    let (rows, blocks) = rows_and_lens();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((1, Col::T)),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &BTreeSet::new(),
        vec![Vec::new(), vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((2, Col::T)));
    assert!(
        acts.iter()
            .any(|a| matches!(a, Act::Select(Some(n)) if n == "L1")),
        "{acts:?}"
    );
    // ブロックの外の面へ動くと、ブロックの選びを外す
    let mut st = LensData {
        active: KeyTurn::taken(),
        sel: Some("L1".into()),
        cur: Some((3, Col::T)),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &BTreeSet::new(),
        vec![Vec::new(), vec![key(egui::Key::ArrowDown)], Vec::new()],
    );
    assert_eq!(st.cur, Some((4, Col::T)));
    assert_eq!(st.sel, None);
    assert!(
        acts.iter().any(|a| matches!(a, Act::Select(None))),
        "{acts:?}"
    );
}

#[test]
fn ui_shift_arrows_select_a_range_and_delete_removes_it_from_the_back() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let shift = egui::Modifiers::SHIFT;
    let acts = drive(
        &mut st,
        &rows,
        vec![
            vec![key_mod(egui::Key::ArrowDown, shift)],
            Vec::new(),
            vec![key(egui::Key::Delete)],
            Vec::new(),
        ],
    );
    let ops: Vec<&Value> = acts
        .iter()
        .filter_map(|a| match a {
            Act::Ops(v) => Some(v),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        ops,
        [
            &json!({ "op": "delete_surface", "surface": 3 }),
            &json!({ "op": "delete_surface", "surface": 2 }),
        ],
        "{acts:?}"
    );
}

#[test]
fn ui_insert_key_adds_a_surface_after_and_alt_insert_before() {
    let rows = sample_rows();
    let ops_of = |acts: &[Act]| -> Vec<Value> {
        acts.iter()
            .filter_map(|a| match a {
                Act::Ops(v) => Some(v.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    };
    // Insert は前に（OpticStudio と同じ）
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![vec![key(egui::Key::Insert)], Vec::new()],
    );
    assert_eq!(
        ops_of(&acts),
        [json!({ "op": "insert_surface", "at": 2, "surface": {}, "after": false })],
        "{acts:?}"
    );
    // Alt+Insert は後に
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let acts = drive(
        &mut st,
        &rows,
        vec![
            vec![key_mod(egui::Key::Insert, egui::Modifiers::ALT)],
            Vec::new(),
        ],
    );
    assert_eq!(
        ops_of(&acts),
        [json!({ "op": "insert_surface", "at": 3, "surface": {}, "after": true })],
        "{acts:?}"
    );
}

#[test]
fn ui_escape_cancels_editing_without_an_edit() {
    let rows = sample_rows();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::T)),
        ..Default::default()
    };
    let mut frames = vec![vec![egui::Event::Text("9".into())]];
    frames.extend((0..3).map(|_| Vec::new()));
    frames.push(vec![key(egui::Key::Escape)]);
    frames.push(Vec::new());
    let acts = drive(&mut st, &rows, frames);
    assert!(st.edit.is_none(), "Esc で書き換えを閉じる");
    assert!(
        !acts.iter().any(|a| matches!(a, Act::Edit { .. })),
        "{acts:?}"
    );
}

#[test]
fn ui_locked_block_refuses_typing_but_ctrl_l_unlocks() {
    let (rows, blocks) = rows_and_lens();
    let locked: BTreeSet<String> = ["L1".to_string()].into();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::R)),
        sel: Some("L1".into()),
        ..Default::default()
    };
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &locked,
        vec![Vec::new(), vec![egui::Event::Text("5".into())], Vec::new()],
    );
    assert!(
        acts.iter().any(|a| matches!(a, Act::Refused(_))),
        "ロックしたブロックの面は打てない: {acts:?}"
    );
    assert!(st.edit.is_none());
    let acts = drive_with(
        &mut st,
        &rows,
        &blocks,
        &locked,
        vec![
            vec![key_mod(egui::Key::L, egui::Modifiers::COMMAND)],
            Vec::new(),
        ],
    );
    assert!(
        acts.iter()
            .any(|a| matches!(a, Act::Lock(n, false) if n == "L1")),
        "{acts:?}"
    );
}

/// 「ブロック」の見せ方で 1 フレームずつ回す（[`drive_with`]）
fn drive_blocks(st: &mut LensData, frames: Vec<Vec<egui::Event>>) -> Vec<Act> {
    let (rows, blocks) = rows_and_lens();
    let mut pf = LensTable {
        show: Show::Blocks,
        ..Default::default()
    };
    let frames = frames.into_iter().map(|e| (e, &[][..])).collect();
    drive_table(st, &mut pf, &rows, &blocks, &BTreeSet::new(), frames)
}

#[test]
fn ui_enter_on_a_folded_block_opens_it_and_ctrl_enter_folds_it_again() {
    // たたんだ L1 の行（鍵は最後の面 3）で Enter → 開く
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((3, Col::R)),
        ..Default::default()
    };
    drive_blocks(&mut st, vec![vec![key(egui::Key::Enter)], Vec::new()]);
    assert!(st.open.contains("L1"), "Enter で開く");
    // 開いた L1 の中の面で Ctrl+Enter → たたむ（今のセルはたたんだ行へ）
    st.cur = Some((2, Col::R));
    let fold = key_mod(egui::Key::Enter, egui::Modifiers::COMMAND);
    drive_blocks(&mut st, vec![vec![fold], Vec::new()]);
    assert!(!st.open.contains("L1"), "Ctrl+Enter でたたむ");
    assert_eq!(st.cur.map(|x| x.0), Some(3));
}

/// たたんだ行の Delete・Ctrl+D は要素ごと、面の行の Ctrl+D は面の写し
#[test]
fn ui_block_rows_delete_and_duplicate_the_element() {
    let dup = || key_mod(egui::Key::D, egui::Modifiers::COMMAND);
    let at = |j| LensData {
        active: KeyTurn::taken(),
        cur: Some((j, Col::R)),
        ..Default::default()
    };
    let acts = drive_blocks(&mut at(3), vec![vec![dup()], vec![key(egui::Key::Delete)]]);
    assert!(acts.contains(&Act::Duplicate("L1".into())), "{acts:?}");
    assert!(acts.contains(&Act::Remove("L1".into())), "{acts:?}");
    let (rows, blocks) = rows_and_lens();
    let none = BTreeSet::new();
    let acts = drive_with(&mut at(2), &rows, &blocks, &none, vec![vec![dup()]]);
    let op = json!({ "op": "duplicate_surface", "surface": 2 });
    assert!(acts.contains(&Act::Ops(vec![op])), "{acts:?}");
}

/// ロックしたブロックの中には足せないが、前後には足せる
#[test]
fn ui_insert_is_refused_only_inside_a_locked_block() {
    let (rows, blocks) = rows_and_lens();
    let locked: BTreeSet<String> = ["L1".to_string()].into();
    let after = |j| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((j, Col::R)),
            ..Default::default()
        };
        let k = key_mod(egui::Key::Insert, egui::Modifiers::ALT);
        let acts = drive_with(&mut st, &rows, &blocks, &locked, vec![vec![k]]);
        acts.iter().any(|a| matches!(a, Act::Ops(_)))
    };
    assert!(after(1), "L1 の前");
    assert!(!after(2), "L1 の中");
    assert!(after(3), "L1 の後");
}

/// 隠した列は出さず、矢印でも飛ばす。隠した列のセルは曲率半径に移る。見出しつきの貼り付けは隠した列にも入る
#[test]
fn ui_hidden_columns_are_skipped_but_pasted_by_name() {
    let rows = sample_rows();
    let mut pf = LensTable {
        hide: vec!["material".into(), "coating".into(), "r".into()],
        ..Default::default()
    };
    let cols = pf.cols(0);
    assert!(!cols.contains(&Col::Material) && !cols.contains(&Col::Coating));
    assert!(cols.contains(&Col::R), "曲率半径は隠せない");
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::Material)),
        ..Default::default()
    };
    let none = BTreeSet::new();
    let mut go = |st: &mut LensData, e: Vec<egui::Event>| {
        let frames = vec![(Vec::new(), &[][..]), (e, &[][..])];
        drive_table(st, &mut pf, &rows, &[], &none, frames)
    };
    go(&mut st, Vec::new());
    assert_eq!(st.cur, Some((2, Col::R)));
    go(&mut st, vec![key(egui::Key::ArrowRight)]);
    go(&mut st, vec![key(egui::Key::ArrowRight)]);
    assert_eq!(st.cur, Some((2, Col::Semi)));
    let t = format!("{}\t{}\n\t1\nN-BK7\t2\n", tr("Material"), tr("Thickness"));
    let acts = go(&mut st, vec![egui::Event::Paste(t)]);
    let Some(Act::Fields { j: 1, fields }) = acts.first() else {
        panic!("{acts:?}")
    };
    assert_eq!(fields["material"], json!("N-BK7"));
}

/// 覚えた列の幅で出し、境を引かなければ書き換えない
#[test]
fn ui_column_widths_come_from_the_preferences() {
    let rows = sample_rows();
    let widths = |w: Option<f32>| {
        let mut pf = LensTable::default();
        pf.widths.extend(w.map(|w| ("comment".to_string(), w)));
        let was = pf.clone();
        let mut st = LensData::default();
        let frames = (0..4).map(|_| (Vec::new(), &[][..])).collect();
        drive_table(&mut st, &mut pf, &rows, &[], &BTreeSet::new(), frames);
        assert_eq!(pf, was);
    };
    widths(None);
    widths(Some(163.0));
}

/// 長いブロック名で広がった列と、今のセルの面で変わったパラメータの見出しは、利用者の幅として覚えない
#[test]
fn ui_content_does_not_set_column_widths() {
    let (rows, mut blocks) = rows_and_lens();
    blocks[0].name = "A quite long catalog lens name #2".into();
    for show in [Show::Surfaces, Show::Blocks] {
        let mut pf = LensTable {
            show,
            ..Default::default()
        };
        let mut st = LensData::default();
        let frames = (0..6).map(|_| (Vec::new(), &[][..])).collect();
        drive_table(&mut st, &mut pf, &rows, &blocks, &BTreeSet::new(), frames);
        assert!(pf.widths.is_empty(), "{show:?}: {:?}", pf.widths);
    }
    let mut rows = sample_rows();
    rows[2].typ = "EVENASPH".into();
    rows[2].asph = vec![0.0; 8];
    let mut pf = LensTable::default();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((1, Col::R)),
        ..Default::default()
    };
    let mut frames: Vec<(Vec<egui::Event>, &[GlassChoice])> = Vec::new();
    for ev in [
        vec![],
        vec![],
        vec![key(egui::Key::ArrowDown)],
        vec![],
        vec![],
    ] {
        frames.push((ev, &[][..]));
    }
    drive_table(&mut st, &mut pf, &rows, &[], &BTreeSet::new(), frames);
    assert_eq!(st.cur.map(|c| c.0), Some(2));
    assert!(pf.widths.is_empty(), "{:?}", pf.widths);
}

fn glass(n: &str) -> GlassChoice {
    GlassChoice {
        name: n.into(),
        desc: String::new(),
    }
}

#[test]
fn ui_material_list_selects_the_current_glass_after_the_catalog_arrives() {
    // 開いたときはカタログがまだ無い（使っているガラスと鏡だけ）。届いた後も今の値（F2）を選ぶ
    let mut rows = sample_rows();
    rows[1].material = "N-SK16".into();
    rows[2].material = "F2".into();
    let mut st = LensData {
        active: KeyTurn::taken(),
        cur: Some((2, Col::Material)),
        ..Default::default()
    };
    let g = [glass("MGF2"), glass("QUARTZ"), glass("F2"), glass("N-SK16")];
    let mut frames: Vec<(Vec<egui::Event>, &[GlassChoice])> =
        vec![(vec![key(egui::Key::F2)], &[]), (Vec::new(), &[])];
    frames.extend((0..3).map(|_| (Vec::new(), &g[..])));
    let acts = drive_glasses(&mut st, &rows, &[], &BTreeSet::new(), frames);
    assert!(
        acts.iter().any(|a| matches!(a, Act::NeedGlasses)),
        "{acts:?}"
    );
    let e = st.edit.as_ref().expect("書き換え中");
    let m = e.choices.as_ref().unwrap().4.clone();
    assert_eq!(m[e.pick].0, "F2", "{m:?}");
}

/// 膜の列も候補の一覧で選べる（書き換え始めると膜の候補を頼む）。打った名前は前方一致の別の膜に替えずにそのまま、
/// ↓ で選べば候補
#[test]
fn ui_coating_column_offers_choices_but_keeps_typed_names() {
    let rows = sample_rows();
    let c = [glass("AR_V"), glass("BBAR")];
    let run = |frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((1, Col::Coating)),
            ..Default::default()
        };
        let frames = frames.into_iter().map(|e| (e, &c[..])).collect();
        let acts = drive_glasses(&mut st, &rows, &[], &BTreeSet::new(), frames);
        (st, acts)
    };
    let (st, acts) = run(vec![vec![key(egui::Key::F2)], Vec::new(), Vec::new()]);
    assert!(
        acts.iter().any(|a| matches!(a, Act::NeedCoatings)),
        "{acts:?}"
    );
    let e = st.edit.as_ref().expect("書き換え中");
    let m = e.choices.as_ref().unwrap().4.clone();
    assert!(m.iter().any(|x| x.0 == "BBAR"), "{m:?}");
    // 打った「AR」は AR_V に替えない
    let (_, acts) = run(vec![
        vec![egui::Event::Text("AR".into())],
        Vec::new(),
        vec![key(egui::Key::Enter)],
        Vec::new(),
    ]);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 1, col: Col::Coating, value } if value == "AR")),
        "{acts:?}"
    );
    // ↓ で選んだ候補
    let (_, acts) = run(vec![
        vec![egui::Event::Text("AR".into())],
        Vec::new(),
        vec![key(egui::Key::ArrowDown)],
        Vec::new(),
        vec![key(egui::Key::Enter)],
        Vec::new(),
    ]);
    assert!(
        acts.iter().any(|a| matches!(a,
            Act::Edit { j: 1, col: Col::Coating, value } if value == "AR_V" || value == "BBAR")),
        "{acts:?}"
    );
}

/// Alt+↑↓・PageUp/PageDown で今のセルの数を増減する（共通の表と同じ刻み: 0.1、Shift 1、Ctrl 0.01、
/// PageUp/PageDown は 10 倍）。今のセルは動かない
#[test]
fn ui_alt_arrows_and_page_keys_nudge_a_number() {
    let rows = sample_rows();
    let t = |frames: Vec<Vec<egui::Event>>| {
        let mut st = LensData {
            active: KeyTurn::taken(),
            cur: Some((2, Col::T)),
            ..Default::default()
        };
        let acts = drive(&mut st, &rows, frames);
        let v = acts.iter().find_map(|a| match a {
            Act::Edit {
                j: 2,
                col: Col::T,
                value,
            } => value.as_f64(),
            _ => None,
        });
        (v, st.cur)
    };
    let alt = egui::Modifiers::ALT;
    let shift = egui::Modifiers::SHIFT;
    let at = Some((2, Col::T));
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::ArrowUp, alt)]]),
        (Some(3.1), at)
    );
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::ArrowDown, alt | shift)]]),
        (Some(2.0), at)
    );
    assert_eq!(t(vec![vec![key(egui::Key::PageUp)]]), (Some(4.0), at));
    let ctrl = egui::Modifiers::COMMAND;
    assert_eq!(
        t(vec![vec![key_mod(egui::Key::PageDown, ctrl)]]),
        (Some(2.9), at)
    );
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
    let out = fan_out(vec![edit(2), Act::NeedGlasses], 2, &[1, 2, 3], &ro);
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
    );
    let Act::Batch(v) = &out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(v.len(), 3);
    assert_eq!(fan_out(vec![edit(2)], 2, &[2], &ro), vec![edit(2)]);
    assert_eq!(fan_out(vec![edit(5)], 5, &[1, 2], &ro), vec![edit(5)]);
    // まとめるのは 2 つ以上のとき
    assert_eq!(batch(vec![edit(1)]), vec![edit(1)]);
    assert_eq!(
        batch(vec![Act::Refused("x".into()), edit(1), edit(2)]),
        vec![Act::Batch(vec![edit(1), edit(2)]), Act::Refused("x".into())]
    );
}
