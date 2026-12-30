//! プロジェクトの差を文書の操作に訳す（`doc_ops::diff`）: 当てると後のプロジェクトになり、項目の変更は細かい操作になる

use lensbench_project::doc_ops::{apply, changes, diff, DocOp};
use lensbench_project::Project;
use serde_json::{json, Value};

fn read(v: &Value) -> Project {
    serde_json::from_value(v.clone()).unwrap()
}

fn doc() -> Value {
    json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0], [0, 1]]},
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 20, "t": 3, "medium": "N-BK7"}, {"radius": -20}]}},
            {"type": "air", "t": 4},
            {"type": "group", "id": "G", "blocks": [
                {"type": "lens", "id": "L2", "source": {"surfaces": [{"radius": 30, "t": 2, "medium": "N-BK7"}, {"radius": -30}]}},
                {"type": "air", "t": 3}]},
            {"type": "air", "t": 20}
        ],
        "states": [{"name": "near", "set": {"L1": {"decenter": [0.1, 0]}}}]
    })
}

/// a → b の操作を当てると b になる（操作の列を返す）。当てて確かめない差（`changes`、段の名前用）も同じ操作
fn round(a: &Value, b: &Value) -> Vec<DocOp> {
    let (pa, pb) = (read(a), read(b));
    let ops = diff(&pa, &pb).unwrap();
    assert_eq!(
        serde_json::to_value(changes(&pa, &pb).unwrap()).unwrap(),
        serde_json::to_value(&ops).unwrap()
    );
    let got = apply(&pa, &ops).unwrap();
    assert_eq!(
        serde_json::to_value(got).unwrap(),
        serde_json::to_value(pb).unwrap()
    );
    ops
}

fn kinds(ops: &[DocOp]) -> Vec<String> {
    ops.iter()
        .map(|o| {
            serde_json::to_value(o).unwrap()["op"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn field_changes_become_fine_operations() {
    let a = doc();
    assert!(round(&a, &a).is_empty());
    let mut b = a.clone();
    b["blocks"][2]["decenter"] = json!([0.2, 0]);
    b["blocks"][1]["t"] = json!(6);
    b["blocks"][3]["t"] = json!(4.5);
    b["blocks"][4]["blocks"][1]["t"] = json!(2.5);
    b["blocks"][4]["blocks"][0]["source"]["surfaces"][0]["radius"] = json!(31);
    b["aperture"]["value"] = json!(5);
    b["states"][0]["set"]["L1"]["decenter"] = json!([0.3, 0]);
    let ops = round(&a, &b);
    assert_eq!(
        kinds(&ops),
        [
            "set_project",
            "set_air",
            "set_block",
            "set_air",
            "set_block",
            "set_air"
        ]
    );
    let v = serde_json::to_value(&ops).unwrap();
    assert_eq!(v[1]["after"], Value::Null, "the air after the lead stop");
    assert_eq!(v[3]["after"], "L1");
    assert_eq!(v[5]["after"], "L2");
    // 項目を消すのは null
    let mut c = b.clone();
    c["blocks"][2].as_object_mut().unwrap().remove("decenter");
    assert_eq!(
        serde_json::to_value(round(&b, &c)).unwrap()[0]["fields"]["decenter"],
        Value::Null
    );
}

/// 同じ場所で id だけ変わったら id の変更で、id を指す所（状態の値）も同じブロックを指したまま
#[test]
fn a_new_id_in_place_is_a_rename() {
    let a = doc();
    let mut b = a.clone();
    b["blocks"][2]["id"] = json!("LA");
    b["blocks"][3]["t"] = json!(4.5);
    b["states"][0]["set"] = json!({"LA": {"decenter": [0.1, 0]}});
    let ops = round(&a, &b);
    assert_eq!(kinds(&ops), ["set_project", "rename_block", "set_air"]);
    assert_eq!(serde_json::to_value(&ops).unwrap()[2]["after"], "LA");
    // 状態の値を変えないままなら、名前の変更で状態の鍵も付いていく
    let mut c = a.clone();
    c["blocks"][4]["id"] = json!("G2");
    let ops = round(&a, &c);
    assert_eq!(kinds(&ops), ["rename_block"]);
    // 後の id が前にもあれば（入れ替え）、置き換え
    let mut d = a.clone();
    d["blocks"][2]["id"] = json!("L2");
    d["blocks"][4]["blocks"][0]["id"] = json!("L1");
    d["states"][0]["set"] = json!({"L2": {"decenter": [0.1, 0]}});
    assert_eq!(kinds(&round(&a, &d)), ["set_project", "replace_blocks"]);
}

/// 形が変わる変更（ブロックを足す・消す・動かす、id の無いブロックの値）は並びの置き換えで、それでも当てると同じ
#[test]
fn shape_changes_replace_the_blocks() {
    let a = doc();
    let mut b = a.clone();
    let l3 = json!({"type": "lens", "id": "L3", "source": {"surfaces": [{"radius": 10, "t": 1, "medium": "N-BK7"}, {"radius": -10}]}});
    b["blocks"].as_array_mut().unwrap().insert(5, l3);
    b["blocks"][0]["semi"] = json!(2.5);
    assert_eq!(kinds(&round(&a, &b)), ["replace_blocks"]);
    // 消したブロックを状態が指していれば、状態も一緒に変える
    let mut c = a.clone();
    c["blocks"].as_array_mut().unwrap().remove(2);
    c["states"] = json!([]);
    assert_eq!(kinds(&round(&a, &c)), ["set_project", "replace_blocks"]);
}

/// 例のプロジェクトの値を 1 つずつ変えても、当てると後のプロジェクトになる
#[test]
fn example_projects_round_trip() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/projects");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let a: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let Ok(pa) = serde_json::from_value::<Project>(a.clone()) else {
            continue;
        };
        let a = serde_json::to_value(&pa).unwrap();
        // 最後の id のあるブロックの項目を足す
        let mut b = a.clone();
        let blocks = b["blocks"].as_array_mut().unwrap();
        if let Some(x) = blocks
            .iter_mut()
            .rev()
            // カメラは傾きを持たない（面に付くだけ）
            .find(|x| x["id"].is_string() && x["type"] != "air" && x["type"] != "camera")
        {
            x["tilt"] = json!([0.5, 0.25, 0]);
            // 型で読み直して変わらない（傾きを持たない種類）なら数えない
            let b = serde_json::to_value(read(&b)).unwrap();
            if b == a {
                continue;
            }
            let ops = round(&a, &b);
            assert_eq!(kinds(&ops), ["set_block"], "{}", p.display());
            n += 1;
        }
    }
    assert!(n >= 10, "{n} examples");
}

/// 数を全部 f64 に（1 と 1.0 を同じに比べる）
fn floats(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(floats).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), floats(x))).collect()),
        x => x.clone(),
    }
}

/// 基本の面の上書きを変えると、状態の `surface_edits` の受け継いだ項目が合わせて変わり、状態で変えた項目は残る。
/// 基本と同じになった状態の並びは消える
#[test]
fn base_surface_edits_follow_into_states() {
    let mut a = doc();
    a["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"radius": 21, "conic": -0.5}}]);
    a["states"] = json!([
        // 半径は状態で変え、円錐係数は受け継ぐ
        {"name": "A", "set": {"L1": {"surface_edits": [{"surface": 0, "set": {"radius": 25, "conic": -0.5}}]}}},
        // 半径だけ変える（円錐係数は状態で外した）
        {"name": "B", "set": {"L1": {"surface_edits": [{"surface": 0, "set": {"radius": 22}}]}}}
    ]);
    let set = |fields: Value| DocOp::SetBlock {
        block: "L1".into(),
        fields: fields.as_object().unwrap().clone(),
    };
    let p = apply(
        &read(&a),
        &[set(
            json!({"surface_edits": [{"surface": 0, "set": {"radius": 21, "conic": -1.0}},
            {"surface": 1, "set": {"radius": -19}}]}),
        )],
    )
    .unwrap();
    let v = serde_json::to_value(&p).unwrap();
    // A: 半径はそのまま、円錐係数は基本に合わせ、面 1 の上書きは足す
    assert_eq!(
        floats(&v["states"][0]["set"]["L1"]["surface_edits"]),
        floats(
            &json!([{"surface": 0, "set": {"radius": 25, "conic": -1}}, {"surface": 1, "set": {"radius": -19}}])
        )
    );
    // B: 外した円錐係数は外したまま、面 1 は足す
    assert_eq!(
        floats(&v["states"][1]["set"]["L1"]["surface_edits"]),
        floats(
            &json!([{"surface": 0, "set": {"radius": 22}}, {"surface": 1, "set": {"radius": -19}}])
        )
    );
    // 状態 A の半径を基本と同じにしてから、基本の半径を変える: 状態の並びは基本と同じになって消える
    let mut b = v.clone();
    b["states"] = json!([{"name": "A", "set": {"L1": {"surface_edits": v["blocks"][2]["surface_edits"].clone()}}}]);
    let p = apply(&read(&b), &[set(json!({"surface_edits": null}))]).unwrap();
    let w = serde_json::to_value(&p).unwrap();
    assert!(w["states"][0].get("set").is_none(), "{}", w["states"]);
    // ブロックを set に持たない状態・set の無い状態は変えない（null を足して読めなくしない）
    let mut c = v.clone();
    c["states"] = json!([
        {"name": "A", "set": {"L1": {"surface_edits": [{"surface": 0, "set": {"radius": 25}}]}}},
        {"name": "B", "set": {"L2": {"surface_edits": [{"surface": 0, "set": {"radius": 31}}]}}},
        {"name": "C"}
    ]);
    let p = apply(
        &read(&c),
        &[set(
            json!({"surface_edits": [{"surface": 0, "set": {"radius": 23}}]}),
        )],
    )
    .unwrap();
    let w = serde_json::to_value(&p).unwrap();
    assert_eq!(floats(&w["states"][1]), floats(&c["states"][1]));
    assert_eq!(w["states"][2], json!({"name": "C"}));
}

/// 並びの値（`asph`）の中の数も 1 と 1.0 を同じに比べる: 整数で書いた状態の並びも受け継いだ値として合わせる
#[test]
fn inherited_array_values_follow_with_integers() {
    let mut a = doc();
    a["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"asph": [0.0, 1.0]}}]);
    a["states"] = json!([
        {"name": "A", "set": {"L1": {"off": true, "surface_edits": [{"surface": 0, "set": {"asph": [0, 1]}}]}}}
    ]);
    let p = apply(
        &read(&a),
        &[DocOp::SetBlock {
            block: "L1".into(),
            fields: json!({"surface_edits": [{"surface": 0, "set": {"asph": [0.0, 2.0]}}]})
                .as_object()
                .unwrap()
                .clone(),
        }],
    )
    .unwrap();
    let v = serde_json::to_value(&p).unwrap();
    // 状態の並びは基本と同じになって消え、off だけ残る
    assert_eq!(
        v["states"][0]["set"]["L1"],
        json!({"off": true}),
        "{}",
        v["states"]
    );
}

/// 前の絞りを外す・置く・値を変える差は `set_lead`（外すと後の空気は先頭の空気に残り、置くと先頭の空気がその後の
/// 空気になる。先頭の空気が無ければ厚み 0 の空気を足す）。後の空気の値の変更は前の絞りがある間の `set_air`
#[test]
fn lead_stop_changes_are_set_lead() {
    let a = doc();
    // 外す（後の空気の値も変える）
    let mut b = a.clone();
    b["blocks"].as_array_mut().unwrap().remove(0);
    b["blocks"][0]["t"] = json!(7);
    assert_eq!(kinds(&round(&a, &b)), ["set_air", "set_lead"]);
    // 置く（先頭の空気がその後の空気になる）
    assert_eq!(kinds(&round(&b, &a)), ["set_lead", "set_air"]);
    // 先頭の空気が無い文書に置くと、厚み 0 の空気を足す
    let mut c = b.clone();
    c["blocks"].as_array_mut().unwrap().remove(0);
    let mut d = c.clone();
    let head = [
        json!({"type": "stop", "semi": 2}),
        json!({"type": "air", "t": 0}),
    ];
    d["blocks"].as_array_mut().unwrap().splice(0..0, head);
    assert_eq!(kinds(&round(&c, &d)), ["set_lead"]);
    // 半径だけを変える
    let mut e = a.clone();
    e["blocks"][0]["semi"] = json!(3);
    e["aperture"]["value"] = json!(6);
    assert_eq!(kinds(&round(&a, &e)), ["set_project", "set_lead"]);
    // 外す操作は前の絞りの無い文書では誤り
    let r = apply(&read(&c), &[DocOp::SetLead { stop: None }]);
    assert!(r.is_err());
}

/// 空気間隔の高速パス（`apply` / `diff` / `changes` / `diff_applied`）が通常の JSON 経路と同じ結果・エラーを返す
#[test]
fn fast_apply_and_diff_match_general_path() {
    use lensbench_project::doc_ops::diff_applied;

    let mut base = doc();
    base["blocks"] = json!([
        {"type": "stop", "semi": 2},
        {"type": "air", "t": 5},
        {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 20, "t": 3, "medium": "N-BK7"}, {"radius": -20}]}},
        {"type": "air", "t": 4},
        {"type": "group", "id": "G", "blocks": [
            {"type": "lens", "id": "L2", "source": {"surfaces": [{"radius": 30, "t": 2, "medium": "N-BK7"}, {"radius": -30}]}},
            {"type": "air", "id": "AG", "t": 3}
        ]},
        {"type": "air", "id": "AF", "t": 20}
    ]);
    let p = read(&base);

    // 1. 空操作・SetBlock (named air / integer JSON)・SetAir (after=None / Some)・SetState
    assert_eq!(
        serde_json::to_value(apply(&p, &[]).unwrap()).unwrap(),
        serde_json::to_value(&p).unwrap()
    );
    let mut b1 = base.clone();
    b1["blocks"][5]["t"] = json!(25.5);
    b1["blocks"][3]["t"] = json!(7);
    b1["blocks"][1]["t"] = json!(6.25);
    b1["blocks"][4]["blocks"][1]["t"] = json!(9.0);
    let ops = round(&base, &b1);
    assert_eq!(
        kinds(&ops),
        ["set_air", "set_air", "set_block", "set_block"]
    );
    let (da_ops, da_p) = diff_applied(&p, &read(&b1)).unwrap();
    assert_eq!(
        serde_json::to_value(&da_ops).unwrap(),
        serde_json::to_value(&ops).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&da_p).unwrap(),
        serde_json::to_value(read(&b1)).unwrap()
    );

    // 2. +0.0 と -0.0 の区別
    let mut bz = base.clone();
    bz["blocks"][5]["t"] = json!(0.0);
    let mut bn = base.clone();
    bn["blocks"][5]["t"] = json!(-0.0);
    let _ = round(&bz, &bn);

    // 3. SetState（air block の t）。行の動き rows は系の値だけなので、ブロックと一緒なら誤り
    let with_rows = DocOp::SetState {
        state: "near".into(),
        block: Some("AF".into()),
        fields: json!({"t": 33.5}).as_object().unwrap().clone(),
        rows: Some(vec![serde_json::from_value(
            json!({"list": "fields", "map": [0]}),
        )
        .unwrap()]),
    };
    let e = apply(&serde_json::from_value(base.clone()).unwrap(), &[with_rows]).unwrap_err();
    assert!(e.contains("rows"), "{e}");
    let st_ops = [DocOp::SetState {
        state: "near".into(),
        block: Some("AF".into()),
        fields: json!({"t": 33.5}).as_object().unwrap().clone(),
        rows: None,
    }];
    let st_p = apply(&p, &st_ops).unwrap();
    assert_eq!(
        serde_json::to_value(&st_p).unwrap()["states"][0]["set"]["AF"]["t"],
        json!(33.5)
    );

    // 4. 248 ブロック・16 状態の大規模系でも単一変更で正しく動く
    let mut blocks = vec![json!({"type": "stop", "semi": 2})];
    for i in 0..123 {
        blocks.push(json!({"type": "air", "id": format!("A{i}"), "t": 1.0}));
        blocks.push(json!({"type": "lens", "id": format!("L{i}"), "source": {"surfaces": [{"radius": 20, "t": 3, "medium": "N-BK7"}, {"radius": -20}]}}));
    }
    blocks.push(json!({"type": "air", "id": "AF", "t": 50.0}));
    let states: Vec<Value> = (1..=16)
        .map(|k| json!({"name": format!("S{k}"), "set": {"AF": {"t": 50.0 + k as f64 * 0.1}}}))
        .collect();
    let big_v = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": blocks,
        "states": states
    });
    assert_eq!(big_v["blocks"].as_array().unwrap().len(), 248);
    let mut big_b = big_v.clone();
    big_b["blocks"][247]["t"] = json!(55.25);
    let big_ops = round(&big_v, &big_b);
    assert_eq!(big_ops.len(), 1);
    assert_eq!(kinds(&big_ops), ["set_block"]);

    // 5. エラーケースでも一般経路と同じく失敗する
    assert!(apply(
        &p,
        &[DocOp::SetBlock {
            block: "NOPE".into(),
            fields: json!({"t": 1.0}).as_object().unwrap().clone(),
        }]
    )
    .is_err());
    assert!(apply(
        &p,
        &[DocOp::SetBlock {
            block: "L1".into(),
            fields: json!({"source": "bad"}).as_object().unwrap().clone(),
        }]
    )
    .is_err());
    assert!(apply(
        &p,
        &[DocOp::SetBlock {
            block: "AF".into(),
            fields: json!({"t": "bad"}).as_object().unwrap().clone(),
        }]
    )
    .is_err());
    assert!(apply(
        &p,
        &[DocOp::SetState {
            state: "NO_STATE".into(),
            block: Some("AF".into()),
            fields: json!({"t": 1.0}).as_object().unwrap().clone(),
            rows: None
        }]
    )
    .is_err());
}
