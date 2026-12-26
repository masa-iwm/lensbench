//! 差し替え探索の表・文書から選べる物・結果の行を文書に入れる操作

use lensbench_design::swap::SwapResult;
use lensbench_docedit::elem::{prelude::*, Block, ElemKind};
use lensbench_gui_base::sheet::{copy_all, round_trip_check};
use lensbench_gui_model::run_set::swap::doc::{doc_project, gap_names};
use lensbench_gui_model::run_set::swap::sheets::{columns, SlotSheet, StartSheet, VarSheet};
use lensbench_gui_model::run_set::swap::{insert_row_ops, SlotRow, Start, SwapSet, VarRow};
use serde_json::{json, Value};

/// 差し替え探索の 1 組（足りない鍵は既定で埋める）
fn swap_row(mut v: Value) -> SwapResult {
    for (k, d) in [
        ("i", json!(0)),
        ("stop", json!("")),
        ("iterations", json!(0)),
    ] {
        v[k] = d;
    }
    serde_json::from_value(v).unwrap()
}

/// 要素の並び blocks の文書
fn test_doc(aperture: Value, blocks: Vec<Value>) -> lensbench_project::Project {
    let v = json!({
        "name": "Catalog lens system",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": aperture,
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": blocks,
    });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    lensbench_docedit::doc_open::open(&v, &root).unwrap()
}

fn cat(v: &str, q: &str) -> Block {
    Block::new_catalog(v, q)
}

#[test]
fn spec_terms_starts_states() {
    let v = json!({
        "slots": [], "vars": ["d1.t=0:"], "merit": "spot", "reference": "centroid",
        "rings": 3, "iters": 30, "max_count": 100000,
        "terms": [{"type": "paraxial", "q": "efl", "min": 351.0}],
        "starts": [{"d1.t": 10.0, "d2.t": 5.0}, {"d1.t": 20.0}],
        "states": ["wide", "tele"], "state_vars": ["G2.shift"],
        "clear_aperture": true, "jac": "auto",
    });
    let mut p = SwapSet::default();
    p.set_spec(&v).unwrap();
    assert_eq!(p.starts.len(), 2);
    assert_eq!(p.starts[0]["d2.t"], 5.0);
    assert_eq!(p.state_vars[0].name, "G2.shift");
    // 既定と同じ値（merit・reference・rings・iters・max_count）は書かない
    let mut w = v.clone();
    for k in ["merit", "reference", "rings", "iters", "max_count"] {
        w.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(p.spec().unwrap(), w);
    // 出発点の表の列: 変数、状態ごとの変数、どちらでもない名前（d2.t は変数でない）
    assert_eq!(
        columns(&p),
        [
            ("d1.t".into(), true),
            ("G2.shift".into(), true),
            ("d2.t".into(), false)
        ]
    );
    // 状態を選ばなければ state_vars は送らず、表の列にも出さない
    p.states.clear();
    assert!(p.spec().unwrap().get("state_vars").is_none());
    assert!(!columns(&p).iter().any(|c| c.0 == "G2.shift"));
    // 範囲つき・オブジェクトの形の状態ごとの変数も読む
    p.set_spec(&json!({"states": ["a"], "state_vars": [{"name": "G2.shift", "min": -1}]}))
        .unwrap();
    assert_eq!(
        (p.state_vars[0].lo.as_str(), p.state_vars[0].hi.as_str()),
        ("-1", "")
    );
    assert_eq!(p.spec().unwrap()["state_vars"], json!(["G2.shift=-1:"]));
    // 出発点の値が数でなければ読めない
    assert!(p.set_spec(&json!({"starts": [{"d1.t": "x"}]})).is_err());
}

/// 前の絞り（間隔 5）と要素 picks（id・後の空気 5）の文書
fn elems_doc(picks: &[(&str, Block)]) -> lensbench_project::Project {
    let mut blocks = vec![
        json!({"type": "stop", "semi": 2.5}),
        json!({"type": "air", "t": 5.0}),
    ];
    for (id, p) in picks {
        blocks.push(p.block(id));
        blocks.push(json!({"type": "air", "t": 5.0}));
    }
    test_doc(json!({"type": "epd", "value": 5.0}), blocks)
}

/// 行 row を文書の操作で入れた文書
fn put_row(
    t: &lensbench_project::Project,
    row: &SwapResult,
) -> Result<lensbench_project::Project, String> {
    insert_row_ops(t, row, None)
        .expect("the document has ids to point at")
        .and_then(|ops| lensbench_project::doc_ops::apply(t, &ops))
}

/// 文書の行 k の要素と後の空気
fn elem_at(q: &lensbench_project::Project, k: usize) -> (Block, Option<f64>) {
    let rows = lensbench_docedit::doc_view::DocView::build(q, None, &Default::default());
    let id = &rows.ids()[k];
    (
        lensbench_docedit::doc_edit::pick_in(q, id).unwrap(),
        rows.air(k),
    )
}

#[test]
fn combo_ids_and_insert() {
    let c = elems_doc(&[
        ("PCX-100", cat("LB", "PCX-100")),
        ("ACH-45", cat("LB", "ACH-45")),
    ]);
    let (p, cands) = doc_project(&c);
    let airs: Vec<&str> = p["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["type"] == "air")
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(airs, ["d0", "PCX-100_air", "ACH-45_air"]);
    let names = [("d1", "PCX-100_air"), ("d2", "ACH-45_air")];
    let want = names.map(|(a, b)| (a.to_string(), b.to_string()));
    assert_eq!(
        gap_names(&c)
            .into_iter()
            .filter(|g| g.0 != "d0")
            .collect::<Vec<_>>(),
        want
    );
    assert_eq!(cands.blocks.len(), 2);
    assert_eq!(cands.gaps.last().unwrap().0, "ACH-45_air");
    let row = swap_row(json!({
        "lenses": [{"block": "ACH-45", "vendor": "LB", "part": "BCX-50", "reversed": true}],
        "vars": [{"name": "PCX-100_air.t", "param": "", "x": 7.5}, {"name": "ACH-45_air.t", "param": "", "x": 40.0}],
    }));
    let d = put_row(&c, &row).unwrap();
    let (b, air) = elem_at(&d, 1);
    assert_eq!(b.part_no(), "BCX-50");
    assert!(b.reversed());
    assert_eq!(air, Some(40.0));
    assert_eq!(elem_at(&d, 0).1, Some(7.5));
    // 入れられない変数なら入れない
    let bad =
        swap_row(json!({"lenses": [], "vars": [{"name": "G2.shift", "param": "", "x": 1.0}]}));
    assert!(put_row(&c, &bad).is_err());
    // .zmx の玉・ユーザーカタログの項目からの差し替えは、前のファイルを持ち越さずカタログの玉のブロックに
    let mut z = Block::new_zmx_lens("a.zmx", 2);
    z.set_stop_front(true);
    z.set_decenter([0.5, 0.0]);
    z.set_tilt([1.0, 0.0, 0.0]);
    z.set_on(false);
    z.set_off_air(true);
    let mut c = elems_doc(&[("Z1", z), ("ACH-45", cat("LB", "ACH-45"))]);
    let mut v = serde_json::to_value(&c).unwrap();
    v["blocks"][3]["t"] = json!(3.0);
    c = serde_json::from_value(v).unwrap();
    let row = swap_row(json!({
        "lenses": [{"block": "Z1", "vendor": "LB", "part": "BCX-50", "reversed": false}],
        "vars": [],
    }));
    let d = put_row(&c, &row).unwrap();
    let (p, air) = elem_at(&d, 0);
    assert_eq!(
        (p.kind(), p.user_file(), air),
        (ElemKind::Catalog, "", Some(3.0))
    );
    assert!(p.stop_front());
    assert_eq!((p.decenter(), p.tilt()), ([0.5, 0.0], [1.0, 0.0, 0.0]));
    assert!(!p.on() && p.off_air());
    let b = p.block("x");
    assert_eq!(
        b["source"],
        json!({"catalog": {"vendor": "LB", "part": "BCX-50"}})
    );
}

#[test]
fn combo_stop_element_counts() {
    // 要素の絞りがあっても 間隔は前の要素の名前で、最後は像面の前
    let ids = ["PCX-100", "S1", "ACH-45"];
    let c = elems_doc(&[
        (ids[0], cat("LB", "PCX-100")),
        (ids[1], Block::new(ElemKind::Stop)),
        (ids[2], cat("LB", "ACH-45")),
    ]);
    let (p, cands) = doc_project(&c);
    let bs = p["blocks"].as_array().unwrap();
    for k in 1..=3 {
        assert_eq!(bs[2 + 2 * k - 1]["type"], "air");
        assert_eq!(
            bs[2 + 2 * k - 1]["id"],
            json!(format!("{}_air", ids[k - 1]))
        );
        assert_eq!(bs[2 + 2 * k - 2]["id"], json!(ids[k - 1]));
    }
    let last = cands.gaps.last().unwrap();
    assert_eq!(last.0, "ACH-45_air");
    assert!(last.1.contains(ids[2]), "{}", last.1);
    let row =
        swap_row(json!({"lenses": [], "vars": [{"name": "S1_air.t", "param": "", "x": 4.0}]}));
    let d = put_row(&c, &row).unwrap();
    assert_eq!(elem_at(&d, 1).1, Some(4.0));
}

#[test]
fn insert_into_group() {
    // 群の中の玉の差し替えも入る（文書の操作でも入れ子の玉を探す）
    let c = elems_doc(&[
        ("PCX-100", cat("LB", "PCX-100")),
        ("ACH-45", cat("LB", "ACH-45")),
        ("PCX-50", cat("LB", "PCX-50")),
    ]);
    let mut v = serde_json::to_value(&c).unwrap();
    let bl = v["blocks"].as_array().unwrap().clone();
    v["blocks"] = json!([bl[0], bl[1], bl[2], bl[3],
        {"type": "group", "id": "G1", "blocks": [bl[4], bl[5], bl[6]]}, bl[7]]);
    let c: lensbench_project::Project = serde_json::from_value(v).unwrap();
    let row = swap_row(json!({
        "lenses": [{"block": "ACH-45", "vendor": "LB", "part": "BCX-50", "reversed": true}],
        "vars": [],
    }));
    let d = put_row(&c, &row).unwrap();
    assert_eq!(elem_at(&d, 1).0.part_no(), "BCX-50");
}

#[test]
fn swap_var_sheet_round_trip() {
    let mut vars = vec![VarRow {
        name: "air1.t".into(),
        lo: "0".into(),
        hi: "12.5".into(),
    }];
    lensbench_gui_base::sheet::round_trip_check(&VarSheet {
        vars: &mut vars,
        sys: &Default::default(),
        names: Vec::new(),
        lo0: "0",
    })
    .unwrap();
}

/// 玉の候補の表まるごとを見出しつきで写して貼り戻すと何も書かない
#[test]
fn slot_sheet_round_trip() {
    let mut slots = vec![SlotRow {
        block: "L1".into(),
        vendor: "Edmund".into(),
        efl: ["10".into(), "50.5".into()],
        flip: true,
        ..Default::default()
    }];
    let blocks = vec![("L1".to_string(), "L1".to_string())];
    let sh = SlotSheet {
        slots: &mut slots,
        blocks: &blocks,
    };
    let t = copy_all(&sh);
    assert!(t.contains("50.5\t"), "{t}");
    round_trip_check(&sh).unwrap();
}

/// 出発点の表まるごとを見出しつきで写して貼り戻すと何も書かない（⚠ の付いた列も名前で合う、数は全桁）
#[test]
fn start_sheet_round_trip() {
    let mut rows = vec![Start::from([("a.t".to_string(), 1.0 / 3.0)]), Start::new()];
    let base = vec![("a.t".to_string(), 2.0)];
    let sh = StartSheet {
        rows: &mut rows,
        cols: vec![("a.t".into(), true), ("b.t".into(), false)],
        base: &base,
    };
    let t = copy_all(&sh);
    assert!(t.starts_with("a.t\tb.t\n"), "{t}");
    assert!(t.contains(&format!("{}", 1.0 / 3.0)), "全桁: {t}");
    round_trip_check(&sh).unwrap();
}
