//! 状態の値の試験: 開いた文書が状態の値（群の ON/OFF・置き方、欄の無い値）を書いたまま持つ、要素を分け直すと今の
//! ブロックが受けない状態の値を書かない、取り込みの群・ブロックの作り直しの要素の欄（`Block`）

use super::doc_look::kinds;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::*;
use lensbench_project::Project;
use serde_json::Value;

fn open(v: &Value) -> Project {
    lensbench_docedit::doc_open::open(v, std::path::Path::new(".")).unwrap()
}

/// 開いた文書の JSON（元と同じ。比べる形は `canon`）
fn kept(v: &Value) -> Value {
    let out = serde_json::to_value(open(v)).unwrap();
    let want = lensbench_docedit::doc_from::prepare(v, std::path::Path::new("."));
    assert_eq!(
        super::canon::canon(&want).unwrap(),
        super::canon::canon(&out).unwrap()
    );
    out
}

/// 群の状態ごとの ON/OFF・偏心・傾きも群の欄で持ち、開いても状態の set のまま
#[test]
fn group_on_and_place_in_states_round_trip() {
    let lens = serde_json::json!({ "type": "lens", "id": "A", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
            { "type": "group", "id": "G", "tilt": [1, 0, 0], "blocks": [lens] }, { "type": "air", "t": 10 }],
        "states": [{ "name": "S", "set": { "G": { "on": false, "decenter": [0.5, 0], "tilt": [2, 0, 0] } } }]
    });
    let out = kept(&v);
    assert!(kinds(&open(&v)).iter().all(|k| *k != ElemKind::Raw));
    assert_eq!(out["blocks"][2]["tilt"], serde_json::json!([1.0, 0.0, 0.0]));
    let g = &out["states"][0]["set"]["G"];
    assert_eq!(g["on"], false);
    assert_eq!(g["decenter"], serde_json::json!([0.5, 0.0]));
    assert_eq!(g["tilt"], serde_json::json!([2.0, 0.0, 0.0]));
}

/// 欄の無い状態の値（玉の反転・空気の媒質）も開け、書いたまま持つ
#[test]
fn block_state_values_without_fields_round_trip() {
    let lens = serde_json::json!({ "type": "lens", "id": "L1", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let set = serde_json::json!({
        "L1": { "reversed": true },
        "A1": { "t": 6.0, "medium": "N-SF11" },
        "G": { "on": false }
    });
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, lens,
            { "type": "air", "id": "A1", "t": 5 },
            { "type": "group", "id": "G", "blocks": [{ "type": "lens", "id": "L2", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } }] },
            { "type": "air", "t": 10 }],
        "states": [{ "name": "s", "set": set.clone() }]
    });
    assert!(kinds(&open(&v)).iter().all(|k| *k != ElemKind::Raw));
    assert_eq!(kept(&v)["states"][0]["set"], set);
}

/// 状態に傾きだけ・偏心だけを書いた玉・群も開け、書いた項目だけを持つ
#[test]
fn state_place_with_one_item_opens() {
    let lens = |id: &str| {
        serde_json::json!({ "type": "lens", "id": id, "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } })
    };
    for set in [
        serde_json::json!({ "L1": { "tilt": [1, 0, 0] }, "G": { "decenter": [0.5, 0] } }),
        serde_json::json!({ "L1": { "decenter": [0.2, 0] }, "G": { "tilt": [0, 2, 0] } }),
    ] {
        let v = serde_json::json!({
            "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, lens("L1"), { "type": "air", "t": 5 },
                { "type": "group", "id": "G", "blocks": [lens("L2")] }, { "type": "air", "t": 10 }],
            "states": [{ "name": "s", "set": set.clone() }]
        });
        let out = kept(&v);
        for id in ["L1", "G"] {
            let got: Vec<&String> = out["states"][0]["set"][id]
                .as_object()
                .unwrap()
                .keys()
                .collect();
            let want: Vec<&String> = set[id].as_object().unwrap().keys().collect();
            assert_eq!(got, want, "{id}");
        }
    }
}

/// 状態の値を今のブロックが受けない分け直し（状態で反転した玉を面の並びにする）は断る。外すとその状態が
/// 反転しない系で計算される（レビュー指摘）
#[test]
fn state_values_the_new_block_does_not_take_are_refused() {
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 },
                { "radius": -20, "semi": 5 }] } },
            { "type": "air", "t": 10 }],
        "states": [{ "name": "s", "set": { "L1": { "reversed": true } } }]
    });
    // 状態で反転したレンズを面の並びにすると反転を書けない。外すと反転しない系で計算されるので断る
    let r = lensbench_docedit::reshape::reshape_doc(&open(&v), "L1", 0, "", false).unwrap();
    assert!(r.is_err(), "{r:?}");
}

/// .zmx の取り込みの群は取り込みのブロックの groups にある。作りかけの群（面の範囲なし）は書き出さず、
/// id の無い群は名前を id に書く。群を並べ替えても基本の移動は同じ id の群に残る
#[test]
fn import_groups_live_in_the_block() {
    use serde_json::json;
    let mut p = Block::new(ElemKind::ZmxRange);
    let g = |from: usize, to: usize, name: &str| ZGroup {
        from,
        to,
        name: name.into(),
        ..Default::default()
    };
    p.set_zgroups(&[g(2, 3, "G1"), g(0, 0, "")]);
    assert_eq!(p.zgroups().len(), 2);
    let b = p.block("Z");
    assert_eq!(
        b["groups"],
        json!([{"id": "G1", "name": "G1", "from": 2, "to": 3}])
    );
    // 基本の移動はブロックの群の値（開いたプロジェクトの値）
    let mut p = lensbench_docedit::elem::raw::read_block(
        &json!({"type": "import", "source": {"file": {"path": ""}},
            "groups": [{"id": "G1", "from": 2, "to": 3, "shift": 1.5}]}),
    )
    .unwrap();
    p.with_zgroups(|gs| {
        gs.insert(
            0,
            ZGroup {
                from: 5,
                to: 6,
                name: "G0".into(),
                ..Default::default()
            },
        )
    });
    assert_eq!(p.zgroup_shift(1), Some(1.5));
    assert_eq!(p.zgroup_shift(0), Some(0.0));
}

/// 取り込みの中の群の面の上書き（群の最初の面から数える）は、範囲を後ろへ広げても残り、最初の面を動かす・範囲を
/// 狭めると外れる（前は残って指す面がずれた）
#[test]
fn import_group_faces_follow_the_range() {
    use serde_json::json;
    let edits = |p: &Block| p.block("Z")["groups"][0]["surface_edits"].clone();
    let fresh = || {
        lensbench_docedit::elem::raw::read_block(
            &json!({"type": "import", "source": {"file": {"path": ""}},
                "groups": [{"id": "G1", "from": 2, "to": 4,
                    "surface_edits": [{"surface": 1, "set": {"radius": 50.0}}]}]}),
        )
        .unwrap()
    };
    let mut p = fresh();
    assert!(edits(&p).is_array());
    p.with_zgroups(|gs| gs[0].to = 6);
    assert!(edits(&p).is_array(), "grown at the back");
    for (from, to) in [(3, 6), (2, 3)] {
        let mut p = fresh();
        p.with_zgroups(|gs| (gs[0].from, gs[0].to) = (from, to));
        assert!(edits(&p).is_null(), "{from}..{to}");
    }
}

/// 要素のブロックを作り直しても（ブロックの差し替え）要素の id は変わらない
#[test]
fn replacing_a_block_keeps_the_element_id() {
    let mut p = lensbench_docedit::elem::raw::read_block(
        &serde_json::json!({ "type": "stop", "id": "S9", "semi": 2 }),
    )
    .unwrap();
    *p.id_mut() = "S9".into();
    p.set_block(raw::read_block(&serde_json::json!({ "type": "stop", "semi": 3 })).unwrap());
    assert_eq!((p.id(), p.semi()), ("S9", 3.0));
}

/// 状態で変えた面を消すと（`doc_edit::face_count_ops`）、状態の面の上書きは消えた面を指さず、状態の系は基本と同じ
#[test]
fn removing_an_edited_face_drops_the_state_list() {
    use serde_json::json;
    for base_k in [false, true] {
        let mut s = vec![json!({ "surface": 1, "set": { "radius": 40.0 } })];
        let mut b = json!({ "type": "surfaces", "id": "S1", "surfaces": [
            { "radius": 30, "t": 2 }, { "radius": -30, "t": 0 }] });
        if base_k {
            let k = json!({ "surface": 0, "set": { "conic": -0.5 } });
            b["surface_edits"] = json!([k]);
            s.insert(0, k);
        }
        let v = serde_json::json!({
            "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, b, { "type": "air", "t": 10 }],
            "states": [{ "name": "A", "set": { "S1": { "surface_edits": s } } }]
        });
        let p = open(&v);
        let ops = lensbench_docedit::doc_edit::face_count_ops(&p, None, "S1", 1, true).unwrap();
        let q = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
        let out = serde_json::to_value(&q).unwrap();
        let es = &out["states"][0]["set"]["S1"]["surface_edits"];
        if !base_k {
            // 対象の面がすべて消えたら、空の `surface_edits` を残さない
            assert!(es.is_null(), "empty list kept: {out}");
        }
        assert!(
            es.as_array()
                .is_none_or(|a| a.iter().all(|e| e["surface"] != 1)),
            "base k {base_k}: {out}"
        );
        let dir = super::doc_look::root();
        let glass = super::doc_look::glass();
        let sys = |p: &Project| format!("{:?}", super::doc_look::system(p, &dir, &glass).surfaces);
        assert_eq!(sys(&q.with_state("A").unwrap()), sys(&q), "base k {base_k}");
    }
}
