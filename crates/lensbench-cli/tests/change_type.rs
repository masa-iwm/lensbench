//! serve の `change_type`: 視野・開口の種類を替えると、ほかの状態と動きの表の値も同じ光になるように換算する。
//! 欄の値だけを替えると、残りの数が新しい種類の値として読まれる（15° が 15 mm になる）

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

/// 3 群ズーム（P17）に、状態ごとの視野・F 値と、それを持つ動きの表を足した物。状態 narrow は印が無く、表と違う視野を持つ
fn zoom() -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let angle = |y: f64| json!({"type": "angle", "points": [[0, 0], [0, y / 2.0], [0, y]]});
    p["fields"] = angle(3.0);
    p["aperture"] = json!({"type": "fnum", "value": 25.0});
    for (i, y, f) in [(1, 2.5, 30.0), (2, 2.0, 40.0)] {
        p["states"][i]["system"] =
            json!({"fields": angle(y), "aperture": {"type": "fnum", "value": f}});
    }
    let mut narrow = p["states"][0].clone();
    narrow["name"] = json!("narrow");
    narrow["system"] = json!({"fields": angle(1.0)});
    p["states"].as_array_mut().unwrap().push(narrow);
    p["motions"] = json!([{
        "name": "zoom", "role": "zoom", "axis": "free", "at": [0, 1, 2],
        "values": {
            "G2.shift": [0, 2, 5], "G3.shift": [0, 6, 14],
            "fields/points/1/1": [1.5, 1.25, 1.0], "fields/points/2/1": [3.0, 2.5, 2.0],
            "aperture/value": [25, 30, 40]
        },
        "marks": [{"at": 0, "state": "wide"}, {"at": 1, "state": "mid"}, {"at": 2, "state": "tele"}]
    }]);
    // 書き戻した形にそろえる
    call(&open(&p, None), "doc_get", json!({}))["project"].clone()
}

fn open(p: &Value, state: Option<&str>) -> Session {
    let sv = Session::default();
    call(&sv, "doc_set", json!({ "project": p, "state": state }));
    sv
}

/// 種類を替えた文書と返事
fn change(p: &Value, q: Value) -> (Value, Value) {
    let sv = open(p, q["state"].as_str());
    let before = call(&sv, "doc_get", json!({}))["project"].clone();
    let r = call(&sv, "change_type", q);
    // 返すだけで、系は変えない
    assert_eq!(call(&sv, "doc_get", json!({}))["project"], before);
    call(&sv, "doc_edit", json!({ "ops": r["ops"] }));
    (call(&sv, "doc_get", json!({}))["project"].clone(), r)
}

/// 視野ごとの主光線の像の高さと、像側の F 値
fn light(p: &Value, state: &str, at: Option<f64>) -> Vec<f64> {
    let sv = open(p, Some(state));
    if let Some(z) = at {
        call(&sv, "motion_at", json!({ "at": { "zoom": z } }));
    }
    let s = call(&sv, "analyze", json!({ "cmd": "spot" }));
    let mut v: Vec<f64> = (s["spot"].as_array().unwrap().iter())
        .map(|f| f["chief"][1].as_f64().unwrap())
        .collect();
    let i = call(&sv, "analyze", json!({ "cmd": "info" }));
    v.push(i["image_fno"].as_f64().unwrap());
    v
}

/// 状態 states と、そこで選んだ動きの位置 at で、2 つの文書の光が相対 tol まで同じ
fn same_light(a: &Value, b: &Value, states: &[&str], at: &[Option<f64>], tol: f64) {
    for s in states {
        for z in at {
            let (x, y) = (light(a, s, *z), light(b, s, *z));
            for (i, (u, v)) in x.iter().zip(&y).enumerate() {
                assert!(
                    (u - v).abs() <= tol * u.abs().max(1e-3),
                    "{s} {z:?} {i}: {x:?} {y:?}"
                );
            }
        }
    }
}

const ALL: [&str; 4] = ["wide", "mid", "tele", "narrow"];
const NODES: [Option<f64>; 4] = [None, Some(0.0), Some(1.0), Some(2.0)];

fn keys(p: &Value) -> Vec<String> {
    let t = p["motions"][0]["values"].as_object().unwrap();
    t.keys().cloned().collect()
}

#[test]
fn every_state_and_every_position_of_a_motion_keep_their_image_heights() {
    let p = zoom();
    for kind in ["real_image_height", "paraxial_image_height"] {
        let (q, r) = change(&p, json!({ "fields": kind }));
        assert_eq!(r["left"], json!([]), "{r}");
        assert_eq!(q["fields"]["type"], kind);
        for s in q["states"].as_array().unwrap() {
            if let Some(f) = s["system"].get("fields") {
                assert_eq!(f["type"], kind, "{s}");
            }
        }
        same_light(&p, &q, &ALL, &NODES, 2e-5);
        // 戻しても同じ
        let (back, _) = change(&q, json!({ "fields": "angle" }));
        same_light(&p, &back, &ALL, &NODES, 4e-5);
    }
    // 表の点の間では、像高のほうを補間する（角度の補間とは少し違うだけで、角度の数を mm と読んだ値にはならない）
    let (q, _) = change(&p, json!({ "fields": "real_image_height" }));
    same_light(&p, &q, &["wide"], &[Some(0.5), Some(1.5)], 0.01);
}

#[test]
fn the_stop_size_keeps_the_f_number_of_every_state_and_position() {
    let mut p = zoom();
    p["blocks"][0]["id"] = json!("S");
    let (q, r) = change(&p, json!({ "aperture": "float" }));
    assert_eq!(r["left"], json!([]), "{r}");
    assert_eq!(q["aperture"]["type"], "float");
    let t = keys(&q);
    assert!(
        t.contains(&"S.semi".into()) && !t.contains(&"aperture/value".into()),
        "{t:?}"
    );
    same_light(&p, &q, &ALL, &NODES, 2e-5);
    let (back, _) = change(&q, json!({ "aperture": "fnum" }));
    // 絞りの面の径は、開口の種類が変わっても残る（径は面の物）
    assert!(keys(&back).contains(&"aperture/value".into()));
    same_light(&p, &back, &ALL, &NODES, 4e-5);
}

/// 名前の無い先頭の絞りの半径は、状態にも動きの表にも書けない。状態は前の種類のまま、表の量は残ったと返す
#[test]
fn a_table_that_cannot_be_converted_is_left_and_told() {
    let p = zoom();
    let (q, r) = change(&p, json!({ "aperture": "float" }));
    assert_eq!(r["left"], json!(["aperture/value"]), "{r}");
    assert!(r["notes"].to_string().contains("mid, tele"), "{r}");
    same_light(&p, &q, &ALL, &[None], 2e-5);
}

/// 動きの表は、もともと別の種類で自分の値を持つ状態にも当たる。前と同じ光にならなければ、その状態の名前を出す
#[test]
fn a_state_of_another_type_overruled_by_the_new_table_is_told() {
    let mut p = zoom();
    p["motions"][0]["values"] = json!({ "G2.shift": [0, 2, 5], "G3.shift": [0, 6, 14] });
    for s in p["states"].as_array_mut().unwrap() {
        s.as_object_mut().unwrap().remove("system");
    }
    p["states"][2]["system"] = json!({ "fields": {
        "type": "real_image_height", "points": [[0, 0], [0, 0.15], [0, 0.3]] } });
    let (q, r) = change(&p, json!({ "fields": "real_image_height" }));
    let at = Some(2.0);
    assert!((light(&p, "tele", at)[2] - 0.3).abs() < 1e-6);
    assert!(light(&q, "tele", at)[2] > 1.0, "{q}");
    let told = |n: &&Value| n.to_string().contains("not the same as before in tele (");
    assert!(
        r["notes"].as_array().unwrap().iter().any(|n| told(&n)),
        "{r}"
    );
    same_light(&p, &q, &["wide", "mid", "narrow"], &NODES, 2e-5);
}

#[test]
fn values_of_one_state_change_only_that_state_unless_a_motion_holds_them() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    let (q, _) = change(&p, json!({ "state": "mid", "fields": "real_image_height" }));
    assert_eq!(q["fields"], p["fields"]);
    assert_eq!(q["states"][2], p["states"][2]);
    assert_eq!(
        q["states"][1]["system"]["fields"]["type"],
        "real_image_height"
    );
    same_light(&p, &q, &ALL, &[None], 2e-5);
}

#[test]
fn unknown_or_missing_settings_are_errors() {
    let sv = open(&zoom(), None);
    for q in [
        json!({}),
        json!({"fields": "angle", "aperture": "float"}),
        json!({"fields": "furlong"}),
        json!({"kind": "angle"}),
        json!({"fields": "real_image_height", "state": "nowhere"}),
    ] {
        assert!(sv.call("change_type", &q, None).is_err(), "{q}");
    }
    // 同じ種類なら何もしない
    let r = call(&sv, "change_type", json!({ "fields": "angle" }));
    assert_eq!(r["ops"], json!([]));
}

/// 印の無い状態の視野を動きの表が別の値に替えることを知らせる。値が同じなら言わない
#[test]
fn a_motion_that_overrules_a_state_is_told() {
    let said = |p: &Value| {
        let sv = open(p, None);
        let v = call(&sv, "notices", json!({}));
        let l = v["notices"].as_array().unwrap().clone();
        let has = |n: &&Value| {
            n.to_string()
                .contains("replaces the fields or the aperture")
        };
        l.iter().find(has).map(Value::to_string)
    };
    let mut p = zoom();
    let t = said(&p).unwrap();
    assert!(
        t.contains("narrow") && t.contains("fields/points/2/1 3.000000 / 1.000000"),
        "{t}"
    );
    p["states"][3]["system"]["fields"] = p["fields"].clone();
    assert_eq!(said(&p), None);
}

/// いくつかの状態をまとめて替える: 前の変更を当てた文書に順に当て、どの状態も前と同じ光。換算できない変更だけ飛ばす
#[test]
fn a_list_of_changes_is_applied_in_order() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    let (q, r) = change(
        &p,
        json!({"changes": [
            {"state": null, "fields": "real_image_height"},
            {"state": "tele", "fields": "angle"},
            {"state": "nowhere", "fields": "angle"},
            {"state": "mid", "aperture": "epd"},
            {"state": "mid", "fields": "real_image_height"},
        ]}),
    );
    let of = |i: usize, k: &str| q["states"][i]["system"][k]["type"].clone();
    assert_eq!(q["fields"]["type"], "real_image_height");
    assert_eq!(
        (of(1, "fields"), of(2, "fields")),
        (json!("real_image_height"), json!("angle"))
    );
    assert_eq!(
        (of(1, "aperture"), of(2, "aperture")),
        (json!("epd"), json!("fnum"))
    );
    let c = r["changes"].as_array().unwrap();
    assert_eq!(
        (&c[0]["was"], &c[1]["was"]),
        (&json!("angle"), &json!("real_image_height"))
    );
    assert!(c[2]["error"].is_string() && c[4]["was"].is_null(), "{r}");
    same_light(&p, &q, &ALL, &[None], 4e-5);
}

/// ほかの状態の値のピックアップの視野も、種類を替えた後に前と同じ光
#[test]
fn picked_up_fields_keep_their_light() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    p["states"][2]["picks"] =
        json!([{"to": {"system": "fields/points/2/1"}, "from": "wide", "scale": 0.5}]);
    for q in [
        json!({"fields": "real_image_height"}),
        json!({"state": "wide", "fields": "real_image_height"}),
        json!({"state": "tele", "fields": "real_image_height"}),
    ] {
        let (q, r) = change(&p, q);
        assert!(
            r["notes"].to_string().contains("fields/points/2/1 (tele)"),
            "{r}"
        );
        same_light(&p, &q, &ALL, &[None], 2e-5);
    }
}

/// ピックアップの鎖（wide → mid → tele）: 途中の状態だけ替えても、その先の状態は前と同じ光
#[test]
fn a_chain_of_picked_up_fields_keeps_its_light() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    for (i, from, k) in [(1, "wide", 0.8), (2, "mid", 0.5)] {
        p["states"][i]["picks"] =
            json!([{"to": {"system": "fields/points/2/1"}, "from": from, "scale": k}]);
    }
    for (q, tele) in [
        (json!({"state": "mid", "fields": "real_image_height"}), true),
        (
            json!({"state": "wide", "fields": "real_image_height"}),
            false,
        ),
        (
            json!({"state": "tele", "fields": "real_image_height"}),
            true,
        ),
        (json!({"fields": "real_image_height"}), true),
    ] {
        let (q, r) = change(&p, q);
        let told = r["notes"].to_string().contains("fields/points/2/1 (tele)");
        assert_eq!(told, tele, "{r}");
        same_light(&p, &q, &ALL, &[None], 2e-5);
    }
}

/// 絞りの半径のピックアップ（鎖も）は、絞りの径への換算で書いた半径を上書きしない。もともと絞りの径を使う状態が写す・
/// 受け継ぐ半径も前のまま
#[test]
fn picked_up_stop_radii_keep_their_light() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    p["blocks"][0]["id"] = json!("S");
    let pick = |from: &str| json!([{"to": {"block": "S", "item": "semi"}, "from": from}]);
    let mut one = p.clone();
    one["states"][2]["picks"] = pick("wide");
    let mut chain = one.clone();
    chain["states"][1]["picks"] = pick("wide");
    chain["states"][2]["picks"] = pick("mid");
    let mut float = p.clone();
    float["states"][2]["system"]["aperture"] = json!({"type": "float", "value": 0});
    let mut follows = float.clone();
    follows["states"][2]["picks"] = pick("mid");
    for (p, picked) in [(one, true), (chain, true), (float, false), (follows, true)] {
        for q in [
            json!({"aperture": "float"}),
            json!({"state": "mid", "aperture": "float"}),
            json!({"state": "tele", "aperture": "float"}),
        ] {
            let (after, r) = change(&p, q.clone());
            same_light(&p, &after, &ALL, &[None], 2e-5);
            if q["state"].is_null() && picked {
                assert!(r["notes"].to_string().contains("S.semi (tele)"), "{r}");
            }
        }
    }
}

/// 絞りのあるレンズを反転した状態でも、換算した半径は絞りの面に書き、その面のピックアップだけを外す（番号は基本の向き）
#[test]
fn picked_up_stop_radii_of_a_turned_lens_keep_their_light() {
    let mut p = zoom();
    p.as_object_mut().unwrap().remove("motions");
    p["blocks"][0] = json!({"type": "lens", "id": "S", "stop": 0, "source": {"surfaces": [
        {"radius": 900, "semi": 4, "t": 1, "medium": 1.5168}, {"radius": 1000, "semi": 4}]}});
    p["states"][2]["set"]["S"] = json!({"reversed": true});
    // 反転した tele で光が先に当たる（絞りの）面は、基本の向きの面 1
    let pick =
        |i: usize| json!({"to": {"block": "S", "surface": i, "field": "semi"}, "from": "wide"});
    p["states"][2]["picks"] = json!([pick(0), pick(1)]);
    for q in [
        json!({"aperture": "float"}),
        json!({"state": "tele", "aperture": "float"}),
    ] {
        let (after, r) = change(&p, q);
        same_light(&p, &after, &ALL, &[None], 2e-5);
        assert!(r["notes"].to_string().contains("S:1.semi (tele)"), "{r}");
        let left = after["states"][2]["picks"].as_array().unwrap();
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0]["to"]["surface"], json!(0));
    }
}
