//! ソルブ・ピックアップつきのコピーと貼り付けの試験（[`super`]）

use super::*;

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

fn paste_all(rows: &[Row], at: &[usize], ci: usize, text: &str) -> Vec<Act> {
    let all: Vec<usize> = (0..rows.len()).collect();
    let cols = Col::all(0);
    let p = Paste {
        rows,
        targets: at,
        all: &all,
        cols: &cols,
        all_cols: &cols,
        ci,
        ro: &|_, _| None,
        derived: &|_, _, _| false,
    };
    p.acts(text)
}

/// 表全体は、ソルブのある列の分だけ右にソルブの列が付き、貼り戻しても何も変わらない。ソルブの字を変えると置き直し、
/// 空にすると外して値を書く。読めない字は一覧に出し、そのセルは変えない
#[test]
fn the_whole_table_carries_its_solves() {
    let rows = linked_rows();
    let all = [0, 1, 2, 3, 4];
    let cols = Col::all(0);
    let t = copy_text(&rows, &all, &cols, true);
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
    let go = |t: &str| paste_all(&rows, &[0], 0, t);
    assert_eq!(go(&t), []);
    // ソルブで決まる値だけが違っても、書かず、断らない
    let mut other = rows.clone();
    other[3].t = 77.0;
    assert_eq!(go(&copy_text(&other, &all, &cols, true)), []);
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
    let copy = || copy_text(&rows, &[3], &[Col::R, Col::T], false);
    let t = copy();
    assert_eq!(t, "23\t4");
    let acts = paste_all(&rows, &[2], ci, &format!("{t}\r\n"));
    let [Act::Paste { ops, then }] = acts.as_slice() else {
        panic!("{acts:?}")
    };
    assert_eq!((ops.len(), then.len()), (2, 0), "{acts:?}");
    assert_eq!(ops[0]["what"], "c");
    // 自分を参照することになる面には置けない
    let acts = paste_all(&rows, &[1], ci, &t);
    assert!(
        matches!(acts.as_slice(), [Act::Paste { ops, .. }, Act::Refused(_)] if ops.len() == 1),
        "{acts:?}"
    );
    let plain = |acts: Vec<Act>| matches!(acts.as_slice(), [Act::Fields { .. }]);
    assert!(plain(paste_all(&rows, &[2], ci + 4, &t)));
    assert!(plain(paste_all(&rows, &[2], ci, "23\t5")));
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
        all: &all,
        cols: &cols,
        all_cols: &cols,
        ci: 0,
        ro: &|_, _| None,
        derived: &|_, _, _| false,
    };
    // 面 0・1・2（3 と 4 は書かない）
    let text = format!("{}\n20\t0\t\n21\t0\t\n\t\t\t\t\t\n", head.join("\t"));
    let acts = p.acts(&text);
    let [Act::Paste { ops, then }] = &acts[..] else {
        panic!("{acts:?}")
    };
    assert_eq!(ops.len(), 3, "{ops:?}");
    let want = json!({"r": 0.0, "k": -1.5, "cx": 0.0});
    let fields = want.as_object().unwrap().clone();
    assert_eq!(then, &[Act::Fields { j: 2, fields }]);
}
