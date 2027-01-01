//! 文書の群の反転（`reverse_group`）: 群の面が、群の中心で y 軸のまわりに 180° 回した位置・向き・形になる。2 回で元に
//! 戻り、面と値を指す所（状態・ピックアップ・範囲・変数・`turn`）も付いて行く。裏返せない群は理由の誤りになる

use lensbench_core::System;
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::{expand, reverse_group_op, Env, ExpandOpts, Expansion, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn project(blocks: Value, more: Value) -> Project {
    let mut v = json!({"name": "t", "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": blocks});
    for (k, x) in more.as_object().unwrap() {
        v[k] = x.clone();
    }
    serde_json::from_value(v).unwrap()
}

fn reversed(p: &Project, id: &str) -> Result<Project, String> {
    let op = reverse_group_op(p, &env(), id).map_err(|e| e.to_string())?;
    apply(p, &[op])
}

fn build(p: &Project, state: Option<&str>) -> Expansion {
    let o = ExpandOpts {
        state,
        ..ExpandOpts::default()
    };
    expand(p, &env(), &o).unwrap()
}

/// ブロック id の面（座標ブレークを除く）
fn faces(e: &Expansion, id: &str) -> Vec<usize> {
    let [a, z] = e.block_spans().iter().find(|s| s.id == id).unwrap().forward[0];
    (a..=z)
        .filter(|&j| !e.system.surfaces[j].is_coord_break())
        .collect()
}

/// 点を y 軸のまわりに 180° 回した向き
fn turn(p: [f64; 3]) -> [f64; 3] {
    [-p[0], p[1], -p[2]]
}

/// 群 g の面が、前の系 a を裏返した位置・向き・形で b にある。c は回す中心の z の 2 倍
fn check(a: &Expansion, b: &Expansion, g: &str) {
    let (ja, jb) = (faces(a, g), faces(b, g));
    assert_eq!(ja.len(), jb.len());
    let frame = |s: &System, j: usize| {
        let f = s.frames().surf[j].unwrap();
        (f.o, f.r)
    };
    // 絞りの前後に関わらず大域の座標の原点は動くので、群の後ろの最初の面（回さない）との差で比べる
    let near = |x: f64, y: f64, what: &str| assert!((x - y).abs() < 1e-9, "{what}: {x} {y}");
    let n = ja.len();
    let last = |s: &System| s.surfaces.len() - 1;
    let (ra, rb) = (
        frame(&a.system, last(&a.system)),
        frame(&b.system, last(&b.system)),
    );
    let rel = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    // 回す中心: 1 枚目の面から決め、ほかの面が同じ中心で合うことを見る
    let mut twice = None;
    for i in 0..n {
        let (x, y) = (ja[i], jb[n - 1 - i]);
        let ((oa, ma), (ob, mb)) = (frame(&a.system, x), frame(&b.system, y));
        let (pa, pb) = (turn(rel(oa, ra.0)), rel(ob, rb.0));
        near(pa[0], pb[0], "x");
        near(pa[1], pb[1], "y");
        near(pb[2] - pa[2], *twice.get_or_insert(pb[2] - pa[2]), "z");
        let axis = |m: [[f64; 3]; 3], k: usize| [m[0][k], m[1][k], m[2][k]];
        for (k, s) in [(0, -1.0), (1, 1.0), (2, -1.0)] {
            let (u, w) = (turn(axis(ma, k)), axis(mb, k));
            (0..3).for_each(|q| near(u[q] * s, w[q], "axis"));
        }
        let (fa, fb) = (&a.system.surfaces[x], &b.system.surfaces[y]);
        near(fa.c, -fb.c, "c");
        assert_eq!(fa.k, fb.k);
        for (q, w) in fa.asph().iter().zip(fb.asph()) {
            near(*q, -w, "asph");
        }
        let section = |s: &System, j: usize| s.surfaces[j].x_section();
        if let (Some(p), Some(q)) = (section(&a.system, x), section(&b.system, y)) {
            near(p.c, -q.c, "cx");
            assert_eq!(p.k, q.k);
        } else {
            assert_eq!(section(&a.system, x), section(&b.system, y));
        }
        assert_eq!(fa.xy().is_some(), fb.xy().is_some());
        // z(x, y) → −z(−x, y)
        for (p, q) in [(fa, fb), (fb, fa)] {
            for (m, n, v) in p.xy().into_iter().flat_map(|p| p.terms()) {
                let turned = if m % 2 == 0 { -v } else { v };
                near(q.xy().unwrap().get(m, n), turned, "xy");
            }
        }
        if i + 1 < n {
            assert_eq!(a.system.n(x), b.system.n(jb[n - 2 - i]));
        }
        assert_eq!(a.system.stop() == x, b.system.stop() == y);
    }
}

fn l1() -> Value {
    json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 30, "conic": -1.2, "asph": [0, 2e-6], "semi": 8, "t": 5, "medium": "N-BK7"},
        {"radius": -80, "semi": 7}]}})
}

fn l2() -> Value {
    json!({"type": "lens", "id": "L2", "source": {"surfaces": [
        {"radius": 40, "t": 3, "medium": "F2", "semi": 9}, {"radius": 100, "semi": 8}]}})
}

fn with(mut b: Value, more: Value) -> Value {
    for (k, x) in more.as_object().unwrap() {
        b[k] = x.clone();
    }
    b
}

fn air(t: f64) -> Value {
    json!({"type": "air", "t": t})
}

fn system(group: Value) -> Value {
    let mut first = json!({"type": "surfaces", "id": "IN", "surfaces": [{"semi": 9}]});
    // 系の絞りは 1 つ
    if !group.to_string().contains("\"stop\"") {
        first["stop"] = json!(0);
    }
    let g = json!({"type": "group", "id": "G", "blocks": group});
    json!([first, air(20.0), g, air(30.0)])
}

/// 傾き・偏心・絞り・理想レンズ・入れ子の群・面の上書きの入った群
fn rich() -> Project {
    let nested = json!({"type": "group", "id": "N", "shift": 0.4, "decenter": [0.1, 0.2],
        "blocks": [with(l2(), json!({"id": "L4"})), air(1.5), with(l1(), json!({"id": "L5"}))]});
    let faces = json!({"type": "surfaces", "id": "S", "surfaces": [
        {"radius": 50, "t": 2, "semi": 6}, {"action": {"paraxial": {"f": 90}}, "semi": 6}]});
    let ideal = json!({"type": "surfaces", "id": "P", "surfaces": [
        {"action": {"paraxial": {"f": 80}}, "semi": 9}]});
    project(
        system(json!([
            air(1.0),
            with(l1(), json!({"tilt": [3, -4, 5], "decenter": [0.3, -0.2],
                "surface_edits": [{"surface": 0, "set": {"conic": -1.5, "t": 5.5}}, {"surface": 1, "set": {"c": -0.01}}]})),
            air(3.0),
            with(l2(), json!({"decenter": [0.5, 0.1], "reversed": true})),
            {"type": "stop", "id": "ST", "aperture": {"type": "rect", "hx": 2, "hy": 3, "dx": 0.5}},
            air(2.0), nested, air(1.0), faces, air(0.5), ideal,
            with(l2(), json!({"id": "L6", "tilt": [-2, 6, 0]})),
        ])),
        json!({}),
    )
}

#[test]
fn a_reversed_group_is_the_group_turned_around() {
    let p = rich();
    let q = reversed(&p, "G").unwrap();
    let (a, b) = (build(&p, None), build(&q, None));
    check(&a, &b, "G");
    // 前後の面の位置は変わらない（軸に沿った全長）
    let z = |e: &Expansion| {
        let f = &e.system.frames().surf;
        f.last().unwrap().unwrap().o[2] - f[faces(e, "IN")[0]].unwrap().o[2]
    };
    assert!((z(&a) - z(&b)).abs() < 1e-9);
    // もう 1 回で元の系
    let c = build(&reversed(&q, "G").unwrap(), None);
    check(&b, &c, "G");
    for (x, y) in faces(&a, "G").into_iter().zip(faces(&c, "G")) {
        let (x, y) = (&a.system.surfaces[x], &c.system.surfaces[y]);
        assert!((x.c - y.c).abs() < 1e-15 && (x.t - y.t).abs() < 1e-12);
    }
}

/// 群 g の面の位置（群の後ろの最後の面から見た）と向き
fn places(e: &Expansion, g: &str) -> Vec<([f64; 3], [[f64; 3]; 3])> {
    let f = &e.system.frames().surf;
    let end = f.last().unwrap().unwrap().o;
    (faces(e, g).into_iter())
        .map(|j| {
            let x = f[j].unwrap();
            ([x.o[0] - end[0], x.o[1] - end[1], x.o[2] - end[2]], x.r)
        })
        .collect()
}

/// 端の要素が傾いた群: 1 回の反転で、最初と最後の面の頂点の z は変わらない（その間で鏡像になる）。2 回で、どの面も元の
/// 位置と向きに戻り、ブロックも増えない。傾いた要素の回す中心が移る分の間隔は、群の後ろの端にだけ出る
#[test]
fn a_group_with_tilted_ends_comes_back_in_place() {
    let plate = json!({"type": "lens", "id": "PL", "tilt": [45, 0, 0], "source": {"surfaces": [
        {"t": 5, "medium": "N-BK7", "semi": 12}, {"semi": 12}]}});
    let tilted = json!({"tilt": [5, 3, 0], "decenter": [0.1, 0.2]});
    let groups = [
        json!([l1(), air(8.0), plate]),
        json!([plate, air(8.0), l1()]),
        json!([
            air(2.0),
            with(l1(), tilted.clone()),
            air(5.0),
            l2(),
            air(3.0)
        ]),
        json!([air(2.0), l1(), air(5.0), with(l2(), tilted.clone())]),
        json!([with(l1(), tilted), air(5.0), l2(), air(4.0), plate, {"type": "air", "id": "B", "t": 3.0}]),
    ];
    for g in groups {
        // 群を動かす状態と、後ろの端の空気を変える状態でも同じ
        let mut states = json!([{"name": "far", "set": {"G": {"shift": 0.5}}}]);
        if g.to_string().contains("\"B\"") {
            states = json!([{"name": "far", "set": {"G": {"shift": 0.5}, "B": {"t": 4.5}}}]);
        }
        let p = project(system(g.clone()), json!({"states": states}));
        let once = reversed(&p, "G").unwrap();
        let twice = reversed(&once, "G").unwrap();
        for state in [None, Some("far")] {
            let (a, b, c) = (build(&p, state), build(&once, state), build(&twice, state));
            check(&a, &b, "G");
            let (pa, pb, pc) = (places(&a, "G"), places(&b, "G"), places(&c, "G"));
            let n = pa.len();
            for k in [0, n - 1] {
                let (x, y) = (pa[k].0[2], pb[k].0[2]);
                assert!(
                    (x - y).abs() < 1e-9,
                    "{g}: end vertex {k} moved from {x} to {y}"
                );
            }
            for (k, (x, y)) in pa.iter().zip(&pc).enumerate() {
                for q in 0..3 {
                    let d = (x.0[q] - y.0[q]).abs();
                    assert!(d < 1e-9, "{g}: surface {k} is off by {d} after two turns");
                    (0..3).for_each(|w| assert!((x.1[q][w] - y.1[q][w]).abs() < 1e-12));
                }
            }
        }
        let count = |p: &Project| {
            serde_json::to_value(p).unwrap()["blocks"][2]["blocks"]
                .as_array()
                .map_or(0, Vec::len)
        };
        assert_eq!(count(&p), count(&twice), "{g}");
        // 群の前の端には何も足さない
        let lead = |p: &Project| serde_json::to_value(p).unwrap()["blocks"][2]["blocks"][0].clone();
        assert_eq!(
            lead(&p)["type"] == "air",
            lead(&once)["type"] == "air",
            "{g}"
        );
        if lead(&p)["type"] == "air" {
            assert_eq!(lead(&p)["t"], lead(&once)["t"], "{g}");
        }
    }
}

/// 後ろの端に出た空気を状態が変えていれば、もう 1 回の反転で厚み 0 になっても残す（状態の値が消えない）
#[test]
fn an_end_air_that_a_state_changes_stays() {
    let plate = json!({"type": "lens", "id": "PL", "tilt": [45, 0, 0], "source": {"surfaces": [
        {"t": 5, "medium": "N-BK7", "semi": 12}, {"semi": 12}]}});
    let p = project(system(json!([l1(), air(8.0), plate])), json!({}));
    let mut once = serde_json::to_value(reversed(&p, "G").unwrap()).unwrap();
    let d = 5.0 * (1.0 - 45f64.to_radians().cos());
    let end = &mut once["blocks"][2]["blocks"][3];
    assert!((end["t"].as_f64().unwrap() - d).abs() < 1e-12, "{end}");
    end["id"] = json!("Z");
    once["states"] = json!([{"name": "s", "set": {"Z": {"t": 2.0}}}]);
    let once: Project = serde_json::from_value(once).unwrap();
    let twice = serde_json::to_value(reversed(&once, "G").unwrap()).unwrap();
    let end = &twice["blocks"][2]["blocks"][3];
    assert_eq!(end["id"], "Z");
    assert!(end["t"].as_f64().unwrap().abs() < 1e-12, "{end}");
    let t = twice["states"][0]["set"]["Z"]["t"].as_f64().unwrap();
    assert!((t - (2.0 - d)).abs() < 1e-12, "{t}");
}

/// バイコーニックの断面・XY 多項式の項は、群の裏返しで符号と向きが変わる（面の上書き・状態の値・変数の範囲）
#[test]
fn biconic_and_xy_values_turn_with_the_group() {
    let shape = json!({"shape": "biconic_xy", "biconic": {"radius_x": 60, "conic_x": -0.4},
        "xy": {"norm": 8, "terms": [[2, 1, 1e-3], [1, 2, -2e-3], [0, 1, 3e-3], [3, 0, 1e-3]]}});
    let g = json!([
        with(
            l1(),
            json!({"tilt": [2, 0, 0], "surface_edits": [{"surface": 1, "set": shape}]})
        ),
        air(3.0),
        with(l2(), json!({}))
    ]);
    let more = json!({
        "states": [{"name": "s", "set": {"L1": {"surface_edits": [{"surface": 1, "set":
            {"shape": "biconic_xy", "biconic": {"cx": 0.01}, "xy": {"norm": 8, "terms": [[2, 0, 1e-3], [1, 0, 2e-3]]}}}]}}}],
        "design": {"optimize": {"vars": ["L1:1.cx=-0.1:0.2", "L1:1.kx", "L1:1.x2y1=-1:2", "L1:1.x1y2=-1:2"]}}
    });
    let p = project(system(g), more);
    let q = reversed(&p, "G").unwrap();
    for s in [None, Some("s")] {
        let a = build(&p, s);
        assert!(a.system.surfaces.iter().any(|d| d.xy().is_some()));
        check(&a, &build(&q, s), "G");
    }
    assert_eq!(
        serde_json::to_value(&q).unwrap()["design"]["optimize"]["vars"],
        json!([
            "L1:0.cx=-0.2:0.1",
            "L1:0.kx",
            "L1:0.x2y1=-2:1",
            "L1:0.x1y2=-1:2"
        ])
    );
}

/// 種類を書かずに `asph`・Zernike の項だけを変えた上書き・ピックアップ・変数も、群の裏返しで面の種類のとおりに直す
#[test]
fn values_without_the_type_turn_by_the_type_of_the_face() {
    let coef = [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0];
    let new = [0.5, -0.3, 0.1, -0.2, 2e-3, 1e-3, -1e-3, -40.0];
    let rows = json!({"surfaces": [
        {"radius": 30, "semi": 8, "t": 5, "medium": "N-BK7", "shape": "irregular", "irregular": {
            "decenter": [coef[0], coef[1]], "tilt": [coef[2], coef[3]], "zs": coef[4], "za": coef[5],
            "zc": coef[6], "angle": coef[7]}},
        {"radius": -80, "semi": 7, "shape": "zernike_standard", "zernike": {"fringe": false, "norm": 8,
            "coef": [0, 1e-3, 2e-3], "extrapolate": true, "dx": 0, "dy": 0}}]});
    let own = json!([{"surface": 0, "set": {"asph": new}},
        {"surface": 1, "set": {"zernike": {"coef": [0, 3e-3, -1e-3, 2e-3]}}}]);
    let more = json!({
        "states": [
            {"name": "s", "set": {"L1": {"surface_edits": own}}},
            {"name": "one", "picks": [{"from": "s", "to": {"block": "L1", "surface": 0, "field": "asph", "index": 1}, "scale": 2, "offset": 0.1},
                {"from": "s", "to": {"block": "L1", "surface": 0, "field": "asph", "index": 0}, "scale": 2, "offset": 0.1}]},
            {"name": "all", "picks": [{"from": "s", "to": {"block": "L1", "surface": 0, "field": "asph"}}]}],
        "design": {"optimize": {"vars": ["L1:0.a2=-1:2", "L1:0.a4=-1:2", "L1:0.a10=-1:2"]}}
    });
    // 基本の上書きが種類を替えていても、上書きの並びを置き換える状態は中身の面の種類で読む
    let plain = json!([{"surface": 0, "set": {"shape": "standard"}}]);
    for (base, catalog) in [
        (json!([]), false),
        (own.clone(), false),
        (plain, false),
        (json!([]), true),
    ] {
        let mut l = json!({"type": "lens", "id": "L1", "source": rows, "surface_edits": base});
        if catalog {
            // 番号の直しは裏返して置いた玉でも同じ
            l["reversed"] = json!(true);
        }
        let mut more = more.clone();
        if base.to_string().contains("standard") {
            more["states"].as_array_mut().unwrap().truncate(1);
        }
        if catalog {
            let t = more
                .to_string()
                .replace("\"surface\":0", "\"surface\":9")
                .replace("\"surface\":1", "\"surface\":0")
                .replace("\"surface\":9", "\"surface\":1")
                .replace("L1:0.", "L1:1.");
            more = serde_json::from_str(&t).unwrap();
        }
        let p = project(system(json!([l, air(3.0), l2()])), more.clone());
        let q = reversed(&p, "G").unwrap();
        for s in std::iter::once(None).chain(
            more["states"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["name"].as_str()),
        ) {
            let (a, b) = (build(&p, s), build(&q, s));
            let (ja, jb) = (faces(&a, "G"), faces(&b, "G"));
            for (i, x) in ja.iter().enumerate() {
                let mut d = a.system.surfaces[*x].clone();
                d.flip_z().unwrap();
                d.mirror_x().unwrap();
                let e = &b.system.surfaces[jb[jb.len() - 1 - i]];
                let what = format!("{s:?} {base} {catalog} {i}");
                assert_eq!(d.typ(), e.typ(), "{what}");
                assert_eq!(d.asph().len(), e.asph().len(), "{what}");
                for (u, v) in d.asph().iter().zip(e.asph()) {
                    assert!(
                        (u - v).abs() < 1e-15,
                        "{what}: {:?} {:?}",
                        d.asph(),
                        e.asph()
                    );
                }
                let z = |d: &lensbench_core::surface::Surface| d.zern().map(|z| z.coef.clone());
                assert_eq!(z(&d), z(e), "{what}");
            }
        }
        let vars = &serde_json::to_value(&q).unwrap()["design"]["optimize"]["vars"];
        let to = if catalog { 0 } else { 1 };
        // 偏心 y はそのまま、偏心 x と Zs は符号が変わる。基本の上書きが標準面にしていれば、どの係数も符号が変わる
        let plain = base.to_string().contains("standard");
        let a4 = if plain { "-2:1" } else { "-1:2" };
        let want =
            [("a2", "-2:1"), ("a4", a4), ("a10", "-2:1")].map(|(k, r)| format!("L1:{to}.{k}={r}"));
        assert_eq!(*vars, json!(want));
    }
}

/// 基本の上書きで種類を替えた面のピックアップと変数の範囲は、上書きの後の種類で直す。状態が種類を替えていればその種類
#[test]
fn picks_and_variables_turn_by_the_type_after_the_edits() {
    let rows = json!({"surfaces": [{"radius": 30, "semi": 8, "t": 5, "medium": "N-BK7"},
        {"radius": -80, "semi": 7}]});
    let irregular =
        json!({"shape": "irregular", "asph": [0.1, 0.2, 0.3, 0.4, 1e-3, 2e-3, 3e-3, 20.0]});
    let tilted = json!({"shape": "tilted", "asph": [0.01, 0.02]});
    let power =
        json!({"shape": "odd_asphere", "asph": [1e-3, 2e-3, 3e-3, 4e-3, 1e-5, 2e-6, 3e-7, 1e-8]});
    let edits = |set: &Value| json!([{"surface": 0, "set": set}]);
    for (base, other) in [
        (&irregular, &irregular),
        (&tilted, &tilted),
        (&irregular, &power),
        (&power, &irregular),
        (&irregular, &json!({"shape": null, "asph": power["asph"]})),
    ] {
        let n = base["asph"].as_array().unwrap().len();
        for index in 0..n {
            let to = json!({"block": "L1", "surface": 0, "field": "asph", "index": index});
            let more = json!({
                "states": [{"name": "s", "set": {"L1": {"surface_edits": edits(other)}}},
                    {"name": "one", "picks": [{"from": "s", "to": to, "scale": 2, "offset": 0.1}]},
                    {"name": "two", "set": {"L1": {"surface_edits": edits(other)}},
                        "picks": [{"from": "", "to": to, "src": to, "scale": 2, "offset": 0.1}]}],
                "design": {"optimize": {"vars": ["L1:0.a2=-1:2", "L1:0.a4=-1:2"]}}
            });
            let l =
                json!({"type": "lens", "id": "L1", "source": rows, "surface_edits": edits(base)});
            let p = project(system(json!([l, air(3.0), l2()])), more);
            let q = reversed(&p, "G").unwrap();
            for s in [None, Some("s"), Some("one"), Some("two")] {
                let (a, b) = (build(&p, s), build(&q, s));
                let mut d = a.system.surfaces[faces(&a, "G")[0]].clone();
                d.flip_z().unwrap();
                d.mirror_x().unwrap();
                let e = &b.system.surfaces[*faces(&b, "L1").last().unwrap()];
                assert_eq!(d.typ(), e.typ());
                for (u, v) in d.asph().iter().zip(e.asph()) {
                    let what = format!("{s:?} {index} {:?} {:?}", d.asph(), e.asph());
                    assert!((u - v).abs() < 1e-12, "{what}");
                }
            }
            let vars = &serde_json::to_value(&q).unwrap()["design"]["optimize"]["vars"];
            let want = match base["shape"].as_str().unwrap() {
                "irregular" => ["L1:1.a2=-2:1", "L1:1.a4=-1:2"],
                "tilted" => ["L1:1.a2=-1:2", "L1:1.a4=-2:1"],
                _ => ["L1:1.a2=-2:1", "L1:1.a4=-2:1"],
            };
            assert_eq!(*vars, json!(want));
        }
    }
}

/// 面の誤差は、中身・上書き・状態・ピックアップのどれで書いても群と一緒に回る（角度・格子も）
#[test]
fn figure_errors_turn_with_the_group() {
    let zern = json!({"fringe": false, "norm": 8, "coef": [0, 1e-3, 2e-3, 0, 3e-3, 0, 0, 1e-3, 2e-3, 1e-3],
        "extrapolate": true, "dx": 0.5, "dy": -0.3});
    let n = 5usize;
    let z: Vec<_> = (0..n * n)
        .map(|k| {
            json!([
                1e-3 * ((k * k) as f64).sin(),
                1e-4 * (k % n) as f64,
                2e-4,
                1e-5
            ])
        })
        .collect();
    let grid = json!({"data": {"nx": n, "ny": n, "dx": 5, "dy": 5, "xdec": 1, "ydec": 2, "z": z,
        "nodata": vec![false; n * n], "linear": false}});
    let g = json!([
        with(
            l1(),
            json!({"tilt": [2, 0, 0], "surface_edits": [
            {"surface": 1, "set": {"figure_error": {"zernike": zern, "angle": 20, "size": {"value": 2, "measure": "rms"}}}}]})
        ),
        air(3.0),
        with(
            l2(),
            json!({"reversed": true, "surface_edits": [
            {"surface": 0, "set": {"figure_error": {"zernike": zern, "grid": grid, "scale": 0.5, "added": zern}}}]})
        )
    ]);
    let more = json!({
        "states": [
            {"name": "s", "picks": [
                {"to": {"block": "L1", "surface": 1, "field": "figure_error_angle"}, "scale": 2, "offset": 5},
                {"to": {"block": "L1", "surface": 1, "field": "figure_error_size"}, "scale": 3}]},
            {"name": "off", "set": {"L1": {"surface_edits": [
                {"surface": 1, "set": {"figure_error": {"zernike": zern, "on": false}}}]}}}],
        "design": {"optimize": {"vars": ["L1:1.errsize=0:3", "L1:1.errangle=-10:30"]}}
    });
    let p = project(system(g), more);
    let q = reversed(&p, "G").unwrap();
    let mut shown = 0;
    for s in [None, Some("s"), Some("off")] {
        let (a, b) = (build(&p, s), build(&q, s));
        check(&a, &b, "G");
        let (ja, jb) = (faces(&a, "G"), faces(&b, "G"));
        for (i, x) in ja.iter().enumerate() {
            let (d, e) = (
                &a.system.surfaces[*x],
                &b.system.surfaces[jb[jb.len() - 1 - i]],
            );
            assert_eq!(d.figure().is_some(), e.figure().is_some());
            let (Some(d), Some(e)) = (d.figure(), e.figure()) else {
                continue;
            };
            shown += 1;
            for (x, y) in [(1.0, 2.0), (-3.0, 0.5), (4.0, -4.0)] {
                let (u, v) = (d.eval(x, y).0, e.eval(-x, y).0);
                assert!((u + v).abs() < 1e-15 && u != 0.0, "{s:?} {i}: {u} {v}");
            }
        }
    }
    assert_eq!(shown, 5);
    assert_eq!(
        serde_json::to_value(&q).unwrap()["design"]["optimize"]["vars"],
        json!(["L1:0.errsize=0:3", "L1:0.errangle=-30:10"])
    );
}

/// 傾きの無い群は、2 回で同じ文書に戻る（id の無かった空気に名前が付くだけ）
#[test]
fn twice_gives_the_same_document() {
    let g = json!([
        air(1.0),
        with(l1(), json!({"decenter": [0.3, -0.2], "surface_edits": [{"surface": 0, "set": {"c": 0.02, "t": 4.0}}]})),
        {"type": "air", "id": "A", "t": 3.0},
        with(l2(), json!({"reversed": true, "stop": 1})),
        {"type": "air", "id": "B", "t": 2.0}
    ]);
    let p = project(system(g), json!({}));
    let mut p = apply(&p, &[]).unwrap();
    let once = reversed(&p, "G").unwrap();
    let twice = reversed(&once, "G").unwrap();
    // 群のすぐ後の空気の名前
    if let lensbench_project::Block::Air { id, .. } = &mut p.blocks[3] {
        *id = String::new();
    }
    assert_eq!(
        serde_json::to_value(&p).unwrap(),
        serde_json::to_value(&twice).unwrap()
    );
    let v = serde_json::to_value(&once).unwrap();
    let ids: Vec<&str> = (v["blocks"][2]["blocks"].as_array().unwrap().iter())
        .map(|b| b["id"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(ids, ["", "L2", "A", "L1", "B"]);
    assert_eq!(v["blocks"][2]["blocks"][1]["stop"], 0);
}

#[test]
fn values_that_point_into_the_group_follow_it() {
    let g = json!([
        with(l1(), json!({"tilt": [2, 0, 0]})), {"type": "air", "id": "A", "t": 3.0},
        with(l2(), json!({"decenter": [0.5, 0.1], "surface_ops": [
            {"op": "add_pickup", "dst": 0, "src": {"block": "L1", "surface": 0}, "what": "c", "scale": 0.5, "offset": 0.001},
            {"op": "add_pickup", "dst": 0, "src": {"block": "L1", "surface": 0}, "what": "t"}]})),
        air(2.0), with(l2(), json!({"id": "L3"}))
    ]);
    let more = json!({
        "states": [
            {"name": "s", "set": {"L2": {"decenter": [0.7, 0.3]}, "A": {"t": 6.0},
                "L3": {"reversed": true, "surface_edits": [{"surface": 1, "set": {"c": 0.004}}]}}},
            {"name": "t", "picks": [{"to": {"block": "L3", "surface": 0, "field": "c"},
                "src": {"block": "IN", "surface": 0, "field": "c"}, "offset": 0.02}]}],
        "beams": [{"name": "g", "turn": [{"block": "L3", "surface": 1}, {"block": "L1", "surface": 0}]}],
        "ranges": [{"value": "L2.decenter/0", "min": -1, "max": 2}, {"value": "A.t", "min": 1, "max": 9}],
        "design": {"optimize": {"vars": ["L1:0.c=-0.1:0.2", "L1:0.t", "L2.decenter/0", "L3_air.t", "L2_air.t"]}}
    });
    let p = project(system(g), more);
    let q = reversed(&p, "G").unwrap();
    for s in [None, Some("s"), Some("t")] {
        check(&build(&p, s), &build(&q, s), "G");
    }
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        v["beams"][0]["turn"],
        json!([{"block": "L1", "surface": 1}, {"block": "L3", "surface": 0}])
    );
    assert_eq!(v["ranges"][0]["min"], -2.0);
    assert_eq!(v["ranges"][0]["max"], 1.0);
    let more = v["ranges"][1]["min"].as_f64().unwrap() - 1.0;
    assert!(more > 0.0 && more < 0.1, "{more}");
    assert_eq!(
        v["design"]["optimize"]["vars"],
        json!([
            "L1:1.c=-0.2:0.1",
            "L1:0.t",
            "L2.decenter/0",
            "L3_air.t",
            "L2_air.t"
        ])
    );
    // 名前の付いていなかった間隔は、同じ間隔のまま
    let b = build(&q, None);
    let id = |s: &str| faces(&b, s);
    assert!(id("L3")[0] < id("L2")[0]);
    let list = v["blocks"][2]["blocks"].as_array().unwrap();
    assert_eq!(list[1]["id"], "L2_air");
    assert_eq!(v["blocks"][3]["id"], "L3_air");
}

/// 群そのものの置き方・移動を決める（か元にする）状態のピックアップは変えず、群の中を指すものだけ直す
#[test]
fn picks_of_the_place_of_the_group_stay() {
    let at = |id: &str, item: &str| json!({"block": id, "item": item});
    let shifts = json!([
        {"name": "fixed", "picks": [{"to": at("G", "shift"), "scale": 0, "offset": 2.5}]},
        {"name": "scaled", "picks": [{"to": at("G", "shift"), "scale": 2, "offset": 0.5}]},
        {"name": "from_group", "picks": [{"to": at("N", "shift"), "src": at("G", "shift"), "scale": 0.5, "offset": 0.2}]},
        {"name": "from_inner", "picks": [{"to": at("G", "shift"), "src": at("N", "shift"), "scale": 2, "offset": 0.2}]},
        {"name": "inner", "picks": [{"to": at("N", "shift"), "scale": 2, "offset": 0.1}]}
    ]);
    let places = json!([
        {"name": "decenter", "picks": [{"to": at("G", "decenter/0"), "scale": 3, "offset": 0.1}]},
        {"name": "tilt", "picks": [{"to": at("G", "tilt/0"), "scale": 2, "offset": 0.7},
            {"to": at("G", "tilt/2"), "scale": 0, "offset": 1.5}]},
        {"name": "whole", "picks": [{"to": at("G", "decenter"), "from": "decenter"}, {"to": at("G", "tilt"), "from": "tilt"}]}
    ]);
    let tilted = json!({"decenter": [0.2, 0.1], "tilt": [0.5, 0.4, 0.3]});
    for (place, states) in [(json!({}), shifts), (tilted, places)] {
        let inner = json!({"type": "group", "id": "N", "shift": 0.3, "blocks": [l2()]});
        let mut blocks = system(json!([
            l1(),
            air(5.0),
            inner,
            air(5.0),
            with(l1(), json!({"id": "L3"}))
        ]));
        blocks[2] = with(
            with(blocks[2].clone(), json!({"shift": 1.0})),
            place.clone(),
        );
        let p = project(blocks, json!({ "states": states }));
        let q = reversed(&p, "G").unwrap();
        // 群の最初の面の位置と向き（群の前の面から見て）
        let front = |e: &Expansion| {
            let f = &e.system.frames().surf;
            let (o, g) = (f[faces(e, "IN")[0]].unwrap(), f[faces(e, "G")[0]].unwrap());
            let d = [g.o[0] - o.o[0], g.o[1] - o.o[1], g.o[2] - o.o[2]];
            d.into_iter()
                .chain(g.r.into_iter().flatten())
                .collect::<Vec<f64>>()
        };
        let base = front(&build(&p, None));
        for st in p.states.iter().map(|s| Some(s.name.as_str())).chain([None]) {
            let (a, b) = (build(&p, st), build(&q, st));
            for (x, y) in front(&a).into_iter().zip(front(&b)) {
                assert!((x - y).abs() < 1e-9, "{st:?}: {x} {y}");
            }
            let own = !matches!(st, None | Some("inner" | "from_group"));
            assert_eq!(front(&a) != base, own, "{st:?}");
            // 傾いていない群は、中の面も裏返した位置にある
            if place == json!({}) {
                check(&a, &b, "G");
            }
        }
    }
}

#[test]
fn groups_that_cannot_be_reversed_say_why() {
    let bad = |g: Value, more: Value, why: &str| {
        let e = reversed(&project(system(g), more), "G").unwrap_err();
        assert!(e.contains(why), "{e} / {why}");
    };
    let none = || json!({});
    bad(
        json!([l1(), air(2.0), {"type": "mirror", "id": "M"}]),
        none(),
        "M is a mirror",
    );
    bad(json!([air(2.0)]), none(), "no element");
    bad(
        json!([with(l1(), json!({"at": {"o": [0, 0, 5]}}))]),
        none(),
        "L1 is placed in global coordinates (at)",
    );
    bad(
        json!([with(
            l1(),
            json!({"surface_ops": [{"op": "add_solve", "surface": 0, "kind": "marginal_angle"}]})
        )]),
        none(),
        "a solve or a pickup (add_solve) of L1",
    );
    bad(
        json!([with(l1(), json!({"tilt": [1, 0, 0]}))]),
        json!({"states": [{"name": "s", "set": {"L1": {"tilt": [2, 0, 0]}}}]}),
        "state s changes tilt of L1",
    );
    bad(
        json!([with(
            l1(),
            json!({"surface_edits": [{"surface": 1, "set": {"before": {"decenter": [0.5, 0]}}}]})
        )]),
        none(),
        "L1: the edit of before on surface 1",
    );
    // 基本の上書きの厚みを、状態の上書きが外す（偏心と前後の間隔の補正が、状態の長さと合わなくなる）
    let edit = |set: Value| json!([{"surface": 0, "set": set}]);
    let state = |l: Value| json!({"states": [{"name": "s", "set": {"L1": l}}]});
    let tilted = |tilt: Value| {
        let more = json!({"tilt": tilt, "surface_edits": edit(json!({"t": 3.4}))});
        json!([with(l1(), more)])
    };
    let other = state(json!({"surface_edits": edit(json!({"conic": -1}))}));
    let why = "state s changes the length of the tilted block L1";
    bad(tilted(json!([-3, 2, 1])), other.clone(), why);
    let flat = project(system(tilted(json!([0, 0, 0]))), other);
    let q = reversed(&flat, "G").unwrap();
    check(&build(&flat, Some("s")), &build(&q, Some("s")), "G");
    let e = apply(
        &project(system(json!([with(l1(), json!({"stop": 0}))])), none()),
        &[DocOp::ReverseGroup {
            group: "G".into(),
            sizes: Default::default(),
        }],
    );
    assert!(e.unwrap_err().contains("the number of surfaces of L1"));
}

/// 回折の面の位相は、群の裏返しで x の奇数次の項だけ符号が変わる（面の上書き・状態の値・変数の範囲）。溝の密度と次数は同じ
#[test]
fn diffractive_values_turn_with_the_group() {
    let phase = json!({"action": {"binary1": {"phase": {"order": 1, "norm": 8,
        "terms": [[2, 1, 3.0], [1, 2, -2.0], [0, 1, 30.0], [1, 0, 12.0]]}}}});
    let g = json!([
        with(
            l1(),
            json!({"tilt": [2, 0, 0], "surface_edits": [{"surface": 1, "set": phase}]})
        ),
        air(3.0),
        with(
            l2(),
            json!({"surface_edits": [{"surface": 0, "set": {"action": {"grating": {"lines_per_mm": 100, "order": -1}}}}]})
        )
    ]);
    let more = json!({
        "states": [{"name": "s", "set": {
            "L1": {"surface_edits": [{"surface": 1, "set": {"action": {"binary1": {"phase":
                {"order": 2, "norm": 8, "terms": [[2, 0, 1.0], [1, 0, 2.0]]}}}}}]},
            "L2": {"surface_edits": [{"surface": 0, "set": {"action": {"grating": {"lines_per_mm": 50}}}}]}}}],
        "design": {"optimize": {"vars": ["L1:1.phx2y1=-1:2", "L1:1.phx1y2=-1:2", "L1:1.order", "L2:0.lines=50:200"]}}
    });
    let p = project(system(g), more);
    let q = reversed(&p, "G").unwrap();
    for s in [None, Some("s")] {
        let a = build(&p, s);
        assert!(a.system.surfaces.iter().any(|d| d.bin1().is_some()));
        assert!(a.system.surfaces.iter().any(|d| d.grating().is_some()));
        check(&a, &build(&q, s), "G");
    }
    let vars = serde_json::to_value(&q).unwrap()["design"]["optimize"]["vars"].clone();
    let last = vars[3].as_str().unwrap();
    assert!(last.ends_with(".lines=50:200"), "{last}");
    assert_eq!(
        vars.as_array().unwrap()[..3],
        [
            json!("L1:0.phx2y1=-1:2"),
            json!("L1:0.phx1y2=-2:1"),
            json!("L1:0.order")
        ]
    );
}
