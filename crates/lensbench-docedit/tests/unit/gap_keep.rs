//! 要素を動かす・外すときの間隔の決まり（`gap_keep`）: 間隔の合計が変わらない、後へ動かして前へ動かすと元に戻る

use lensbench_docedit::doc_edit::{remove_elem_ops, swap_ops};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::port_edit::{port_ops, PortEdit};
use lensbench_docedit::tree_move::{move_ops, Spot};
use lensbench_project::doc_ops::apply;
use lensbench_project::{Block, Project};
use serde_json::{json, Value};

use super::expect::docs;

fn doc(blocks: Value, more: Value) -> Project {
    let mut v = json!({
        "wavelengths": [{ "um": 0.55 }],
        "aperture": { "type": "epd", "value": 4.0 },
        "blocks": blocks,
    });
    let m = v.as_object_mut().unwrap();
    m.extend(more.as_object().unwrap().clone());
    Project::from_json(&v.to_string()).unwrap()
}

fn plate(id: &str) -> Value {
    json!({ "type": "surfaces", "id": id, "surfaces": [
        { "c": 0.0, "t": 3.0, "medium": "N-BK7" }, { "c": 0.0, "t": 0.0 }
    ] })
}

fn stop() -> Value {
    json!({ "type": "stop", "semi": 2.0 })
}

fn air(t: f64) -> Value {
    json!({ "type": "air", "t": t })
}

/// 状態 state の文書
fn at_state(p: &Project, state: Option<&str>) -> Project {
    match state {
        Some(n) => p.with_state(n).unwrap(),
        None => p.clone(),
    }
}

/// 並びの要素の id と空気の厚さ（状態 state）
fn list(p: &Project, state: Option<&str>) -> Vec<String> {
    let q = at_state(p, state);
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                Block::Air { t, .. } => out.push(format!("{t}")),
                Block::Group { id, blocks, .. } => {
                    out.push(format!("{id}("));
                    walk(blocks, out);
                    out.push(")".into());
                }
                _ => out.push(b.id().to_string()),
            }
        }
    }
    let mut out = Vec::new();
    walk(&q.blocks, &mut out);
    out
}

fn swap(p: &Project, id: &str, dir: i32) -> Project {
    apply(p, &swap_ops(p, id, dir).unwrap().unwrap()).unwrap()
}

fn remove(p: &Project, id: &str) -> Project {
    apply(p, &remove_elem_ops(p, id).unwrap().unwrap()).unwrap()
}

/// 40 mm の間に入れた平板を隣の要素の後ろへ動かすと、前の間は 40 mm に戻る。前へ動かすと元の文書
#[test]
fn moving_a_plate_leaves_the_old_gap_whole() {
    let p = doc(
        json!([
            stop(),
            air(10.0),
            plate("A"),
            air(30.0),
            plate("B"),
            air(50.0),
            plate("C"),
            air(7.0)
        ]),
        json!({}),
    );
    let q = swap(&p, "A", 1);
    let want = ["", "40", "B", "12.5", "A", "37.5", "C", "7"];
    assert_eq!(list(&q, None), want);
    assert_eq!(swap(&q, "A", -1), p);
    // 最後の要素の後ろへ動かしても、像面までの長さは同じ
    let q = swap(&p, "B", 1);
    let want = ["", "10", "A", "80", "C", "2.625", "B", "4.375"];
    assert_eq!(list(&q, None), want);
    assert_eq!(swap(&q, "B", -1), p);
}

/// 先頭に間隔の無い並び（無限遠の物体、前の絞りも無い）: 先頭の要素を動かしても合計は変わらず、戻すと元の文書になる
#[test]
fn moving_the_first_element_keeps_the_total() {
    let mut first = plate("A");
    first["stop"] = json!(0);
    let p = doc(
        json!([
            first,
            air(10.0),
            plate("B"),
            air(30.0),
            plate("C"),
            air(50.0)
        ]),
        json!({}),
    );
    let q = swap(&p, "A", 1);
    assert_eq!(list(&q, None), ["B", "10", "A", "30", "C", "50"]);
    assert_eq!(swap(&q, "A", -1), p);
    // 後ろの要素を先頭へ動かしても同じ並び
    assert_eq!(list(&swap(&p, "B", -1), None), list(&q, None));
    let r = swap(&q, "A", 1);
    assert_eq!(list(&r, None)[..3], ["B", "40", "C"]);
    assert!((total(&r, None) - total(&p, None)).abs() < 1e-9);
    // 前の絞りのすぐ後（間隔 0）に置いた先頭も同じ。0 を分けて隣に触れさせない
    let z = doc(
        json!([
            stop(),
            air(0.0),
            plate("A"),
            air(10.0),
            plate("B"),
            air(30.0)
        ]),
        json!({}),
    );
    let q = swap(&z, "A", 1);
    assert_eq!(list(&q, None), ["", "0", "B", "10", "A", "30"]);
    assert_eq!(swap(&q, "A", -1), z);
    assert_eq!(list(&remove(&z, "A"), None), ["", "10", "B", "30"]);
    // 外すと、前に間隔が無いので後ろの間隔も無くなる
    assert_eq!(list(&remove(&p, "B"), None), ["A", "40", "C", "50"]);
}

/// 外すと、後ろの間隔は前の間隔に足される（前の絞りの後・有限の物体までの距離・面の並びの最後の厚みも）
#[test]
fn removing_an_element_keeps_its_gaps() {
    let blocks = json!([
        stop(),
        air(10.0),
        plate("A"),
        air(30.0),
        plate("B"),
        air(50.0)
    ]);
    let p = doc(blocks, json!({}));
    assert_eq!(list(&remove(&p, "A"), None), ["", "40", "B", "50"]);
    assert_eq!(list(&remove(&p, "B"), None), ["", "10", "A", "80"]);
    // 1 つも残らなければ、絞りの後は元のまま
    let none = remove(&remove(&p, "B"), "A");
    assert_eq!(list(&none, None), ["", "10"]);
    let mut b = plate("A");
    b["surfaces"][1]["t"] = json!(4.0);
    b["stop"] = json!(0);
    let mut c = plate("C");
    c["stop"] = json!(null);
    c.as_object_mut().unwrap().remove("stop");
    let p = doc(
        json!([b, air(30.0), c, air(50.0)]),
        json!({ "object_distance": 100.0 }),
    );
    let q = remove(&p, "A");
    assert_eq!(q.object_distance, Some(134.0));
}

/// 有限の物体の系で、先頭の要素を含む物を先頭へ動かしても、物体からの合計は変わらない。群から出るだけなら物体距離もそのまま
#[test]
fn moving_the_first_element_to_the_front_keeps_the_object_distance() {
    let mut a = plate("A");
    a["stop"] = json!(0);
    let group = json!({ "type": "group", "id": "G", "blocks": [a, air(20.0), plate("B")] });
    let p = doc(
        json!([
            group,
            air(30.0),
            plate("C"),
            air(50.0),
            plate("D"),
            air(9.0)
        ]),
        json!({ "object_distance": 100.0 }),
    );
    let go = |ids: &[&str], to: Spot| {
        let ids: Vec<String> = ids.iter().map(|x| x.to_string()).collect();
        let q = apply(&p, &move_ops(&p, &GuiView::default(), &ids, &to).unwrap()).unwrap();
        let sum = total(&q, None);
        assert!((sum - 209.0).abs() < 1e-6, "{ids:?} {to:?}: {sum}");
        q
    };
    for to in [Spot::Front, Spot::Before("G".into())] {
        let q = go(&["A"], to);
        assert_eq!(q.object_distance, Some(100.0));
        assert_eq!(
            list(&q, None),
            ["A", "20", "G(", "B", ")", "30", "C", "50", "D", "9"]
        );
    }
    let front: [&[&str]; 4] = [&["A", "C"], &["A", "B"], &["C", "D"], &["B"]];
    for ids in front {
        assert_eq!(go(ids, Spot::Front).object_distance, Some(100.0));
    }
    let q = go(&["A", "D"], Spot::Before("B".into()));
    assert_eq!(q.object_distance, Some(100.0));
}

/// 有限の物体の系で先頭を隣と入れ替えると、間隔は元の所に残り、戻すと元の文書になる
#[test]
fn swapping_the_first_element_before_a_near_object_comes_back() {
    let mut e = plate("E");
    e["stop"] = json!(0);
    let p = doc(
        json!([e, air(3.6), plate("F"), air(15.6), plate("H"), air(40.0)]),
        json!({ "object_distance": 150.0,
            "states": [{ "name": "far", "system": { "object_distance": null } }] }),
    );
    let q = swap(&p, "E", 1);
    assert_eq!(q.object_distance, Some(150.0));
    assert_eq!(list(&q, None), ["F", "3.6", "E", "15.6", "H", "40"]);
    let back = swap(&q, "E", -1);
    assert_eq!(back.object_distance, Some(150.0));
    assert_eq!(list(&back, None), list(&p, None));
    assert_eq!(back.states, p.states);
}

/// BS の口の先の頭の空気に名前が無くても、状態ごとに違う間隔を受け取る（名前が付く）
#[test]
fn the_head_of_a_port_takes_gaps_of_states() {
    let mut named = air(30.0);
    named["id"] = json!("A_air");
    let port = json!([air(10.0), plate("A"), named, plate("B"), air(50.0)]);
    let bs = json!({ "type": "splitter", "id": "BS", "form": "cube", "size": 20, "glass": "N-BK7",
        "ratio": 0.5, "ports": { "b": port } });
    let p = doc(
        json!([bs]),
        json!({ "states": [{ "name": "T", "set": { "A_air": { "t": 20.0 } } }] }),
    );
    let ops = port_ops(
        &p,
        &PortEdit::Remove {
            bs: "BS".into(),
            port: 0,
            id: "A".into(),
        },
    );
    let q = apply(&p, &ops.unwrap().unwrap()).unwrap();
    let head = |s: Option<&str>| {
        let q = s.map_or(q.clone(), |s| q.with_state(s).unwrap());
        let Some(Block::Splitter { spec, .. }) = q.blocks.iter().find(|b| b.id() == "BS") else {
            panic!("BS");
        };
        let Block::Air { id, t, .. } = &spec.ports.b[0] else {
            panic!("air");
        };
        (id.clone(), *t)
    };
    assert_eq!(head(None), ("BS_b_air".to_string(), 40.0));
    assert_eq!(head(Some("T")), ("BS_b_air".to_string(), 30.0));
}

/// 状態のピックアップで決まる間隔も、合計を保つ。ピックアップは残り、要る分だけオフセットが変わる
#[test]
fn gaps_of_state_pickups_keep_the_total() {
    let named = |id: &str, t: f64| json!({ "type": "air", "id": id, "t": t });
    let to = |id: &str| json!({ "block": id, "item": "t" });
    let p = doc(
        json!([
            stop(),
            air(5.0),
            plate("E0"),
            named("A0", 10.0),
            plate("E1"),
            named("A1", 20.0),
            plate("E2"),
            named("A2", 30.0)
        ]),
        json!({ "object_distance": 100.0, "states": [
            { "name": "twice", "picks": [{ "to": to("A0"), "scale": 2.0 }] },
            { "name": "same", "picks": [{ "to": to("A0") }, { "to": to("A1") }] },
            // A2 は A1 と逆に動き、元の行ごと外れることもある
            { "name": "chain", "picks": [
                { "to": to("A1"), "from": "twice", "src": to("A0") },
                { "to": to("A2"), "from": "chain", "src": to("A1"), "scale": -1.0, "offset": 60.0 }] },
            { "name": "tilt", "picks": [
                { "to": { "block": "E0", "item": "decenter/0" }, "src": to("A0"), "scale": 0.01 }] },
            { "name": "own", "set": { "A0": { "t": 14.0 } } },
            { "name": "far", "picks": [{ "to": { "system": "object_distance" }, "scale": 3.0 }] }] }),
    );
    let states: Vec<Option<&str>> = std::iter::once(None)
        .chain(p.states.iter().map(|s| Some(s.name.as_str())))
        .collect();
    let same = |q: &Project, what: &str| {
        for s in &states {
            let (a, b) = (total(&p, *s), total(q, *s));
            assert!((a - b).abs() < 1e-9, "{what} {s:?}: {a} -> {b}");
        }
    };
    let go = |id: &str, to: Spot| {
        let ops = move_ops(&p, &GuiView::default(), &[id.to_string()], &to).unwrap();
        apply(&p, &ops).unwrap()
    };
    for id in ["E0", "E1", "E2"] {
        for to in [Spot::Front, Spot::End, Spot::After("E1".into())] {
            same(&go(id, to.clone()), &format!("{id} {to:?}"));
        }
        same(&remove(&p, id), &format!("remove {id}"));
    }
    let q = go("E1", Spot::End);
    // 間隔を元にした偏心も、値は変わらない
    let dec = |p: &Project| {
        let s = p.with_state("tilt").unwrap();
        let b = lensbench_docedit::doc_edit::find_block(&s.blocks, "E0").unwrap();
        serde_json::to_value(b).unwrap()["decenter"][0]
            .as_f64()
            .unwrap()
    };
    assert!((dec(&p) - 0.1).abs() < 1e-12 && (dec(&q) - 0.1).abs() < 1e-9);
    let pick = &q.states[0].picks[0];
    assert_eq!((pick.scale, pick.offset), (2.0, -20.0));
    // 基本と同じ間隔の状態は、ピックアップもそのまま
    assert_eq!(q.states[1].picks, p.states[1].picks);
    assert_eq!(q.states[5].picks, p.states[5].picks);
    // 間に足すと、どの状態でも半分ずつ
    let edit = FigEdit::Insert {
        at: 1,
        pick: Box::new(serde_json::from_value(plate("N")).unwrap()),
        air: 5.0,
        split: true,
        lock: false,
    };
    for s in &states {
        let q = apply(&p, &fig_ops(&p, *s, &edit).unwrap().unwrap()).unwrap();
        same(&q, &format!("insert {s:?}"));
        // 見ている状態によらず同じ文書になる
        assert_eq!(list(&q, None)[2..6], ["E0", "5", "S1", "5"]);
        assert_eq!(list(&q, Some("own"))[2..6], ["E0", "7", "S1", "7"]);
        assert_eq!(q.states[5].set.len(), 0);
    }
}

/// 空気が 2 つ続く所（要素の後ろ・群の最後の空気と群の後ろの空気・口の先）へ間に足しても、合計は変わらず和を半分ずつに分ける
#[test]
fn inserting_between_two_airs_keeps_the_total() {
    let group = |v: Value| json!({ "type": "group", "id": "G", "blocks": v });
    let named = |t: f64| json!({ "type": "air", "id": "A", "t": t });
    let bs = |port: Value| {
        json!({ "type": "splitter", "id": "BS", "form": "cube", "size": 10,
            "glass": "N-BK7", "ports": { "b": port } })
    };
    let cases = [
        json!([plate("E0"), named(10.0), air(2.0), plate("E1"), air(20.0)]),
        json!([
            group(json!([plate("E0"), named(4.0)])),
            air(8.0),
            plate("E1"),
            air(20.0)
        ]),
        json!([
            plate("E0"),
            named(4.0),
            group(json!([air(8.0), plate("E1")])),
            air(20.0)
        ]),
        // 口の先の 2 つ目の要素の前と、頭の空気
        json!([bs(json!([
            air(30.0),
            plate("E0"),
            named(4.0),
            air(8.0),
            plate("E1"),
            air(20.0)
        ]))]),
        json!([bs(json!([named(4.0), air(8.0), plate("E1"), air(20.0)]))]),
    ];
    for (n, blocks) in cases.into_iter().enumerate() {
        for states in [
            json!([]),
            json!([{ "name": "own", "set": { "A": { "t": 6.0 } } }]),
        ] {
            let p = doc(blocks.clone(), json!({ "states": states }));
            let at = (lensbench_project::rows::rows(&p).iter())
                .position(|r| r.id == "E1")
                .unwrap();
            let edit = FigEdit::Insert {
                at,
                pick: Box::new(serde_json::from_value(plate("N")).unwrap()),
                air: 5.0,
                split: true,
                lock: false,
            };
            for s in std::iter::once(None).chain(p.states.iter().map(|s| Some(s.name.as_str()))) {
                let q = apply(&p, &fig_ops(&p, s, &edit).unwrap().unwrap()).unwrap();
                let was = lensbench_project::rows::rows(&at_state(&p, s))[at].before;
                let rs = lensbench_project::rows::rows(&at_state(&q, s));
                let got = (rs[at].id.as_str(), rs[at].before, rs[at].after);
                assert_eq!(got, ("S1", was / 2.0, was / 2.0), "{n} {s:?}");
                assert_eq!(rs[at + 1].id, "E1");
            }
        }
    }
}

/// 口の先で空気が 2 つ続く所の後ろの要素をドラッグしても、口の頭の空気は変えない（手前の要素は動かない）
#[test]
fn dragging_behind_two_airs_in_a_port_leaves_the_head() {
    let port = json!([
        air(30.0),
        plate("E0"),
        air(4.0),
        air(8.0),
        plate("E1"),
        air(20.0)
    ]);
    let p = doc(
        json!([{ "type": "splitter", "id": "BS", "form": "cube", "size": 10,
            "glass": "N-BK7", "ports": { "b": port } }]),
        json!({}),
    );
    let k = (lensbench_project::rows::rows(&p).iter())
        .position(|r| r.id == "E1")
        .unwrap();
    assert!(fig_ops(&p, None, &FigEdit::Shift { k, d: 1.0 }).is_none());
    // 頭の要素は、頭の空気で動く
    let shift = FigEdit::Shift { k: k - 1, d: 1.0 };
    let q = apply(&p, &fig_ops(&p, None, &shift).unwrap().unwrap()).unwrap();
    let rs = lensbench_project::rows::rows(&q);
    assert_eq!((rs[k - 1].before, rs[k - 1].after), (31.0, 11.0));
}

/// 状態ごとの間隔も、状態ごとに合計を保つ。名前の無い空気には画面と同じ名前が付く
#[test]
fn gaps_of_states_are_kept_state_by_state() {
    let mut named = air(30.0);
    named["id"] = json!("A_air");
    let p = doc(
        json!([
            plate("S"),
            air(10.0),
            plate("A"),
            named,
            plate("B"),
            air(50.0)
        ]),
        json!({ "states": [{ "name": "T", "set": { "A_air": { "t": 20.0 } } }, { "name": "U" }] }),
    );
    let q = remove(&p, "A");
    assert_eq!(list(&q, None), ["S", "40", "B", "50"]);
    assert_eq!(list(&q, Some("T")), ["S", "30", "B", "50"]);
    assert_eq!(list(&q, Some("U")), ["S", "40", "B", "50"]);
    assert_eq!(q.states[0].set.keys().collect::<Vec<_>>(), ["S_air"]);
    let q = swap(&p, "A", 1);
    assert_eq!(list(&q, None), ["S", "40", "B", "12.5", "A", "37.5"]);
    let t = list(&q, Some("T"));
    assert_eq!(t[1], "30");
    let sum: f64 = [&t[3], &t[5]]
        .iter()
        .map(|x| x.parse::<f64>().unwrap())
        .sum();
    assert!((sum - 50.0).abs() < 1e-9, "{t:?}");
    let back = swap(&q, "A", -1);
    for s in [None, Some("T"), Some("U")] {
        assert_eq!(list(&back, s), list(&p, s));
    }
    // 前の絞りの後の空気にも名前が付き、図でその間隔を動かすと、見ている状態の値が変わる
    let mut named = air(30.0);
    named["id"] = json!("A_air");
    let p = doc(
        json!([stop(), air(10.0), plate("A"), named, plate("B"), air(50.0)]),
        json!({ "states": [{ "name": "T", "set": { "A_air": { "t": 20.0 } } }] }),
    );
    let q = remove(&p, "A");
    assert_eq!(list(&q, None), ["", "40", "B", "50"]);
    assert_eq!(list(&q, Some("T")), ["", "30", "B", "50"]);
    let e = FigEdit::Shift { k: 0, d: 1.0 };
    let q = apply(&q, &fig_ops(&q, Some("T"), &e).unwrap().unwrap()).unwrap();
    assert_eq!(list(&q, None)[..2], ["", "40"]);
    assert_eq!(list(&q, Some("T")), ["", "31", "B", "49"]);
}

/// 群の端の要素が群を出入りしても、間隔の合計は同じ
#[test]
fn moving_in_and_out_of_a_group_keeps_the_gaps() {
    let g = json!({ "type": "group", "id": "G", "blocks": [plate("A"), air(8.0), plate("B")] });
    let p = doc(
        json!([plate("S"), air(10.0), g, air(20.0), plate("C"), air(50.0)]),
        json!({}),
    );
    let q = swap(&p, "B", 1);
    // 群は行の範囲なので、隣の要素が代わりに群に入る
    let want = ["S", "10", "G(", "A", "28", "C", ")"];
    assert_eq!(list(&q, None)[..7], want);
    assert_eq!(total(&q, None), total(&p, None));
    let q = remove(&p, "B");
    assert_eq!(list(&q, None), ["S", "10", "G(", "A", ")", "28", "C", "50"]);
}

/// 光を戻すミラーの後ろへは動かせない（ミラーを前へ動かすのも同じ）
#[test]
fn nothing_moves_behind_a_returning_mirror() {
    let m = json!({ "type": "mirror", "id": "M", "back": true });
    let p = doc(
        json!([
            stop(),
            air(10.0),
            plate("A"),
            air(30.0),
            plate("B"),
            air(50.0),
            m
        ]),
        json!({}),
    );
    assert!(swap_ops(&p, "B", 1).unwrap().is_err());
    assert!(swap_ops(&p, "M", -1).unwrap().is_err());
    assert_eq!(
        list(&swap(&p, "A", 1), None),
        ["", "40", "B", "12.5", "A", "37.5", "M"]
    );
}

/// 間隔の合計（口の先の並びも。状態 state、有限の物体までの距離も）
pub(super) fn total(p: &Project, state: Option<&str>) -> f64 {
    let q = match state {
        Some(n) => p.with_state(n).unwrap(),
        None => p.clone(),
    };
    fn walk(bs: &[Block]) -> f64 {
        bs.iter()
            .map(|b| match b {
                Block::Air { t, .. } => *t,
                Block::Group { blocks, .. } => walk(blocks),
                Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .into_iter()
                    .map(|l| walk(l))
                    .sum(),
                _ => 0.0,
            })
            .sum()
    }
    walk(&q.blocks) + q.object_distance.unwrap_or(0.0)
}

/// 見本の文書の要素を 1 つずつ外す・入れ替えても、どの状態でも間隔の合計は変わらない
#[test]
fn the_sample_documents_keep_their_gaps() {
    let (mut moved, mut removed) = (0, 0);
    let files = ["crates/lensbench-docedit/tests/data/bs_in_group.json"];
    for (f, p) in docs(&["examples/projects", "tests/splitter"], &files) {
        let mut ids = Vec::new();
        walk_ids(&p.blocks, String::new(), &mut ids);
        let open = !lensbench_project::rows::lead_stop(&p)
            && p.object_distance.is_none()
            && (p.states.iter()).all(|s| !s.system.contains_key("object_distance"));
        // 無限遠の物体の前には間隔が無いので、先頭を外すと後ろの間隔も無くなる
        let first = |id: &str| open && ids.iter().find(|x| x.0.is_empty()).unwrap().1 == id;
        let states = std::iter::once(None).chain(p.states.iter().map(|s| Some(s.name.as_str())));
        let states: Vec<Option<&str>> = states.collect();
        let same = |q: &Project, what: &str| {
            for s in &states {
                let (a, b) = (total(&p, *s), total(q, *s));
                assert!((a - b).abs() < 1e-6, "{f} {what} {s:?}: {a} -> {b}");
            }
        };
        for (port, id) in &ids {
            let b = lensbench_docedit::doc_edit::find_block(&p.blocks, id).unwrap();
            let branched = matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty());
            let alone = ids.iter().filter(|x| x.0 == *port).count() == 1;
            let thick = matches!(b, Block::Surfaces { .. });
            // 往路を戻るミラーの後の空気は、BS から戻って出た後の長さなので、ミラーと一緒に外れる
            let back = matches!(b, Block::Mirror { back: true, .. });
            if !branched && !alone && !thick && !back && !first(id) {
                let ops = match port.split_once('/') {
                    Some((bs, k)) => port_ops(
                        &p,
                        &PortEdit::Remove {
                            bs: bs.into(),
                            port: ["b", "c", "d"].iter().position(|x| *x == k).unwrap(),
                            id: id.clone(),
                        },
                    ),
                    None => remove_elem_ops(&p, id),
                };
                if let Some(Ok(q)) = ops.map(|o| o.and_then(|o| apply(&p, &o))) {
                    // 絞りを外して前の絞りが付くと、頭の空気が 0 で入る
                    same(&q, &format!("remove {id}"));
                    removed += 1;
                }
            }
            for d in [-1, 1] {
                let Some(Ok(ops)) = swap_ops(&p, id, d) else {
                    continue;
                };
                let q = apply(&p, &ops).unwrap();
                same(&q, &format!("swap {id} {d}"));
                moved += 1;
            }
        }
    }
    assert!(moved >= 40 && removed >= 40, "{moved} {removed}");
}

/// 要素の id と、入っている並び（最上位は空、BS の口の先は `BS/b` など）
pub(super) fn walk_ids(bs: &[Block], at: String, out: &mut Vec<(String, String)>) {
    for b in bs {
        match b {
            Block::Air { .. } | Block::Detector(_) => {}
            Block::Group { blocks, .. } => walk_ids(blocks, at.clone(), out),
            _ if b.id().is_empty() => {}
            _ => out.push((at.clone(), b.id().to_string())),
        }
        if let Block::Splitter { id, spec, .. } = b {
            for (k, l) in [
                ("b", &spec.ports.b),
                ("c", &spec.ports.c),
                ("d", &spec.ports.d),
            ] {
                walk_ids(l, format!("{id}/{k}"), out);
            }
        }
    }
}

/// 並びの最後に足すと、どの状態を見ていても前の間隔は全部の状態で 5 mm、状態ごとの違いは足した要素の後ろへ移る。
/// 像面を合わせて延ばす分も全部の状態で同じ
#[test]
fn adding_at_the_end_changes_every_state() {
    use lensbench_docedit::doc_view::DocView;
    use lensbench_docedit::fig_edit::{add_edits, last_gap_differs, lengthen_last};
    use lensbench_docedit::selection::Place;
    let at = |t: f64| json!({ "type": "air", "id": "Z", "t": t });
    let blocks = json!([stop(), air(10.0), plate("A"), at(30.0)]);
    let cases = [
        // 状態で違わない間隔
        (json!([{ "name": "a" }, { "name": "b" }]), [30.0; 3]),
        // b だけ違う
        (
            json!([{ "name": "a" }, { "name": "b", "set": { "Z": { "t": 42.0 } } }]),
            [30.0, 30.0, 42.0],
        ),
        // ピックアップ
        (
            json!([{ "name": "a" }, { "name": "b", "picks": [
                { "to": { "block": "Z", "item": "t" }, "from": "a", "scale": 2.0 } ] }]),
            [30.0, 30.0, 60.0],
        ),
    ];
    for (states, was) in cases {
        let p = doc(blocks.clone(), json!({ "states": states }));
        for (k, st) in [None, Some("a"), Some("b")].into_iter().enumerate() {
            let view = GuiView {
                state: st.map(String::from),
                ..Default::default()
            };
            let d = lensbench_docedit::doc::Doc::of(std::sync::Arc::new(p.clone()), view);
            let v = d.base_rows();
            assert_eq!(last_gap_differs(&p, &v), was[2] != was[0]);
            let pick = Block::new(lensbench_docedit::elem::ElemKind::Plate);
            let (edits, _) = add_edits(&v, Place::End, pick, 20.0, false);
            let d = d.apply(&d.place(&edits).unwrap().ops).unwrap();
            let gaps = |p: &Project| {
                [None, Some("a"), Some("b")].map(|s| {
                    let l = list(p, s);
                    [l[3].clone(), l[5].clone()].map(|x| x.parse::<f64>().unwrap())
                })
            };
            let want = |more: f64| was.map(|w| [5.0, 20.0 + w - was[k] + more]);
            assert_eq!(gaps(&d.project), want(0.0), "{st:?} {states}");
            let v: DocView = d.base_rows();
            let ops = lengthen_last(&d.project, &v, 7.5).unwrap().unwrap();
            let q = d.apply(&ops).unwrap();
            assert_eq!(gaps(&q.project), want(7.5), "{st:?} {states}");
            if was[2] == was[0] {
                assert!(q.project.states.iter().all(|s| s.set.is_empty()));
            }
        }
    }
}

/// 動きの表が持つ最後の間隔も、足した要素の後ろへ移る
#[test]
fn adding_at_the_end_moves_the_motion_table() {
    use lensbench_docedit::fig_edit::lengthen_last;
    let z = json!({ "type": "air", "id": "Z", "t": 30.0 });
    let p = doc(
        json!([stop(), air(10.0), plate("A"), z]),
        json!({ "motions": [{ "name": "zoom", "role": "zoom", "axis": "free",
            "at": [0.0, 1.0], "values": { "Z.t": [30.0, 45.0] } }] }),
    );
    let d = lensbench_docedit::doc::Doc::of(std::sync::Arc::new(p), GuiView::default());
    let (edits, _) = lensbench_docedit::fig_edit::add_edits(
        &d.base_rows(),
        lensbench_docedit::selection::Place::End,
        Block::new(lensbench_docedit::elem::ElemKind::Plate),
        20.0,
        false,
    );
    let d = d.apply(&d.place(&edits).unwrap().ops).unwrap();
    let ops = lengthen_last(&d.project, &d.base_rows(), 1.0);
    let d = d.apply(&ops.unwrap().unwrap()).unwrap();
    let Some(Block::Air { id, t, .. }) = d.project.blocks.last() else {
        panic!("{:?}", d.project.blocks)
    };
    assert_eq!(*t, 21.0);
    let values = &d.project.motions[0].values;
    assert_eq!(values.len(), 1);
    assert_eq!(values[&format!("{id}.t")], [Some(21.0), Some(36.0)]);
}
