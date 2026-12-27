//! `lensbench_docedit::doc_open` の試験: 開くときの文書の形（期待値）。前の開き方（組合せを通す）との照合は GUI の
//! `opened_doc_matches_the_combination_path`

use lensbench_docedit::doc_open::{empty, open};
use serde_json::{json, Value};
use std::path::Path;

fn blocks(v: Value) -> Result<Value, String> {
    let mut p =
        json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 } });
    p["blocks"] = v;
    open(&p, Path::new("")).map(|q| serde_json::to_value(q.blocks).unwrap())
}

fn lens(id: Option<&str>) -> Value {
    let mut b = json!({ "type": "lens", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7" }, { "radius": -20 }] } });
    if let Some(id) = id {
        b["id"] = json!(id);
    }
    b
}

/// 絞りが無ければ前の絞り（EPD なら入射瞳径の半分）と空気 0 を最初の要素の頂点に（展開の仮の絞りと同じ所）。先頭の
/// id の無い空気は外し、物体が有限の距離なら物体距離（状態の分も）に足す。媒質のある先頭の空気は残す
#[test]
fn a_document_without_a_stop_gets_the_lead_stop() {
    let got =
        blocks(json!([{ "type": "air", "t": 7 }, lens(Some("A")), { "type": "air", "t": 9 }]))
            .unwrap();
    let want = json!([{ "type": "stop", "semi": 2.0 }, { "type": "air", "t": 0.0 }, lens(Some("A")),
                      { "type": "air", "t": 9.0 }]);
    assert_eq!(got, norm(want));
    let p = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "object_distance": 100, "states": [{ "name": "near", "system": { "object_distance": 50 } }],
        "blocks": [{ "type": "air", "t": 7 }, lens(Some("A")), { "type": "air", "t": 9 }] });
    let q = open(&p, Path::new("")).unwrap();
    assert_eq!(q.object_distance, Some(107.0));
    assert_eq!(q.states[0].system["object_distance"], json!(57.0));
    let got = blocks(json!([{ "type": "air", "t": 7, "medium": 1.33 }, lens(Some("A"))])).unwrap();
    assert_eq!(got[0]["t"], 7.0, "{got}");
    assert_eq!(got[1]["type"], "stop", "{got}");
    assert_eq!(got[2]["t"], 0.0, "{got}");
    // 絞りがあれば足さない（先頭の空気もそのまま）
    let got = blocks(json!([{ "type": "air", "t": 7 }, { "type": "stop", "id": "S", "semi": 1 }]))
        .unwrap();
    assert_eq!(got[0]["t"], 7.0);
    assert_eq!(got.as_array().unwrap().len(), 2, "{got}");
}

/// id の無い要素は種類の頭と番号（持つ id とは重ならない）。前の絞りは要素でない
#[test]
fn elements_without_an_id_are_named() {
    let got = blocks(json!([
        { "type": "stop", "semi": 2 }, { "type": "air", "t": 1 },
        lens(None), { "type": "air", "t": 1 }, lens(Some("L1")), { "type": "air", "t": 1 }, lens(None)
    ]))
    .unwrap();
    let ids: Vec<&Value> = got.as_array().unwrap().iter().map(|b| &b["id"]).collect();
    assert_eq!(ids[0], &Value::Null);
    assert_eq!(
        [ids[2], ids[4], ids[6]],
        [&json!("L2"), &json!("L1"), &json!("L3")]
    );
}

/// 間に空気の無い要素の間に空気 0 を置く
#[test]
fn elements_next_to_each_other_get_a_zero_air() {
    let got = blocks(json!([{ "type": "stop", "id": "S", "semi": 2 }, lens(Some("A"))])).unwrap();
    assert_eq!(got[1], json!({ "type": "air", "t": 0.0 }));
}

/// 組合せで書けなかった形は前と同じく断る
#[test]
fn shapes_the_combination_could_not_write_are_refused() {
    let two_airs = blocks(
        json!([{ "type": "air", "t": 1 }, { "type": "air", "t": 2, "medium": 1.33 },
                                 lens(Some("A"))]),
    );
    assert!(two_airs.unwrap_err().contains("can't be joined"));
    let bs = json!({ "type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7",
                     "ports": { "b": [{ "type": "air", "t": 5 }, lens(Some("B1"))] } });
    let after = blocks(
        json!([{ "type": "stop", "id": "S", "semi": 2 }, { "type": "air", "t": 1 }, bs,
                              { "type": "air", "t": 3 }]),
    );
    assert_eq!(after.unwrap_err(), "blocks after a branched splitter");
}

/// 状態の数（群の移動・空気・偏心・傾き）は小数に、基本と同じ経路は外す
#[test]
fn state_values_are_written_as_the_combination_wrote_them() {
    let p = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [{ "type": "stop", "id": "S", "semi": 2 }, { "type": "air", "id": "a", "t": 1 }, lens(Some("A"))],
        "states": [{ "name": "x", "set": { "a": { "t": 5 }, "A": { "decenter": [0, 1] } },
                     "system": { "object_distance": 500 } }] });
    let q = serde_json::to_value(open(&p, Path::new("")).unwrap()).unwrap();
    let st = &q["states"][0];
    assert!(
        st["set"]["a"]["t"].is_f64() && st["set"]["A"]["decenter"][0].is_f64(),
        "{st}"
    );
    assert!(st["system"]["object_distance"].is_f64(), "{st}");
}

/// 空の文書は前の絞りと空気だけ
#[test]
fn the_empty_document_has_only_the_lead_stop() {
    let p = serde_json::to_value(empty()).unwrap();
    assert_eq!(
        p["blocks"],
        json!([{ "type": "stop", "semi": 2.5 }, { "type": "air", "t": 2.0 }])
    );
    assert_eq!(p["aperture"], json!({ "type": "epd", "value": 5.0 }));
}

/// `set` の無い状態があっても、ほかの状態の `off` をブロックへ移して開く（空の `set` を作って読めなくしない）
#[test]
fn a_state_without_set_opens_next_to_a_state_with_off() {
    let p = json!({ "wavelengths": [{ "um": 0.55 }], "aperture": { "type": "epd", "value": 4 },
        "blocks": [lens(Some("A")), { "type": "air", "t": 7 }, lens(Some("B")), { "type": "air", "t": 9 }],
        "states": [{ "name": "full" }, { "name": "less", "set": { "B": { "on": false, "off": "air" } } }] });
    let q = open(&p, Path::new("")).unwrap();
    assert!(q.states[0].set.is_empty());
    let b = lensbench_project::doc_ops::find_block(&q.blocks, "B").unwrap();
    assert_eq!(serde_json::to_value(b).unwrap()["off"], "air");
    assert!(!q.states[1].set["B"].contains_key("off"));
}

/// 型を通した書き方（既定の値を書かない、数は小数）
fn norm(v: Value) -> Value {
    let bs: Vec<lensbench_project::Block> = serde_json::from_value(v).unwrap();
    serde_json::to_value(bs).unwrap()
}

/// 要素の無い新しい文書の、前の絞りからの間隔は、絞りの後の空気の厚み（面の表の STO の厚みと同じ）
#[test]
fn the_front_gap_of_an_empty_document_is_its_air() {
    use lensbench_docedit::doc_view::DocView;
    use lensbench_docedit::selection::FRONT_GAP;
    let v = DocView::build(&empty(), None, &Default::default());
    assert_eq!(v.gap(FRONT_GAP), Some(2.0));
}
