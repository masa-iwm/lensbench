//! 群の反転（`reverse_group`）の後も、設計の設定（項・公差・変数）が、同じ面・間隔・ガラスの同じ量を指す

use lensbench_core::System;
use lensbench_design::dls_spec::OptimizeParams;
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::{expand, reverse_group_op, Env, ExpandOpts, Project};
use serde_json::{json, Value};

/// 絞り・群（玉 L1・空気 A・接合の玉 D・空気・玉 L3）
fn project(design: Value, l1: Value) -> Project {
    let lens =
        |id: &str, faces: Value| json!({"type": "lens", "id": id, "source": {"surfaces": faces}});
    let glass = |n: f64, v: f64| json!({"n": n, "v": v});
    let mut first = lens(
        "L1",
        json!([{"radius": 40, "t": 4, "medium": glass(1.5, 60.0), "semi": 6}, {"radius": -60, "conic": -2, "semi": 5}]),
    );
    for (k, x) in l1.as_object().unwrap() {
        first[k] = x.clone();
    }
    let v = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0], [0, 2]]},
        "blocks": [
            {"type": "stop", "id": "S", "semi": 2}, {"type": "air", "id": "IN", "t": 20},
            {"type": "group", "id": "G", "blocks": [
                first, {"type": "air", "id": "A", "t": 2},
                lens("D", json!([{"radius": 45, "t": 5, "medium": glass(1.52, 64.0), "semi": 7},
                    {"radius": -30, "t": 1.5, "medium": glass(1.62, 36.0), "semi": 7}, {"radius": -90, "semi": 7}])),
                {"type": "air", "t": 3},
                lens("L3", json!([{"radius": 70, "t": 2.5, "medium": glass(1.7, 50.0), "semi": 6}, {"radius": 200, "semi": 6}])),
            ]},
            {"type": "air", "id": "OUT", "t": 60}],
        "design": design,
    });
    Project::from_json(&v.to_string()).unwrap()
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: ".".into(),
        glass_dirs: vec![],
        catalog: None,
    }
}

fn system(p: &Project) -> System {
    expand(p, &env(), &ExpandOpts::default()).unwrap().system
}

fn reversed(p: &Project) -> Result<Project, String> {
    let op: DocOp = reverse_group_op(p, &env(), "G").map_err(|e| e.to_string())?;
    apply(p, &[op])
}

/// 項 1 つの残差（符号は見ない）
fn residuals(p: &Project) -> Vec<f64> {
    let v = json!({"merit": "none", "vars": ["IN.t"], "terms": p.design.optimize.as_ref().unwrap()["terms"]});
    let o: OptimizeParams = serde_json::from_value(v).unwrap();
    let (q, _) = o.problem(vec![system(p)]).unwrap();
    let r = q.residuals(&[20.0]).unwrap();
    r.iter().map(|x| x.abs()).collect()
}

#[test]
fn terms_keep_their_values() {
    for t in [
        json!({"type": "thickness", "surf": "L1:0", "min": 7}),
        json!({"type": "thickness", "surf": "D:1", "target": 9}),
        json!({"type": "thickness", "surf": "L1:1", "target": 9}),
        json!({"type": "thickness", "surf": "L3:1", "target": 9}),
        json!({"type": "thickness", "surf": "G:6", "target": 9}),
        json!({"type": "thickness", "surf": "L1:0", "to": "D:1", "target": 9}),
        json!({"type": "thickness", "surf": "G:1", "to": "G:4", "target": 9}),
        json!({"type": "thickness", "surf": "L1:0", "edge": true, "axis": "+x", "zone": 0.8, "target": 9}),
        json!({"type": "thickness", "surf": "D:0", "to": "D:1", "each": "glass", "min": 3}),
        json!({"type": "param", "name": "L1:0.c", "target": 0.01}),
        json!({"type": "param", "name": "L1:1.c", "min": 0.01}),
        json!({"type": "param", "name": "L1:1.k", "target": 1}),
        json!({"type": "param", "name": "D:1.t", "target": 9}),
        json!({"type": "param", "name": "D:2.t", "target": 9}),
        json!({"type": "param", "name": "A.t", "max": 1}),
        json!({"type": "surface", "surf": "L1:0", "q": "curv", "target": 0.01}),
        json!({"type": "surface", "surf": "L1:1", "q": "sag", "x": 2, "y": 1, "min": 0.1}),
        json!({"type": "surface", "surf": "L1:0", "q": "thick", "x": 2, "y": 1, "target": 9}),
        json!({"type": "surface", "surf": "L1:1", "q": "conic", "target": 1}),
        json!({"type": "surface", "surf": "D:0", "q": "power", "target": 1}),
        json!({"type": "surface", "surf": "D:1", "q": "nd", "target": 1}),
        json!({"type": "surface", "surf": "D:0", "q": "vd", "target": 1}),
        json!({"type": "surface", "surf": "L1:0", "to": "L3:0", "q": "nd", "min": 1.6}),
        json!({"type": "surface", "surf": "L1:0", "to": "L3:1", "q": "semi", "max": 5.5}),
        json!({"type": "semi", "surf": "L1:1", "to": "D:2", "max": 5.5}),
        json!({"type": "volume", "surf": "D:1", "target": 1}),
        json!({"type": "volume", "surf": "D:0", "to": "D:1", "target": 1}),
        json!({"type": "bfs", "surf": "L1:1", "q": "curv", "target": 0.1}),
        json!({"type": "local_curv", "surf": "L1:1", "q": "max", "target": 0.1}),
        json!({"type": "local_curv", "surf": "L1:1", "q": "inflection", "target": 0.1}),
        json!({"type": "cardinal", "q": "efl", "from": "L1:0", "to": "D:2", "target": 1}),
        json!({"type": "calc", "op": "diff", "target": 9, "args": [
            {"type": "thickness", "surf": "L1:0"}, {"type": "thickness", "surf": "D:1"}]}),
    ] {
        let p = project(json!({"optimize": {"terms": [t.clone()]}}), json!({}));
        let q = reversed(&p).unwrap();
        let (a, b) = (residuals(&p), residuals(&q));
        assert!(a.iter().any(|x| *x > 1e-6), "{t}: {a:?}");
        let new = &q.design.optimize.as_ref().unwrap()["terms"];
        assert_eq!(a.len(), b.len(), "{t}");
        for (x, y) in a.iter().zip(&b) {
            assert!(
                (x - y).abs() < 1e-9 * x.max(1.0),
                "{t} → {new}: {a:?} {b:?}"
            );
        }
        let back = residuals(&reversed(&q).unwrap());
        assert!((a[0] - back[0]).abs() < 1e-9 * a[0].max(1.0), "{t}");
    }
}

/// 反転の後の書き方の決まっていない設定は、理由を出して断る（黙って別の量を見ない）
#[test]
fn settings_that_cannot_follow_refuse_the_group() {
    let term = |t: Value| json!({"optimize": {"terms": [t]}});
    let bad = |d: Value, l1: Value, why: &str| {
        let e = reversed(&project(d.clone(), l1)).unwrap_err();
        assert!(e.contains(why), "{d}: {e}");
    };
    for (t, why) in [
        (
            json!({"type": "tsag", "surf": "L1:0", "target": 0}),
            "the tsag term of L1:0",
        ),
        (
            json!({"type": "surface", "surf": "D:0", "q": "gz", "target": 0}),
            "the surface term of D:0",
        ),
        // 群の外から中まで
        (
            json!({"type": "thickness", "surf": "S:0", "to": "L1:0", "target": 0}),
            "the thickness term of L1:0",
        ),
        // 群の後の間隔を入れた和
        (
            json!({"type": "thickness", "surf": "D:0", "to": "L3:1", "target": 0}),
            "the thickness term of D:0",
        ),
        (
            json!({"type": "calc", "op": "sum", "args": [{"type": "param", "name": "L1:0.c"}]}),
            "the setting of L1:0.c",
        ),
        (
            json!({"type": "param", "name": "L1:0.p3", "target": 0}),
            "the setting of L1:0.p3",
        ),
    ] {
        bad(term(t), json!({}), why);
    }
    let space = json!({"tolerance": {"lenses": {"L1": {"space": 0.1}}}});
    bad(space, json!({}), "the setting of L1 space");
    // チルトした要素の前後の間隔は、反転で厚みが変わる
    let sum = json!({"type": "thickness", "surf": "L1:0", "to": "D:0", "target": 0});
    bad(
        term(sum),
        json!({"tilt": [2, 0, 0]}),
        "the thickness term of L1:0",
    );
}

#[test]
fn tolerances_and_variables_follow_their_surfaces() {
    let d = json!({
        "optimize": {"vars": [{"name": "L1:0.c", "min": -0.01, "max": 0.05}, "D:0.t=1:6"],
            "glass": {"surfaces": ["L1:0", "D:1"]}, "best_asphere": {"surfaces": ["L1:0"]}},
        "tolerance": {
            "tols": [
                {"param": "L1:0.nd", "pm": 0.0005}, {"param": "D:1.vd", "pm": 0.5},
                {"param": "L1:0.c", "lo": -1e-5, "hi": 3e-5}, {"param": "L1:0.r", "lo": -0.001, "hi": 0.002, "relative": true},
                {"params": ["L1:0.c", "D:0.t"], "lo": -1, "hi": 2}, {"param": "D:0.t", "lo": -1, "hi": 2},
            ],
            "compensators": {"param": "L1.decenter/0", "lo": -1, "hi": 2}},
        "swap": {"starts": [{"L1:0.c": 0.02, "A.t": 3}], "slots": [{"block": "L1"}]},
        "zoom": {"vars": [{"name": "L1:0.c", "lo": "-0.010", "hi": ""}]},
    });
    let p = project(d.clone(), json!({}));
    let q = reversed(&p).unwrap();
    let v = serde_json::to_value(&q.design).unwrap();
    assert_eq!(
        v["optimize"],
        json!({"vars": [{"name": "L1:1.c", "min": -0.05, "max": 0.01}, "D:1.t=1:6"],
            "glass": {"surfaces": ["L1:0", "D:0"]}, "best_asphere": {"surfaces": ["L1:1"]}})
    );
    assert_eq!(
        v["tolerance"],
        json!({
            "tols": [
                {"param": "L1:0.nd", "pm": 0.0005}, {"param": "D:0.vd", "pm": 0.5},
                {"param": "L1:1.c", "lo": -3e-5, "hi": 1e-5}, {"param": "L1:1.r", "lo": -0.001, "hi": 0.002, "relative": true},
                {"params": ["L1:1.c", "D:1.t"], "lo": -1, "hi": 2, "scale": [-1.0, 1.0]}, {"param": "D:1.t", "lo": -1, "hi": 2},
            ],
            "compensators": {"param": "L1.decenter/0", "lo": -2.0, "hi": 1.0}})
    );
    assert_eq!(v["swap"]["starts"], json!([{"L1:1.c": -0.02, "A.t": 3}]));
    assert_eq!(v["zoom"]["vars"][0]["lo"], "");
    assert_eq!(v["zoom"]["vars"][0]["hi"], "0.010");
    // 公差は元と同じガラスを指す
    let (a, b) = (system(&p), system(&q));
    let nd = |s: &System, n: &str| s.surfaces[s.find_surface(n).unwrap()].mat.clone();
    assert_eq!(nd(&a, "D:1"), nd(&b, "D:0"));
    assert_eq!(nd(&a, "L1:0"), nd(&b, "L1:0"));
}
