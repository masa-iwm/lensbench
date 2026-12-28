//! 光束をまたぐ最適化: 変数 `ブロック:面.種類` を光束ごとの系・往復の面に当て、構成の差の項（diff）で光路長の差を合わせる

use lensbench_design::dls_spec::{OptimizeParams, VarSpec};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// P16（被検の玉 TEST を往復する腕と参照の腕）に光束 test・ref と、TEST の面 1 の部分反射で戻る光束 ghost を足し、
/// TEST の面 0 の半径を r0 にしたもの
fn project(r0: f64) -> Project {
    let txt =
        std::fs::read_to_string(root().join("examples/projects/P16_twyman_green.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    v["blocks"][2]["ports"]["b"][1]["source"]["surfaces"][0]["radius"] = json!(r0);
    v["beams"] = json!([
        {"name": "test", "path": "TR"},
        {"name": "refb", "path": "RT"},
        {"name": "ghost", "path": "TR", "turn": {"block": "TEST", "surface": 1}}
    ]);
    Project::from_json(&v.to_string()).unwrap()
}

fn beams(
    p: &Project,
) -> (
    Vec<lensbench_core::System>,
    Vec<Vec<lensbench_project::BlockSpans>>,
) {
    ["test", "refb", "ghost"]
        .iter()
        .map(|b| {
            let x = expand(
                p,
                &env(),
                &ExpandOpts {
                    state: Some(b),
                    ..Default::default()
                },
            )
            .unwrap();
            let sp = x.block_spans();
            (x.system, sp)
        })
        .unzip()
}

/// 共通の玉の面を変えると、光束ごとの系（往復の 2 面・部分反射の枝）がそれぞれ単独で変えたものと一致する
#[test]
fn a_block_face_variable_moves_every_pass_of_every_beam() {
    let (sys, spans) = beams(&project(60.0));
    let op = OptimizeParams {
        vars: vec![VarSpec::Name("TEST:0.r".into())],
        terms: vec![mt(
            json!({"type": "paraxial", "q": "efl", "target": 0, "weight": 0}),
        )],
        merit: lensbench_design::dls_spec::Merit::None,
        ..OptimizeParams::default()
    };
    let (prob, _) = op.problem_with(sys, &spans).unwrap();
    prob.check().unwrap();
    let v = &prob.vars[0];
    // test・ghost: 往路の面だけ（復路・戻りの面は展開が往路の面のピックアップでつなぐので従う）、refb: なし
    let n = |c: usize| {
        usize::from(v.configs.as_ref().unwrap().contains(&c))
            + v.links.iter().filter(|l| l.config == c).count()
    };
    assert_eq!((n(0), n(1), n(2)), (1, 0, 1));
    assert_eq!(prob.x0().unwrap(), vec![60.0]);
    let got = prob.systems(&[55.0]).unwrap();
    let (want, _) = beams(&project(55.0));
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g.surfaces.len(), w.surfaces.len());
        for (a, b) in g.surfaces.iter().zip(&w.surfaces) {
            assert!((a.c - b.c).abs() < 1e-15, "{} {}", a.c, b.c);
        }
        let ta = g
            .try_trace(
                lensbench_core::FieldSel::Index(1),
                &[0.3],
                &[0.7],
                None,
                None,
                false,
            )
            .unwrap();
        let tb = w
            .try_trace(
                lensbench_core::FieldSel::Index(1),
                &[0.3],
                &[0.7],
                None,
                None,
                false,
            )
            .unwrap();
        assert!((ta.rays[0].opl - tb.rays[0].opl).abs() < 1e-9);
    }
}

/// diff の項で 2 つの光束の主光線の光路長の差を合わせる（参照のミラーの位置を変数に）
#[test]
fn a_difference_term_matches_the_path_lengths_of_two_beams() {
    let (sys, spans) = beams(&project(60.0));
    let opth = json!({"type": "ray", "q": "opth", "field": 1, "px": 0, "py": 0});
    let op = OptimizeParams {
        vars: vec![VarSpec::Full {
            name: "M_REF.shift".into(),
            lo: None,
            hi: None,
            configs: Some(vec![2]),
        }],
        terms: vec![mt(
            json!({"type": "diff", "a": 1, "b": 2, "term": opth, "target": 0.0}),
        )],
        merit: lensbench_design::dls_spec::Merit::None,
        ..OptimizeParams::default()
    };
    let (prob, _) = op.problem_with(sys.clone(), &spans).unwrap();
    prob.check().unwrap();
    let x0 = prob.x0().unwrap();
    let d0 = prob.term_values(&x0).unwrap()[0].value();
    let opl = |s: &lensbench_core::System| {
        s.try_trace(
            lensbench_core::FieldSel::Index(0),
            &[0.0],
            &[0.0],
            None,
            None,
            false,
        )
        .unwrap()
        .rays[0]
            .opl
    };
    assert!((d0 - (opl(&sys[0]) - opl(&sys[1]))).abs() < 1e-9, "{d0}");
    assert!(d0.abs() > 1.0, "{d0}");
    let run = op.run_in(&prob, &[root().join("tests/glass")]).unwrap();
    let d = run.problem.term_values(&run.result.x).unwrap()[0].value();
    assert!(d.abs() < 1e-6, "{d}");
    // 往復なので、ミラーを光路長の差の半分だけ動かす（反射の後の腕なので、厚さの符号は逆）
    assert!(
        ((run.result.x[0] - x0[0]).abs() - d0.abs() / 2.0).abs() < 1e-6,
        "{:?} {x0:?} {d0}",
        run.result.x
    );
}

/// 項の JSON を読む（試験用）
fn mt(v: serde_json::Value) -> lensbench_design::merit_term::MeritTerm {
    lensbench_design::merit_term::MeritTerm::from_value(&v).unwrap()
}

/// ブロックの中の厚さ `L1:0.t` も変数にでき（往路を 1 回通るブロック）、ブロックの最後の面の後の厚さ・往復する玉の厚さは
/// 誤り。状態のピックアップの欄の名前（`radius`・`conic`）も読む
#[test]
fn block_face_thickness_and_field_aliases() {
    let v = json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5},
        "blocks": [{"type": "stop", "id": "ST", "semi": 2.5}, {"type": "air", "id": "A0", "t": 5},
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 50, "medium": "N-BK7", "t": 3}, {"radius": -50}]}},
            {"type": "air", "id": "A1", "t": 50}]
    });
    let p = Project::from_json(&v.to_string()).unwrap();
    let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
    let sp = vec![x.block_spans()];
    let prob = |name: &str| {
        OptimizeParams {
            vars: vec![VarSpec::Name(name.into())],
            terms: vec![mt(
                json!({"type": "paraxial", "q": "efl", "target": 0, "weight": 0}),
            )],
            merit: lensbench_design::dls_spec::Merit::None,
            ..OptimizeParams::default()
        }
        .problem_with(vec![x.system.clone()], &sp)
        .map(|(p, _)| p)
    };
    assert_eq!(prob("L1:0.t").unwrap().x0().unwrap(), vec![3.0]);
    assert_eq!(prob("L1:0.radius").unwrap().x0().unwrap(), vec![50.0]);
    assert_eq!(prob("L1:0.conic").unwrap().x0().unwrap(), vec![0.0]);
    let e = prob("L1:1.t").unwrap_err().to_string();
    assert!(e.contains("belongs to the next block"), "{e}");
    // 空気・玉の動きはブロックの id で
    assert_eq!(prob("A1.t").unwrap().x0().unwrap(), vec![50.0]);
    assert_eq!(prob("L1.decenter/1").unwrap().x0().unwrap(), vec![0.0]);
}

/// 系のパラメータの前置き `unit:`・`surf:` はブロックの面の変数にしない（系の面の番号で引く）
#[test]
fn unit_and_surf_prefixes_are_system_parameters() {
    assert!(lensbench_project::face_var("unit:3.c").is_none());
    assert!(lensbench_project::face_var("surf:3.c").is_none());
    assert!(lensbench_project::face_var("L:0.c").is_some());
}

/// モデルガラスの数の変数 `L1:0.nd`: 玉の中の媒質（表から通る面の後、裏から戻る面の前）のどの通りにも同じ値が当たる。
/// 反転した玉でも、番号は光の通る順。モデルガラスでない面では誤り
#[test]
fn block_face_model_glass_numbers() {
    let model = json!({"n": 1.6, "v": 50});
    for (reversed, back) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut v = json!({
            "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 5},
            "blocks": [{"type": "stop", "id": "ST", "semi": 2.5}, {"type": "air", "id": "A0", "t": 5},
                {"type": "lens", "id": "L1", "reversed": reversed, "source": {"surfaces": [
                    {"radius": 50, "medium": model, "t": 3}, {"radius": -40, "medium": model, "t": 2},
                    {"radius": -90}]}},
                {"type": "air", "id": "A1", "t": 50}]
        });
        if back {
            let blocks = v["blocks"].as_array_mut().unwrap();
            blocks
                .push(json!({"type": "mirror", "id": "M", "back": true, "surface": {"semi": 20}}));
            blocks.push(json!({"type": "air", "id": "A2", "t": 90}));
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        let x = expand(&p, &env(), &ExpandOpts::default()).unwrap();
        let sp = vec![x.block_spans()];
        let prob = |name: &str| {
            OptimizeParams {
                vars: vec![VarSpec::Name(name.into())],
                terms: vec![mt(
                    json!({"type": "paraxial", "q": "efl", "target": 0, "weight": 0}),
                )],
                merit: lensbench_design::dls_spec::Merit::None,
                ..OptimizeParams::default()
            }
            .problem_with(vec![x.system.clone()], &sp)
            .map(|(p, _)| p)
        };
        let q = prob("L1:1.nd").unwrap();
        assert_eq!(q.x0().unwrap(), vec![1.6]);
        let s = &q.systems(&[1.7]).unwrap()[0];
        let mats: Vec<String> = (s.surfaces.iter())
            .map(|d| d.mat.name())
            .filter(|m| m.contains(','))
            .collect();
        let one = ["1.6,50", "1.7,50"].map(String::from).to_vec();
        let mut both = one.clone();
        if back {
            both.extend(one.into_iter().rev());
        }
        assert_eq!(mats, both, "reversed {reversed}, back {back}");
        assert!(prob("L1:2.nd").and_then(|p| p.x0()).is_err());
    }
}

/// 状態ごとに別のガラスへ置き換わった面の、モデルガラスの数の変数の値は、その状態のガラスのもの。同じ名前の変数が同じ値に
/// 着いても、評価関数が構成を分けていないという注意は出さない
#[test]
fn replaced_model_glasses_have_their_own_numbers() {
    let doc = |other: serde_json::Value| {
        let v = json!({
            "glass_catalogs": ["SCHOTT"],
            "wavelengths": [{"um": 0.4861}, {"um": 0.5876}, {"um": 0.6563}], "primary": 2,
            "aperture": {"type": "epd", "value": 15},
            "blocks": [{"type": "stop", "semi": 8}, {"type": "air", "t": 5},
                {"type": "lens", "id": "L1", "source": {"surfaces": [
                    {"radius": 60, "t": 6, "medium": {"n": 1.6, "v": 60}, "semi": 10},
                    {"radius": -45, "semi": 10}]}},
                {"type": "air", "id": "A", "t": 60}],
            "states": [{"name": "a"}, {"name": "b", "set": {"L1": {"surface_edits": [
                {"surface": 0, "set": other}]}}}]
        });
        Project::from_json(&v.to_string()).unwrap()
    };
    let run = |other: serde_json::Value, vars: serde_json::Value| {
        let p = doc(other);
        let (s, sp): (Vec<_>, Vec<_>) = ["a", "b"]
            .iter()
            .map(|n| {
                let o = ExpandOpts {
                    state: Some(n),
                    ..Default::default()
                };
                let x = expand(&p, &env(), &o).unwrap();
                let sp = x.block_spans();
                (x.system, sp)
            })
            .unzip();
        let mut op: OptimizeParams = serde_json::from_value(json!({
            "vars": vars,
            "glass": {"surfaces": ["L1:0"], "candidates": 1, "passes": 1}, "iters": 3
        }))
        .unwrap();
        lensbench_design::var_states::split_by_value(&mut op.vars, &s, &sp);
        let (prob, _) = op.problem_with(s, &sp).unwrap();
        let r = op.run_in(&prob, &[root().join("tests/glass")]).unwrap();
        let names = op.var_names(&prob);
        let glass: Vec<(f64, f64)> = (r.problem.configs.iter())
            .map(|s| s.glass_nd_vd(&s.surfaces[2].mat).unwrap())
            .map(|g| (g.0, g.1))
            .collect();
        let x: Vec<(String, f64)> = names.iter().cloned().zip(r.x.iter().copied()).collect();
        (glass, x, r.notes(&prob, &names))
    };
    let of = |x: &[(String, f64)], n: &str| -> Vec<f64> {
        (x.iter().filter(|v| v.0 == n)).map(|v| v.1).collect()
    };
    let one = |name: &str, c: usize, lo: f64, hi: f64| json!({"name": name, "configs": [c], "lo": lo, "hi": hi});
    let vars = json!([
        one("L1:0.nd", 1, 1.5, 1.56),
        one("L1:0.nd", 2, 1.72, 1.8),
        one("L1:0.vd", 1, 55.0, 70.0),
        one("L1:0.vd", 2, 25.0, 32.0),
        "A.t"
    ]);
    let (glass, x, _) = run(json!({"nd": 1.75, "vd": 28}), vars);
    assert!((glass[0].1 - glass[1].1).abs() > 10.0, "{glass:?}");
    assert_eq!(of(&x, "L1:0.nd"), [glass[0].0, glass[1].0], "{x:?}");
    assert_eq!(of(&x, "L1:0.vd"), [glass[0].1, glass[1].1], "{x:?}");
    let (glass, x, notes) = run(json!({"nd": 1.601}), json!(["L1:0.nd", "L1:0.vd", "A.t"]));
    assert_eq!(glass[0], glass[1]);
    assert_eq!(of(&x, "L1:0.nd").len(), 2, "{x:?}");
    let same = notes.iter().any(|n| n.contains("ended at the same value"));
    assert!(!same, "{notes:?}");
}
