//! 動きのスライダーの目盛りと、文書ごとの位置

use lensbench_gui_model::position::*;
use lensbench_project::doc_ops::apply;
use lensbench_project::motions::Motion;
use lensbench_project::Project;
use serde_json::{json, Value};

/// L1 → d → 群 G（L2）→ b。状態 wide・tele と、ズーム（10〜40 mm）・ズームで量の変わるフォーカス（∞〜500 mm）
fn doc() -> Project {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 4.0, "medium": 1.5, "semi": 6.0}, {"radius": -80.0, "semi": 6.0}]}})
    };
    serde_json::from_value(json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4.0},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            lens("L1"), {"type": "air", "id": "d", "t": 5.0},
            {"type": "group", "id": "G", "blocks": [lens("L2")]},
            {"type": "air", "id": "b", "t": 30.0}
        ],
        "states": [
            {"name": "wide", "set": {"L1": {"surface_edits": [
                {"surface": 0, "set": {"radius": 60.0}}, {"surface": 1, "set": {"semi": 5.0}}]}}},
            {"name": "tele", "set": {"G": {"shift": 3.0}, "L1": {"decenter": [0.5, 0.0]}},
             "picks": [{"to": {"block": "G", "item": "shift"}, "from": "wide", "src": {"block": "d", "item": "t"}}]}
        ],
        "motions": [
            {"name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
             "values": {"G.shift": [0.0, 1.0, 3.0], "L1.decenter/1": [0.0, 0.1, 0.2],
                        "L1:0.c": [0.02, 0.021, 0.022]},
             "marks": [{"at": 10.0, "state": "wide"}, {"at": 40.0, "state": "tele"}]},
            {"name": "near", "role": "focus", "axis": "object_distance", "at": [null, 500.0],
             "over": {"motion": "zoom", "at": [10.0, 40.0]}, "add": {"b.t": [[0.0, 1.0], [0.0, 2.0]]}}
        ]
    }))
    .unwrap()
}

fn motion(p: &Project, name: &str) -> Motion {
    p.motion(name).unwrap().clone()
}

#[test]
fn the_handle_stops_at_the_marks_and_at_short_numbers() {
    let p = doc();
    let z = motion(&p, "zoom");
    assert_eq!(pulled(&z, 0.008), Some(10.0));
    assert_eq!(pulled(&z, 0.995), Some(40.0));
    assert_eq!(pulled(&z, 0.3), Some(15.16));
    let f = motion(&p, "near");
    assert_eq!((pulled(&f, 0.0), pulled(&f, 1.0)), (None, Some(500.0)));
    assert_eq!(pulled(&f, 0.3), Some(1667.0));
    assert_eq!(title(&z), "Zoom");
    assert_eq!(title(&f), "Focus (near)");
    assert_eq!(
        (text(&f, None), text(&f, Some(1667.0))),
        ("∞".into(), "1667 mm".into())
    );
}

#[test]
fn keys_move_by_a_share_of_the_travel_and_between_the_marks() {
    let mut z = motion(&doc(), "zoom");
    z.marks[0].at = Some(20.0);
    let by = |at, d, n| keyed(&z, at, Key::By(d), n);
    assert_eq!(by(Some(20.0), 0.01, 1), Some(20.279));
    assert_eq!(by(Some(20.279), -0.01, 1), Some(20.0));
    assert_eq!(by(Some(39.9), 0.1, 1), Some(40.0));
    assert_eq!(by(Some(10.0), -1.0, 1), Some(10.0));
    let mark = |at, way, n| keyed(&z, at, Key::Mark(way), n);
    assert_eq!(mark(Some(12.0), 1, 1), Some(20.0));
    assert_eq!(mark(Some(12.0), 1, 2), Some(40.0));
    assert_eq!(mark(Some(20.0), -1, 1), Some(10.0));
    assert_eq!(mark(Some(40.0), 1, 1), Some(40.0));
}

#[test]
fn playing_goes_back_and_forth() {
    let t = |from, back, s: f64| played(from, back, s * PLAY_SECS);
    for (x, want) in [
        (t(0.0, false, 0.25), 0.25),
        (t(0.5, false, 1.0), 0.5),
        (t(0.5, false, 0.75), 0.75),
        (t(0.5, true, 0.25), 0.25),
        (t(0.0, false, 7.0), 1.0),
    ] {
        assert!((x - want).abs() < 1e-12, "{x} {want}");
    }
}

/// つまみは状態の印に出て、状態を替えると選んだ位置が外れる。ズームで量の変わるフォーカスは、ズームの位置も決める
#[test]
fn positions_follow_the_state_and_bring_the_zoom_a_focus_needs() {
    let p = doc();
    let (z, f) = (motion(&p, "zoom"), motion(&p, "near"));
    let mut at = Positions::default();
    assert!(!at.follow_state(Some("tele")));
    assert_eq!(at.thumb(&z, Some("tele")), Some(40.0));
    assert_eq!(at.placed(&z, Some("tele")), Some(Some(40.0)));
    at.put(&p, Some("tele"), "near", Some(800.0));
    assert_eq!(at.at(), json!({ "near": 800.0 }));
    at.put(&p, Some("tele"), "zoom", Some(15.0));
    assert!(at.follow_state(None));
    assert_eq!((at.at(), at.moving()), (json!({}), false));
    assert_eq!(
        (at.thumb(&z, None), at.thumb(&f, None)),
        (z.ends()[0], f.ends()[0])
    );
    // 印の無い状態のシステムは、どの位置でもない（前に動かした位置を残すと、そこにあるように見える）
    assert_eq!((at.placed(&z, None), at.placed(&f, None)), (None, None));
    assert!(at.ends(&p).is_empty());
    // 足りない動きは、表の始めの位置から（前に動かした位置は使わない）
    at.put(&p, None, "near", None);
    assert_eq!(at.at(), json!({ "near": null, "zoom": 10.0 }));
    // 図に重ねる両端は、最後に動かした動きのもの。ほかの動きは今の位置のまま
    let ends = |at: &Positions| at.ends(&p).iter().map(|e| to_json(e)).collect::<Vec<_>>();
    assert_eq!(
        ends(&at),
        [
            json!({ "near": null, "zoom": 10.0 }),
            json!({ "near": 500.0, "zoom": 10.0 })
        ]
    );
    at.put(&p, None, "zoom", Some(20.0));
    assert_eq!(ends(&at)[1], json!({ "near": null, "zoom": 40.0 }));
}

fn to_json(at: &[lensbench_project::motions::MotionPos]) -> Value {
    let all = at.iter().map(|x| (x.name.clone(), json!(x.at)));
    Value::Object(all.collect())
}

/// 文書を組み直した返事: もう使えない位置だけを外して理由を出し、残りは当て直す
#[test]
fn an_edit_drops_only_the_positions_that_no_longer_fit() {
    let mut p = doc();
    let mut at = Positions::default();
    at.put(&p, Some("wide"), "zoom", Some(35.0));
    at.iris = Some(8.0);
    let iris = json!({ "f_number": 8.0, "open": 4.0, "clamped": false, "aperture": {} });
    at.read(&json!({ "at": at.at(), "iris": iris }));
    assert!(!at.pending());
    let lost = json!({ "at": {}, "iris": iris, "at_notes": ["gone"] });
    p.motions[0].at = vec![Some(10.0), Some(20.0), Some(30.0)];
    assert_eq!(
        at.loaded(&lost, &p, true, false),
        Some("warning: gone".into())
    );
    assert_eq!(at.at(), json!({ "iris": 8.0 }));
    assert!(at.pending());
    // 当てられなければ、計算の側の位置に戻る
    at.refused();
    assert_eq!((at.at(), at.pending()), (json!({}), false));
    // 違う文書では全部外す。写しの別の窓は、計算の側の位置をそのまま使う
    let v = json!({ "at": { "zoom": 12.0 }, "iris": null });
    assert_eq!(at.loaded(&v, &p, false, true), None);
    assert_eq!(at.at(), json!({ "zoom": 12.0 }));
    at.loaded(&v, &p, false, false);
    assert_eq!(at.at(), json!({}));
}

/// 足した状態は、動きの量・面の上書き・並びの項目を全部の形で持ち、書いた量のピックアップを外す
#[test]
fn an_added_state_holds_every_value_of_the_position() {
    let p = doc();
    let mut at = Positions::default();
    let read = |at: &mut Positions, state: &str, z: f64| {
        at.release();
        at.put(&p, Some(state), "zoom", Some(z));
        let q = p.with_state(state).unwrap();
        let placed = q.clone().with_positions(&at.list(), Some(state)).unwrap();
        let m: serde_json::Map<String, Value> = (q.moved_at(&at.list(), &placed).unwrap())
            .into_iter()
            .map(|(k, (m, v))| (k, json!({ "motion": m, "value": v })))
            .collect();
        at.read(&json!({ "at": at.at(), "iris": null, "moved": m }));
    };
    read(&mut at, "wide", 20.0);
    assert_eq!(at.lines(&p), [("Zoom".to_string(), "20 mm".to_string())]);
    let name = at.state_name(&p, |n| n == "20mm");
    assert_eq!(name, "20mm 2");
    let no = |_: &str, _: &str| None;
    let ops = at.state_ops(&p, Some("wide"), &name, &no).unwrap();
    let q = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let set = &q["states"][1]["set"];
    assert_eq!(q["states"][1]["name"], "20mm 2");
    assert_eq!(set["G"]["shift"], 1.0);
    assert_eq!(set["L1"]["decenter"], json!([0.0, 0.1]));
    assert_eq!(
        set["L1"]["surface_edits"],
        json!([{ "surface": 0, "set": { "c": 0.021 } }, { "surface": 1, "set": { "semi": 5.0 } }])
    );
    // 位置の数と違う焦点距離は、名前にはその値、見出しには位置の数
    let held = json!({ "at": { "zoom": 20.0 }, "iris": null, "actual": { "zoom": 20.4567 },
        "at_notes": ["motion zoom can't move d2.t, G2.shift (set by a solve)"] });
    at.read(&held);
    assert_eq!(at.lines(&p)[0].1, "20 mm");
    assert_eq!(at.state_name(&p, |_| false), "20.457mm");
    assert!(
        at.notes[0].contains("d2 Thickness, G2 Shift (set"),
        "{:?}",
        at.notes
    );
    // tele から: 群の移動のピックアップを外し、偏心の x は残す
    read(&mut at, "tele", 20.0);
    let ops = at.state_ops(&p, Some("tele"), "m", &no).unwrap();
    let q = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
    let s = &q["states"][2];
    assert_eq!(s["set"]["L1"]["decenter"], json!([0.5, 0.1]));
    assert_eq!(s["set"]["G"]["shift"], 1.0);
    assert!(s.get("picks").is_none_or(|p| p == &json!([])));
}

/// 反転した状態から足した状態も、面の上書きは基本の向きの番号で持ち、位置を当てた系と同じ値になる
#[test]
fn an_added_state_of_a_reversed_lens_keeps_its_faces() {
    let v = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "K", "surface_edits": [{"surface": 1, "set": {"semi": 5}}],
                "source": {"surfaces": [{"radius": 50, "t": 3, "medium": 1.5}, {"radius": -80}]}},
            {"type": "air", "t": 50}],
        "states": [{"name": "back", "set": {"K": {"reversed": true}}}]
    });
    let p = Project::from_json(&v.to_string()).unwrap();
    let mut at = Positions::default();
    // 状態で光が当たる順の面 0（基本の面 1）の曲率
    at.read(&json!({ "at": { "zoom": 1.0 }, "iris": null,
        "moved": { "K:0.c": { "motion": "zoom", "value": 0.02 } } }));
    let face = |f: &str, k: &str| (k == "k" && matches!(f, "K:0" | "K:1")).then(|| json!(0.0));
    let ops = at.state_ops(&p, Some("back"), "m", &face).unwrap();
    let q = apply(&p, &ops).unwrap();
    let set = &serde_json::to_value(&q).unwrap()["states"][1]["set"]["K"];
    assert_eq!(set["reversed"], true);
    assert_eq!(
        set["surface_edits"],
        json!([{ "surface": 1, "set": { "semi": 5, "c": -0.02 } }])
    );
}
