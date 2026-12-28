//! 動き（`motions`）: 位置を当てた値と補間、書き方の誤り、文書の操作に付いて行くこと

use lensbench_project::doc_ops::{apply, dropped_motions, DocOp};
use lensbench_project::motions::{Motion, MotionAdd, MotionPos};
use lensbench_project::Project;
use serde_json::{json, Value};

/// 物体 → A0 → 群 F（L1）→ A1 → 群 Z（L2・A9・L3）→ A2。状態 wide・tele
fn doc(motions: Value) -> Value {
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
            {"type": "stop", "id": "S", "semi": 2.0}, {"type": "air", "id": "A0", "t": 1.0},
            {"type": "group", "id": "F", "blocks": [lens("L1")]}, {"type": "air", "id": "A1", "t": 20.0},
            {"type": "group", "id": "Z", "shift": 0.5, "blocks": [lens("L2"), {"type": "air", "id": "A9", "t": 3.0}, lens("L3")]},
            {"type": "air", "id": "A2", "t": 40.0}],
        "states": [{"name": "wide", "set": {"A2": {"t": 30.0}}}, {"name": "tele", "set": {"Z": {"shift": 4.0}}}],
        "motions": motions,
    })
}

fn two() -> Value {
    json!([
        {"name": "focus", "role": "focus", "axis": "object_distance", "at": [null, 1000.0, 500.0],
         "over": {"motion": "zoom", "at": [10.0, 40.0]},
         "add": {"F.shift": [[0.0, -1.0, -2.0], [0.0, -4.0, -8.0]], "Z.shift": [[0.0, 0.1, 0.2], [0.0, 0.1, 0.2]]}},
        {"name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 20.0, 40.0],
         "values": {"Z.shift": [0.0, 1.0, 5.0], "A9.t": [3.0, 3.5, 4.0], "L1:0.c": [0.02, 0.021, 0.022]},
         "marks": [{"at": 10.0, "state": "wide"}, {"at": 40.0, "state": "tele"}]}
    ])
}

fn read(v: &Value) -> lensbench_core::Result<Project> {
    Project::from_json(&v.to_string())
}

fn pos(name: &str, at: f64) -> MotionPos {
    MotionPos {
        name: name.into(),
        at: at.is_finite().then_some(at),
    }
}

/// 文書の値（ブロックの項目）
fn item(p: &Project, id: &str, k: &str) -> f64 {
    fn find<'v>(bs: &'v Value, id: &str) -> Option<&'v Value> {
        bs.as_array()?.iter().find_map(|b| match b["id"] == id {
            true => Some(b),
            false => find(&b["blocks"], id),
        })
    }
    let v = serde_json::to_value(p).unwrap();
    find(&v["blocks"], id).unwrap()[k]
        .as_f64()
        .unwrap_or_default()
}

/// 表の点では表の値そのもの。間は点の値を行き過ぎず、横軸は焦点距離の対数・距離の逆数
#[test]
fn a_position_sets_the_values_of_the_table() {
    let p = read(&doc(two())).unwrap();
    let at = |a: &[MotionPos]| p.with_motions(a, None).unwrap();
    for (f, shift, t) in [(10.0, 0.0, 3.0), (20.0, 1.0, 3.5), (40.0, 5.0, 4.0)] {
        let q = at(&[pos("zoom", f)]);
        assert_eq!((item(&q, "Z", "shift"), item(&q, "A9", "t")), (shift, t));
    }
    // A9 は対数の横軸で等間隔に 0.5 ずつなので、対数の真ん中は値の真ん中
    let q = at(&[pos("zoom", (10.0f64 * 20.0).sqrt())]);
    assert!((item(&q, "A9", "t") - 3.25).abs() < 1e-12);
    let s = item(&q, "Z", "shift");
    assert!(s > 0.0 && s < 1.0, "{s}");
    // 動かさない量・文書は変わらない
    assert_eq!(item(&q, "A2", "t"), 40.0);
    assert_eq!(item(&p, "Z", "shift"), 0.5);
    assert_eq!(p.with_motions(&[], None).unwrap(), p);
}

/// フォーカスは、並びの順によらずズームの後に足す。足す量はズームの位置の間も補間し、物体距離は位置の値になる
#[test]
fn focus_adds_to_the_zoom_position() {
    let p = read(&doc(two())).unwrap();
    let both = |z: f64, f: f64| {
        let a = p
            .with_motions(&[pos("focus", f), pos("zoom", z)], None)
            .unwrap();
        let b = p
            .with_motions(&[pos("zoom", z), pos("focus", f)], None)
            .unwrap();
        assert_eq!(a, b);
        a
    };
    let q = both(40.0, 500.0);
    assert_eq!(q.object_distance, Some(500.0));
    assert_eq!(item(&q, "F", "shift"), -8.0);
    assert!((item(&q, "Z", "shift") - 5.2).abs() < 1e-12);
    // 逆数の真ん中（2000 mm）と対数の真ん中（20 mm）。表が一次なので値も真ん中
    let q = both(20.0, 2000.0);
    assert!((item(&q, "F", "shift") - -1.25).abs() < 1e-12);
    let q = both(20.0, f64::INFINITY);
    assert_eq!((q.object_distance, item(&q, "F", "shift")), (None, 0.0));

    // ズームの位置を選ばなければ、当てた状態の印の位置。印も無ければ誤り
    let st = p.with_state("tele").unwrap();
    let q = st
        .with_motions(&[pos("focus", 500.0)], Some("tele"))
        .unwrap();
    assert_eq!(item(&q, "F", "shift"), -8.0);
    assert!((item(&q, "Z", "shift") - 4.2).abs() < 1e-12);
    let e = p.with_motions(&[pos("focus", 500.0)], None).unwrap_err();
    assert!(
        e.to_string().contains("a position of zoom is needed"),
        "{e}"
    );
}

/// 面の欄の値は、同じ値を書いた面の上書きと同じ系になる
#[test]
fn a_surface_field_is_set_when_the_system_is_built() {
    let p = read(&doc(two())).unwrap();
    let env = lensbench_project::Env::default();
    let sys = |p: &Project| {
        lensbench_project::expand(p, &env, &Default::default())
            .unwrap()
            .system
    };
    let q = sys(&p.with_motions(&[pos("zoom", 20.0)], None).unwrap());
    let mut v = doc(json!([]));
    v["blocks"][2]["blocks"][0]["surface_edits"] = json!([{"surface": 0, "set": {"c": 0.021}}]);
    v["blocks"][4]["shift"] = json!(1.0);
    v["blocks"][4]["blocks"][1]["t"] = json!(3.5);
    let want = sys(&read(&v).unwrap());
    let vals = |s: &lensbench_core::System| -> Vec<(f64, f64)> {
        s.surfaces.iter().map(|x| (x.c, x.t)).collect()
    };
    assert_eq!(vals(&q), vals(&want));

    // 面の欄の後にシステムの値（住所の並びで後）を当てても、面の欄の値は残る
    let mut m = two();
    m[1]["values"]["wavelengths/0/um"] = json!([0.5, 0.6, 0.7]);
    let q = sys(&read(&doc(m))
        .unwrap()
        .with_motions(&[pos("zoom", 20.0)], None)
        .unwrap());
    assert_eq!(vals(&q), vals(&want));
    assert_eq!(q.wavelengths[0], 0.6);
}

/// 位置の選び方の誤り
#[test]
fn wrong_positions() {
    let p = read(&doc(two())).unwrap();
    for (at, want) in [
        (vec![pos("pan", 1.0)], "no motion pan (focus, zoom)"),
        (vec![pos("zoom", 50.0)], "50 is outside 10 to 40"),
        (vec![pos("zoom", -20.0)], "-20 is outside"),
        (vec![pos("zoom", f64::NAN)], "is outside"),
        (
            vec![pos("zoom", 10.0), pos("focus", 100.0)],
            "outside infinity to 500",
        ),
        (vec![pos("zoom", 10.0), pos("zoom", 20.0)], "two positions"),
    ] {
        let e = p.with_motions(&at, None).unwrap_err().to_string();
        assert!(e.contains(want), "{e} / {want}");
    }
    // 端の丸めの差は端
    let q = p.with_motions(&[pos("zoom", 40.000000001)], None).unwrap();
    assert_eq!(item(&q, "Z", "shift"), 5.0);
}

/// 書き方の誤り
#[test]
fn wrong_tables() {
    let z = |x: Value| {
        let mut m = json!({"name": "z", "role": "zoom", "axis": "efl", "at": [10.0, 20.0], "values": {"Z.shift": [0.0, 1.0]}});
        for (k, y) in x.as_object().unwrap() {
            m[k] = y.clone();
        }
        json!([m])
    };
    let pair = |x: Value| {
        let mut a = z(json!({}));
        a.as_array_mut().unwrap().push(x);
        a
    };
    for (m, want) in [
        (z(json!({"name": "iris"})), "kept for the aperture stop"),
        (z(json!({"name": "a=b"})), "can't be a name"),
        (z(json!({"at": [10.0]})), "2 or more positions"),
        (z(json!({"at": [10.0, 10.0]})), "in order"),
        (z(json!({"at": [-10.0, 10.0]})), "same sign"),
        (
            z(json!({"at": [null, 10.0]})),
            "infinity can't be a position",
        ),
        (z(json!({"values": {}})), "moves nothing"),
        (
            z(json!({"values": {"Z.shift": [0.0]}})),
            "1 values for 2 positions",
        ),
        (
            z(json!({"values": {"Z.shift": [0.0, null]}})),
            "finite number",
        ),
        (z(json!({"values": {"Q.shift": [0.0, 1.0]}})), "no block Q"),
        (z(json!({"values": {"Z.x": [0.0, 1.0]}})), "no value x"),
        (
            z(json!({"values": {"primary": [1.0, 2.0]}})),
            "can't change smoothly|not a value that can change smoothly",
        ),
        (
            z(json!({"values": {"L1:0.radius": [1.0, 2.0]}})),
            "must be one of",
        ),
        (z(json!({"add": {"Z.shift": [0.0, 1.0]}})), "in both"),
        (z(json!({"add": {"A1.t": [[0.0, 1.0]]}})), "rows need over"),
        (
            z(json!({"marks": [{"at": 30.0, "state": "wide"}]})),
            "the mark of wide",
        ),
        (
            z(json!({"marks": [{"at": 10.0, "state": "none"}]})),
            "no state none",
        ),
        // 同じ量を違う書き方で 2 回書けない
        (
            z(json!({"values": {"Z.shift": [0.0, 1.0], "Z.shift ": [0.0, 2.0]}})),
            "\"Z.shift \" must be written as Z.shift",
        ),
        (z(json!({"values": {"L1:00.c": [0.0, 1.0]}})), "as L1:0.c"),
        (
            z(json!({"values": {"L1:0.asph/00": [0.0, 1.0]}})),
            "as L1:0.asph/0",
        ),
        (z(json!({"add": {" A1.t": [0.0, 1.0]}})), "as A1.t"),
        (
            pair(
                json!({"name": "z2", "role": "zoom", "axis": "free", "at": [0.0, 1.0], "values": {"A1.t": [1.0, 2.0]}}),
            ),
            "same role",
        ),
        (
            pair(
                json!({"name": "f", "role": "focus", "axis": "free", "at": [0.0, 1.0], "values": {"Z.shift": [1.0, 2.0]}}),
            ),
            "also moved by z",
        ),
        (
            pair(
                json!({"name": "f", "role": "focus", "axis": "free", "at": [0.0, 1.0], "over": {"motion": "z", "at": [10.0, 15.0]},
            "add": {"F.shift": [[0.0, 1.0], [0.0, 1.0]]}}),
            ),
            "doesn't cover z at 20",
        ),
        (
            pair(
                json!({"name": "f", "role": "focus", "axis": "free", "at": [0.0, 1.0], "over": {"motion": "y", "at": [10.0, 20.0]},
            "add": {"F.shift": [[0.0, 1.0], [0.0, 1.0]]}}),
            ),
            "must name a zoom",
        ),
    ] {
        let e = read(&doc(m.clone()))
            .err()
            .unwrap_or_else(|| panic!("no error: {m}"))
            .to_string();
        assert!(want.split('|').any(|w| e.contains(w)), "{e} / {want}");
    }
}

fn ops(p: &Project, v: Value) -> Project {
    let ops: Vec<DocOp> = serde_json::from_value(v).unwrap();
    let q = apply(p, &ops).unwrap();
    // 書き出して開き直せる
    Project::from_json(&q.to_json()).unwrap();
    q
}

fn moved(p: &Project, name: &str) -> Vec<String> {
    p.motion(name)
        .map(|m| m.moves().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// 名前・面の番号の変更に付いて行き、消したブロックの量と、動かす量の無くなった動きは外れる
#[test]
fn the_tables_follow_the_blocks() {
    let p = read(&doc(two())).unwrap();
    let q = ops(
        &p,
        json!([{"op": "rename_block", "block": "Z", "to": "V"}, {"op": "rename_block", "block": "L1", "to": "front"},
        {"op": "renumber_surfaces", "block": "front", "at": 0}]),
    );
    assert_eq!(moved(&q, "zoom"), ["A9.t", "V.shift", "front:1.c"]);
    assert_eq!(
        moved(&q, "focus"),
        ["F.shift", "V.shift", "object_distance"]
    );
    let q = ops(&p, json!([{"op": "remove_block", "block": "F"}]));
    assert_eq!(moved(&q, "zoom"), ["A9.t", "Z.shift"]);
    assert_eq!(moved(&q, "focus"), ["Z.shift", "object_distance"]);
    // ズームの動かす量が無くなれば、沿うフォーカスも外れる
    let q = ops(
        &q,
        json!([{"op": "remove_block", "block": "A9"}, {"op": "ungroup", "group": "Z"}]),
    );
    assert!(q.motions.is_empty(), "{:?}", q.motions);
}

/// 消したブロックと一緒に表から外れた量と、表ごと外れた動きが分かる。名前の変更は数えない（前は何も分からなかった）
#[test]
fn what_leaves_the_tables_is_told() {
    let p = read(&doc(two())).unwrap();
    let told = |v: Value| {
        let o: Vec<DocOp> = serde_json::from_value(v).unwrap();
        let d = dropped_motions(&o, &p);
        (d.values_text(), d.tables)
    };
    let none = || (String::new(), Vec::new());
    let t = told(json!([{"op": "remove_block", "block": "F"}]));
    assert_eq!(t, ("focus (F.shift), zoom (L1:0.c)".into(), vec![]));
    let t = told(json!([{"op": "rename_block", "block": "Z", "to": "V"}]));
    assert_eq!(t, none());
    // 名前を変えてから解いても、外れた量だけ
    let t = told(
        json!([{"op": "rename_block", "block": "Z", "to": "V"}, {"op": "ungroup", "group": "V"}]),
    );
    assert_eq!(t, ("focus (V.shift), zoom (V.shift)".into(), vec![]));
    // 続けて消して動かす物が無くなれば、表ごと
    let t = told(
        json!([{"op": "remove_block", "block": "F"}, {"op": "remove_block", "block": "A9"}, {"op": "ungroup", "group": "Z"}]),
    );
    assert_eq!(t.0, "");
    assert_eq!(t.1, ["focus", "zoom"]);
    // 動きの表を書き換える操作で消した物は、知らせない
    let t = told(json!([{"op": "set_project", "fields": {"motions": null}}]));
    assert_eq!(t, none());
}

/// 印は状態の名前に付いて行き、消した状態の印は外れる
#[test]
fn the_marks_follow_the_states() {
    let p = read(&doc(two())).unwrap();
    let q = ops(
        &p,
        json!([{"op": "rename_state", "state": "wide", "to": "W"}, {"op": "remove_state", "state": "tele"}]),
    );
    let z = q.motion("zoom").unwrap();
    assert_eq!(z.marks.len(), 1);
    assert_eq!(z.mark_of("W"), Some(Some(10.0)));
}

/// 群を反転しても、動きの先の系は、動きを当てた系を反転したものと同じ
#[test]
fn a_reversed_group_moves_the_same_way() {
    let p = read(&doc(json!([{"name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 40.0],
        "values": {"L2:0.c": [0.02, 0.03]}, "add": {"L2.decenter/0": [0.1, 0.5], "A9.t": [0.0, 1.0]}}])))
    .unwrap();
    let env = lensbench_project::Env::default();
    let rows = |p: &Project| -> Vec<[f64; 4]> {
        let s = lensbench_project::expand(p, &env, &Default::default())
            .unwrap()
            .system;
        s.surfaces.iter().map(|x| [x.c, x.t, x.semi, 0.0]).collect()
    };
    let reversed = |p: &Project| {
        let op = lensbench_project::reverse_group_op(p, &env, "Z").unwrap();
        Project::from_json(&apply(p, &[op]).unwrap().to_json()).unwrap()
    };
    let at = [pos("zoom", 40.0)];
    let a = reversed(&p).with_motions(&at, None).unwrap();
    // 文書に同じ値を書いてから反転したもの
    let mut v = doc(json!([]));
    v["blocks"][4]["blocks"][0]["surface_edits"] = json!([{"surface": 0, "set": {"c": 0.03}}]);
    v["blocks"][4]["blocks"][0]["decenter"] = json!([0.5, 0.0]);
    v["blocks"][4]["blocks"][1]["t"] = json!(4.0);
    let b = reversed(&read(&v).unwrap());
    let (a, b) = (rows(&a), rows(&b));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        for (x, y) in x.iter().zip(y) {
            assert!(x == y || (x - y).abs() < 1e-12, "{a:?}\n{b:?}");
        }
    }
}

/// 反転の直しが表の点ごとに変わる動き（中の要素の傾き、傾いた要素の長さ）のある群は、反転できない。群そのものの傾きは動かせる
#[test]
fn a_group_whose_elements_are_tilted_by_a_motion_isnt_reversed() {
    let env = lensbench_project::Env::default();
    let reverse = |values: Value, add: Value, tilt: Value| {
        let mut v = doc(
            json!([{"name": "zoom", "role": "zoom", "axis": "efl", "at": [10.0, 40.0],
            "values": values, "add": add}]),
        );
        v["blocks"][4]["blocks"][0]["tilt"] = tilt;
        lensbench_project::reverse_group_op(&read(&v).unwrap(), &env, "Z").map(|_| ())
    };
    let row = json!([0.0, 1.0]);
    let flat = json!([0.0, 0.0, 0.0]);
    let bent = json!([1.0, 0.0, 0.0]);
    for (values, add, tilt, why) in [
        (
            json!({"L2.tilt/0": row}),
            json!({}),
            &flat,
            "motion zoom tilts L2",
        ),
        (
            json!({}),
            json!({"L3.tilt/1": row}),
            &flat,
            "motion zoom tilts L3",
        ),
        (
            json!({"L2:0.t": [4.0, 5.0]}),
            json!({}),
            &bent,
            "changes the length of the tilted block L2",
        ),
    ] {
        let e = reverse(values, add, tilt.clone()).unwrap_err();
        assert!(e.to_string().contains(why), "{e}");
    }
    reverse(
        json!({"L2:0.t": [4.0, 5.0], "Z.tilt/0": row}),
        json!({"L2.tilt/2": row}),
        flat,
    )
    .unwrap();
}

/// 書いた表は、読み書きで変わらない（1 行の表と行の並びを取り違えない）
#[test]
fn round_trip() {
    let p = read(&doc(two())).unwrap();
    let q = Project::from_json(&p.to_json()).unwrap();
    assert_eq!(p.motions, q.motions);
    let f = q.motion("focus").unwrap();
    assert!(matches!(f.add["F.shift"], MotionAdd::Table(_)));
}

/// 割合と位置は互いに戻る。横軸の取り方（対数・逆数）で等間隔
#[test]
fn fractions_follow_the_axis() {
    let m = |axis: &str, at: serde_json::Value| -> Motion {
        let n = at.as_array().unwrap().len();
        serde_json::from_value(serde_json::json!({
            "name": "m", "role": "zoom", "axis": axis, "at": at, "values": { "A.t": vec![1.0; n] }
        }))
        .unwrap()
    };
    let z = m("efl", serde_json::json!([10.0, 15.0, 40.0]));
    assert!((z.at_fraction(0.5).unwrap() - 20.0).abs() < 1e-12);
    let p = m("pmag", serde_json::json!([-0.5, -2.0]));
    assert!((p.at_fraction(0.5).unwrap() + 1.0).abs() < 1e-12);
    let f = m("object_distance", serde_json::json!([null, 500.0]));
    assert_eq!(
        (f.at_fraction(0.0), f.at_fraction(1.0)),
        (None, Some(500.0))
    );
    assert!((f.at_fraction(0.25).unwrap() - 2000.0).abs() < 1e-9);
    assert_eq!(f.fraction(None), Some(0.0));
    for x in [&z, &p, &f] {
        for t in [0.0, 0.2, 0.7, 1.0] {
            assert!((x.fraction(x.at_fraction(t)).unwrap() - t).abs() < 1e-12);
        }
    }
    assert_eq!(z.fraction(Some(41.0)), None);
}
