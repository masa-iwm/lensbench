//! id の参照の整合（`refs`）と、文書の操作の id の変更・移動・状態の操作

use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::{refs, Project};
use serde_json::{json, Value};

fn ops(v: Value) -> Vec<DocOp> {
    serde_json::from_value(v).unwrap()
}

fn doc() -> Value {
    json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "solve", "points": [[0, 0], [0, 1]],
            "solve": {"cond": "position", "surface": {"block": "L2", "surface": 0}}},
        "glrs": {"block": "L1", "surface": 1},
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 20, "t": 3, "medium": "N-BK7"}, {"radius": -20}]},
             "surface_ops": [{"op": "add_pickup", "dst": {"block": "L1", "surface": 1}, "src": {"block": "L2", "surface": 0}, "what": "c", "scale": -1}]},
            {"type": "air", "id": "A1", "t": 4},
            {"type": "group", "id": "G", "blocks": [
                {"type": "lens", "id": "L2", "source": {"surfaces": [{"radius": 30, "t": 2, "medium": "N-BK7"}, {"radius": -30}]}}]},
            {"type": "air", "t": 20}
        ],
        "states": [
            {"name": "near", "set": {"L1": {"decenter": [0.1, 0]}, "A1": {"t": 5}},
             "picks": [{"to": {"block": "A1", "item": "t"}, "src": {"block": "L1", "item": "decenter/0"}}]},
            {"name": "far", "system": {"object_distance": 1000},
             "picks": [{"to": {"block": "A1", "item": "t"}, "from": "near"}]}
        ],
        "beams": [{"name": "ghost", "turn": [{"block": "L1", "surface": 1}, {"block": "L2", "surface": 0}]}],
        "gui": {"view": {"locked": ["L1", "L2"], "state": "near", "mc_order": [["L1", "on"], [null, "stop"]]}}
    })
}

/// 参照の一覧: 文書の中の id と、切れた参照
#[test]
fn ids_and_dangling_references() {
    let v = doc();
    let ids: Vec<_> = refs::ids(&v).into_iter().collect();
    assert_eq!(ids, ["A1", "G", "L1", "L2"]);
    assert!(refs::dangling(&v).is_empty(), "{:?}", refs::dangling(&v));
    let mut w = v.clone();
    w["states"][0]["set"]["X"] = json!({"t": 1});
    w["beams"][0]["turn"][0]["block"] = json!("Y");
    assert_eq!(
        refs::dangling(&w),
        ["reference: no block Y", "state: no block X"]
    );
    // 機構部品の厚さを決める空気・動かす量の範囲・動きの量も見る（id の無い空気の自動の名前とシステムの値は有る）
    let mut w = v.clone();
    w["mechanics"] = json!([{"gap": "A9"}, {"gap": "L2_air"}]);
    w["ranges"] = json!([{"value": "A8.t"}, {"value": "A1.t"}, {"value": "object_distance"}]);
    w["motions"] = json!([{"name": "z", "values": {"A7.t": [1.0], "A1.t": [2.0]}}]);
    let new = |x: &String| !refs::dangling(&v).contains(x);
    let got: Vec<_> = refs::dangling(&w).into_iter().filter(new).collect();
    assert_eq!(
        got,
        [
            "mechanics: no block A9",
            "motions: no block A7",
            "ranges: no block A8"
        ]
    );
}

/// id を変えると、状態の値の鍵・ピックアップ・面の参照・光束・gui.view も変わる
#[test]
fn rename_block_follows_every_reference() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "L1", "to": "F1"},
        {"op": "rename_block", "block": "L2", "to": "F2"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    let s = v.to_string();
    assert!(!s.contains("\"L1\"") && !s.contains("\"L2\""), "{s}");
    assert_eq!(v["blocks"][2]["id"], "F1");
    assert_eq!(v["blocks"][4]["blocks"][0]["id"], "F2");
    assert_eq!(v["states"][0]["set"]["F1"], json!({"decenter": [0.1, 0]}));
    assert_eq!(v["states"][0]["picks"][0]["src"]["block"], "F1");
    assert_eq!(v["fields"]["solve"]["surface"]["block"], "F2");
    assert_eq!(v["glrs"]["block"], "F1");
    assert_eq!(v["beams"][0]["turn"][1]["block"], "F2");
    assert_eq!(v["blocks"][2]["surface_ops"][0]["src"]["block"], "F2");
    assert_eq!(v["gui"]["view"]["locked"], json!(["F1", "F2"]));
    assert_eq!(v["gui"]["view"]["mc_order"][0][0], "F1");
    // 使われている id・無い id は誤り
    let e = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "L1", "to": "A1"}])),
    )
    .unwrap_err();
    assert!(e.contains("already used"), "{e}");
    let e = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "Q", "to": "Z"}])),
    )
    .unwrap_err();
    assert!(e.contains("no block Q"), "{e}");
}

/// ブロックを消すと、指していた参照も消える。視野の条件の面が指していれば誤り
#[test]
fn remove_block_drops_its_references() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let q = apply(&p, &ops(json!([{"op": "remove_block", "block": "A1"}]))).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["states"][0]["set"], json!({"L1": {"decenter": [0.1, 0]}}));
    assert!(v["states"][0].get("picks").is_none(), "{v}");
    assert!(v["states"][1].get("picks").is_none(), "{v}");
    let q = apply(&p, &ops(json!([{"op": "remove_block", "block": "L1"}]))).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert!(v.get("glrs").is_none());
    assert_eq!(v["beams"][0]["turn"], json!({"block": "L2", "surface": 0}));
    assert_eq!(v["gui"]["view"]["locked"], json!(["L2"]));
    assert_eq!(v["gui"]["view"]["mc_order"], json!([[null, "stop"]]));
    assert_eq!(v["states"][0]["set"], json!({"A1": {"t": 5}}));
    // 群ごと消すと中の L2 を指す視野の条件が切れる
    let e = apply(&p, &ops(json!([{"op": "remove_block", "block": "G"}]))).unwrap_err();
    assert!(e.contains("no block L2"), "{e}");
}

/// ボタンで合わせた印のマウント: id を変えると付いて行き、ブロックを消すと印を外す
#[test]
fn fitted_mount_follows_rename_and_remove() {
    let mut d = doc();
    d["fitted"] = json!([{"fit": "camera", "mount": "L1", "window": true}, {"fit": "waves", "count": 3, "qe": true}]);
    let p = Project::from_json(&d.to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "L1", "to": "F1"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["fitted"][0]["mount"], "F1");
    let q = apply(&p, &ops(json!([{"op": "remove_block", "block": "L1"}]))).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        v["fitted"],
        json!([{"fit": "waves", "count": 3, "qe": true}])
    );
}

/// ブロックを動かす: 群への出し入れ、自分の中へは動かせない
#[test]
fn move_block_in_and_out_of_groups() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "move_block", "block": "L1", "into": "G"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    let ids: Vec<_> = v["blocks"][3]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].clone())
        .collect();
    assert_eq!(ids, [json!("L2"), json!("L1")]);
    let q = apply(
        &p,
        &ops(json!([{"op": "move_block", "block": "L2", "before": "L1"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["blocks"][2]["id"], "L2");
    assert!(v["blocks"][5]["blocks"].as_array().unwrap().is_empty());
    let e = apply(
        &p,
        &ops(json!([{"op": "move_block", "block": "G", "into": "G"}])),
    )
    .unwrap_err();
    assert!(e.contains("itself"), "{e}");
    let e = apply(
        &p,
        &ops(json!([{"op": "move_block", "block": "G", "after": "L2"}])),
    )
    .unwrap_err();
    assert!(e.contains("itself"), "{e}");
}

/// 群にする（同じ並びの範囲を間の空気ごと）・群を解く（中をその場所に戻し、群を指す状態の値を消す）
#[test]
fn group_and_ungroup() {
    let mut d = doc();
    d["states"][0]["set"]["G"] = json!({"shift": 1.5});
    let p = Project::from_json(&d.to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "group", "first": "L1", "last": "G", "group": "H"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["blocks"][2]["id"], "H");
    let ids: Vec<_> = v["blocks"][2]["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].clone())
        .collect();
    assert_eq!(ids, [json!("L1"), json!("A1"), json!("G")]);
    assert_eq!(v["blocks"].as_array().unwrap().len(), 4);
    // 解くと元の並びに戻り、群の状態の値は消える
    let back = apply(&q, &ops(json!([{"op": "ungroup", "group": "H"}]))).unwrap();
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::to_value(&p).unwrap()
    );
    let u = apply(&p, &ops(json!([{"op": "ungroup", "group": "G"}]))).unwrap();
    let v = serde_json::to_value(&u).unwrap();
    assert_eq!(v["blocks"][4]["id"], "L2");
    assert!(v["states"][0]["set"].get("G").is_none(), "{v}");
    for (o, want) in [
        (
            json!({"op": "group", "first": "G", "last": "L1", "group": "H"}),
            "not after",
        ),
        (
            json!({"op": "group", "first": "L1", "last": "L2", "group": "H"}),
            "not after",
        ),
        (
            json!({"op": "group", "first": "L1", "last": "G", "group": "A1"}),
            "already used",
        ),
        (json!({"op": "ungroup", "group": "L1"}), "not a group"),
    ] {
        let e = apply(&p, &ops(json!([o]))).unwrap_err();
        assert!(e.contains(want), "{o}: {e}");
    }
}

/// 状態を足す・名前を変える・消す・値を変える
#[test]
fn state_operations() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([
            {"op": "add_state", "state": "mid", "from": "near", "after": "near"},
            {"op": "set_state", "state": "mid", "block": "A1", "fields": {"t": 6}},
            {"op": "set_state", "state": "mid", "block": "L1", "fields": {"decenter": null}},
            {"op": "set_state", "state": "mid", "fields": {"object_distance": 500}},
            {"op": "rename_state", "state": "near", "to": "close"}
        ])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    let names: Vec<_> = v["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].clone())
        .collect();
    assert_eq!(names, [json!("close"), json!("mid"), json!("far")]);
    assert_eq!(v["states"][1]["set"], json!({"A1": {"t": 6}}));
    assert_eq!(v["states"][1]["system"], json!({"object_distance": 500}));
    assert_eq!(v["states"][2]["picks"][0]["from"], "close");
    assert_eq!(v["gui"]["view"]["state"], "close");
    // 動かす: after の後へ、省くと最初へ（値はそのまま）
    let names = |q: &Project| -> Vec<String> { q.states.iter().map(|s| s.name.clone()).collect() };
    let m = apply(
        &q,
        &ops(json!([{"op": "move_state", "state": "close", "after": "far"}])),
    )
    .unwrap();
    assert_eq!(names(&m), ["mid", "far", "close"]);
    let m = apply(&m, &ops(json!([{"op": "move_state", "state": "far"}]))).unwrap();
    assert_eq!(names(&m), ["far", "mid", "close"]);
    assert_eq!(
        serde_json::to_value(&m.states[1]).unwrap()["set"],
        json!({"A1": {"t": 6}})
    );
    assert!(apply(
        &m,
        &ops(json!([{"op": "move_state", "state": "far", "after": "x"}]))
    )
    .is_err());
    // 消すと、その状態から写すピックアップも消える
    let q = apply(&q, &ops(json!([{"op": "remove_state", "state": "close"}]))).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert!(v["states"][1].get("picks").is_none(), "{v}");
    assert!(v["gui"]["view"].get("state").is_none());
    // 誤り: 重なる名前・光束の名前・無いブロック・光束が当てる状態
    for (o, want) in [
        (json!({"op": "add_state", "state": "far"}), "already exists"),
        (json!({"op": "add_state", "state": "ghost"}), "beam name"),
        (
            json!({"op": "set_state", "state": "far", "block": "Q", "fields": {"t": 1}}),
            "no block Q",
        ),
    ] {
        let e = apply(&p, &ops(json!([o]))).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    let mut w = doc();
    w["beams"][0]["state"] = json!("far");
    let p = Project::from_json(&w.to_string()).unwrap();
    let e = apply(&p, &ops(json!([{"op": "remove_state", "state": "far"}]))).unwrap_err();
    assert!(e.contains("beam ghost uses state far"), "{e}");
}

/// 状態のピックアップを置き換える・外す。無いブロックを指せば誤り、当てた状態は写した値になる
#[test]
fn set_picks_replaces_the_state_picks() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "set_picks", "state": "far", "picks": [
            {"to": {"block": "A1", "item": "t"}, "scale": 2.0}]}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        v["states"][1]["picks"],
        json!([{"to": {"block": "A1", "item": "t"}, "scale": 2.0}])
    );
    let far = q.with_state("far").unwrap();
    let bs = serde_json::to_value(&far.blocks).unwrap();
    let t = bs
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "A1")
        .unwrap()["t"]
        .clone();
    assert_eq!(t, json!(8.0), "{t}");
    // 空にすると picks を書かない
    let q = apply(
        &q,
        &ops(json!([{"op": "set_picks", "state": "near", "picks": []}])),
    )
    .unwrap();
    assert!(serde_json::to_value(&q).unwrap()["states"][0]
        .get("picks")
        .is_none());
    for (o, want) in [
        (
            json!({"op": "set_picks", "state": "far", "picks": [{"to": {"block": "Q", "item": "t"}}]}),
            "Q",
        ),
        (
            json!({"op": "set_picks", "state": "x", "picks": []}),
            "no state x",
        ),
    ] {
        let e = apply(&p, &ops(json!([o]))).unwrap_err();
        assert!(e.contains(want), "{e}");
    }
}

/// 操作で参照が切れたら誤り（前から切れていた参照は問わない）
#[test]
fn operations_must_not_break_references() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let e = apply(
        &p,
        &ops(json!([{"op": "set_project", "fields": {"glrs": {"block": "Z", "surface": 0}}}])),
    )
    .unwrap_err();
    assert!(e.contains("no block Z"), "{e}");
}

/// 合流（join）の入る BS も参照: id を変えると付いていき、BS を消すと誤り
#[test]
fn join_follows_its_splitter() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let txt =
        std::fs::read_to_string(root.join("examples/projects/P20_mach_zehnder.json")).unwrap();
    let p = Project::from_json(&txt).unwrap();
    let joins = |v: &Value| v.to_string().matches(r#""splitter":"BS2""#).count();
    assert_eq!(joins(&serde_json::to_value(&p).unwrap()), 1);
    let q = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "BS2", "to": "BSX"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(joins(&v), 0);
    assert_eq!(v.to_string().matches(r#""splitter":"BSX""#).count(), 1);
    let e = apply(&p, &ops(json!([{"op": "remove_block", "block": "BS2"}]))).unwrap_err();
    assert!(e.contains("no block BS2"), "{e}");
    let mut w: Value = serde_json::from_str(&txt).unwrap();
    assert!(refs::dangling(&w).is_empty());
    refs::rename(&mut w, "BS2", "NONE");
    assert_eq!(refs::dangling(&w), ["reference: no block NONE"]);
}

/// もう 1 度通る（pass）プリズムも参照: id を変えると付いていき、プリズムを消すと誤り
#[test]
fn pass_follows_its_prism() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let txt = std::fs::read_to_string(root.join("examples/projects/P25_delay_line.json")).unwrap();
    let p = Project::from_json(&txt).unwrap();
    let q = apply(
        &p,
        &ops(json!([{"op": "rename_block", "block": "V1", "to": "VX"}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v.to_string().matches(r#""prism":"VX""#).count(), 1);
    assert_eq!(v.to_string().matches(r#""prism":"V1""#).count(), 0);
    let e = apply(&p, &ops(json!([{"op": "remove_block", "block": "V1"}]))).unwrap_err();
    assert!(e.contains("no block V1"), "{e}");
}

/// 部品表の利用者の欄（`parts`）の置いた所 `at`: ブロックの id を変えると付いていき、消すと項目が外れ、切れた参照は一覧に出る。
/// 型番で書いた項目・機構部品の名前・id の無いブロックの位置（`#3`）は触らない
#[test]
fn parts_follow_block_ids() {
    let mut v = doc();
    v["mechanics"] = json!([{"name": "tube", "mech": {"outer_diameter": 30, "length": 40}}]);
    v["parts"] = json!([
        {"at": "L1", "price": 10},
        {"at": "G/L2", "price": 20},
        {"at": "tube", "price": 30},
        {"at": "#1", "note": "stop"},
        {"vendor": "LB", "part": "X-1", "price": 40}
    ]);
    assert!(refs::dangling(&v).is_empty(), "{:?}", refs::dangling(&v));
    refs::rename_block(&mut v, "L1", "F1").unwrap();
    refs::rename_block(&mut v, "G", "H").unwrap();
    let at: Vec<&str> = v["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["at"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(at, ["F1", "H/L2", "tube", "#1", ""]);
    let mut w = v.clone();
    w["parts"][0]["at"] = json!("Z");
    assert_eq!(refs::dangling(&w), ["parts: no block Z"]);
    let gone = ["F1".to_string()].into_iter().collect();
    refs::forget(&mut v, &gone);
    assert_eq!(v["parts"].as_array().unwrap().len(), 4);
    assert_eq!(v["parts"][0]["at"], "H/L2");
}

/// 面の番号の付け替え（面を足す・消す前）: 面の参照（視野の条件・glrs・ピックアップ・光束の turn・機構部品の `on`・
/// MC の並び）が付いて来る。消える面を指す項目は外し、視野の条件・機構部品が指していれば誤り
#[test]
fn renumber_surfaces_follows_face_references() {
    let mut d = doc();
    d["mechanics"] = json!([{"name": "m", "source": {"user": {"path": "p.json", "item": "x"}},
        "on": {"block": "L2", "surface": 1}}]);
    d["gui"]["view"]["mc_order"] = json!([
        ["L2", "face:1:radius"],
        ["L2", "face:0:cb:dx"],
        ["L1", "face:1:radius"]
    ]);
    let p = Project::from_json(&d.to_string()).unwrap();
    let ins = apply(
        &p,
        &ops(json!([{"op": "renumber_surfaces", "block": "L2", "at": 1}])),
    )
    .unwrap();
    let v = serde_json::to_value(&ins).unwrap();
    assert_eq!(v["fields"]["solve"]["surface"]["surface"], 0);
    assert_eq!(v["mechanics"][0]["on"]["surface"], 2);
    assert_eq!(v["blocks"][2]["surface_ops"][0]["src"]["surface"], 0);
    assert_eq!(
        v["gui"]["view"]["mc_order"],
        json!([
            ["L2", "face:2:radius"],
            ["L2", "face:0:cb:dx"],
            ["L1", "face:1:radius"]
        ])
    );
    // L1 の面 1 を消す: glrs は既定に、それを指すピックアップと turn の項目は外れる
    let del = apply(
        &p,
        &ops(json!([{"op": "renumber_surfaces", "block": "L1", "at": 1, "remove": true}])),
    )
    .unwrap();
    let v = serde_json::to_value(&del).unwrap();
    assert!(v.get("glrs").is_none(), "{v}");
    assert!(
        v["blocks"][2]
            .get("surface_ops")
            .is_none_or(|o| o == &json!([])),
        "{v}"
    );
    assert_eq!(v["beams"][0]["turn"], json!({"block": "L2", "surface": 0}));
    assert_eq!(
        v["gui"]["view"]["mc_order"],
        json!([["L2", "face:1:radius"], ["L2", "face:0:cb:dx"]])
    );
    for (at, want) in [(0, "field condition"), (1, "mechanical part")] {
        let e = apply(
            &p,
            &ops(json!([{"op": "renumber_surfaces", "block": "L2", "at": at, "remove": true}])),
        )
        .unwrap_err();
        assert!(e.contains(want), "{at}: {e}");
    }
}

/// `coordbrk` の付け替え: 座標ブレークを指す参照と MC の座標ブレークの行だけが付いて来る（面の参照は変えない）
#[test]
fn renumber_surfaces_moves_coordinate_break_references() {
    let mut d = doc();
    d["glrs"] = json!({"block": "L2", "surface": 0, "coordbrk": true});
    d["gui"]["view"]["mc_order"] = json!([["L2", "face:1:radius"], ["L2", "face:0:cb:dx"]]);
    d["states"].as_array_mut().unwrap().push(
        json!({"name": "cb", "set": {"L2": {"surface_edits": [
            {"coordinate_break": 0, "set": {"t": 0.2}},
            {"surface": 0, "set": {"t": 0.3}}
        ]}}}),
    );
    let p = Project::from_json(&d.to_string()).unwrap();
    let v = serde_json::to_value(
        apply(
            &p,
            &ops(json!([{"op": "renumber_surfaces", "block": "L2", "at": 0, "coordbrk": true}])),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(v["glrs"]["surface"], 1);
    let es = &v["states"].as_array().unwrap().last().unwrap()["set"]["L2"]["surface_edits"];
    assert_eq!(es[0]["coordinate_break"], 1, "{es}");
    assert_eq!(es[1]["surface"], 0, "{es}");
    assert_eq!(
        v["gui"]["view"]["mc_order"],
        json!([["L2", "face:1:radius"], ["L2", "face:1:cb:dx"]])
    );
    assert_eq!(v["fields"]["solve"]["surface"]["surface"], 0);
    // 座標ブレークを消す: それを指す glrs は既定に、MC の行は外れる
    let v = serde_json::to_value(
        apply(
            &p,
            &ops(json!([{"op": "renumber_surfaces", "block": "L2", "at": 0,
                "remove": true, "coordbrk": true}])),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(v.get("glrs").is_none(), "{v}");
    assert_eq!(
        v["gui"]["view"]["mc_order"],
        json!([["L2", "face:1:radius"]])
    );
}

/// 設計の設定の変数の名前: id の変更と面の番号の付け替えに付いて来る。無くなった面の変数は外れる（座標ブレークの
/// 付け替えでは変えない）
#[test]
fn design_variables_follow_renames_and_renumbering() {
    let mut d = doc();
    d["design"] = json!({
        "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "L1:1.c", "lo": -0.1}, {"name": "L1.decenter/0"},
            {"name": "A1.t"}, {"name": "L2:0.c"}]},
        "swap": {"slots": [{"block": "L1"}], "vars": ["L1:1.k=-1:0"]}
    });
    let p = Project::from_json(&d.to_string()).unwrap();
    let run =
        |o: Value| serde_json::to_value(apply(&p, &ops(o)).unwrap()).unwrap()["design"].clone();
    let v = run(json!([{"op": "rename_block", "block": "L1", "to": "M"}]));
    assert_eq!(
        v,
        json!({
            "optimize": {"vars": [{"name": "M:0.c"}, {"name": "M:1.c", "lo": -0.1}, {"name": "M.decenter/0"},
                {"name": "A1.t"}, {"name": "L2:0.c"}]},
            "swap": {"slots": [{"block": "M"}], "vars": ["M:1.k=-1:0"]}
        })
    );
    let v = run(json!([{"op": "renumber_surfaces", "block": "L1", "at": 1}]));
    assert_eq!(v["optimize"]["vars"][1]["name"], "L1:2.c");
    assert_eq!(v["swap"]["vars"], json!(["L1:2.k=-1:0"]));
    assert_eq!(v["optimize"]["vars"][0]["name"], "L1:0.c");
    let v = run(json!([{"op": "renumber_surfaces", "block": "L1", "at": 0, "remove": true}]));
    assert_eq!(
        v["optimize"]["vars"],
        json!([{"name": "L1:0.c", "lo": -0.1}, {"name": "L1.decenter/0"}, {"name": "A1.t"}, {"name": "L2:0.c"}])
    );
    let v = run(json!([{"op": "renumber_surfaces", "block": "L1", "at": 0, "coordbrk": true}]));
    assert_eq!(v, d["design"]);
}

/// ブロックを消すと、そのブロック（と中のブロック）を指す設計の変数も外す（残すと最適化が「無い id」の誤りになる）
#[test]
fn remove_block_drops_its_design_variables() {
    let mut d = doc();
    d["design"] = json!({
        "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "A1.t"}, {"name": "L2:0.c"}, {"name": "G.shift"}]},
        "swap": {"slots": [{"block": "L1"}], "vars": ["L1:1.k=-1:0", "A1.t=1:9"]},
        "tolerance": {"compensators": ["L1:1.t", "A1.t"]}
    });
    let p = Project::from_json(&d.to_string()).unwrap();
    let run =
        |o: Value| serde_json::to_value(apply(&p, &ops(o)).unwrap()).unwrap()["design"].clone();
    let v = run(json!([{"op": "remove_block", "block": "L1"}]));
    assert_eq!(
        v,
        json!({
            "optimize": {"vars": [{"name": "A1.t"}, {"name": "L2:0.c"}, {"name": "G.shift"}]},
            "swap": {"slots": [], "vars": ["A1.t=1:9"]},
            "tolerance": {"compensators": ["A1.t"]}
        })
    );
    // 群を解くと群の変数だけ外れ、中の玉の変数は残る
    let v = run(json!([{"op": "ungroup", "group": "G"}]));
    assert_eq!(
        v["optimize"]["vars"],
        json!([{"name": "L1:0.c"}, {"name": "A1.t"}, {"name": "L2:0.c"}])
    );
}

/// 取り込みの群を消す・並べ替えると（`renumber_groups`）、群を番号で指す所（状態のピックアップ・設計の変数・
/// マルチコンフィグの表の行の並び）も付け替え、消した群を指すものは外す。群の id で指す状態の値は変わらない
#[test]
fn renumber_groups_follows_group_numbers() {
    let d = json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "import", "id": "Z", "source": {"file": {"path": "x.zmx"}},
             "groups": [{"id": "Z1", "from": 1, "to": 2}, {"id": "Z2", "from": 3, "to": 4},
                 {"id": "Z3", "from": 5, "to": 6, "shift": 0.5}]},
            {"type": "air", "t": 20}
        ],
        "states": [
            {"name": "s", "set": {"Z3": {"shift": 1.0}},
             "picks": [{"to": {"block": "Z", "item": "groups/2/shift"}},
                 {"to": {"block": "Z", "item": "groups/1/shift"}, "src": {"block": "Z", "item": "groups/2/shift"}}]}
        ],
        "design": {"optimize": {"vars": [{"name": "Z.groups/2/shift=-1:1"}, {"name": "Z.groups/0/shift"}]}},
        "gui": {"view": {"mc_order": [["Z", "zshift:2"], ["Z", "zshift:0"], ["Z", "config"]]}}
    });
    let p: Project = serde_json::from_value(d.clone()).unwrap();
    // 前の群 Z1 を消した（Z2・Z3 が 1 つ前へ）
    let q = apply(
        &p,
        &ops(json!([{"op": "renumber_groups", "block": "Z", "map": [null, 0, 1]}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        v["states"][0]["picks"],
        json!([{"to": {"block": "Z", "item": "groups/1/shift"}},
            {"to": {"block": "Z", "item": "groups/0/shift"}, "src": {"block": "Z", "item": "groups/1/shift"}}])
    );
    assert_eq!(v["states"][0]["set"], d["states"][0]["set"]);
    assert_eq!(
        v["design"]["optimize"]["vars"],
        json!([{"name": "Z.groups/1/shift=-1:1"}])
    );
    assert_eq!(
        v["gui"]["view"]["mc_order"],
        json!([["Z", "zshift:1"], ["Z", "config"]])
    );
    // 中の群 Z2 を消すと、Z2 を指すピックアップは外れる
    let q = apply(
        &p,
        &ops(json!([{"op": "renumber_groups", "block": "Z", "map": [0, null, 1]}])),
    )
    .unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        v["states"][0]["picks"],
        json!([{"to": {"block": "Z", "item": "groups/1/shift"}}])
    );
}

/// 状態の `set` の、取り込みの中への道 `T/L2` の鍵: 頭のブロックの id を変えると付いていき、消すと外れ、切れた参照に出ない
#[test]
fn state_set_paths_follow_the_import_id() {
    let mut v = doc();
    v["states"] =
        json!([{"name": "s", "set": {"G/L9": {"decenter": [0, 1]}, "L1": {"decenter": [0, 1]}}}]);
    assert!(refs::dangling(&v).is_empty(), "{:?}", refs::dangling(&v));
    refs::rename_block(&mut v, "G", "H").unwrap();
    let mut keys: Vec<&String> = v["states"][0]["set"].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["H/L9", "L1"]);
    let mut w = v.clone();
    w["states"][0]["set"]["Z/L9"] = json!({});
    assert_eq!(refs::dangling(&w), ["state: no block Z/L9"]);
    refs::forget(&mut v, &["H".to_string()].into_iter().collect());
    let keys: Vec<&String> = v["states"][0]["set"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["L1"]);
}

/// 文書の操作は、書き出すと読めなくなるプロジェクトを作らない（id の綴り・状態の知らない項目）。すでに読めない所のある
/// 文書は、ほかの所の編集を止めない
#[test]
fn operations_keep_the_project_readable() {
    let p = Project::from_json(
        &json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 4},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [
                { "type": "stop", "id": "S", "semi": 2.0 },
                { "type": "air", "id": "A", "t": 5.0 },
                { "type": "stop", "id": "T", "semi": 3.0 },
            ],
            "states": [{ "name": "s1" }],
        })
        .to_string(),
    )
    .unwrap();
    let bad = [
        json!({ "op": "rename_block", "block": "S", "to": "a/b" }),
        json!({ "op": "rename_block", "block": "S", "to": "a:b" }),
        json!({ "op": "rename_block", "block": "S", "to": " a" }),
        json!({ "op": "group", "first": "S", "last": "T", "group": "a/b" }),
        json!({ "op": "insert_block", "block": { "type": "stop", "id": "a:b", "semi": 1.0 } }),
        json!({ "op": "set_state", "state": "s1", "block": "A", "fields": { "nope": 1.0 } }),
        json!({ "op": "set_block", "block": "S", "fields": { "nope": 1.0 } }),
    ];
    let mut passed = Vec::new();
    for v in &bad {
        let op: DocOp = serde_json::from_value(v.clone()).unwrap();
        if let Ok(q) = apply(&p, &[op]) {
            passed.push((v.to_string(), Project::from_json(&q.to_json()).err()));
        }
    }
    assert!(passed.is_empty(), "{passed:#?}");
    // 前から読めない文書（手で組んだもの）でも、ほかの所は直せる
    let mut old = p.clone();
    let lensbench_project::Block::Stop { id, .. } = &mut old.blocks[0] else {
        unreachable!()
    };
    *id = "a/b".into();
    let op = serde_json::from_value(json!({
        "op": "set_block", "block": "T", "fields": { "semi": 4.0 }
    }))
    .unwrap();
    apply(&old, &[op]).unwrap();
}

/// 動かす量の範囲（`ranges`）は、ブロックの id の変更に付いていき、ブロックを消すと外れる（残ると開けないファイルになる）
#[test]
fn ranges_follow_the_blocks() {
    let p = Project::from_json(
        &json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 4},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [
                { "type": "stop", "id": "S", "semi": 2.0 },
                { "type": "air", "id": "A", "t": 5.0 },
                { "type": "stop", "id": "T", "semi": 3.0 },
                { "type": "air", "id": "B", "t": 5.0 },
            ],
            "ranges": [{ "value": "A.t", "max": 9.0 }, { "value": "B.t", "max": 8.0 }],
        })
        .to_string(),
    )
    .unwrap();
    let names = |p: &Project| {
        Project::from_json(&p.to_json())
            .unwrap()
            .ranges
            .iter()
            .map(|r| r.value.clone())
            .collect::<Vec<_>>()
    };
    let q = apply(
        &p,
        &ops(json!([{ "op": "rename_block", "block": "A", "to": "gap" }])),
    )
    .unwrap();
    assert_eq!(names(&q), ["gap.t", "B.t"]);
    let q = apply(
        &q,
        &ops(json!([{ "op": "remove_block", "block": "S", "air": true }])),
    )
    .unwrap();
    assert_eq!(names(&q), ["B.t"]);
}

/// 機構部品つきの系: 筒 tube は L1 の後ろの面、cap はその後ろにつなぐ。holder は L1 を座に当てて持つ。ring は空気 A1 の間隔環、
/// clamp は L1 も持つが L2 の面に置く。first は基準の面を書かない（システムの最初の面）
fn doc_mechs() -> Value {
    let part = |name: &str, x: Value| {
        let mut m = json!({"name": name, "mech": {"outer_diameter": 30, "length": 4}});
        m.as_object_mut()
            .unwrap()
            .extend(x.as_object().unwrap().clone());
        m
    };
    let mut d = doc();
    d["mechanics"] = json!([
        part("first", json!({})),
        part(
            "tube",
            json!({"on": {"block": "L1", "surface": 1}, "offset": [0, 0, 6]})
        ),
        part("cap", json!({"after": "tube"})),
        part("holder", json!({"seat": true, "holds": ["L1", "L2"]})),
        part("ring", json!({"gap": "A1"})),
        part(
            "clamp",
            json!({"on": {"block": "L2"}, "holds": ["L1", "L2"]})
        ),
    ]);
    d["parts"] = json!([{"at": "cap", "price": 1}, {"at": "clamp", "price": 2}]);
    d
}

fn mech_list(v: &Value) -> Vec<&str> {
    let a = v["mechanics"].as_array();
    (a.into_iter().flatten())
        .map(|m| m["name"].as_str().unwrap())
        .collect()
}

/// 要素を消すと、その要素に置いた機構部品（面・座・間隔環）と、後ろにつないだ部品も消え、名前が分かる。前は `on` だけが
/// 落ちて、部品がシステムの最初の面へ移っていた
#[test]
fn mechanics_go_with_the_element_they_are_placed_on() {
    let p = Project::from_json(&doc_mechs().to_string()).unwrap();
    let cut = |o: Value| {
        let o = ops(o);
        let q = apply(&p, &o).unwrap();
        let gone = lensbench_project::doc_ops::dropped_mechs(&o, &p, &q);
        (serde_json::to_value(&q).unwrap(), gone)
    };
    let (v, gone) = cut(json!([{"op": "remove_block", "block": "L1"}]));
    assert_eq!(mech_list(&v), ["first", "ring", "clamp"]);
    assert_eq!(v["mechanics"][2]["holds"], json!(["L2"]));
    assert_eq!(gone, ["tube", "cap", "holder"]);
    // 消えた部品の、部品表の欄も外す
    assert_eq!(v["parts"].as_array().unwrap().len(), 1);
    assert_eq!(v["parts"][0]["at"], "clamp");
    // 後の空気ごと
    let (v, gone) = cut(json!([{"op": "remove_block", "block": "L1", "air": true}]));
    assert_eq!(mech_list(&v), ["first", "clamp"]);
    assert_eq!(gone, ["tube", "cap", "holder", "ring"]);
    // 間隔環の空気の id を変えると付いていく
    let (v, gone) = cut(json!([{"op": "rename_block", "block": "A1", "to": "B1"}]));
    assert_eq!(v["mechanics"][4]["gap"], "B1");
    assert!(gone.is_empty());
}

/// 群を消すと、中の要素に置いた機構部品も消える（視野の条件の無い系で）
#[test]
fn mechanics_go_with_a_removed_group() {
    let mut d = doc_mechs();
    d["fields"] = json!({"type": "angle", "points": [[0, 0]]});
    let p = Project::from_json(&d.to_string()).unwrap();
    let o = ops(json!([{"op": "remove_block", "block": "G"}]));
    let q = apply(&p, &o).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(mech_list(&v), ["first", "tube", "cap", "holder", "ring"]);
    assert_eq!(v["mechanics"][3]["holds"], json!(["L1"]));
}

/// 群の面に置いた機構部品は、群を解くと同じ面を持つ中の要素に置き直す。中の要素の面の数が文書に無く、決められなければ
/// 部品を消して名前を出す
#[test]
fn ungroup_keeps_mechanics_on_the_same_face() {
    let mut d = doc();
    d["fields"] = json!({"type": "angle", "points": [[0, 0]]});
    let l3 = json!({"type": "lens", "id": "L3",
        "source": {"surfaces": [{"radius": 50, "t": 2, "medium": "N-BK7"}, {"radius": -50}]}});
    let inner = d["blocks"][4]["blocks"].as_array_mut().unwrap();
    inner.extend([json!({"type": "air", "t": 3}), l3]);
    let on = |k: usize| {
        json!({"name": format!("m{k}"), "mech": {"outer_diameter": 30, "length": 4},
            "on": {"block": "G", "surface": k}})
    };
    d["mechanics"] = json!([on(0), on(1), on(2), on(3)]);
    let o = ops(json!([{"op": "ungroup", "group": "G"}]));
    let run = |d: &Value| {
        let p = Project::from_json(&d.to_string()).unwrap();
        let q = apply(&p, &o).unwrap();
        let gone = lensbench_project::doc_ops::dropped_mechs(&o, &p, &q);
        (serde_json::to_value(&q).unwrap(), gone)
    };
    let (v, gone) = run(&d);
    let at: Vec<(&str, u64)> = (v["mechanics"].as_array().unwrap().iter())
        .map(|m| {
            let on = &m["on"];
            (
                on["block"].as_str().unwrap(),
                on["surface"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    assert_eq!(at, [("L2", 0), ("L2", 1), ("L3", 0), ("L3", 1)]);
    assert!(gone.is_empty());
    // 先頭の玉がカタログの品なら、面の数が文書から分からない
    d["blocks"][4]["blocks"][0]["source"] = json!({"catalog": {"vendor": "V", "part": "P"}});
    let (v, gone) = run(&d);
    assert_eq!(mech_list(&v), ["m0"]);
    assert_eq!(v["mechanics"][0]["on"]["block"], "L2");
    assert_eq!(gone, ["m1", "m2", "m3"]);
}

/// 名前を書いていない機構部品（展開では品の名前か mech1・mech2… と呼ぶ）も、同じ物を指し続ける
#[test]
fn unnamed_mechanics_keep_their_places() {
    let base = |mechs: Value, parts: Value| {
        let lens = |id: &str| {
            json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 30, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -30, "semi": 5}]}})
        };
        json!({
            "wavelengths": [{"um": 0.55}], "glass_catalogs": ["SCHOTT"],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 5}, lens("L0"),
                {"type": "air", "t": 5}, lens("L1"), {"type": "air", "t": 20}],
            "mechanics": mechs, "parts": parts,
        })
    };
    let on = |id: &str| json!({"mech": {"outer_diameter": 30, "length": 4}, "on": {"block": id}});
    let after =
        |n: &str| json!({"name": "c", "mech": {"outer_diameter": 30, "length": 4}, "after": n});
    let cut = |v: Value| {
        let p = Project::from_json(&v.to_string()).unwrap();
        let o = ops(json!([{"op": "remove_block", "block": "L1"}]));
        let q = apply(&p, &o).unwrap();
        let gone = lensbench_project::doc_ops::dropped_mechs(&o, &p, &q);
        let glass = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let env = lensbench_project::Env {
            glass_dirs: vec![glass],
            ..Default::default()
        };
        let x = lensbench_project::expand(&q, &env, &Default::default()).unwrap();
        let at: Vec<(String, usize)> = x
            .system
            .mechanics
            .iter()
            .map(|m| (m.name.clone(), m.surface))
            .collect();
        (serde_json::to_value(&q).unwrap(), gone, at)
    };
    let at = |n: &str, k: usize| (n.to_string(), k);
    // 消えた無名の部品の後ろの部品も消える
    let (v, gone, _) = cut(base(json!([on("L1"), after("mech1")]), json!([])));
    assert!(
        v["mechanics"].is_null() || v["mechanics"] == json!([]),
        "{v}"
    );
    assert_eq!(gone, ["mech1", "c"]);
    // 番号の詰まる部品は、指されていれば前の番号の名前を書いて残す
    let (_, gone, places) = cut(base(json!([on("L1"), on("L0"), after("mech2")]), json!([])));
    assert_eq!(gone, ["mech1"]);
    assert_eq!(places[0].0, "mech2");
    assert_eq!(places[1], at("c", places[0].1));
    // 消えた部品を指していた物は、番号の詰まった別の部品につながらない
    let (_, gone, places) = cut(base(json!([on("L1"), on("L0"), after("mech1")]), json!([])));
    assert_eq!(gone, ["mech1", "c"]);
    assert_eq!(places.len(), 1);
    // 部品表が番号の名前で指していても断らない
    let parts = json!([{"at": "mech1", "price": 1}, {"at": "mech2", "price": 2}]);
    let (v, gone, _) = cut(base(json!([on("L1"), on("L0")]), parts));
    assert_eq!(v["parts"], json!([{"at": "mech2", "price": 2.0}]));
    assert_eq!(
        (v["mechanics"][0]["name"].as_str(), gone),
        (Some("mech2"), vec!["mech1".to_string()])
    );
    // 指されていなければ、名前は書かない。知らせる名前は、カタログの品なら品の名前
    let (v, _, places) = cut(base(json!([on("L1"), on("L0")]), json!([])));
    assert!(v["mechanics"][0]["name"].is_null());
    assert_eq!(places[0].0, "mech1");
    let mut item = on("L1");
    item.as_object_mut().unwrap().remove("mech");
    item["source"] = json!({"user": {"path": "x.json", "item": "TUBE"}});
    let (_, gone, _) = cut(base(json!([item]), json!([])));
    assert_eq!(gone, ["TUBE"]);
}

/// 群を解くと、群の面を番号で指す所は、中の入れ子の群・鏡・面の並びの後ろの面でも、展開した系の同じ面を指す。文書から面の数の
/// 分からない品の後ろの面を指す所は消える
#[test]
fn faces_of_a_dissolved_group_stay_the_same() {
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": r, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -r, "semi": 5}]}})
    };
    let air = |t: f64| json!({"type": "air", "t": t});
    let inner = json!([
        {"type": "group", "id": "H", "blocks": [
            lens("L1", 201.0), air(4.0),
            {"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {"radius": 202, "semi": 9}}
        ]},
        air(30.0),
        {"type": "mirror", "id": "M2", "off_axis": [0, 20], "surface": {"radius": -203, "conic": -1, "semi": 5}},
        air(30.0),
        {"type": "surfaces", "id": "S", "surfaces": [
            {"radius": 204, "semi": 9, "t": 1}, {"coordinate_break": {"tilt": [0, 0, 1]}}, {"radius": 205, "semi": 9}]},
        air(5.0),
        lens("L3", 206.0),
        air(5.0),
        {"type": "mirror", "id": "M3", "surface": {"radius": 207, "semi": 20}}
    ]);
    // 往路を戻る鏡で終わる群
    let back = json!([
        {"type": "group", "id": "H", "blocks": [lens("L1", 201.0)]}, air(4.0), lens("L3", 206.0), air(5.0),
        {"type": "mirror", "id": "M3", "back": true, "surface": {"radius": 207, "semi": 20}}
    ]);
    let doc = |inner: &Value, n: usize| {
        let name = |k: usize| json!({"name": format!("G:{k}.c")});
        let on = |k: usize| json!({"name": format!("m{k}"), "source": {"user": {"path": "x.json", "item": "T"}}, "on": {"block": "G", "surface": k}});
        let v = json!({
            "wavelengths": [{"um": 0.55}], "glass_catalogs": ["SCHOTT"],
            "aperture": {"type": "epd", "value": 2}, "fields": {"points": [[0, 0]]},
            "blocks": [{"type": "stop", "semi": 2}, air(5.0), {"type": "group", "id": "G", "blocks": inner}],
            "mechanics": (0..n).map(on).collect::<Vec<_>>(),
            "design": {"optimize": {"vars": (0..n).map(name).collect::<Vec<_>>()}}
        });
        Project::from_json(&v.to_string()).unwrap()
    };
    let un = ops(json!([{"op": "ungroup", "group": "G"}]));
    // 名前 id の k 番目の面の曲率（往路の、座標ブレークでない面）
    let faces = |p: &Project| {
        let mut p = p.clone();
        p.mechanics.clear();
        let glass = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let env = lensbench_project::Env::in_dir("/".as_ref(), &[glass], None);
        let e = lensbench_project::expand(&p, &env, &Default::default()).unwrap();
        move |name: &str| {
            let (id, k) = name.split_once(':').unwrap();
            let k: usize = k.trim_end_matches(".c").parse().unwrap();
            let mine = e.map.iter().enumerate().filter(|(_, m)| {
                m.blocks.iter().any(|b| b == id)
                    && (m.face.as_ref()).is_some_and(|f| !f.cb && !f.back && f.pass == 0)
            });
            let j = mine.map(|(j, _)| j).nth(k).unwrap();
            (j, e.system.surfaces[j].c)
        }
    };
    for (inner, n) in [(&inner, 9), (&back, 5)] {
        let p = doc(inner, n);
        let q = apply(&p, &un).unwrap();
        let (was, now) = (faces(&p), faces(&q));
        let v = serde_json::to_value(&q).unwrap();
        let vars = v["design"]["optimize"]["vars"].as_array().unwrap();
        assert_eq!((vars.len(), q.mechanics.len()), (n, n), "{v}");
        for k in 0..n {
            let want = was(&format!("G:{k}.c"));
            let name = vars[k]["name"].as_str().unwrap();
            assert_eq!(now(name), want, "G:{k} -> {name}");
            let on = &v["mechanics"][k]["on"];
            let at = on["surface"].as_u64().unwrap_or(0);
            let name = format!("{}:{at}", on["block"].as_str().unwrap());
            assert_eq!(now(&name), want, "G:{k} -> {name}");
        }
    }
    // 外してある要素の後ろの面は、状態で戻すと番号がずれるので決められない
    let mut off = inner;
    off[0]["blocks"][0]["on"] = json!(false);
    let v = serde_json::to_value(apply(&doc(&off, 3), &un).unwrap()).unwrap();
    assert_eq!(v["design"]["optimize"]["vars"], json!([]), "{v}");
}

/// 空気の知らない項目は誤り（ブロックの `set_block` と同じ）
#[test]
fn set_air_refuses_unknown_keys() {
    let p = Project::from_json(&doc().to_string()).unwrap();
    let e = apply(
        &p,
        &ops(json!([{"op": "set_air", "after": "L2", "fields": {"t": 3.0, "thickness": 4.0}}])),
    )
    .unwrap_err();
    assert!(e.contains("unknown key thickness"), "{e}");
}

/// 前の要素の名前から付いた空気の id（状態の値のために書いた `L1_air`）は、要素の id に付いて行く。人が付けた名前は残す
#[test]
fn the_named_air_follows_its_element() {
    for (air, want) in [("L1_air", "F1_air"), ("L1_air#2", "F1_air"), ("gap", "gap")] {
        let mut v = json!({
            "blocks": [
                {"type": "lens", "id": "L1"},
                {"type": "air", "id": air, "t": 5.0},
                {"type": "lens", "id": "L2"},
            ],
            "states": [{"name": "far", "set": {air: {"t": 9.0}}}],
            "design": {"variables": [{"param": format!("{air}.t")}]},
        });
        refs::rename_block(&mut v, "L1", "F1").unwrap();
        assert_eq!(v["blocks"][1]["id"], want);
        assert_eq!(v["states"][0]["set"][want]["t"], 9.0, "{v}");
        assert_eq!(v["design"]["variables"][0]["param"], format!("{want}.t"));
    }
}
