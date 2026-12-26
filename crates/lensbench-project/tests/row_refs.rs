//! 視野・波長・状態の行を足す・消す・並べ替える操作で、行を番号・名前で指す所が同じ物を指し続けるか、無くなったと分かるか

use lensbench_project::doc_ops::{apply, diff, DocOp};
use lensbench_project::row_refs::follow_rows;
use lensbench_project::Project;
use serde_json::{json, Value};

/// 行を中身で見分ける文書: 視野は y の角度、波長は µm、状態は a1 の厚み。状態 D だけが自分の視野・波長を持つ。行を指す所の
/// 全部の種類を、どの行にも 1 つずつ置く
fn document() -> Value {
    let lens = |id: &str, r: f64| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": r, "t": 4, "medium": "N-BK7", "semi": 6}, {"radius": -r, "semi": 6}]}})
    };
    let state = |n: &str, t: f64| json!({"name": n, "set": {"a1": {"t": t}}});
    let mut states = vec![
        state("A", 4.0),
        state("B", 8.0),
        state("C", 12.0),
        state("D", 16.0),
    ];
    states[3]["system"] = json!({
        "fields": {"type": "angle", "points": [[0, 10], [0, 11], [0, 12]]},
        "wavelengths": [{"um": 0.7}, {"um": 0.8}, {"um": 0.9}],
        "primary": 2,
    });
    states[1]["picks"] = json!([
        {"to": {"system": "wavelengths/1/um"}, "from": "A"},
        {"to": {"system": "fields/points/2/1"}, "from": "D"},
    ]);
    let term = |f: usize, w: usize, c: usize| json!({"type": "ray", "q": "y", "field": f, "wave": w, "config": c, "target": 0});
    let mut terms = Vec::new();
    for c in 1..=4 {
        for i in 1..=3 {
            terms.push(term(i, 4 - i, c));
        }
    }
    let mut lat = term(1, 2, 1);
    lat["type"] = json!("lateral");
    lat["wave2"] = json!(3);
    let spread = json!({"type": "spread", "term": term(2, 3, 1)});
    // 省いた番号は既定（1 番目・主波長）のまま
    let plain = json!({"type": "ray", "q": "y", "target": 0});
    terms.extend([lat, spread, plain]);
    let args = json!({"field": 2, "wave": 3, "fields": [1, 3], "waves": [2, 1], "surface": "L1:0", "beams": "A,B"});
    json!({
        "format": "lensbench-project", "format_version": 2, "name": "rows",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.4}, {"um": 0.5}, {"um": 0.6}], "primary": 2,
        "aperture": {"type": "epd", "value": 6},
        "fields": {"type": "angle", "points": [[0, 0], [0, 1], [0, 2]], "weights": [1, 1, 1]},
        "blocks": [{"type": "stop", "id": "st", "semi": 4}, {"type": "air", "id": "a0", "t": 5}, lens("L0", 80.0),
            {"type": "air", "id": "a1", "t": 6}, lens("L1", 90.0), {"type": "air", "id": "a2", "t": 45}],
        "states": states,
        "ranges": [{"value": "wavelengths/2/um", "min": 0.55, "max": 0.65}],
        "design": {
            "optimize": {"configs": "all", "vars": [{"name": "a0.t", "configs": [1, 3]}, {"name": "a2.t"}],
                "terms": terms},
            "tolerance": {"configs": ["C", "D", "A"], "tols": [], "terms": [term(1, 1, 1), term(2, 2, 2), term(3, 3, 3)]},
            "swap": {"slots": [], "states": ["B", "D"], "terms": [term(3, 1, 1), term(1, 3, 2)]},
            "zoom": {"states": {"A": {"on": true, "target": "4"}, "C": {"on": false, "target": "12"}}},
            "analyses": {"ghost": args},
            "report": {"items": [{"kind": "summary"}, {"kind": "analysis", "name": "footprint", "params": args}]},
        },
        "gui": {
            "view": {"mc_order": [[null, "sys:fy:2"], [null, "sys:wave:1"], ["a1", "air"]]},
            "board": {"cards": [{"analysis": {"name": "footprint", "params": args}, "pin": {"field": 2, "wave": 3}}],
                "spaces": {"evaluate": [{"analysis": {"name": "interference", "params": {"beam1": "B", "beam2": "C"}}}]}},
        },
    })
}

/// 指す所と、指している物の中身の並び。無くなった行を指す引数は「無い」、並びに無い番号は「外」
fn look(p: &Value) -> Vec<(String, String)> {
    let states = p["states"].as_array().cloned().unwrap_or_default();
    let named = |n: &str| states.iter().find(|s| s["name"] == n).cloned();
    let sys = |s: Option<&Value>, k: &str| {
        let own = s.map(|s| s["system"][k].clone()).filter(|x| !x.is_null());
        own.unwrap_or_else(|| p[k].clone())
    };
    let nth = |s: Option<&Value>, field: bool, n: &Value| -> String {
        let Some(n) = n.as_u64() else {
            assert!(n.as_str().is_some_and(|s| s.ends_with('?')), "{n}");
            return "無い".into();
        };
        let x = match field {
            true => sys(s, "fields")["points"][n as usize - 1][1].clone(),
            false => sys(s, "wavelengths")[n as usize - 1]["um"].clone(),
        };
        x.as_f64().map_or("外".into(), |x| x.to_string())
    };
    let thick = |s: Option<&Value>| s.map_or("外".into(), |s| s["set"]["a1"]["t"].to_string());
    let mut out = Vec::new();
    let mut put = |at: String, what: String| out.push((at, what));
    put("primary".into(), nth(None, false, &p["primary"]));
    for s in &states {
        let at = format!("states {}", thick(Some(s)));
        if !s["system"]["primary"].is_null() {
            put(at.clone(), nth(Some(s), false, &s["system"]["primary"]));
        }
        for x in s["picks"].as_array().into_iter().flatten() {
            let from = named(x["from"].as_str().unwrap());
            let src = if x["src"].is_null() {
                &x["to"]
            } else {
                &x["src"]
            };
            for (who, at_) in [(Some(s), &x["to"]), (from.as_ref(), src)] {
                put(
                    format!("{at} picks"),
                    address(at_["system"].as_str().unwrap(), &nth, who),
                );
            }
        }
    }
    for r in p["ranges"].as_array().into_iter().flatten() {
        put(
            "ranges".into(),
            address(r["value"].as_str().unwrap(), &nth, None),
        );
    }
    let d = &p["design"];
    for (sec, key) in [
        ("optimize", "configs"),
        ("tolerance", "configs"),
        ("swap", "states"),
    ] {
        let list: Vec<Value> = match &d[sec][key] {
            Value::Array(a) => a
                .iter()
                .filter_map(|n| named(n.as_str().unwrap()))
                .collect(),
            _ => states.clone(),
        };
        if d[sec][key].is_array() {
            for s in &list {
                put(format!("{sec}.{key}"), thick(Some(s)));
            }
        }
        for t in d[sec]["terms"].as_array().into_iter().flatten() {
            let (t, kind) = match t["type"].as_str().unwrap() {
                "spread" => (&t["term"], "spread"),
                k => (t, k),
            };
            if t["config"].is_null() {
                put(
                    format!("{sec} default"),
                    format!("{} {}", t["field"], t["wave"]),
                );
                continue;
            }
            let s = list.get(t["config"].as_u64().unwrap() as usize - 1);
            let mut what = vec![
                thick(s),
                nth(s, true, &t["field"]),
                nth(s, false, &t["wave"]),
            ];
            if !t["wave2"].is_null() {
                what.push(nth(s, false, &t["wave2"]));
            }
            put(format!("{sec} {kind}"), what.join(" "));
        }
        for v in d[sec]["vars"].as_array().into_iter().flatten() {
            for n in v["configs"].as_array().into_iter().flatten() {
                put(
                    format!("{sec}.vars"),
                    thick(list.get(n.as_u64().unwrap() as usize - 1)),
                );
            }
        }
    }
    for (n, x) in d["zoom"]["states"].as_object().unwrap() {
        assert_eq!(
            thick(named(n).as_ref()),
            format!("{}.0", x["target"].as_str().unwrap())
        );
        put("zoom".into(), thick(named(n).as_ref()));
    }
    let cards = &p["gui"]["board"];
    let sets = [
        ("ghost", &d["analyses"]["ghost"]),
        ("report", &d["report"]["items"][1]["params"]),
        ("card", &cards["cards"][0]["analysis"]["params"]),
        (
            "space",
            &cards["spaces"]["evaluate"][0]["analysis"]["params"],
        ),
    ];
    let state = |n: &str| match n.strip_suffix('?') {
        Some(_) => "無い".into(),
        None => thick(named(n).as_ref()),
    };
    for (at, a) in sets {
        for (k, x) in a.as_object().unwrap() {
            let all = || x.as_array().cloned().unwrap_or_else(|| vec![x.clone()]);
            let what: Vec<String> = match k.as_str() {
                "field" | "fields" => all().iter().map(|n| nth(None, true, n)).collect(),
                "wave" | "waves" => all().iter().map(|n| nth(None, false, n)).collect(),
                "surface" => vec![x.to_string()],
                _ => x.as_str().unwrap().split(',').map(state).collect(),
            };
            what.into_iter().for_each(|w| put(format!("{at}.{k}"), w));
        }
    }
    let pin = &cards["cards"][0]["pin"];
    for (k, f) in [("field", true), ("wave", false)] {
        put(
            format!("pin.{k}"),
            match pin[k].as_u64() {
                Some(0) => "無い".into(),
                _ => nth(None, f, &pin[k]),
            },
        );
    }
    for x in p["gui"]["view"]["mc_order"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let key = x[1].as_str().unwrap();
        if let Some(i) = key.strip_prefix("sys:fy:") {
            put(
                "mc_order".into(),
                nth(None, true, &json!(i.parse::<u64>().unwrap() + 1)),
            );
        } else if let Some(i) = key.strip_prefix("sys:wave:") {
            put(
                "mc_order".into(),
                nth(None, false, &json!(i.parse::<u64>().unwrap() + 1)),
            );
        }
    }
    out
}

/// 系の値の住所の行の中身
fn address(
    s: &str,
    nth: &dyn Fn(Option<&Value>, bool, &Value) -> String,
    who: Option<&Value>,
) -> String {
    let i = |s: &str| json!(s.split('/').next().unwrap().parse::<u64>().unwrap() + 1);
    match s.strip_prefix("fields/points/") {
        Some(r) => nth(who, true, &i(r)),
        None => nth(who, false, &i(s.strip_prefix("wavelengths/").unwrap())),
    }
}

fn run(v: &Value, ops: Value) -> Value {
    let p = Project::from_json(&v.to_string()).unwrap();
    let ops: Vec<DocOp> = serde_json::from_value(ops).unwrap();
    serde_json::to_value(apply(&p, &ops).unwrap_or_else(|e| panic!("{e}: {ops:?}"))).unwrap()
}

fn fields(ys: &[f64]) -> Value {
    let pts: Vec<Value> = ys.iter().map(|y| json!([0, y])).collect();
    json!({"type": "angle", "points": pts, "weights": vec![1; ys.len()]})
}

fn waves(um: &[f64]) -> Value {
    um.iter().map(|w| json!({"um": w})).collect()
}

/// 操作の後の指す所は、前と同じ物を指すか、並びから外れているか、無いと印が付く。指す物が残っているのに外れた所も無い
#[test]
fn rows_named_by_number_stay_the_same_rows() {
    let base = |k: &str, x: Value| json!([{"op": "set_project", "fields": {k: x}}]);
    let own = |k: &str, x: Value| json!([{"op": "set_state", "state": "D", "fields": {k: x}}]);
    // 操作と、消えた物の中身
    let cases: Vec<(Value, &[&str])> = vec![
        (base("fields", fields(&[1.0, 2.0])), &["0"]),
        (base("fields", fields(&[0.0, 2.0])), &["1"]),
        (base("fields", fields(&[-1.0, 0.0, 1.0, 2.0])), &[]),
        (base("fields", fields(&[2.0, 0.0, 1.0])), &[]),
        (base("fields", fields(&[0.0, 0.5, 1.0, 1.5, 2.0])), &[]),
        (base("wavelengths", waves(&[0.5, 0.6])), &["0.4"]),
        (base("wavelengths", waves(&[0.4, 0.6])), &["0.5"]),
        (base("wavelengths", waves(&[0.6, 0.5, 0.4])), &[]),
        (base("wavelengths", waves(&[0.3, 0.4, 0.45, 0.5, 0.6])), &[]),
        (own("fields", fields(&[11.0, 12.0])), &["10"]),
        (own("fields", fields(&[12.0, 11.0, 10.0, 9.0])), &[]),
        (own("wavelengths", waves(&[0.9, 0.7])), &["0.8"]),
        (json!([{"op": "remove_state", "state": "A"}]), &["4.0"]),
        (json!([{"op": "remove_state", "state": "C"}]), &["12.0"]),
        (json!([{"op": "remove_state", "state": "D"}]), &["16.0"]),
        (json!([{"op": "move_state", "state": "C"}]), &[]),
        (
            json!([{"op": "move_state", "state": "A", "after": "D"}]),
            &[],
        ),
        (
            json!([{"op": "add_state", "state": "N", "after": "A"}]),
            &[],
        ),
        (
            json!([{"op": "rename_state", "state": "B", "to": "Z"}]),
            &[],
        ),
        (
            json!([{"op": "rename_block", "block": "L0", "to": "M"}]),
            &[],
        ),
        (
            json!([
            {"op": "move_state", "state": "D"},
            {"op": "set_project", "fields": {"fields": fields(&[2.0, 1.0, 0.0]), "wavelengths": waves(&[0.5, 0.6, 0.4])}},
            {"op": "rename_state", "state": "D", "to": "E"},
            {"op": "remove_state", "state": "B"}]),
            &["8.0"],
        ),
    ];
    let v = run(&document(), json!([]));
    let was = look(&v);
    assert!(was.iter().all(|x| x.1 != "外" && x.1 != "無い"), "{was:?}");
    for (ops, gone) in cases {
        let w = run(&v, ops.clone());
        let now = look(&w);
        let lost = |x: &&(String, String)| {
            let hit = x.1.split(' ').any(|y| gone.contains(&y));
            // 消した状態の中の行と、そこから写すピックアップも消える
            let inside = |s: &str| s.split(' ').nth(1).is_some_and(|y| gone.contains(&y));
            hit || inside(&x.0) || gone == ["16.0"] && x.0.ends_with("picks")
        };
        // 主波長と、同じ状態の複数の構成の行は別に見る
        let keep = |v: &[(String, String)]| -> Vec<(String, String)> {
            let mut v: Vec<_> = v
                .iter()
                .filter(|x| !lost(x) && x.1 != "無い")
                .cloned()
                .collect();
            v.sort();
            v
        };
        let skip = |v: Vec<(String, String)>| -> Vec<(String, String)> {
            let moved = |x: &(String, String)| x.0 == "primary" || x.0.starts_with("states ");
            let ours = |x: &(String, String)| !(moved(x) && !gone.is_empty());
            v.into_iter().filter(ours).collect()
        };
        assert_eq!(skip(keep(&was)), skip(keep(&now)), "{ops}");
        assert!(now.iter().all(|x| x.1 != "外"), "{ops}: {now:?}");
        // 主波長は、消えても並びの中
        assert!(
            w["primary"].as_u64().unwrap() as usize <= w["wavelengths"].as_array().unwrap().len()
        );
    }
}

/// 名前を並べた構成から状態を消しても、最後の 1 つは残す（空の並びは「読み込んだ系だけ」になる）
#[test]
fn the_last_named_configuration_is_kept() {
    let mut v = document();
    v["design"]["swap"]["states"] = json!(["C"]);
    v["design"]["swap"]["terms"] = json!([{"type": "ray", "q": "y", "config": 1, "target": 0}]);
    let w = run(&v, json!([{"op": "remove_state", "state": "C"}]));
    assert_eq!(w["design"]["swap"]["states"], json!(["C"]));
    assert_eq!(w["design"]["swap"]["terms"][0]["config"], 1);
    assert_eq!(w["design"]["tolerance"]["configs"], json!(["D", "A"]));
}

/// 行の動きを操作に書けば、値で見分けられない行（同じ値の行を足した・動かした）も追う。合わない動きは断る
#[test]
fn a_written_row_map_tells_equal_rows_apart() {
    let ys = fields(&[0.0, 0.0, 1.0, 2.0]);
    let with = |map: Value| {
        let rows = json!([{"list": "fields", "map": map}]);
        json!([{"op": "set_project", "fields": {"fields": ys}, "rows": rows}])
    };
    let first = |v: &Value| v["design"]["optimize"]["terms"][0]["field"].clone();
    assert_eq!(first(&run(&document(), with(json!([1, 2, 3])))), 2);
    assert_eq!(first(&run(&document(), with(json!([0, 2, 3])))), 1);
    let p = Project::from_json(&document().to_string()).unwrap();
    for bad in [json!([0, 1]), json!([0, 0, 1]), json!([0, 1, 4])] {
        let ops: Vec<DocOp> = serde_json::from_value(with(bad)).unwrap();
        assert!(apply(&p, &ops).unwrap_err().contains("rows"));
    }
}

/// 2 つの文書の差の操作は、当てると必ず後の文書になる（行を指す所を二重に直さない）
#[test]
fn diff_writes_the_document_as_it_is() {
    let a = Project::from_json(&document().to_string()).unwrap();
    let mut v = document();
    v["fields"] = fields(&[1.0, 2.0, 0.0]);
    v["ranges"] = json!([]);
    v["states"][1]["picks"] = json!([]);
    v["wavelengths"] = waves(&[0.6, 0.5]);
    v["primary"] = json!(1);
    v["states"].as_array_mut().unwrap().swap(0, 2);
    let b = Project::from_json(&v.to_string()).unwrap();
    assert_eq!(apply(&a, &diff(&a, &b).unwrap()).unwrap(), b);
    assert_eq!(apply(&b, &diff(&b, &a).unwrap()).unwrap(), a);
}

/// 解析の引数の面・要素の名前も、要素の改名・面の付け替え・消すに付いて行く。解析の名前は要素の id と同じでも変えない
#[test]
fn analysis_arguments_follow_elements() {
    let mut v = document();
    v["blocks"][2]["id"] = json!("footprint");
    let arg = |w: &Value| {
        assert_eq!(w["design"]["report"]["items"][1]["name"], "footprint");
        let a = &w["design"]["report"]["items"][1]["params"]["surface"];
        assert_eq!(*a, w["design"]["analyses"]["ghost"]["surface"]);
        assert_eq!(
            *a,
            w["gui"]["board"]["cards"][0]["analysis"]["params"]["surface"]
        );
        a.clone()
    };
    assert_eq!(
        arg(&run(
            &v,
            json!([{"op": "rename_block", "block": "L1", "to": "Q"}])
        )),
        "Q:0"
    );
    assert_eq!(
        arg(&run(&v, json!([{"op": "remove_block", "block": "L1"}]))),
        "L1?:0"
    );
    assert_eq!(
        arg(&run(
            &v,
            json!([{"op": "rename_block", "block": "footprint", "to": "Q"}])
        )),
        "L1:0"
    );
    assert_eq!(
        arg(&run(
            &v,
            json!([{"op": "remove_block", "block": "footprint"}])
        )),
        "L1:0"
    );
    let at = |remove: bool| json!([{"op": "renumber_surfaces", "block": "L1", "at": 0, "remove": remove}]);
    assert_eq!(arg(&run(&v, at(false))), "L1:1");
    assert_eq!(arg(&run(&v, at(true))), "L1:0?");
}

/// ファイルのパスの引数は、頭が要素の id と同じでも変えない。パラメータの名前の引数は付いて行く
#[test]
fn file_arguments_are_left_alone() {
    let mut v = document();
    v["blocks"][2]["id"] = json!("C");
    let args = json!({"beam_file": "L1.zbf", "out": "C:\\out\\a.csv", "x": "L1.shift", "y": "rms", "other": "L1:0"});
    v["design"]["analyses"]["ghost"] = args.clone();
    for (block, x) in [("L1", "Q.shift"), ("C", "L1.shift")] {
        let w = run(
            &v,
            json!([{"op": "rename_block", "block": block, "to": "Q"}]),
        );
        let got = &w["design"]["analyses"]["ghost"];
        for k in ["beam_file", "out", "y"] {
            assert_eq!(got[k], args[k], "{block} {k}");
        }
        assert_eq!(got["x"], x);
        assert_eq!(got["other"], if block == "L1" { "Q:0" } else { "L1:0" });
    }
}

#[test]
fn rows_are_matched_by_value_and_place() {
    let m = |a: &[i32], b: &[i32]| {
        let v = |x: &[i32]| x.iter().map(|n| json!(n)).collect::<Vec<_>>();
        follow_rows(&v(a), &v(b))
    };
    let some = |x: &[usize]| x.iter().map(|i| Some(*i)).collect::<Vec<_>>();
    // その場で書き換えた行・同じ値になった行
    assert_eq!(m(&[1, 2, 3], &[1, 9, 3]), some(&[0, 1, 2]));
    assert_eq!(m(&[1, 2, 3], &[2, 2, 3]), some(&[0, 1, 2]));
    // 消す・足す・並べ替える
    assert_eq!(m(&[1, 2, 3], &[2, 3]), [None, Some(0), Some(1)]);
    assert_eq!(m(&[1, 2, 3], &[9, 1, 2, 3]), some(&[1, 2, 3]));
    assert_eq!(m(&[1, 2, 3], &[3, 1, 2]), some(&[1, 2, 0]));
    // 足して 1 行書き換える・消して並べ替える
    assert_eq!(m(&[1, 2, 3], &[8, 1, 9, 3]), some(&[1, 2, 3]));
    assert_eq!(
        m(&[1, 2, 3, 4], &[4, 1, 2]),
        [Some(1), Some(2), None, Some(0)]
    );
    // 全部が新しい並びは番号のまま。短くなれば、はみ出した行は消えた
    assert_eq!(m(&[1, 2], &[7, 8, 9]), some(&[0, 1]));
    assert_eq!(m(&[1, 2, 3], &[7, 8]), [Some(0), Some(1), None]);
}

/// 光束をつなぐ光源の視野の番号は、元の光束の状態の並びの同じ行を指す（1 は書き出しで省かれる）。その行は消せない
#[test]
fn chained_sources_follow_the_field_of_their_beam() {
    let mut v = document();
    let src = |id: &str, beam: &str, field: usize| json!({"id": id, "emission": {"fiber": {"mfd_um": 10}}, "from_beam": {"beam": beam, "field": field}});
    v["beams"] =
        json!([{"name": "b0", "source": "s0"}, {"name": "bd", "source": "s0", "state": "D"}]);
    let first = json!({"id": "s0", "emission": {"fiber": {"mfd_um": 10}}, "power_w": 1});
    v["sources"] = json!([
        first,
        src("s1", "b0", 1),
        src("s2", "b0", 3),
        src("s3", "bd", 2)
    ]);
    v["states"][0]["system"] = json!({"sources": [first, src("s1", "b0", 2)]});
    let got = |w: &Value| -> Vec<u64> {
        let state = w["states"][0]["system"]["sources"].as_array().unwrap();
        let all = w["sources"].as_array().unwrap().iter().chain(state);
        all.filter(|s| s["id"] != "s0")
            .map(|s| s["from_beam"]["field"].as_u64().unwrap_or(1))
            .collect()
    };
    let base = |ys: &[f64]| json!([{"op": "set_project", "fields": {"fields": fields(ys)}}]);
    assert_eq!(got(&run(&v, json!([]))), [1, 3, 2, 2]);
    assert_eq!(got(&run(&v, base(&[-1.0, 0.0, 1.0, 2.0]))), [2, 4, 2, 3]);
    assert_eq!(got(&run(&v, base(&[2.0, 0.0, 1.0]))), [2, 1, 2, 3]);
    let own = json!([{"op": "set_state", "state": "D", "fields": {"fields": fields(&[9.0, 10.0, 11.0, 12.0])}}]);
    assert_eq!(got(&run(&v, own)), [1, 3, 3, 2]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let cut: Vec<DocOp> = serde_json::from_value(base(&[0.0, 1.0])).unwrap();
    let e = apply(&p, &cut).unwrap_err();
    assert!(e.contains("source s2") && e.contains("field 3"), "{e}");
    // 光源も一緒に書き換えるなら、書いたとおり
    let both = json!([{"op": "set_project", "fields": {"fields": fields(&[0.0, 1.0]), "sources": [first, src("s2", "b0", 2)]}}]);
    assert_eq!(got(&run(&v, both))[0], 2);
}

/// 汎用プロットの項（JSON の字）の中の番号と面の名前も、同じ行・同じ要素を指す
#[test]
fn terms_in_arguments_are_followed() {
    let mut v = document();
    let term = json!({"type": "spread", "term": {"type": "ray", "q": "y", "field": 2, "wave": 3, "surf": "L1:0", "target": 0}});
    v["design"]["analyses"]["ghost"] = json!({"term": term.to_string()});
    let ops = |ys: &[f64]| {
        json!([{"op": "set_project", "fields": {"fields": fields(ys), "wavelengths": waves(&[0.6, 0.4, 0.5])}},
        {"op": "rename_block", "block": "L1", "to": "Q"}])
    };
    let got = |w: &Value| -> Value {
        let s = w["design"]["analyses"]["ghost"]["term"].as_str().unwrap();
        let t: Value = serde_json::from_str(s).unwrap();
        json!([t["term"]["field"], t["term"]["wave"], t["term"]["surf"]])
    };
    assert_eq!(got(&run(&v, ops(&[1.0, 2.0]))), json!([1, 1, "Q:0"]));
    assert_eq!(got(&run(&v, ops(&[0.0, 2.0]))), json!(["2?", 1, "Q:0"]));
}

/// 自分の波長を持ち主波長を書いていない状態は、プロジェクトの主波長の番号が動いても、自分の並びが動いても、同じ波長が主波長
#[test]
fn states_without_a_primary_keep_their_primary_row() {
    let mut v = document();
    v["states"][3]["system"]
        .as_object_mut()
        .unwrap()
        .remove("primary");
    // 初めは 0.8（2 番目）
    let um = |w: &Value| {
        let s = &w["states"][3]["system"];
        let n = s["primary"].as_u64().or(w["primary"].as_u64()).unwrap_or(1);
        s["wavelengths"][n as usize - 1]["um"].as_f64().unwrap()
    };
    let base = |f: Value| json!([{"op": "set_project", "fields": f}]);
    let more = waves(&[0.3, 0.4, 0.5, 0.6]);
    assert_eq!(um(&run(&v, json!([]))), 0.8);
    assert_eq!(um(&run(&v, base(json!({"wavelengths": more})))), 0.8);
    assert_eq!(
        um(&run(&v, base(json!({"wavelengths": more, "primary": 1})))),
        0.8
    );
    let own = json!([{"op": "set_state", "state": "D", "fields": {"wavelengths": waves(&[0.65, 0.7, 0.8, 0.9])}}]);
    assert_eq!(um(&run(&v, own)), 0.8);
    // 番号が合ったままなら書かない
    let same = run(&v, base(json!({"wavelengths": waves(&[0.4, 0.5])})));
    assert!(same["states"][3]["system"]["primary"].is_null());
}
