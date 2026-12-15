//! 群の試験: 要素を群にまとめる・解く・群の道で組み直す（`doc_edit::group_ops`・`ungroup_ops`・
//! `elem_doc::regroup_ops`）、入れ子の群の系（状態の移動・名前で引く変数・公差）、分岐を作る BS と群

use super::doc_look::{doc_of, elems};
use lensbench_docedit::combo::prelude::*;
use lensbench_docedit::combo::{Block, ElemKind};
use lensbench_docedit::combo_groups::group_path_of;
use lensbench_docedit::doc_edit::{group_ops, ungroup_ops};
use lensbench_docedit::elem_doc::{group_choices, group_path, regroup_ops};
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::Project;
use serde_json::{json, Value};

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 要素 ks（id は L1・L2…、後の空気は 5・6… mm）の文書
fn of(ks: &[Block]) -> Project {
    let ids: Vec<String> = (1..=ks.len()).map(|i| format!("L{i}")).collect();
    let list: Vec<(&str, &Block, &str, f64)> = ks
        .iter()
        .enumerate()
        .map(|(i, k)| (ids[i].as_str(), k, "", 5.0 + i as f64))
        .collect();
    doc_of(&list, json!([]))
}

/// 自作の玉 n 枚
fn lenses(n: usize) -> Project {
    of(&vec![Block::new(ElemKind::Lens); n])
}

/// 要素 first〜last を群 name にした文書（まとめられなければ誤り）
fn group(p: &Project, first: &str, last: &str, name: &str) -> Result<Project, String> {
    group_ops(p, first, last, name).and_then(|ops| apply(p, &ops))
}

/// 玉 n 枚の G1 の中に G2 のある文書
fn nested(n: usize, g1: (&str, &str), g2: (&str, &str)) -> Project {
    let p = group(&lenses(n), g1.0, g1.1, "G1").unwrap();
    group(&p, g2.0, g2.1, "G2").unwrap()
}

/// ブロック id の項目を変えた文書
fn set(p: &Project, id: &str, fields: Value) -> Project {
    let fields = fields.as_object().unwrap().clone();
    apply(
        p,
        &[DocOp::SetBlock {
            block: id.into(),
            fields,
        }],
    )
    .unwrap()
}

/// 書いて開き直した文書
fn reopen(p: &Project) -> Project {
    lensbench_docedit::doc_open::open(&serde_json::to_value(p).unwrap(), &root()).unwrap()
}

/// ブロック id（群の中・BS の口の先も）の JSON
fn block(p: &Project, id: &str) -> Value {
    fn find(v: &Value, id: &str) -> Option<Value> {
        match v {
            Value::Object(o) if o.get("id").and_then(Value::as_str) == Some(id) => Some(v.clone()),
            Value::Object(o) => o.values().find_map(|x| find(x, id)),
            Value::Array(a) => a.iter().find_map(|x| find(x, id)),
            _ => None,
        }
    }
    find(&serde_json::to_value(&p.blocks).unwrap(), id).unwrap()
}

/// 要素ごとの群の道（`G1/G2`）
fn paths(p: &Project) -> Vec<String> {
    elems(p)
        .iter()
        .map(|e| group_path(&p.blocks, &e.id).unwrap_or_default().join("/"))
        .collect()
}

#[test]
fn make_nest_and_ungroup() {
    let p = group(&lenses(4), "L2", "L4", "G1").unwrap();
    assert_eq!(paths(&p), ["", "G1", "G1", "G1"]);
    // 内へ入れ子
    let p = group(&p, "L3", "L4", "G2").unwrap();
    assert_eq!(paths(&p), ["", "G1", "G1/G2", "G1/G2"]);
    // 外へ入れ子（群を全部含む範囲）
    let p = group(&p, "L1", "L4", "G0").unwrap();
    assert_eq!(paths(&p), ["G0", "G0/G1", "G0/G1/G2", "G0/G1/G2"]);
    // 群の一部だけにかかる範囲は断る
    assert!(group(&p, "L1", "L2", "X").is_err());
    assert!(group(&p, "L2", "L3", "X").is_err());
    // 同じ名前・要素の名前・空・/ は断る
    for name in ["G1", "L1", " ", "a/b"] {
        assert!(group(&p, "L4", "L4", name).is_err(), "{name}");
    }
    // 解除: 中の要素・内側の群は残り、役割も消える
    let p = set(&p, "G1", json!({ "role": "zoom" }));
    let q = apply(&p, &ungroup_ops(&p, "G1").unwrap()).unwrap();
    assert_eq!(paths(&q), ["G0", "G0", "G0/G2", "G0/G2"]);
    assert!(ungroup_ops(&q, "G1").is_none());
    assert_eq!(group_choices(&q, "L3"), ["G0", "G0/G2"]);
}

#[test]
fn path_text() {
    assert_eq!(group_path_of(" G1 / G2 /"), ["G1", "G2"]);
    assert!(group_path_of("").is_empty());
}

/// 群の欄（要素ごとの群の道）で組み直す: 続く同じ名前の要素が 1 つの群、役割は名前で引き継ぐ。
/// 要素の名前と同じ名前は群にしない
#[test]
fn set_group_path_regroups() {
    let p = group(&lenses(4), "L2", "L3", "G1").unwrap();
    let p = set(&p, "G1", json!({ "role": "zoom" }));
    let re = |p: &Project, id: &str, path: &[&str]| {
        let path: Vec<String> = path.iter().map(|s| s.to_string()).collect();
        apply(p, &regroup_ops(p, id, &path).unwrap()).unwrap()
    };
    // 後の要素を同じ群へ
    let p = re(&p, "L4", &["G1"]);
    assert_eq!(paths(&p), ["", "G1", "G1", "G1"]);
    assert_eq!(block(&p, "G1")["role"], "zoom");
    // 真ん中を内の群へ
    let p = re(&p, "L3", &["G1", "G2"]);
    assert_eq!(paths(&p), ["", "G1", "G1/G2", "G1"]);
    // 真ん中を外すと、離れた続きは群にしない（最初の続きだけ）
    let p = re(&p, "L3", &[]);
    assert_eq!(paths(&p), ["", "G1", "", ""]);
    let p = re(&p, "L4", &["L1"]);
    assert_eq!(paths(&p), ["", "G1", "", ""]);
}

/// 入れ子の群は入れ子の群のブロックに書かれ（最後の要素の後の空気は群の外）、開き直すと同じ道に戻る。
/// 内の群の状態の移動もプロジェクトで効く
#[test]
fn nested_groups_round_trip_and_move() {
    let mut pr = nested(4, ("L2", "L4"), ("L3", "L4"));
    pr = set(&pr, "G2", json!({ "role": "focus" }));
    pr.states =
        serde_json::from_value(json!([{ "name": "tele", "set": { "G2": { "shift": 1.5 } } }]))
            .unwrap();
    let g1 = block(&pr, "G1");
    assert_eq!(g1["type"], "group");
    let inner = g1["blocks"].as_array().unwrap();
    // L2・空気・G2（L3・空気・L4）。G2 の後の空気は G1 の外
    assert_eq!(inner.len(), 3, "{inner:?}");
    assert_eq!(inner[2]["type"], "group");
    assert_eq!(inner[2]["id"], "G2");
    assert_eq!(inner[2]["role"], "focus");
    assert_eq!(inner[2]["blocks"].as_array().unwrap().len(), 3);
    let back = reopen(&pr);
    assert_eq!(paths(&back), paths(&pr));
    assert_eq!(block(&back, "G2")["role"], "focus");
    // 状態 tele で G2 が 1.5 動く（前の空気が増え、後の空気が減る）
    let root = root();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let (a, t) = (sys(None), sys(Some("tele")));
    let d: Vec<f64> = a
        .surfaces
        .iter()
        .zip(&t.surfaces)
        .map(|(x, y)| y.t - x.t)
        .filter(|x| x.abs() > 1e-12)
        .collect();
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(
        (d[0] - 1.5).abs() < 1e-12 && (d[1] + 1.5).abs() < 1e-12,
        "{d:?}"
    );
}

/// 入れ子の群（G1 の中に G2）を名前で引く: 最適化の変数・ズーム軌跡の解くパラメータ（`G1.shift`・`G2.shift`）と
/// 公差の群の公差（偏心・傾き）が内側・外側のどちらの群でも効き、役割は両方に付けて保存・読込で残る
#[test]
fn nested_groups_by_name_in_optimize_zoom_and_tolerance() {
    let mut pr = nested(4, ("L2", "L4"), ("L3", "L4"));
    pr = set(&pr, "G1", json!({ "role": "zoom" }));
    pr = set(&pr, "G2", json!({ "role": "focus" }));
    pr.states = serde_json::from_value(json!([{ "name": "wide" }, { "name": "tele" }])).unwrap();
    // 役割は入れ子の両方に付き、開き直しても残る
    let root = root();
    let back = reopen(&pr);
    assert_eq!(block(&back, "G1")["role"], "zoom");
    assert_eq!(block(&back, "G2")["role"], "focus");
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state: Option<&str>| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let s = sys(None);
    // 系の群は入れ子の範囲（G2 は G1 の中）
    let span = |n: &str| {
        let u = s.find_unit(n).unwrap_or_else(|| panic!("unit {n}"));
        s.units[u].spans.clone()
    };
    let (g1, g2) = (span("G1"), span("G2"));
    assert_eq!(g1.len(), 1);
    assert_eq!(g2.len(), 1);
    assert!(g1[0][0] < g2[0][0] && g2[0][1] <= g1[0][1], "{g1:?} {g2:?}");
    // 名前で引いた移動: 前の間隔（群の最初の面の前）に足し、後の間隔（群の最後の面）から引く
    let moved = |name: &str| -> Vec<(usize, f64)> {
        let p = s.param(name).unwrap();
        let t = s.with_params(&[(p, 1.0)]).unwrap();
        s.surfaces
            .iter()
            .zip(&t.surfaces)
            .enumerate()
            .map(|(j, (a, b))| (j, b.t - a.t))
            .filter(|x| x.1.abs() > 1e-12)
            .collect()
    };
    for (name, sp) in [("G1.shift", g1[0]), ("G2.shift", g2[0])] {
        let d = moved(name);
        assert_eq!(d.len(), 2, "{name} {d:?}");
        assert_eq!(d[0].0, sp[0] - 1, "{name} {d:?}");
        assert!((d[0].1 - 1.0).abs() < 1e-12, "{name} {d:?}");
        assert_eq!(d[1].0, sp[1], "{name} {d:?}");
        assert!((d[1].1 + 1.0).abs() < 1e-12, "{name} {d:?}");
    }
    // 最適化の変数・ズーム軌跡の解くパラメータとして読める
    let o: lensbench_design::dls_spec::OptimizeParams = lensbench_design::dls_spec::read(
        &serde_json::json!({"vars": ["G1.shift", "G2.shift=-2:2"], "merit": "none"}),
    )
    .unwrap();
    let (prob, _) = o.problem(vec![s.clone()]).unwrap();
    assert_eq!(prob.vars.len(), 2);
    let z: lensbench_design::dls_spec::ZoomParams =
        lensbench_design::dls_spec::read(&serde_json::json!({"vars": ["G1.shift", "G2.shift"]}))
            .unwrap();
    let states = [sys(Some("wide")), sys(Some("tele"))];
    z.spec(&states, &["wide".into(), "tele".into()]).unwrap();
    // 公差の群の公差は内側・外側の群の名前で引け、群ごとの偏心・傾きになる
    let spec = lensbench_design::tolerance::spec_from_json(
        &serde_json::json!({
            "preset": "none",
            "groups": {"G1": {"decenter": 0.1}, "G2": {"tilt": 0.2}},
        }),
        vec![s.clone()],
        &Default::default(),
    )
    .unwrap();
    let labels: Vec<&str> = spec.tols.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(
        labels,
        ["G2 tilt x", "G2 tilt y", "G1 decenter x", "G1 decenter y"]
    );
    let unit_of = |label: &str| {
        let t = spec.tols.iter().find(|t| t.label == label).unwrap();
        t.params[0].unit_index().map(|u| s.units[u].name.clone())
    };
    assert_eq!(unit_of("G1 decenter x").as_deref(), Some("G1"));
    assert_eq!(unit_of("G2 tilt x").as_deref(), Some("G2"));
    // 外側の群の偏心は内側の群の面も一緒に動かす
    let p = s.param("G1.dx").unwrap();
    let t = s.with_params(&[(p, 0.1)]).unwrap();
    let x = |sys: &lensbench_core::System, j: usize| sys.frames().surf[j].expect("frame").o[0];
    let j = g2[0][0];
    assert!((x(&t, j) - x(&s, j) - 0.1).abs() < 1e-9);
}

/// 内側の群が外側の群の途中にある形（G1 = L2〜L5 の中に G2 = L3〜L4）: G2 の後の間隔は G1 の中に残り、
/// `G2.shift` は G1 の中の 2 つの間隔だけを動かす（G1 の前後の間隔は変えない）。状態の移動も同じ
#[test]
fn nested_group_in_the_middle_moves_inside() {
    let mut pr = nested(5, ("L2", "L5"), ("L3", "L4"));
    assert_eq!(paths(&pr), ["", "G1", "G1/G2", "G1/G2", "G1"]);
    pr.states =
        serde_json::from_value(json!([{ "name": "tele", "set": { "G2": { "shift": 1.5 } } }]))
            .unwrap();
    let root = root();
    assert_eq!(paths(&reopen(&pr)), paths(&pr));
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state: Option<&str>| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let s = sys(None);
    let span = |n: &str| {
        let u = s.find_unit(n).unwrap_or_else(|| panic!("unit {n}"));
        s.units[u].spans[0]
    };
    let (g1, g2) = (span("G1"), span("G2"));
    assert!(g1[0] < g2[0] && g2[1] < g1[1], "{g1:?} {g2:?}");
    let diff = |t: &lensbench_core::System| -> Vec<(usize, f64)> {
        s.surfaces
            .iter()
            .zip(&t.surfaces)
            .enumerate()
            .map(|(j, (a, b))| (j, b.t - a.t))
            .filter(|x| x.1.abs() > 1e-12)
            .collect()
    };
    let by_name = |name: &str| {
        let p = s.param(name).unwrap();
        diff(&s.with_params(&[(p, 1.0)]).unwrap())
    };
    for (name, sp, d) in [("G1.shift", g1, 1.0), ("G2.shift", g2, 1.0)] {
        let m = by_name(name);
        assert_eq!(m.len(), 2, "{name} {m:?}");
        assert_eq!((m[0].0, m[1].0), (sp[0] - 1, sp[1]), "{name} {m:?}");
        assert!(
            (m[0].1 - d).abs() < 1e-12 && (m[1].1 + d).abs() < 1e-12,
            "{name} {m:?}"
        );
    }
    // G2 の後の間隔（G2 の最後の面）は G1 の中
    assert!(g2[1] < g1[1]);
    let m = diff(&sys(Some("tele")));
    assert_eq!(m.len(), 2, "{m:?}");
    assert_eq!((m[0].0, m[1].0), (g2[0] - 1, g2[1]), "{m:?}");
    assert!(
        (m[0].1 - 1.5).abs() < 1e-12 && (m[1].1 + 1.5).abs() < 1e-12,
        "{m:?}"
    );
}

/// 群の木は開き直しても同じ（群の移動・表示の名前 `name` も残る）
#[test]
fn group_tree_round_trips_in_the_project() {
    let p = nested(4, ("L2", "L4"), ("L3", "L4"));
    let p = set(&p, "G2", json!({ "shift": 1.5 }));
    let p = set(&p, "G1", json!({ "name": "Front group" }));
    let back = reopen(&p);
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::to_value(&p).unwrap()
    );
    assert_eq!(block(&back, "G2")["shift"], 1.5);
    assert_eq!(block(&back, "G1")["name"], "Front group");
}

/// BS の分岐を作る文書（BS の分岐の操作 `port_edit::port_ops`）
fn branched(p: &Project, bs: &str) -> Project {
    let e = lensbench_docedit::port_edit::PortEdit::Branch {
        bs: bs.into(),
        on: true,
    };
    apply(
        p,
        &lensbench_docedit::port_edit::port_ops(p, &e)
            .unwrap()
            .unwrap(),
    )
    .unwrap()
}

/// BS の口の先の並びのうち、要素のあるもの（口の番号と並び）
fn port_of(p: &Project, bs: &str) -> (usize, Value) {
    let b = block(p, bs);
    ["b", "c", "d"]
        .iter()
        .enumerate()
        .find_map(|(i, k)| {
            let l = b["ports"][k].as_array()?;
            l.iter()
                .any(|x| x["type"] != "air")
                .then(|| (i, Value::Array(l.clone())))
        })
        .unwrap()
}

/// 分岐を作る BS（群の先頭・途中）は群から出て、後の要素は口の先へ移る。群は残る
#[test]
fn a_branching_splitter_leaves_its_group() {
    let three = of(&[
        Block::new(ElemKind::Plate),
        Block::new(ElemKind::Splitter),
        Block::new(ElemKind::Plate),
    ]);
    for (a, b) in [("L2", "L3"), ("L1", "L2")] {
        let p = branched(&group(&three, a, b, "G").unwrap(), "L2");
        assert!(group_path(&p.blocks, "L2").unwrap().is_empty(), "{a}");
        assert_eq!(elems(&p).len(), 2, "{a}");
        let top: Vec<String> = p.blocks.iter().map(|b| b.id().to_string()).collect();
        assert!(top.contains(&"L2".to_string()), "{a}: {top:?}");
        assert!(block(&p, "L2").get("ports").is_some(), "{a}");
        assert!(block(&p, "G")["type"] == "group", "{a}");
    }
}

/// 分岐を作る BS のすぐ後から始まる群は、群のまま口の先へ移る
#[test]
fn a_group_after_a_branching_splitter_moves_into_the_port() {
    let p = of(&[
        Block::new(ElemKind::Splitter),
        Block::new(ElemKind::Plate),
        Block::new(ElemKind::Plate),
    ]);
    let p = branched(&group(&p, "L2", "L3", "G").unwrap(), "L1");
    assert_eq!(elems(&p).len(), 1);
    let (_, port) = port_of(&p, "L1");
    assert!(
        port.as_array().unwrap().iter().any(|b| b["id"] == "G"),
        "{port}"
    );
    assert_eq!(group_path(&p.blocks, "L2").unwrap(), ["G"]);
    assert_eq!(group_path(&p.blocks, "L3").unwrap(), ["G"]);
}

/// 群が BS とその後ろの要素だけなら、分岐を作ると BS は群の前へ出て、群は役割・移動のまま口の先へ移る
#[test]
fn a_group_led_by_a_branching_splitter_moves_into_the_port() {
    let p = of(&[
        Block::new(ElemKind::Splitter),
        Block::new(ElemKind::Plate),
        Block::new(ElemKind::Plate),
    ]);
    let p = group(&p, "L1", "L3", "G").unwrap();
    let p = set(&p, "G", json!({ "role": "focus", "shift": 1.5 }));
    let p = branched(&p, "L1");
    assert!(group_path(&p.blocks, "L1").unwrap().is_empty());
    assert_eq!(group_path(&p.blocks, "L2").unwrap(), ["G"]);
    assert_eq!(group_path(&p.blocks, "L3").unwrap(), ["G"]);
    let g = block(&p, "G");
    assert_eq!((&g["role"], &g["shift"]), (&json!("focus"), &json!(1.5)));
}
