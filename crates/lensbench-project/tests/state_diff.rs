//! 状態の間で違う量の拾い方（動きの表を作る元）

use lensbench_project::open::{OpenSpec, Source};
use lensbench_project::state_diff::StateDiff;
use serde_json::{json, Value};

fn doc(states: Value) -> Value {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 4.0, "medium": 1.5, "semi": 6.0}, {"radius": -80.0, "semi": 6.0}]}})
    };
    json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4.0},
        "fields": {"type": "angle", "points": [[0, 0], [0, 2]]},
        "blocks": [
            {"type": "surfaces", "id": "S", "stop": 0, "surfaces": [
                {"semi": 2.0, "aperture": {"type": "circular", "max": 2.0}}]},
            {"type": "air", "id": "A0", "t": 1.0}, lens("L1"), {"type": "air", "id": "A1", "t": 20.0},
            {"type": "group", "id": "Z", "blocks": [lens("L2")]}, {"type": "air", "id": "A2", "t": 40.0}],
        "states": states,
    })
}

fn diff(states: Value, names: &[&str]) -> lensbench_core::Result<StateDiff> {
    diff_doc(doc(states), names)
}

fn diff_doc(doc: Value, names: &[&str]) -> lensbench_core::Result<StateDiff> {
    let dir = std::env::temp_dir().join(format!("lb-state-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&doc.to_string(), &mut h);
    let f = dir.join(format!("{:x}.json", std::hash::Hasher::finish(&h)));
    std::fs::write(&f, doc.to_string()).unwrap();
    let src = Source::read(&f).unwrap();
    let spec = OpenSpec {
        cfg: 1,
        ..Default::default()
    };
    let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    src.state_diff(&spec, &names)
}

/// 違う数だけを、状態ごとの値で。並びの中は要素ごと、省いた項目は既定の値、状態に無い量は基本の値
#[test]
fn numbers_that_differ() {
    let d = diff(
        json!([
            {"name": "a", "set": {"Z": {"shift": 1.0}, "A1": {"t": 20.0}}},
            {"name": "b", "set": {"L1": {"decenter": [0.0, 0.5]}}, "system": {"object_distance": 900.0,
                "fields": {"type": "angle", "points": [[0, 0], [0, 3]]}}},
        ]),
        &["a", "b"],
    )
    .unwrap();
    let want = json!({
        "Z.shift": [1.0, 0.0], "L1.decenter/1": [0.0, 0.5], "object_distance": [null, 900.0],
        "fields/points/1/1": [2.0, 3.0]});
    assert_eq!(serde_json::to_value(&d.values).unwrap(), want);
    assert!(d.stuck.is_empty() && d.base_only.is_empty(), "{d:?}");
}

/// 面の欄は展開した値で比べる。片方の状態が書いていない欄は、その状態の系の値。半径は曲率で、円の開口は外の半径で
#[test]
fn surface_fields_are_read_from_the_system() {
    let d = diff(
        json!([
            {"name": "a", "set": {"L1": {"surface_edits": [{"surface": 0, "set": {"radius": 40.0}}]},
                "S": {"surface_edits": [{"surface": 0, "set": {"semi": 1.5, "aperture": {"type": "circular", "max": 1.5}}}]}}},
            {"name": "b", "picks": [{"to": {"block": "L2", "surface": 1, "field": "c"}, "scale": 2.0}]},
        ]),
        &["a", "b"],
    )
    .unwrap();
    let want = json!({
        "L1:0.c": [1.0 / 40.0, 1.0 / 50.0], "L2:1.c": [1.0 / -80.0, 2.0 / -80.0],
        "S:0.semi": [1.5, 2.0], "S:0.aperture_max": [1.5, 2.0]});
    assert_eq!(serde_json::to_value(&d.values).unwrap(), want);
    assert!(d.stuck.is_empty(), "{d:?}");
}

/// 連続に変えられない違いは住所で返す。どの状態でも同じで基本とだけ違うものは分ける
#[test]
fn differences_that_are_not_smooth() {
    let edit = |k: &str, v: Value| json!({"surface_edits": [{"surface": 0, "set": {k: v}}]});
    let d = diff(
        json!([
            {"name": "a", "set": {"L1": edit("medium", json!(1.6)), "L2": {"on": false}, "A1": {"t": 9.0}}},
            {"name": "b", "set": {"L2": {"on": false}, "A1": {"t": 9.0}}},
        ]),
        &["a", "b"],
    )
    .unwrap();
    assert_eq!(d.stuck, ["L1:0.medium"]);
    assert_eq!(d.base_only, ["L2.on"]);
    // 基本と違う数は、どの状態でも同じでも表に入れる（基本に当てても状態と同じ系になる）
    assert_eq!(
        serde_json::to_value(&d.values).unwrap(),
        json!({"A1.t": [9.0, 9.0]})
    );
    let e = diff(json!([{"name": "a"}]), &["a", "x"]).unwrap_err();
    assert!(e.to_string().contains("no state x"), "{e}");
}

/// 状態で違う Zernike の係数・正規化半径は、間をつなげない量（動きでは変えられない）
#[test]
fn zernike_terms_that_differ() {
    let zern = |z: Value| json!({"L1": {"surface_edits": [{"surface": 0, "set": {"zernike": z}}]}});
    let mut p = doc(json!([
        {"name": "a", "set": zern(json!({"coef": [0.0, 1e-3]}))},
        {"name": "b", "set": zern(json!({"coef": [0.0, 0.0, 0.0, 2e-3], "norm": 5.0}))},
    ]));
    let face = &mut p["blocks"][2]["source"]["surfaces"][0];
    face["shape"] = json!("zernike_standard");
    face["zernike"] = json!({"fringe": false, "norm": 6.0, "coef": [], "extrapolate": true});
    let d = diff_doc(p, &["a", "b"]).unwrap();
    assert!(d.values.is_empty(), "{d:?}");
    assert_eq!(d.stuck, ["L1:0.zernike_coef", "L1:0.zernike_norm"]);
}

/// 基本の向きの番号で書いたピックアップの面も、状態が反転したレンズでは、その状態で光が当たる順の番号で比べる
#[test]
fn a_pick_on_a_reversed_lens_names_the_shown_face() {
    let state = |name: &str, k: f64| {
        json!({"name": name, "set": {"L2": {"reversed": true}},
            "picks": [{"to": {"block": "L2", "surface": 0, "field": "c"}, "scale": k}]})
    };
    let d = diff(json!([state("a", 1.0), state("b", 2.0)]), &["a", "b"]).unwrap();
    let want = json!({ "L2:1.c": [-1.0 / 50.0, -2.0 / 50.0] });
    assert_eq!(serde_json::to_value(&d.values).unwrap(), want);
}
