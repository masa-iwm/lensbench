//! レンズデータの表のコピーと貼り付けの試験

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::links::Clip;
use lensbench_gui_base::table_io;
use lensbench_gui_model::lens_data::*;
use serde_json::{json, Map};

/// [`Paste::acts`]
#[allow(clippy::too_many_arguments)]
fn paste_acts(
    rows: &[Row],
    targets: &[usize],
    cols: &[Col],
    all_cols: &[Col],
    ci: usize,
    text: &str,
    ro: &dyn Fn(usize, Col) -> Option<String>,
) -> Vec<Act> {
    let p = Paste {
        rows,
        targets,
        ranged: true,
        folded: &|_| false,
        cols,
        all_cols,
        ci,
        ro,
        clip: None,
        derived: &|_, _, _| false,
        bare: &|_| false,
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
    let t = copy_text(&rows, &[1, 2], &cols, false).0;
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
    let acts = paste_acts(&rows, &[1, 2], &cols, &cols, 3, "7", &ro);
    assert_eq!(acts.len(), 2);
    // 範囲を選んでいなければ、今のセルだけ（下の行には書かない）
    let one = Paste {
        rows: &rows,
        targets: &[1, 2],
        ranged: false,
        folded: &|_| false,
        cols: &cols,
        all_cols: &cols,
        ci: 3,
        clip: None,
        ro: &ro,
        derived: &|_, _, _| false,
        bare: &|_| false,
    };
    let acts = one.acts("7");
    assert!(matches!(&acts[..], [Act::Fields { j: 1, .. }]), "{acts:?}");
    // 種類を変えてからパラメータ（EVENASPH の r⁴）
    let acts = paste_acts(
        &rows,
        &[1],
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
        paste_acts(&rows, &[1], &cols, &cols, 3, "7", &no)[0],
        Act::Refused(_)
    ));
    // 全部の面を見出しつきで写して貼り戻すと何も変えない。列の並びを変えて一部の列だけ貼ると、名前の列に書く
    let t = copy_text(&rows, &all, &cols, true).0;
    assert!(t.starts_with(&format!("{}\t", tr("Type"))), "{t}");
    assert!(paste_acts(&rows, &all, &cols, &cols, 0, &t, &ro).is_empty());
    // 見出しつきは今のセル（行 2）に依らず最初の面から当てる
    let edited = format!(
        "{}\t{}\n10\t\n5\t50\n40\t-60\n0\t\n",
        tr("Thickness"),
        tr("Radius")
    );
    let acts = paste_acts(&rows, &[2], &cols, &cols, 0, &edited, &ro);
    assert_eq!(acts.len(), 1, "{acts:?}");
    let Act::Fields { j: 2, fields } = &acts[0] else {
        panic!("{acts:?}")
    };
    assert_eq!(
        (fields.len(), &fields["r"]),
        (1, &json!(-60.0)),
        "{fields:?}"
    );
}

/// ソルブ・ピックアップのある 5 面の表
fn linked_rows() -> Vec<Row> {
    let mut rows: Vec<Row> = (0..5)
        .map(|j| Row {
            typ: "STANDARD".into(),
            r: 20.0 + j as f64,
            t: 1.0 + j as f64,
            semi: 5.0,
            ..Default::default()
        })
        .collect();
    let link = |w: &str, t: &str| (w.to_string(), t.to_string());
    rows[3].links = vec![
        link("c", "pickup 1 scale=-1"),
        link("t", "marginal_height 0"),
    ];
    rows
}

fn paste_all(rows: &[Row], at: &[usize], ci: usize, text: &str, clip: Option<&Clip>) -> Vec<Act> {
    let cols = Col::all(0);
    let p = Paste {
        rows,
        targets: at,
        ranged: false,
        folded: &|_| false,
        cols: &cols,
        all_cols: &cols,
        ci,
        ro: &|_, _| None,
        clip,
        derived: &|_, _, _| false,
        bare: &|_| false,
    };
    p.acts(text)
}

/// 表計算を通って桁が丸まっただけの値は、見出しつきでも行の並びでも書かない（変えられないセルなら断りも出さない）。
/// 見せる桁の中で変えた値と、1 つだけ貼る値は書く
#[test]
fn values_rounded_by_a_spreadsheet_are_not_pasted() {
    let mut rows = linked_rows();
    rows[1].r = 23.6123456789012;
    rows[1].k = -1.23456789e-7;
    let cols = Col::all(0);
    let rounded = |t: &str| {
        let t = t.replace("23.6123456789012", "23.61234568");
        let small = lensbench_gui_base::text::edit_num(-1.23456789e-7);
        assert!(t.contains("23.61234568") && t.contains(&small), "{t}");
        t.replace(&small, "-1.23457E-07")
    };
    let all: Vec<usize> = (0..rows.len()).collect();
    let whole = rounded(&copy_text(&rows, &all, &cols, true).0);
    assert_eq!(paste_all(&rows, &all, 0, &whole, None), []);
    let line = rounded(&copy_text(&rows, &[1], &cols, false).0);
    assert_eq!(paste_all(&rows, &[1], 0, &line, None), []);
    let fixed = |_: usize, _: Col| Some("fixed".to_string());
    assert_eq!(paste_acts(&rows, &[1], &cols, &cols, 0, &line, &fixed), []);
    let fields = |a: Vec<Act>| match &a[..] {
        [Act::Fields { j: 1, fields }] => serde_json::to_value(fields).unwrap(),
        a => panic!("{a:?}"),
    };
    let edited = whole.replace("23.61234568", "23.6123");
    assert_eq!(
        fields(paste_all(&rows, &all, 0, &edited, None)),
        json!({"r": 23.6123})
    );
    let r = cols.iter().position(|c| *c == Col::R).unwrap();
    let one = paste_all(&rows, &[1], r, "23.61234568", None);
    assert_eq!(fields(one), json!({"r": 23.61234568}));
    // ソルブを空にして外したセルには、丸まった値でなく今の全桁の値を書く
    rows[3].t = 4.12345678901234;
    let (th, st) = (tr("Thickness"), link_name(Col::T));
    let off = format!("{th}\t{st}\n1\t\n2\t\n3\t\n4.123456789\t\n5\t");
    let acts = paste_all(&rows, &all, 0, &off, None);
    let [Act::Paste { ops, then }] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert_eq!(ops[0]["op"], "remove_solve");
    let whole = Map::from_iter([("t".to_string(), json!(4.12345678901234))]);
    assert_eq!(
        then,
        &[Act::Fields {
            j: 3,
            fields: whole
        }]
    );
}

/// 表全体は、ソルブのある列の分だけ右にソルブの列が付き、貼り戻しても何も変わらない。ソルブの字を変えると置き直し、
/// 空にすると外して値を書く。読めない字は一覧に出し、そのセルは変えない
#[test]
fn the_whole_table_carries_its_solves() {
    let rows = linked_rows();
    let all = [0, 1, 2, 3, 4];
    let cols = Col::all(0);
    let (t, clip) = copy_text(&rows, &all, &cols, true);
    // 見出しつきの字はソルブの列を持つので、覚えるものは無い
    assert_eq!(clip, None);
    let (sr, st) = (
        trf("{} solve", &[&tr("Radius")]),
        trf("{} solve", &[&tr("Thickness")]),
    );
    let head: Vec<&str> = t.lines().next().unwrap().split('\t').collect();
    assert_eq!(head[cols.len()..], [sr.as_str(), st.as_str()]);
    let line = t.lines().nth(4).unwrap();
    assert!(
        line.ends_with("\tpickup 1 scale=-1\tmarginal_height 0"),
        "{line}"
    );
    let go = |t: &str| paste_all(&rows, &[0], 0, t, None);
    assert_eq!(go(&t), []);
    // ソルブで決まる値だけが違っても、書かず、断らない
    let mut other = rows.clone();
    other[3].t = 77.0;
    assert_eq!(go(&copy_text(&other, &all, &cols, true).0), []);
    // CSV も同じ
    let csv = table_io::csv_to_tsv(&csv_text(&other, &cols));
    assert_eq!(go(&csv), []);

    let th = tr("Thickness");
    // 面 1 に足し、面 3 は外して値を書く（今と同じ値でも）
    let acts = go(&format!("{th}\t{st}\n1\t\n9\tedge 2\n3\t\n4\t\n5\t"));
    let [Act::Paste { ops, then }] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert_eq!(
        ops,
        &[
            json!({"op": "remove_solve", "surface": 3, "what": "t"}),
            json!({"op": "add_solve", "surface": 1, "kind": "edge", "value": 2.0, "param": 0.0}),
        ]
    );
    let t4 = Map::from_iter([("t".to_string(), json!(4.0))]);
    assert_eq!(then, &[Act::Fields { j: 3, fields: t4 }]);
    // 値の列が無ければ、外したセルは今の値のまま
    let r = tr("Radius");
    let acts = go(&format!("{r}\t{st}\n20\t\n21\t\n22\t\n23\t\n24\t"));
    let [Act::Paste { then, .. }] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert_eq!(then.len(), 1, "{then:?}");
    // 読めない字: その面の値も変えず、ほかの面は変える
    let acts = go(&format!("{th}\t{st}\n1\t\n2\t\n9\t\n8\tfoo\n5\t"));
    let [Act::Fields { j: 2, .. }, Act::Refused(why)] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert!(why.contains("foo"), "{why}");
    // ソルブの列が無ければソルブは変えず、ソルブで決まるセルは飛ばす
    let acts = go(&format!("{r}\t{th}\n20\t1\n21\t2\n22\t9\n9\t9\n24\t5"));
    assert!(
        matches!(acts.as_slice(), [Act::Fields { j: 2, .. }]),
        "{acts:?}"
    );
}

/// 一部の行のコピーは数値だけを書き、同じ字を貼れば同じ列にはソルブも付く。列がずれれば・字が違えば数値だけ
#[test]
fn copied_rows_keep_their_solves_inside_the_app() {
    let rows = linked_rows();
    let ci = Col::all(0).iter().position(|c| *c == Col::R).unwrap();
    let (t, clip) = copy_text(&rows, &[3], &[Col::R, Col::T], false);
    assert_eq!(t, "23\t4");
    let acts = paste_all(&rows, &[2], ci, &format!("{t}\r\n"), clip.as_ref());
    let [Act::Paste { ops, then }] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert_eq!((ops.len(), then.len()), (2, 0), "{acts:?}");
    assert_eq!(ops[0]["what"], "c");
    // 自分を参照することになる面には置けない
    let acts = paste_all(&rows, &[1], ci, &t, clip.as_ref());
    assert!(
        matches!(acts.as_slice(), [Act::Paste { ops, .. }, Act::Refused(_)] if ops.len() == 1),
        "{acts:?}"
    );
    let plain = |acts: Vec<Act>| matches!(acts.as_slice(), [Act::Fields { .. }]);
    assert!(plain(paste_all(&rows, &[2], ci + 4, &t, clip.as_ref())));
    assert!(plain(paste_all(&rows, &[2], ci, "23\t5", clip.as_ref())));
    // 覚えたものを渡さなければ数値だけ（別のアプリから）
    assert!(plain(paste_all(&rows, &[2], ci, &t, None)));
}

/// 外したセルの空は、平面・円筒（トロイダルの回転半径の無限大）ならその値。ほかの列の空は今の値のまま
#[test]
fn an_empty_cell_of_a_cleared_pickup_means_flat_where_it_can() {
    let mut rows = linked_rows();
    rows[2].typ = "TOROIDAL".into();
    rows[2].cx = 0.1;
    rows[2].links = vec![
        ("p1".into(), "pickup 1".into()),
        ("c".into(), "pickup 1".into()),
        ("k".into(), "pickup 1".into()),
    ];
    rows[2].k = -1.5;
    let cols = Col::all(1);
    let all = [0, 1, 2, 3, 4];
    let names = [Col::R, Col::Conic, Col::Par(1)];
    let mut head: Vec<String> = names.iter().map(|c| c.header(None)).collect();
    head.extend(names.iter().map(|c| link_name(*c)));
    let p = Paste {
        rows: &rows,
        targets: &all,
        ranged: false,
        folded: &|_| false,
        cols: &cols,
        all_cols: &cols,
        ci: 0,
        ro: &|_, _| None,
        clip: None,
        derived: &|_, _, _| false,
        bare: &|_| false,
    };
    let text = format!(
        "{}\n20\t0\t\n21\t0\t\n\t\t\t\t\t\n23\t0\t\n24\t0\t\n",
        head.join("\t")
    );
    let acts = p.acts(&text);
    let [Act::Paste { ops, then }] = &acts[..] else {
        panic!("{acts:?}")
    };
    assert_eq!(ops.len(), 3, "{ops:?}");
    let want = json!({"r": 0.0, "k": -1.5, "cx": 0.0});
    let fields = want.as_object().unwrap().clone();
    assert_eq!(then, &[Act::Fields { j: 2, fields }]);
}

/// XY 多項式の項のピックアップも、見出しつきの字で運ぶ。X の向きの半径の空は平ら。項の列を持たない面に書いたものは一覧に出す
#[test]
fn the_whole_table_carries_the_pickups_of_xy_terms() {
    let mut rows = linked_rows();
    rows[2].set_type("BICONICXY").unwrap();
    rows[2].set("bic_free", &json!(true));
    rows[2].set("bic_cx", &json!(0.0));
    rows[2].set("xy_coef", &json!([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2e-4]));
    let pick = |w: &str| (w.to_string(), "pickup 1".to_string());
    rows[2].links = vec![pick("p1"), pick("x2y1")];
    let cols = Col::all(17);
    let all = [0, 1, 2, 3, 4];
    let go = |rows: &[Row], t: &str| paste_acts(rows, &all, &cols, &cols, 0, t, &|_, _| None);
    let (t, _) = copy_text(&rows, &all, &cols, true);
    assert_eq!(go(&rows, &t), []);

    // 項のピックアップの無い表に貼ると付く
    let mut bare = rows.clone();
    bare[2].links = vec![pick("p1")];
    let acts = go(&bare, &t);
    let [Act::Paste { ops, .. }] = &acts[..] else {
        panic!("{acts:?}")
    };
    assert_eq!((ops.len(), &ops[0]["what"]), (1, &json!("x2y1")), "{ops:?}");
    // 外すと、項は今の値のまま、X の向きは平らのまま
    let (off, _) = copy_text(&bare, &all, &cols, true);
    let off = off.replace("pickup 1\t", "\t").replace("pickup 1\n", "\n");
    let acts = go(&bare, &off);
    let [Act::Paste { ops, then }] = &acts[..] else {
        panic!("{acts:?}")
    };
    assert!(ops.iter().any(|o| o["what"] == "p1"), "{ops:?}");
    let flat =
        |a: &Act| matches!(a, Act::Fields { j: 2, fields } if fields["bic_cx"] == json!(0.0));
    assert!(then.iter().any(flat), "{then:?}");
    // 標準の面には項の列が無い
    let mut plain = rows.clone();
    plain[2] = linked_rows()[2].clone();
    plain[4] = rows[2].clone();
    assert!(matches!(go(&plain, &t).last(), Some(Act::Refused(_))));
}

/// 見出しつきの字は全部の面の表のときだけ当てる。たたんだブロックの中の面にも入り、たたんだ行にかかる行の並びは断る（どちらも
/// 直す前は見えている行に上から当て、ほかの面に黙って入った）
#[test]
fn values_never_land_on_another_surface() {
    // 面 1〜2 をたたんだ玉（行は 0・2・3）
    let mut rows = linked_rows();
    rows.truncate(4);
    rows[3].links.clear();
    let cols = [Col::R, Col::T];
    let go = |ci: usize, targets: &[usize], text: &str| {
        let p = Paste {
            rows: &rows,
            targets,
            ranged: targets.len() > 1,
            folded: &|j| j == 2,
            cols: &cols,
            all_cols: &cols,
            ci,
            ro: &|_, _| None,
            clip: None,
            derived: &|_, _, _| false,
            bare: &|_| false,
        };
        p.acts(text)
    };
    let refused = |v: &[Act]| matches!(v, [Act::Refused(_)]);
    let whole = copy_text(&rows, &[0, 1, 2, 3], &cols, true).0;
    assert_eq!(go(0, &[2], &whole), []);
    let acts = go(0, &[2], &whole.replace("\n21\t", "\n77\t"));
    let fields = Map::from_iter([("r".to_string(), json!(77.0))]);
    assert_eq!(acts, [Act::Fields { j: 1, fields }]);
    // 行の足りない・多い表（空の行が続くだけなら当てる）
    for part in [&[1usize, 2][..], &[0, 3], &[0, 1, 2, 3, 3]] {
        let t = copy_text(&rows, part, &cols, true).0;
        assert!(refused(&go(0, &[0, 2, 3], &t)), "{t}");
    }
    assert_eq!(go(0, &[2], &format!("{whole}\n\t\n\t\n")), []);
    // 見出しの無い字
    assert!(refused(&go(0, &[2, 3], "21\t2\n22\t3")));
    assert!(refused(&go(0, &[0, 2, 3], "7\n8")));
    assert!(refused(&go(0, &[2], "7\t8")));
    assert!(refused(&go(0, &[2], "7")));
    assert!(matches!(go(1, &[2], "7")[..], [Act::Fields { j: 2, .. }]));
    assert_eq!(go(0, &[0, 2, 3], "7").len(), 1);
}

/// 行の全部の写しは、今のセルの列に依らず最初の列から当てる（直す前は列がずれ、厚みがクリア半径などに入った）
#[test]
fn a_copied_row_stays_in_its_columns() {
    let mut rows = linked_rows();
    rows[3].links.clear();
    rows[4].r = f64::INFINITY;
    let cols = Col::all(0);
    let ci = cols.iter().position(|c| *c == Col::T).unwrap();
    let row = copy_text(&rows, &[3], &cols, false).0;
    let acts = paste_all(&rows, &[1], ci, &row, None);
    let fields = Map::from_iter([("r".into(), json!(23.0)), ("t".into(), json!(4.0))]);
    assert_eq!(acts, [Act::Fields { j: 1, fields }]);
    // 平面のセル 1 つは、空でなく無限大の字
    assert_eq!(copy_text(&rows, &[4], &[Col::R], false).0, "Infinity");
}

/// 1 列だけを見出しつきで写しても、貼り戻せる（直す前は列の名前が物体面のコメントに入り、ほかは 1 行ずれた）。終わりの
/// 空の行は数え、名前 1 つだけの字は値
#[test]
fn one_column_with_its_name_comes_back() {
    let mut rows = linked_rows();
    rows[2].comment = "stop side".into();
    let all = [0, 1, 2, 3, 4];
    for c in [Col::Comment, Col::Material, Col::Conic, Col::Semi] {
        let t = copy_text(&rows, &all, &[c], true).0;
        for end in ["", "\n", "\r\n"] {
            assert_eq!(paste_all(&rows, &[3], 1, &format!("{t}{end}"), None), []);
        }
    }
    let name = tr("Comment");
    let acts = paste_all(&rows, &[3], 1, &format!("{name}\n\n\nfront\n\n\n"), None);
    let fields = Map::from_iter([("comment".to_string(), json!("front"))]);
    assert_eq!(acts, [Act::Fields { j: 2, fields }]);
    let acts = paste_all(&rows, &[3], 1, &format!("{name}\r\n"), None);
    let fields = Map::from_iter([("comment".to_string(), json!(name))]);
    assert_eq!(acts, [Act::Fields { j: 3, fields }]);
    let acts = paste_all(&rows, &[3], 1, &format!("{name}\na\nb"), None);
    assert!(matches!(acts[..], [Act::Refused(_)]), "{acts:?}");
    // 表計算で最後の行を消した字（終わりの改行は行の終わり）: 像面を空と見ない
    let acts = paste_all(
        &rows,
        &[3],
        1,
        &format!("{name}\r\na\r\nb\r\nc\r\nd\r\n"),
        None,
    );
    assert!(matches!(acts[..], [Act::Refused(_)]), "{acts:?}");
}

/// CSV の頭の列は面の番号。曲率から戻した半径の端数は書かず、読み戻しても・同じ字で決めても何も変わらない
#[test]
fn the_csv_numbers_the_surfaces_and_writes_clean_radii() {
    let mut rows = linked_rows();
    rows[1].r = 1.0 / (1.0 / 62.75) - 6.4e-14;
    assert_ne!(rows[1].r, 62.75);
    let cols = [Col::R, Col::T];
    let csv = csv_text(&rows, &cols);
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[0]
        .trim_start_matches('\u{feff}')
        .starts_with(tr("Surface")));
    assert!(lines[2].starts_with("1,62.75,"), "{}", lines[2]);
    assert_eq!(
        paste_all(&rows, &[0], 0, &table_io::csv_to_tsv(&csv), None),
        []
    );
    assert_eq!(commit_act(&rows[1], 1, Col::R, "62.75"), None);
}
