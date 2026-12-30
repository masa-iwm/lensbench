//! 状態をまたぐ変数: 名前の変数に値を当てた系が、文書のその値を変えて展開した系と、どの状態でも同じになる
//! （折り返しのミラーを外して光の向きが変わる状態・要素を外して空気が合わさる状態）

use lensbench_core::System;
use lensbench_design::dls_spec::OptimizeParams;
use lensbench_design::var_states::{split_by_value, var_configs};
use lensbench_optim::Problem;
use lensbench_project::{block_spans, expand, BlockSpans, Env, ExpandOpts, Project};
use serde_json::{json, Value};

fn lens(id: &str, r: [f64; 2], t: f64) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": r[0], "t": t, "conic": -0.5, "asph": [0, 1e-6], "medium": {"n": 1.5, "v": 60}, "semi": 8},
        {"radius": r[1], "semi": 8}]}})
}

fn air(id: &str, t: f64) -> Value {
    json!({"type": "air", "id": id, "t": t})
}

fn project(blocks: Vec<Value>, states: Value) -> Value {
    json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": blocks, "states": states,
    })
}

/// 絞り・玉 A・45° のミラー M・玉 C。状態 `out` は M を外す（C の前後の厚さと曲率の符号が逆になる）
fn folded() -> Value {
    project(
        vec![
            json!({"type": "stop", "id": "S", "semi": 3}),
            air("G0", 1.0),
            lens("A", [60.0, -60.0], 3.0),
            air("G1", 20.0),
            json!({"type": "mirror", "id": "M", "surface": {"semi": 15}, "fold": [45, 0]}),
            air("G2", 25.0),
            json!({"type": "group", "id": "Z", "shift": 1, "blocks": [lens("C", [60.0, -70.0], 2.0)]}),
            air("G3", 30.0),
        ],
        json!([{"name": "in"}, {"name": "out", "set": {"M": {"on": false, "off": "air"}}}]),
    )
}

/// 絞り・玉 A・玉 B・玉 C。状態 `short` は B を外す（G1・B の厚み・G2 が 1 つの間隔になる）
fn merged(states: Value) -> Value {
    project(
        vec![
            json!({"type": "stop", "id": "S", "semi": 3}),
            air("G0", 1.0),
            lens("A", [60.0, -60.0], 3.0),
            air("G1", 5.0),
            lens("B", [80.0, -80.0], 4.0),
            air("G2", 7.0),
            lens("C", [60.0, -60.0], 2.0),
            air("G3", 30.0),
        ],
        states,
    )
}

fn full_short() -> Value {
    json!([{"name": "full"}, {"name": "short", "set": {"B": {"on": false, "off": "air"}}}])
}

/// 文書 v のすべての状態（names の順）の系と、ブロックの面の範囲
fn systems(v: &Value, names: &[&str]) -> (Vec<System>, Vec<Vec<BlockSpans>>) {
    let p = Project::from_json(&v.to_string()).unwrap();
    let env = Env {
        step_files: None,
        base: ".".into(),
        glass_dirs: vec![],
        catalog: None,
    };
    names
        .iter()
        .map(|n| {
            let e = expand(&p.with_state(n).unwrap(), &env, &ExpandOpts::default()).unwrap();
            let spans = block_spans(&e.map);
            (e.system, spans)
        })
        .unzip()
}

fn params(vars: &[&str]) -> OptimizeParams {
    serde_json::from_value(json!({"merit": "spot", "vars": vars})).unwrap()
}

fn problem(v: &Value, names: &[&str], vars: &[&str]) -> Problem {
    let (s, spans) = systems(v, names);
    params(vars).problem_with(s, &spans).unwrap().0
}

#[track_caller]
fn assert_same(a: &System, b: &System, what: &str) {
    assert_eq!(a.surfaces.len(), b.surfaces.len(), "{what}");
    for (j, (x, y)) in a.surfaces.iter().zip(&b.surfaces).enumerate() {
        for (n, u, w) in [("t", x.t, y.t), ("c", x.c, y.c), ("k", x.k, y.k)] {
            let same = u == w || (u - w).abs() <= 1e-12 * (1.0 + u.abs());
            assert!(same, "{what}: surface {j} {n}: {u} and {w}");
        }
        assert_eq!(x.asph(), y.asph(), "{what}: surface {j}");
    }
}

/// 名前の変数 name の値を文書の値 to にして、どの状態の系も edit した文書の系と比べる
fn check(v: &Value, names: &[&str], vars: &[(&str, &str, f64)]) {
    let list: Vec<&str> = vars.iter().map(|x| x.0).collect();
    let p = problem(v, names, &list);
    let x0 = p.x0().unwrap();
    let what = format!("{names:?} {list:?}");
    for (a, b) in p.systems(&x0).unwrap().iter().zip(systems(v, names).0) {
        assert_same(a, &b, &format!("{what} at the start"));
    }
    let mut doc = v.clone();
    let mut x = Vec::new();
    for ((_, at, to), x0) in vars.iter().zip(&x0) {
        let place = doc.pointer_mut(at).unwrap();
        let from = place.as_f64().unwrap();
        *place = json!(to);
        // 曲率は半径の逆数。変数の値は最初の状態のもの（鏡の後は符号が逆、群の移動も入った間隔ならその分も含む）
        let (from, to) = match at.ends_with("radius") {
            true => (1.0 / from, 1.0 / to),
            false => (from, *to),
        };
        x.push(x0 + (to - from) * (x0 / from).signum());
    }
    let want = systems(&doc, names).0;
    for (a, b) in p.systems(&x).unwrap().iter().zip(&want) {
        assert_same(a, b, &what);
    }
    // 途中の値の系を元にし直しても（大域の探索・公差の試行）同じ
    let half: Vec<f64> = x.iter().zip(&x0).map(|(a, b)| 0.5 * (a + b)).collect();
    let q = p.with_configs(p.systems(&half).unwrap());
    for (a, b) in q.systems(&x).unwrap().iter().zip(&want) {
        assert_same(a, b, &format!("{what} from the middle"));
    }
}

#[test]
fn variables_follow_the_light_when_a_fold_mirror_is_removed() {
    let v = folded();
    for names in [["in", "out"], ["out", "in"]] {
        for x in [
            ("G1.t", "/blocks/3/t", 18.0),
            ("G2.t", "/blocks/5/t", 22.0),
            ("G3.t", "/blocks/7/t", 28.0),
            ("C:0.c", "/blocks/6/blocks/0/source/surfaces/0/radius", 50.0),
            (
                "C:1.c",
                "/blocks/6/blocks/0/source/surfaces/1/radius",
                -50.0,
            ),
            ("C:0.k", "/blocks/6/blocks/0/source/surfaces/0/conic", -0.7),
            ("C:0.t", "/blocks/6/blocks/0/source/surfaces/0/t", 2.5),
            ("Z.shift", "/blocks/6/shift", 3.0),
        ] {
            // G1 は out でミラーの後の G2 と合わさる
            check(&v, &names, &[x]);
        }
        let (g1, g2) = (("G1.t", "/blocks/3/t", 18.0), ("G2.t", "/blocks/5/t", 22.0));
        check(&v, &names, &[g1, g2]);
        // 群の移動と、その前後の間隔を一緒には動かせない（片方の値が消える）
        for x in [
            ["G2.t", "Z.shift"],
            ["Z.shift", "G1.t"],
            ["Z.shift", "G3.t"],
        ] {
            let e = problem(&v, &names, &x).check().unwrap_err().to_string();
            assert!(e.contains("shift of Z"), "{names:?} {x:?}: {e}");
        }
    }
}

#[test]
fn airs_merged_into_one_keep_the_rest_of_the_gap() {
    let v = merged(full_short());
    let g1 = ("G1.t", "/blocks/3/t", 6.0);
    let g2 = ("G2.t", "/blocks/5/t", 4.0);
    let g3 = ("G3.t", "/blocks/7/t", 28.0);
    for names in [["full", "short"], ["short", "full"]] {
        for x in [vec![g1], vec![g2], vec![g3], vec![g1, g2, g3], vec![g2, g1]] {
            check(&v, &names, &x);
        }
    }
    // 2 つの空気が両方の状態で合わさっていれば、1 つの厚さを 2 つの変数にはできない
    let (s, _) = systems(&v, &["short"]);
    let (p, _) = params(&["G1.t", "G2.t"]).problem(s).unwrap();
    let e = p.check().unwrap_err().to_string();
    assert!(e.contains("twice"), "{e}");
}

/// 外して同じ長さの空気にする状態でも、レンズの厚み・群の中の厚さは、その空気の長さを変える。長さは面の上書き（状態の
/// ピックアップも）の厚さで決まり、詰める状態（collapse）には効かない
#[test]
fn thicknesses_inside_an_element_kept_as_air_change_its_length() {
    let t = "/blocks/4/source/surfaces/0/t";
    let b = ("B:0.t", t, 6.0);
    let g1 = ("G1.t", "/blocks/3/t", 6.0);
    let mut edited = merged(full_short());
    edited["blocks"][4]["surface_edits"] = json!([{"surface": 0, "set": {"t": 5.5}}]);
    let mut turned = edited.clone();
    turned["blocks"][4]["reversed"] = json!(true);
    let over = ("B:0.t", "/blocks/4/surface_edits/0/set/t", 6.0);
    let mut back = merged(full_short());
    let end =
        json!({"type": "mirror", "id": "R", "back": true, "surface": {"radius": -80, "semi": 15}});
    back["blocks"].as_array_mut().unwrap().push(end);
    for i in [3, 5] {
        back["blocks"][i].as_object_mut().unwrap().remove("id");
    }
    let mut collapse = merged(full_short());
    collapse["states"][1]["set"]["B"]["off"] = json!("collapse");
    let mut fold = folded();
    fold["states"][1]["set"] = json!({"Z": {"on": false, "off": "air"}});
    let inner = "/blocks/6/blocks/0/source/surfaces/0/t";
    for swap in [false, true] {
        let order = |a: &'static str, b: &'static str| if swap { [b, a] } else { [a, b] };
        let names = order("full", "short");
        for x in [vec![b], vec![g1, b], vec![b, g1]] {
            check(&merged(full_short()), &names, &x);
        }
        for v in [&edited, &turned] {
            check(v, &names, &[over]);
        }
        check(&back, &names, &[b]);
        check(&collapse, &names, &[b]);
        for n in ["C:0.t", "Z:0.t"] {
            check(&fold, &order("in", "out"), &[(n, inner, 2.5)]);
        }
    }
    // 群の中の空気も
    let group = json!({"type": "group", "id": "G", "blocks":
        [lens("L", [60.0, -60.0], 3.0), air("gi", 2.0), lens("N", [80.0, -80.0], 2.0)]});
    let v = project(
        vec![
            json!({"type": "stop", "id": "S", "semi": 3}),
            air("a0", 5.0),
            group,
            air("a1", 25.0),
        ],
        json!([{"name": "p"}, {"name": "q", "set": {"G": {"on": false, "off": "air"}}}]),
    );
    for names in [["p", "q"], ["q", "p"]] {
        for n in ["gi.t", "G:1.t"] {
            check(&v, &names, &[(n, "/blocks/2/blocks/1/t", 3.0)]);
        }
    }
    // 群の中で傾けたレンズの長さは、元の光軸の上で進む長さ（5 mm ＋ 3 ＋ 2 ＋ 2 ＋ 25）
    let mut tilted = v.clone();
    tilted["blocks"][2]["blocks"][0]["tilt"] = json!([15, 0, 0]);
    let s = &systems(&tilted, &["q"]).0[0];
    assert!(
        (s.surfaces[1].t - 37.0).abs() < 1e-12,
        "{}",
        s.surfaces[1].t
    );
    for names in [["p", "q"], ["q", "p"]] {
        let t = "/blocks/2/blocks/0/source/surfaces/0/t";
        check(&tilted, &names, &[("L:0.t", t, 4.0)]);
    }
    // ずらした・傾けた群の最後のレンズ: 残した空気は、群の戻りの座標ブレークの厚さに入る
    for (k, x) in [("decenter", json!([1, 0])), ("tilt", json!([4, 0, 0]))] {
        let mut last = v.clone();
        last["blocks"][2][k] = x;
        last["states"][1]["set"] = json!({"N": {"on": false, "off": "air"}});
        for names in [["p", "q"], ["q", "p"]] {
            let t = "/blocks/2/blocks/2/source/surfaces/0/t";
            check(&last, &names, &[("N:0.t", t, 3.0)]);
        }
    }
    // 外した状態だけでは、レンズの厚みは変数にできない（系に無い）
    let (s, spans) = systems(&merged(full_short()), &["short"]);
    assert!(params(&["B:0.t"]).problem_with(s.clone(), &spans).is_err());
    assert!(s[0].param("B:0.t").is_err());
}

/// 取り込んだプロジェクトの中のレンズ・カタログの品を空気で残しても同じ
#[test]
fn thicknesses_inside_an_import_kept_as_air_change_its_length() {
    let dir = std::env::temp_dir().join(format!("lb-kept-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let item = [
        lens("L", [60.0, -60.0], 3.0),
        air("zi", 2.0),
        lens("Q", [90.0, -90.0], 2.0),
    ];
    let mut inner = vec![
        json!({"type": "stop", "id": "S", "semi": 3}),
        air("z0", 1.0),
    ];
    inner.extend(item.clone());
    inner.push(air("z9", 3.0));
    let (file, items) = (dir.join("in.json"), dir.join("items.json"));
    std::fs::write(&file, project(inner, json!([])).to_string()).unwrap();
    let list = json!({"format": "lensbench-catalog", "format_version": 2, "items": {"LL": {"blocks": item}}});
    std::fs::write(&items, list.to_string()).unwrap();
    let edit = json!([{"surface": 0, "set": {"t": 3.5}}]);
    let path = "/blocks/2/surface_edits/0/set/t";
    let inside = "/blocks/2/set/L/surface_edits/0/set/t";
    let from_file = json!({"file": {"path": file, "from": 2, "to": 5}});
    let from_item = json!({"user": {"path": items, "item": "LL"}});
    for (source, off, name, at) in [
        (&from_file, "T", "T:0.t", path),
        (&from_file, "T", "T/L:0.t", inside),
        (&from_file, "T/L", "T/L:0.t", inside),
        (&from_item, "T", "T:0.t", path),
    ] {
        let mut import = json!({"type": "import", "id": "T", "source": source});
        if at == path {
            import["surface_edits"] = edit.clone();
        } else {
            import["set"] = json!({"L": {"surface_edits": edit}});
        }
        let v = project(
            vec![
                json!({"type": "stop", "id": "S", "semi": 3}),
                air("a0", 5.0),
                import,
                air("a1", 25.0),
            ],
            json!([{"name": "p"}, {"name": "q", "set": {off: {"on": false, "off": "air"}}}]),
        );
        for names in [["p", "q"], ["q", "p"]] {
            check(&v, &names, &[(name, at, 4.0)]);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 状態が群を動かす・傾けるズームでも、群の前後の空気の変数は、群の移動の分を残してその空気の分だけを動かす
#[test]
fn airs_beside_a_group_keep_the_move_of_each_state() {
    for set in [
        json!({"shift": 1.5}),
        json!({"tilt": [5, 0, 0]}),
        json!({"tilt": [5, 3, 0], "decenter": [0.2, 0.1], "shift": 1.5}),
    ] {
        let v = project(
            vec![
                json!({"type": "stop", "id": "S", "semi": 3}),
                air("a0", 5.0),
                json!({"type": "group", "id": "G", "blocks": [lens("L", [60.0, -60.0], 3.0)]}),
                air("a1", 25.0),
            ],
            json!([{"name": "p"}, {"name": "q", "set": {"G": &set}}]),
        );
        let (a0, a1) = (("a0.t", "/blocks/1/t", 6.0), ("a1.t", "/blocks/3/t", 22.0));
        // 傾けた群の中の厚みを変えても、群の後ろは文書の値を変えたときと同じ所へ動く
        let inner = "/blocks/2/blocks/0/source/surfaces/0/t";
        let t = ("L:0.t", inner, 4.5);
        for names in [["p", "q"], ["q", "p"]] {
            let mut start = Vec::new();
            for x in [
                vec![a0],
                vec![a1],
                vec![t],
                vec![a0, a1],
                vec![t, a1],
                vec![a0, t, a1],
            ] {
                check(&v, &names, &x);
                let list: Vec<&str> = x.iter().map(|x| x.0).collect();
                let p = problem(&v, &names, &list);
                start.push(p.merit(&p.x0().unwrap()).unwrap());
            }
            // 始めの評価値は、何を変数にしても同じ
            for m in &start {
                assert!((m - start[0]).abs() < 1e-12, "{names:?} {set}: {start:?}");
            }
        }
    }
}

/// 状態が値を変えている変数（空気の厚さ・群の移動・曲率）は、値の違う状態ごとの変数に分かれ、どの状態も自分の値から始まる。値の
/// 同じ状態は 1 つの変数のまま。範囲はどれにも残る
#[test]
fn values_that_differ_between_the_states_become_variables_of_their_own() {
    let v = merged(json!([{"name": "full"},
        {"name": "short", "set": {"B": {"on": false, "off": "air"}, "G1": {"t": 9}}},
        {"name": "same"},
        {"name": "bent", "set": {"C": {"surface_edits": [{"surface": 0, "set": {"radius": 50}}]}}}]));
    let names = ["full", "short", "same", "bent"];
    let (s, spans) = systems(&v, &names);
    let mut p = params(&["G1.t=1:20", "C:0.c", "G3.t"]);
    split_by_value(&mut p.vars, &s, &spans);
    let q = p.problem_with(s.clone(), &spans).unwrap().0;
    let listed: Vec<_> = (p.var_names(&q).into_iter()).zip(var_configs(&q)).collect();
    let want = [
        ("G1.t", Some(vec![1, 3, 4])),
        ("G1.t", Some(vec![2])),
        ("C:0.c", Some(vec![1, 2, 3])),
        ("C:0.c", Some(vec![4])),
        ("G3.t", None),
    ];
    assert_eq!(listed, want.map(|(n, c)| (n.to_string(), c)));
    let x0 = q.x0().unwrap();
    let own = p.own_values(&q, &x0);
    for (a, b) in own.iter().zip([5.0, 9.0, 1.0 / 60.0, 1.0 / 50.0, 30.0]) {
        assert!((a - b).abs() < 1e-12, "{own:?}");
    }
    for (a, b) in q.systems(&x0).unwrap().iter().zip(&s) {
        assert_same(a, b, "at the start");
    }
    // 1 つの状態の値だけを動かせる
    let mut x = x0.clone();
    x[1] += 1.0;
    let mut doc = v.clone();
    doc["states"][1]["set"]["G1"]["t"] = json!(10);
    for (a, b) in (q.systems(&x).unwrap().iter()).zip(systems(&doc, &names).0) {
        assert_same(a, &b, "short moved");
    }
    let r = |i: usize| p.vars[i].resolve(4).unwrap();
    assert_eq!([(r(0).lo, r(0).hi), (r(1).lo, r(1).hi)], [(1.0, 20.0); 2]);
}

/// 高次の非球面係数のような小さい値の違いも、平面と曲面の違いも見分ける（最初の状態の値にそろえない）
#[test]
fn small_values_and_flat_faces_are_told_apart() {
    let state = |set: Value| json!({"C": {"surface_edits": [{"surface": 0, "set": set}]}});
    let asph = |a: f64| json!({"asph": [0, 0, 0, 0, 0, 0, 0, a]});
    let names = ["a", "s"];
    for (name, one, other) in [
        ("C:0.a16", asph(1e-13), asph(8e-13)),
        ("C:0.a16", asph(0.0), asph(8e-13)),
        ("C:0.c", json!({"radius": 50}), json!({"radius": null})),
        ("C:0.r", json!({"radius": 50}), json!({"radius": null})),
    ] {
        let v =
            merged(json!([{"name": "a", "set": state(one)}, {"name": "s", "set": state(other)}]));
        let (s, spans) = systems(&v, &names);
        let mut p = params(&[name]);
        split_by_value(&mut p.vars, &s, &spans);
        let q = p.problem_with(s.clone(), &spans).unwrap().0;
        assert_eq!(var_configs(&q), [Some(vec![1]), Some(vec![2])], "{name}");
        let x0 = q.x0().unwrap();
        for (a, b) in q.systems(&x0).unwrap().iter().zip(&s) {
            let get = |s: &System| s.get_param(s.param("7.c").unwrap()).unwrap();
            assert_eq!(get(a), get(b), "{name}");
        }
        // 評価関数は 1 状態ずつの二乗平均
        if name == "C:0.a16" {
            let m = q.merit(&x0).unwrap();
            let one = names.map(|n| {
                let p = problem(&v, &[n], &[name]);
                p.merit(&p.x0().unwrap()).unwrap()
            });
            let rms = ((one[0].powi(2) + one[1].powi(2)) / 2.0).sqrt();
            assert!((m - rms).abs() < 1e-12, "{m} {one:?}");
            assert!((one[0] - one[1]).abs() > 1e-9, "{one:?}");
        }
        // 補償子は差を保つ。半径は平面から動かせないので断る
        let spec = lensbench_design::tolerance::spec_from_json(
            &json!({"merit": "spot", "preset": "none", "compensators": [name],
                "tols": [{"param": "3.c", "pm": 0.0001}]}),
            s.clone(),
            &Default::default(),
        );
        if name == "C:0.r" {
            let Err(e) = spec else { panic!("not refused") };
            let e = e.to_string();
            assert!(e.contains("vary the curvature"), "{e}");
            continue;
        }
        let spec = spec.unwrap();
        let t = &spec.problem;
        let j = t.vars[0].param;
        let now = t.systems(&t.x0().unwrap()).unwrap();
        for (a, b) in now.iter().zip(&s) {
            assert_eq!(a.get_param(j).unwrap(), b.get_param(j).unwrap(), "{name}");
        }
    }
}

/// 状態が違う値にしている群の移動・間隔を補償子にしても、公称の系は変わらず、どの状態でも同じだけ動く
#[test]
fn a_compensator_keeps_the_values_of_the_states() {
    let mut v = folded();
    v["states"] =
        json!([{"name": "a"}, {"name": "b", "set": {"Z": {"shift": 4}, "G3": {"t": 33}}}]);
    let names = ["a", "b"];
    let (s, _) = systems(&v, &names);
    for (comp, at, to) in [
        (
            "Z.shift",
            ["/blocks/6/shift", "/states/1/set/Z/shift"],
            [1.5, 4.5],
        ),
        ("G3.t", ["/blocks/7/t", "/states/1/set/G3/t"], [30.5, 33.5]),
    ] {
        let spec = lensbench_design::tolerance::spec_from_json(
            &json!({"merit": "spot", "preset": "none", "compensators": [comp],
                "tols": [{"param": "3.c", "pm": 0.0001}]}),
            s.clone(),
            &Default::default(),
        )
        .unwrap();
        let p = &spec.problem;
        let x0 = p.x0().unwrap();
        for (a, b) in p.systems(&x0).unwrap().iter().zip(&s) {
            assert_same(a, b, &format!("{comp} at the start"));
        }
        let mut doc = v.clone();
        for (at, to) in at.iter().zip(to) {
            *doc.pointer_mut(at).unwrap() = json!(to);
        }
        let x = x0[0] + 0.5 * p.vars[0].own.0;
        for (a, b) in (p.systems(&[x]).unwrap().iter()).zip(systems(&doc, &names).0) {
            assert_same(a, &b, &format!("{comp} moved"));
        }
    }
}

/// 状態を並べた最適化は、1 状態ずつと同じ評価値から始まり、どの状態でも同じ系なら 1 状態の解と同じ解になる
#[test]
fn all_states_start_and_end_like_each_state() {
    let run = |names: &[&str], var: &str| {
        let p = problem(&folded(), names, &[var]);
        let m = p.merit(&p.x0().unwrap()).unwrap();
        (m, params(&[var]).run(&p).unwrap().x[0])
    };
    for var in ["G3.t", "C:0.c"] {
        let (m_in, x_in) = run(&["in"], var);
        let (m_out, x_out) = run(&["out"], var);
        let (m, x) = run(&["in", "out"], var);
        assert!(
            (m_in - m_out).abs() < 1e-9 && (m - m_in).abs() < 1e-9,
            "{var}: {m_in} {m_out} {m}"
        );
        assert!(
            (x_in + x_out).abs() < 1e-5 * x_in.abs(),
            "{var}: {x_in} {x_out}"
        );
        assert!((x - x_in).abs() < 1e-5 * x_in.abs(), "{var}: {x_in} {x}");
    }
    let one = |n: &str| {
        let p = problem(&merged(full_short()), &[n], &["G3.t"]);
        p.merit(&p.x0().unwrap()).unwrap()
    };
    let want = ((one("full").powi(2) + one("short").powi(2)) / 2.0).sqrt();
    for var in ["G1.t", "G2.t", "G3.t"] {
        let p = problem(&merged(full_short()), &["full", "short"], &[var]);
        let m = p.merit(&p.x0().unwrap()).unwrap();
        assert!((m - want).abs() < 1e-9, "{var}: {m} {want}");
    }
}

/// 公差の補償子も、合わさった間隔ではその空気の分だけを動かす
#[test]
fn a_compensator_moves_its_part_of_a_merged_gap() {
    let v = merged(full_short());
    let (s, _) = systems(&v, &["full", "short"]);
    let spec = lensbench_design::tolerance::spec_from_json(
        &json!({"merit": "spot", "preset": "none", "compensators": ["G1.t"],
            "tols": [{"param": "3.c", "pm": 0.0001}]}),
        s.clone(),
        &Default::default(),
    )
    .unwrap();
    let p = &spec.problem;
    for (a, b) in p.systems(&p.x0().unwrap()).unwrap().iter().zip(&s) {
        assert_same(a, b, "at the start");
    }
    let mut doc = v;
    *doc.pointer_mut("/blocks/3/t").unwrap() = json!(6);
    for (a, b) in (p.systems(&[6.0]).unwrap().iter()).zip(systems(&doc, &["full", "short"]).0) {
        assert_same(a, &b, "moved");
    }
}

/// 前にある反射の数が構成で違う面には、1 つの公差を当てられない（ずれの向きが逆になる）
#[test]
fn a_tolerance_needs_the_same_light_direction() {
    use lensbench_core::param::{Kind, Param};
    let s = systems(&folded(), &["in"]).0.remove(0);
    let m = (0..s.surfaces.len()).find(|&j| s.surfaces[j].is_mirror());
    let off = s.with_params(&[(Param::new(m.unwrap(), Kind::Ignore), 1.0)]);
    let all = vec![s.clone(), off.unwrap()];
    let spec = |param: &str| {
        lensbench_design::tolerance::spec_from_json(
            &json!({"merit": "spot", "preset": "none", "tols": [{"param": param, "pm": 0.01}]}),
            all.clone(),
            &Default::default(),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    };
    for n in ["C:0.c", "G3.t"] {
        let e = spec(n).unwrap_err();
        assert!(e.contains("different number of mirrors"), "{n}: {e}");
    }
    spec("A:0.c").unwrap();
}

/// BS の中の厚みは、BS を空気に替えた状態と一緒には変数にできない（残した空気は中の厚みとつながらない）。空気に替える状態が
/// 無いとき・BS を丸ごと外す状態・効く状態を BS のある状態に限ったときは変数にできる
#[test]
fn a_thickness_inside_a_splitter_needs_the_splitter_or_no_air_in_its_place() {
    let bs = |id: &str| json!({"type": "splitter", "id": id, "form": "cube", "size": 10, "glass": "N-BK7"});
    let states = |id: &str| {
        json!([{"name": "in"}, {"name": "in2", "set": {"G2": {"t": 9}}},
            {"name": "air", "set": {id: {"on": false, "off": "air"}}},
            {"name": "out", "set": {id: {"on": false, "off": "collapse"}}}])
    };
    let doc = |inner: Value, id: &str| {
        project(
            vec![
                json!({"type": "stop", "id": "S", "semi": 3}),
                lens("A", [60.0, -60.0], 3.0),
                air("G1", 5.0),
                inner,
                air("G2", 30.0),
            ],
            states(id),
        )
    };
    let group = json!({"type": "group", "id": "G", "blocks": [bs("B")]});
    let made = |v: &Value, names: &[&str], var: Value| {
        let (s, spans) = systems(v, names);
        let p: OptimizeParams =
            serde_json::from_value(json!({"merit": "spot", "vars": [var]})).unwrap();
        p.problem_with(s, &spans)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    for v in [doc(bs("B"), "B"), doc(group.clone(), "B")] {
        for names in [["in", "air"], ["air", "in"]] {
            let e = made(&v, &names, json!("B:0.t")).unwrap_err();
            assert!(e.contains("replaces the BS with air"), "{names:?}: {e}");
        }
        made(&v, &["in"], json!("B:0.t")).unwrap();
        made(&v, &["in", "in2"], json!("B:0.t")).unwrap();
        made(&v, &["in", "out"], json!("B:0.t")).unwrap();
        made(&v, &["in", "air"], json!({"name": "B:0.t", "configs": [1]})).unwrap();
        // 面の形・前後の空気は残した空気の長さに関わらない
        made(&v, &["in", "air"], json!("B:0.c")).unwrap();
        made(&v, &["in", "air"], json!("G2.t")).unwrap();
    }
    // 群ごと空気で残すと、群の長さは中の厚みとつながる
    made(&doc(group, "G"), &["in", "air"], json!("B:0.t")).unwrap();
}

/// 面の並びにまとめても、変数の間隔で分け直しても、最適化は同じ所から同じ所へ進む
#[test]
fn an_optimization_is_the_same_after_a_merge_and_a_split() {
    let mut v = project(
        vec![
            air("d0", 100.0),
            lens("A", [60.0, -60.0], 4.0),
            air("d1", 6.0),
            lens("B", [-50.0, 0.0], 2.0),
            air("d2", 90.0),
        ],
        json!([{"name": "a"}]),
    );
    v["blocks"][1]["stop"] = json!(0);
    v["design"] =
        json!({"optimize": {"merit": "spot", "vars": [{"name": "d1.t"}, {"name": "B:0.c"}]}});
    let run = |p: &lensbench_project::Project| {
        let v = serde_json::to_value(p).unwrap();
        let o: OptimizeParams = serde_json::from_value(v["design"]["optimize"].clone()).unwrap();
        let (s, spans) = systems(&v, &["a"]);
        let q = o.problem_with(s, &spans).unwrap().0;
        let r = lensbench_optim::dls(&q, &Default::default()).unwrap();
        assert!(r.merit < r.merit0);
        (r.merit0.to_bits(), r.merit.to_bits())
    };
    let apply = |p: &lensbench_project::Project, op: Value| {
        let op = serde_json::from_value(op).unwrap();
        lensbench_project::doc_ops::apply(p, &[op]).unwrap()
    };
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let q = apply(&p, json!({"op": "merge_blocks", "first": "A", "last": "B"}));
    let r = apply(
        &q,
        json!({"op": "split_block", "block": "A", "after": 1, "to": "B"}),
    );
    assert_eq!(run(&p), run(&q));
    assert_eq!(run(&p), run(&r));
}
