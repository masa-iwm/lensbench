//! 続いたブロックを 1 つの面の並びにまとめる・分ける操作（`merge_blocks`・`split_block`）は、系の面を 1 ビットも変えず、面・間隔を
//! 指す所は同じ面に付いて行く。直せない物があれば理由を出して断る
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    }
}

fn op(v: Value) -> Vec<DocOp> {
    serde_json::from_value(json!([v])).unwrap()
}

fn merge(p: &Project, first: &str, last: &str) -> Result<Project, String> {
    let o = op(json!({"op": "merge_blocks", "first": first, "last": last}));
    apply(p, &o)
}

fn split(p: &Project, block: &str, after: usize, to: &str) -> Result<Project, String> {
    let o = op(json!({"op": "split_block", "block": block, "after": after, "to": to}));
    apply(p, &o)
}

/// 展開した系の面の全部（数は最短で往復する字なので、同じ字なら同じビット）。復路の絞りのコメントと平面の曲率の 0 の符号は
/// 光線を変えないので見ない
fn faces(p: &Project, state: Option<&str>) -> Vec<String> {
    let o = ExpandOpts {
        state,
        ..Default::default()
    };
    let x = expand(p, &env(), &o).unwrap_or_else(|e| panic!("{state:?}: {e}"));
    (x.system.surfaces.iter().map(|s| {
        let t = format!("{s:?}");
        t.replace("STOP (return)", "STOP")
            .replace("c: -0.0,", "c: 0.0,")
    }))
    .collect()
}

/// どの状態でも同じ系か
fn same(p: &Project, q: &Project) {
    let states = p.states.iter().map(|s| Some(s.name.as_str()));
    for st in std::iter::once(None).chain(states) {
        let (a, b) = (faces(p, st), faces(q, st));
        assert_eq!(a.len(), b.len(), "{st:?}");
        for (k, (x, y)) in a.iter().zip(&b).enumerate() {
            assert_eq!(x, y, "{st:?}: surface {k}");
        }
    }
}

/// 玉 2 つ（後ろは裏返し、非球面）と絞り・面の並び・名前のある間隔・無い間隔、間隔とレンズの面を変える状態、設計の設定
fn doc() -> Value {
    json!({
        "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [
            {"type": "surfaces", "id": "F", "surfaces": [{"t": 7}]},
            {"type": "lens", "id": "L1", "stop": 1,
             "source": {"surfaces": [{"radius": 41.7, "t": 4.1, "medium": "N-BK7"}, {"radius": -33.3, "semi": 9}]},
             "surface_edits": [{"surface": 1, "set": {"conic": -0.7}}]},
            {"type": "air", "id": "d1", "t": 3.3},
            {"type": "lens", "id": "L2", "reversed": true,
             "source": {"surfaces": [{"radius": 77.7, "t": 2.3, "medium": "N-SK16", "asph": [0.0, 1.1e-6]}, {"radius": 13.1, "t": 1.9, "medium": "N-BK7", "conic": 0.3}, {}]}},
            {"type": "air", "t": 0.7},
            {"type": "surfaces", "id": "W", "surfaces": [{"t": 1.5, "medium": "N-BK7"}, {"t": 2.25}],
             "surface_ops": [{"op": "add_pickup", "dst": 1, "src": {"block": "L2", "surface": 2}, "what": "c", "scale": -1}]},
            {"type": "air", "t": 50}
        ],
        "states": [
            {"name": "a", "set": {"d1": {"t": 5.5}}},
            {"name": "b", "set": {"L2": {"surface_edits": [{"surface": 0, "set": {"c": 0.01}}]}, "L1": {"stop": 0}}},
            {"name": "c", "picks": [{"to": {"block": "d1", "item": "t"}, "from": "a", "scale": 2.0}]}
        ],
        "design": {"optimize": {"vars": [{"name": "d1.t=1:9"}, {"name": "L2:0.c"}, {"name": "W_air.t"}],
                                "terms": [{"type": "ray", "surf": "L2:2"}]}},
        "gui": {"view": {"locked": ["L1", "L2"], "mc_order": [["d1", "t"], ["L2", "face:1:c"]]}}
    })
}

fn project(v: Value) -> Project {
    Project::from_json(&v.to_string()).unwrap()
}

#[test]
fn a_merge_keeps_every_bit_and_the_names_follow() {
    let p = project(doc());
    let q = merge(&p, "L1", "W").unwrap();
    same(&p, &q);
    let v = serde_json::to_value(&q).unwrap();
    let ids: Vec<&str> = (v["blocks"].as_array().unwrap().iter())
        .map(|b| b["id"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(ids, ["F", "L1", ""]);
    let b = &v["blocks"][1];
    assert_eq!(b["type"], "surfaces");
    assert_eq!(b["surfaces"].as_array().unwrap().len(), 7);
    assert_eq!(b["stop"], 1);
    let o = &v["design"]["optimize"];
    let names: Vec<&str> = (o["vars"].as_array().unwrap().iter())
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["L1:1.t=1:9", "L1:2.c", "L1_air.t"]);
    assert_eq!(o["terms"][0]["surf"], "L1:4");
    let pick = &v["states"][2]["picks"][0]["to"];
    assert_eq!(*pick, json!({"block": "L1", "surface": 1, "field": "t"}));
    assert_eq!(v["gui"]["view"]["locked"], json!(["L1"]));
    assert_eq!(v["gui"]["view"]["mc_order"], json!([["L1", "face:3:c"]]));
}

/// 分けた 2 つをまとめると元の並びに戻り、途中のどこで分けても系と指す面は同じ
#[test]
fn a_split_is_undone_by_a_merge() {
    let p = merge(&project(doc()), "L1", "W").unwrap();
    for (after, n) in [(1, 5), (4, 2)] {
        let q = split(&p, "L1", after, "R").unwrap();
        same(&p, &q);
        let v = serde_json::to_value(&q).unwrap();
        assert_eq!(v["blocks"][2]["type"], "air");
        assert_eq!(v["blocks"][3]["id"], "R");
        assert_eq!(v["blocks"][3]["surfaces"].as_array().unwrap().len(), n);
        assert_eq!(v["gui"]["view"]["locked"], json!(["L1", "R"]));
        let vars = &v["design"]["optimize"]["vars"];
        // 分けた間隔を指す変数・ピックアップは空気へ
        let (gap, pick) = match after {
            1 => ("L1_air.t=1:9", json!({"block": "L1_air", "item": "t"})),
            _ => (
                "L1:1.t=1:9",
                json!({"block": "L1", "surface": 1, "field": "t"}),
            ),
        };
        assert_eq!(vars[0]["name"], gap);
        assert_eq!(v["states"][2]["picks"][0]["to"], pick);
        assert_eq!(vars[1]["name"], if after == 1 { "R:0.c" } else { "L1:2.c" });
        assert_eq!(vars[2]["name"], "R_air.t");
        let back = merge(&q, "L1", "R").unwrap();
        same(&p, &back);
        assert_eq!(
            serde_json::to_value(&back).unwrap(),
            serde_json::to_value(&p).unwrap()
        );
    }
    // 絞りが後ろへ行っても、絞りはちょうど 1 つ
    let mut v = doc();
    v["blocks"][1].as_object_mut().unwrap().remove("stop");
    v["blocks"][3]["stop"] = json!(1);
    let p = merge(&project(v), "L1", "W").unwrap();
    same(&p, &split(&p, "L1", 1, "R").unwrap());
}

/// 分けた所は空気のブロックになり、間隔の厚みを変える状態は空気に付いて行く（光線が往復する系でも同じ系）
#[test]
fn a_gap_changed_by_a_state_becomes_an_air_block() {
    let mut v = doc();
    let p = merge(&project(v.clone()), "L1", "W").unwrap();
    // 面 1 の後は、状態 a が変える間隔 d1
    same(&p, &split(&p, "L1", 1, "R").unwrap());
    let blocks = v["blocks"].as_array_mut().unwrap();
    blocks.extend([
        json!({"type": "mirror", "id": "M", "back": true, "surface": {"radius": -300}}),
        json!({"type": "air", "t": 50}),
    ]);
    v["states"].as_array_mut().unwrap().truncate(2);
    let p = project(v);
    let q = merge(&p, "L1", "W").unwrap();
    same(&p, &q);
    let r = split(&q, "L1", 1, "R").unwrap();
    same(&q, &r);
    let r = serde_json::to_value(&r).unwrap();
    assert_eq!(
        r["blocks"][2],
        json!({"type": "air", "id": "L1_air", "t": 3.3})
    );
    assert_eq!(r["states"][0]["set"]["L1_air"], json!({"t": 5.5}));
    same(&q, &split(&q, "L1", 4, "R").unwrap());
}

/// 基本の面の上書きが間隔を変えていて、状態がその並びを書き直すときも同じ系
#[test]
fn edits_of_the_cut_gap_move_to_the_air() {
    let mut v = serde_json::to_value(merge(&project(doc()), "L1", "W").unwrap()).unwrap();
    v["design"] = json!({});
    v["blocks"][1]["surface_edits"] = json!([{"surface": 1, "set": {"t": 6.5, "medium": 1.33, "c": 0.02}}, {"surface": 2, "set": {"c": 0.03}}]);
    v["states"] = json!([
        {"name": "a", "set": {"L1": {"surface_edits": [{"surface": 2, "set": {"c": 0.01}}]}}},
        {"name": "b", "set": {"L1": {"surface_edits": [{"surface": 1, "set": {"t": 2}}]}}},
        {"name": "c", "set": {"L1": {"stop": 0}}}
    ]);
    let p = project(v);
    let q = split(&p, "L1", 1, "R").unwrap();
    same(&p, &q);
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["blocks"][2]["t"], 6.5);
    assert_eq!(v["states"][0]["set"]["L1_air"]["t"], 3.3);
    assert!(v["states"][2]["set"]["L1_air"].is_null());
}

/// 座標ブレーク・絞りのブロック・液浸の間隔・往路を戻る経路でも同じ系
#[test]
fn breaks_stops_and_double_passes_stay_the_same() {
    let lens = |id: &str, r: f64| json!({"type": "lens", "id": id, "source": {"surfaces": [{"radius": r, "t": 4, "medium": "N-BK7"}, {}]}});
    let base = |blocks: Value| {
        project(json!({
            "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
            "aperture": {"type": "epd", "value": 4}, "blocks": blocks
        }))
    };
    let p = base(json!([
        {"type": "surfaces", "id": "A", "surfaces": [
            {"coordinate_break": {"tilt": [0, 0, 30]}}, {"t": 2, "medium": "N-BK7"}, {"t": 1},
            {"coordinate_break": {"tilt": [0, 0, -30]}, "t": 0.5}]},
        {"type": "air", "t": 2.5},
        {"type": "stop", "id": "S", "semi": 3, "aperture": {"type": "circular", "min": 0, "max": 3}},
        {"type": "air", "t": 1.1},
        lens("X", 60.0),
        {"type": "air", "t": 0.2, "medium": 1.5},
        lens("Y", -60.0),
        {"type": "air", "t": 20},
        {"type": "mirror", "id": "M", "back": true, "surface": {"radius": -300, "semi": 15}}
    ]));
    let q = merge(&p, "A", "Y").unwrap();
    same(&p, &q);
    // 座標ブレークは後ろの分に付く
    let r = split(&q, "A", 1, "B").unwrap();
    same(&p, &r);
    let v = serde_json::to_value(&r).unwrap();
    assert!(v["blocks"][2]["surfaces"][0]["coordinate_break"].is_object());
    // 液浸の間隔では分けられない
    let e = split(&q, "A", 4, "B").unwrap_err();
    assert!(e.contains("there is glass after surface 4"), "{e}");
}

#[test]
fn what_cannot_be_kept_is_refused_with_a_reason() {
    let with = |f: &dyn Fn(&mut Value)| {
        let mut v = doc();
        f(&mut v);
        project(v)
    };
    let cases: Vec<(&str, Project)> = vec![
        (
            "L2 is decentered or tilted",
            with(&|v| v["blocks"][3]["tilt"] = json!([1, 0, 0])),
        ),
        ("L2 is OFF", with(&|v| v["blocks"][3]["on"] = json!(false))),
        (
            "L2 takes its surfaces from a file or a catalog",
            with(&|v| {
                v["blocks"][3] = json!({"type": "lens", "id": "L2", "source": {"catalog": {"vendor": "LB", "part": "X"}}});
            }),
        ),
        (
            "L2 is a mirror",
            with(&|v| v["blocks"][3] = json!({"type": "mirror", "id": "L2"})),
        ),
        (
            "state a changes on of L2",
            with(&|v| v["states"][0]["set"]["L2"] = json!({"on": false})),
        ),
        (
            "L2.tilt/0",
            with(&|v| v["design"]["optimize"]["vars"][1]["name"] = json!("L2.tilt/0")),
        ),
        (
            "use d1.t",
            with(&|v| v["ranges"] = json!([{"value": "d1.t", "min": 1, "max": 9}])),
        ),
        (
            "a mechanical part holds L2",
            with(
                &|v| v["mechanics"] = json!([{"name": "T", "source": {"catalog": {"vendor": "LB", "part": "T"}}, "holds": ["L2"]}]),
            ),
        ),
    ];
    for (why, p) in cases {
        let e = merge(&p, "L1", "W").unwrap_err();
        assert!(e.starts_with("operation 1: L1 to W can't be merged"), "{e}");
        assert!(e.contains(why), "{why}: {e}");
    }
    let p = project(doc());
    assert!(merge(&p, "W", "L1").unwrap_err().contains("is not after"));
    let e = split(&p, "L1", 0, "R").unwrap_err();
    assert!(e.contains("only a surface list can be split"), "{e}");
    let q = merge(&p, "L1", "W").unwrap();
    for (at, to, why) in [
        (0, "R", "there is glass after surface 0"),
        (6, "R", "no surface after surface 6"),
        (1, "F", "already used"),
    ] {
        let e = split(&q, "L1", at, to).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
}
