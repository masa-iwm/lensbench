//! 設計の設定の面を、番号のほかにブロックの面の名前で: 番号で書いたときと同じで、状態で番号が違っても同じ面に当たる

use lensbench_core::System;
use lensbench_design::dls_spec::OptimizeParams;
use lensbench_design::merit::term_from_json;
use lensbench_optim::Term;
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};

/// 玉 A・空気 G1・玉 B・空気 G2・絞り S・空気 G3。状態 `short` は A を外す（B の面の番号が変わる）
fn systems() -> Vec<System> {
    let lens = |id: &str, r: f64, t: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "t": t, "medium": {"n": 1.5, "v": 60}, "semi": 5}, {"radius": -r, "semi": 5}]}})
    };
    let v = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            lens("A", 50.0, 3.0), {"type": "air", "id": "G1", "t": 5},
            lens("B", 40.0, 2.0), {"type": "air", "id": "G2", "t": 1},
            {"type": "stop", "id": "S", "semi": 2}, {"type": "air", "id": "G3", "t": 20},
        ],
        "states": [{"name": "full"}, {"name": "short", "set": {"A": {"on": false, "off": "air"}}}],
    });
    let p = Project::from_json(&v.to_string()).unwrap();
    let env = Env {
        step_files: None,
        base: ".".into(),
        glass_dirs: vec![],
        catalog: None,
    };
    ["full", "short"]
        .map(|n| {
            let q = p.with_state(n).unwrap();
            expand(&q, &env, &ExpandOpts::default()).unwrap().system
        })
        .to_vec()
}

fn term(v: Value, s: &[System]) -> Result<Term, String> {
    term_from_json(&v, s).map_err(|e| e.to_string())
}

/// v の文字の面を系 s の番号にする
fn numbered(v: &Value, s: &System) -> Value {
    match v {
        Value::Object(o) => (o.iter())
            .map(|(k, x)| {
                let x = match (k.as_str(), x.as_str()) {
                    ("surf" | "to" | "from", Some(n)) => json!(s.find_surface(n).unwrap()),
                    _ => numbered(x, s),
                };
                (k.clone(), x)
            })
            .collect(),
        Value::Array(a) => a.iter().map(|x| numbered(x, s)).collect(),
        _ => v.clone(),
    }
}

/// 面を書く項の全部の種類で、名前と番号が同じ項になる
#[test]
fn terms_take_surface_names() {
    let all = systems();
    let s = &all[..1];
    for v in [
        json!({"type": "ray", "field": 1, "q": "y", "py": 1, "surf": "B:0"}),
        json!({"type": "ray", "field": 1, "q": "opth", "surf": "A:0", "to": "image"}),
        json!({"type": "ray", "field": 1, "q": "y", "paraxial": true, "surf": "B:1"}),
        json!({"type": "thickness", "surf": "A:0", "to": "B:1", "target": 3}),
        json!({"type": "thickness", "surf": "B:0", "target": 3}),
        json!({"type": "surface", "surf": "B:0", "q": "curv", "target": 0}),
        json!({"type": "surface", "surf": "A:0", "to": "B:1", "q": "nd", "min": 1}),
        json!({"type": "volume", "surf": "A:0", "to": "B:0", "target": 0}),
        json!({"type": "tsag", "surf": "B:0", "target": 0}),
        json!({"type": "bfs", "surf": "B:0", "q": "curv", "target": 0}),
        json!({"type": "local_curv", "surf": "B:0", "q": "max", "target": 0}),
        json!({"type": "cardinal", "q": "efl", "from": "B:0", "to": "B:1", "target": 0}),
        json!({"type": "seidel", "q": "spha", "surf": "B:0", "target": 0}),
        json!({"type": "semi", "surf": "A:0", "to": "B:1", "max": 6}),
        json!({"type": "calc", "op": "diff", "args": [
            {"type": "thickness", "surf": "A:0"}, {"type": "thickness", "surf": "B:0"}]}),
        json!({"type": "spread", "target": 0, "term": {"type": "thickness", "surf": "B:0"}}),
    ] {
        let n = numbered(&v, &s[0]);
        assert_ne!(n, v);
        assert_eq!(term(v, s).unwrap(), term(n, s).unwrap());
    }
    let e = term(json!({"type": "thickness", "surf": "C:0", "target": 0}), s).unwrap_err();
    assert!(e.contains("no surface named C:0"), "{e}");
}

/// 項は自分の構成の系で名前を引く。構成をまたぐ項は 1 つの番号しか持てないので、番号が違えば誤り
#[test]
fn terms_find_the_surface_of_their_configuration() {
    let all = systems();
    let j: Vec<usize> = all.iter().map(|s| s.find_surface("B:0").unwrap()).collect();
    assert_ne!(j[0], j[1]);
    for c in [1, 2] {
        let t = |x: Value| json!({"type": "thickness", "surf": x, "target": 0, "config": c});
        assert_eq!(
            term(t(json!("B:0")), &all).unwrap(),
            term(t(json!(j[c - 1])), &all).unwrap()
        );
    }
    let inner = json!({"type": "thickness", "surf": "B:0"});
    for v in [
        json!({"type": "spread", "target": 0, "term": inner}),
        json!({"type": "diff", "a": 1, "b": 2, "term": inner}),
    ] {
        let e = term(v, &all).unwrap_err();
        assert!(e.contains("different numbers"), "{e}");
    }
}

fn optimize(v: Value, s: Vec<System>) -> Result<Vec<f64>, String> {
    let p: OptimizeParams = serde_json::from_value(v).unwrap();
    let (q, _) = p.problem(s).map_err(|e| e.to_string())?;
    p.run(&q).map(|r| r.x).map_err(|e| e.to_string())
}

/// 状態で番号の違う空気・玉の変数は、状態ごとの同じ物を動かす（前は最初の状態の番号の面を動かした）
#[test]
fn a_named_variable_moves_the_same_air_in_every_state() {
    let all = systems();
    for c in [1, 2] {
        let x = optimize(
            json!({"merit": "none", "vars": ["G2.t"], "terms": [
                {"type": "param", "name": "G2.t", "target": 6, "config": c}]}),
            all.clone(),
        )
        .unwrap();
        assert!((x[0] - 6.0).abs() < 1e-6, "config {c}: {x:?}");
    }
    // その名前の無い状態には効かない
    let x = optimize(
        json!({"merit": "none", "vars": ["A.dx"], "terms": [
            {"type": "param", "name": "A.dx", "target": 0.5}]}),
        all.clone(),
    )
    .unwrap();
    assert!((x[0] - 0.5).abs() < 1e-6, "{x:?}");
    let e = optimize(json!({"merit": "none", "vars": ["C.t"]}), all).unwrap_err();
    assert!(e.contains('C'), "{e}");
}

/// ガラスの置き換え・非球面の探索の面
#[test]
fn searches_take_surface_names() {
    let all = systems();
    let one = |x: Value, s: Vec<System>| {
        let v = json!({"merit": "spot", "vars": ["G3.t"], "iters": 2,
            "best_asphere": {"surfaces": [x], "terms": 1, "conic": false}});
        let p: OptimizeParams = serde_json::from_value(v).unwrap();
        let (q, _) = p.problem(s).map_err(|e| e.to_string())?;
        let r = p.run(&q).map_err(|e| e.to_string())?;
        Ok::<_, String>(r.asphere.unwrap().surfaces)
    };
    let j = all[0].find_surface("B:0").unwrap();
    assert_eq!(one(json!("B:0"), all[..1].to_vec()), Ok(vec![j]));
    assert_eq!(one(json!(j), all[..1].to_vec()), Ok(vec![j]));
    let e = one(json!("B:0"), all).unwrap_err();
    assert!(e.contains("different numbers"), "{e}");
}

/// 公差の対象は、屈折率・アッベ数も名前で書ける。状態で番号が違う名前は誤り
#[test]
fn tolerances_take_surface_names() {
    let all = systems();
    let spec = |param: &str, s: &[System]| {
        lensbench_design::tolerance::spec_from_json(
            &json!({"merit": "spot", "preset": "none", "tols": [{"param": param, "pm": 0.01}]}),
            s.to_vec(),
            &Default::default(),
        )
        .map(|m| m.tols)
        .map_err(|e| e.to_string())
    };
    let j = all[0].find_surface("B:0").unwrap();
    for k in ["r", "t", "dx", "nd", "vd"] {
        let named = spec(&format!("B:0.{k}"), &all[..1]).unwrap();
        let by_number = spec(&format!("{j}.{k}"), &all[..1]).unwrap();
        assert_eq!(named[0].params, by_number[0].params, "{k}");
        assert_eq!(named[0].glass, by_number[0].glass, "{k}");
    }
    for n in ["B:0.r", "B:0.nd", "G2.t"] {
        let e = spec(n, &all).unwrap_err();
        assert!(e.contains("different surface numbers"), "{n}: {e}");
    }
}

/// .zmx の行には面の番号で書く
#[test]
fn merit_rows_are_written_with_numbers() {
    let all = systems();
    let s = &all[..1];
    let v = json!({"type": "thickness", "surf": "B:0", "target": 3});
    let rows = |v: &Value| {
        let (r, notes) =
            lensbench_design::merit_zmx::rows_from_terms(std::slice::from_ref(v), s, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        format!("{r:?}")
    };
    assert_eq!(rows(&v), rows(&numbered(&v, &s[0])));
}
