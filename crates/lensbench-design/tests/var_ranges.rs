//! 範囲を書いた量を変数にすると、プロジェクトの `ranges` の範囲が変数の既定になる

use lensbench_design::dls_spec::{fill_ranges, OptimizeParams, OptimizeRun, VarSpec, ZoomParams};
use lensbench_project::{expand, Env, Project};
use serde_json::json;

#[test]
fn project_ranges_fill_variables_without_a_range() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
          "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "id": "A1", "t": 20},
            {"type": "lens", "id": "L1", "decenter": [0.2, 0], "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}},
            {"type": "air", "id": "A2", "t": 40}],
          "ranges": [{"value": "A1.t", "min": 10, "max": 30}, {"value": "L1.decenter/0", "max": 1}]}"#,
    )
    .unwrap();
    let mut v: Vec<VarSpec> = ["A1.t", "A1.t=15:25", "L1.dx", "A2.t"]
        .iter()
        .map(|&s| VarSpec::from(s))
        .collect();
    assert!(fill_ranges(&mut v, Some(&p), &[]).is_empty());
    let d: Vec<(f64, f64)> = v
        .iter()
        .map(|x| {
            let r = x.resolve(1).unwrap();
            (r.lo, r.hi)
        })
        .collect();
    // 範囲を書いた変数はそのまま、偏心は今の置き方 0.2 からの動き、範囲の無い量は範囲なし
    assert_eq!(d[0], (10.0, 30.0));
    assert_eq!(d[1], (15.0, 25.0));
    assert_eq!(d[2].0, f64::NEG_INFINITY);
    assert!((d[2].1 - 0.8).abs() < 1e-12, "{:?}", d[2]);
    assert_eq!(d[3], (f64::NEG_INFINITY, f64::INFINITY));
    // .zmx の系（プロジェクトなし）では変えない
    let mut w = vec![VarSpec::from("A1.t")];
    assert!(fill_ranges(&mut w, None, &[]).is_empty());
    assert_eq!(w[0], VarSpec::from("A1.t"));
}

/// 偏心の範囲は構成の状態を当てた値からの動き。変数が効く構成で値が違えば入れずに注意を返す
#[test]
fn ranges_of_moves_start_from_the_state() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
          "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "id": "A1", "t": 20},
            {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}},
            {"type": "air", "id": "A2", "t": 40}],
          "states": [{"name": "home", "set": {}}, {"name": "pushed", "set": {"L1": {"decenter": [0, 0.5]}}},
            {"name": "also", "set": {"L1": {"decenter": [0, 0.5]}, "A1": {"t": 25}}}],
          "ranges": [{"value": "L1.decenter/1", "min": -0.2, "max": 1}, {"value": "A1.t", "min": 10, "max": 30}]}"#,
    )
    .unwrap();
    let range = |v: &VarSpec| {
        let r = v.resolve(3).unwrap();
        (r.lo, r.hi)
    };
    let st = |n: &[&str]| n.iter().map(|x| Some(x.to_string())).collect::<Vec<_>>();
    let close =
        |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12;
    let mut v = vec![VarSpec::from("L1.dy")];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["pushed"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
    // 同じ値の状態どうしなら入れる
    let mut v = vec![VarSpec::from("L1.dy")];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["pushed", "also"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
    // 値の違う状態にまたがれば入れない。厚さ（絶対の値）は状態によらない
    let mut v = vec![VarSpec::from("L1.dy"), VarSpec::from("A1.t")];
    let notes = fill_ranges(&mut v, Some(&p), &st(&["home", "pushed"]));
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(v[0], VarSpec::from("L1.dy"));
    assert_eq!(range(&v[1]), (10.0, 30.0));
    // 変数の configs が選ぶ構成だけを見る
    let mut v = vec![VarSpec::Full {
        name: "L1.dy".into(),
        lo: None,
        hi: None,
        configs: Some(vec![2, 3]),
    }];
    assert!(fill_ranges(&mut v, Some(&p), &st(&["home", "pushed", "also"])).is_empty());
    assert!(close(range(&v[0]), (-0.7, 0.5)), "{:?}", v[0]);
}

/// 絞り・（45° のミラー）・間隔 g 20 mm・N-BK7 の平凸（半径 r、クリア半径 semi）・間隔 bfl の系
fn single(mirror: bool, epd: f64, (r, semi, bfl): (f64, f64, f64)) -> lensbench_core::System {
    let mut blocks = vec![json!({"type": "stop", "semi": epd / 2.0})];
    if mirror {
        blocks.push(json!({"type": "air", "t": 10}));
        blocks.push(json!({"type": "mirror", "surface": {"semi": 10}, "fold": [45, 0]}));
    }
    blocks.extend([
        json!({"type": "air", "id": "g", "t": 20}),
        json!({"type": "lens", "id": "L", "source": {"surfaces": [
            {"radius": r, "t": 4, "medium": "N-BK7", "semi": semi}, {"semi": semi}]}}),
        json!({"type": "air", "id": "bfl", "t": bfl}),
    ]);
    system(&blocks, epd)
}

/// ブロック blocks・入射瞳径 epd の系
fn system(blocks: &[serde_json::Value], epd: f64) -> lensbench_core::System {
    let v = json!({"glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": epd}, "blocks": blocks});
    let env = Env {
        step_files: None,
        base: Default::default(),
        glass_dirs: vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(&v.to_string()).unwrap();
    expand(&p, &env, &Default::default()).unwrap().system
}

/// 変数 var で系 s を最適化した結果、結果の要素の値、注意
fn run(s: lensbench_core::System, var: &str) -> (OptimizeRun, f64, Vec<String>) {
    let op = OptimizeParams {
        vars: vec![VarSpec::from(var)],
        ..Default::default()
    };
    let (p, _) = op.problem(vec![s]).unwrap();
    let r = op.run(&p).unwrap();
    let own = op.own_values(&p, &r.x)[0];
    let notes = r.notes(&p, &op.var_names(&p));
    (r, own, notes)
}

/// 要素の間隔の範囲は、ミラーの後ろでも、プロジェクトに書く値（光の進む向き）で効く
#[test]
fn ranges_after_a_mirror_are_in_the_direction_of_light() {
    let lens = (40.0, 6.0, 60.0);
    let free = run(single(true, 8.0, lens), "bfl.t").1;
    let (r, x, notes) = run(single(true, 8.0, lens), "bfl.t=10:500");
    assert!((x - free).abs() < 1e-6 && x > 60.0, "{x} {free}");
    assert!(r.result.merit < 0.1 * r.result.merit0);
    assert!(notes.is_empty(), "{notes:?}");
    let (_, x, notes) = run(single(true, 8.0, lens), "bfl.t=10:62");
    assert!((x - 62.0).abs() < 1e-9, "{x}");
    // 端で止まった変数を、書いた向きの値で知らせる
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("bfl.t = 62: stopped at the end of the range"));
}

/// 今の値が 0 の間隔は、下限を書かないと 0 で止まり、それを知らせる。下限を負に書けば先へ動き、知らせは出ない
#[test]
fn a_gap_that_stops_at_zero_is_told() {
    let s = || single(false, 4.0, (-40.0, 6.0, 0.0));
    let op = |lo: Option<f64>| {
        let v = VarSpec::Full {
            name: "bfl.t".into(),
            lo,
            hi: None,
            configs: None,
        };
        OptimizeParams {
            vars: vec![v],
            ..Default::default()
        }
    };
    let told = |lo: Option<f64>| {
        let op = op(lo);
        let (p, _) = op.problem(vec![s()]).unwrap();
        let r = op.run(&p).unwrap();
        (r.x[0], r.notes(&p, &op.var_names(&p)))
    };
    let (x, notes) = told(None);
    assert_eq!(x, 0.0);
    assert!(
        notes.iter().any(|n| n.starts_with("bfl.t = 0: stopped at")),
        "{notes:?}"
    );
    let (x, notes) = told(Some(-500.0));
    assert!(x < -10.0 && notes.is_empty(), "{x} {notes:?}");
}

/// 端にあっても、評価だけ（反復 0）のとき・評価関数に効かない変数・端がちょうど良い値のときは、止まったと言わない
#[test]
fn a_variable_resting_at_its_end_is_not_told() {
    let lens = (40.0, 6.0, 60.0);
    let notes = |s: lensbench_core::System, vars: &[&str], iters: usize| {
        let op = OptimizeParams {
            vars: vars.iter().map(|v| VarSpec::from(*v)).collect(),
            iters,
            ..Default::default()
        };
        let (p, _) = op.problem(vec![s]).unwrap();
        op.run(&p).unwrap().notes(&p, &op.var_names(&p))
    };
    let s = || single(false, 8.0, lens);
    let told = |v: &[String]| v.iter().any(|n| n.contains("stopped at the end"));
    assert!(told(&notes(s(), &["bfl.t=10:62"], 20)));
    assert!(!told(&notes(s(), &["bfl.t=10:60"], 0)));
    // 平行光の中の間隔 g（20 mm）
    let v = notes(s(), &["bfl.t=10:500", "g.t=20:30"], 20);
    assert!(!told(&v), "{v:?}");
    let best = run(s(), "bfl.t").1;
    let v = notes(s(), &[&format!("bfl.t=10:{best}")], 20);
    assert!(!told(&v), "{v:?}");
}

/// ズーム軌跡の変数の範囲も、最適化と同じ向きの値で効く。下限を書かなければ 0 で止まり、書けば負にもなる
#[test]
fn zoom_ranges_are_in_element_terms() {
    let names = ["a".to_string(), "b".to_string()];
    let run = |r: f64, var: &str| {
        let cs = [60.0, 65.0].map(|bfl| single(true, 8.0, (r, 6.0, bfl)));
        let op = ZoomParams {
            vars: vec![VarSpec::from(var)],
            ..Default::default()
        };
        let z = lensbench_optim::zoom::solve(&cs, &op.spec(&cs, &names).unwrap()).unwrap();
        // 面の表の値は負なので、光の進む向きに
        [0, 1].map(|k| -z.states[k].x[0])
    };
    let close = |a: [f64; 2], b: f64| a.iter().all(|x| (x - b).abs() < 1e-5);
    let free = run(40.0, "bfl.t=-500:")[0];
    assert!(free > 60.0, "{free}");
    assert!(close(run(40.0, "bfl.t=10:500"), free));
    assert!(close(run(40.0, "bfl.t=10:62"), 62.0));
    // 凹レンズでは像が前にできる
    assert!(close(run(-40.0, "bfl.t"), 0.0));
    assert!(run(-40.0, "bfl.t=-500:").iter().all(|x| *x < -10.0));
}

/// 今の値が範囲の外なら、前の値は今の系のもので、結果が悪くなったことと始めた所を知らせる
#[test]
fn a_start_outside_the_range_is_reported() {
    let s = || single(false, 8.0, (40.0, 6.0, 73.0));
    let now = {
        let op = OptimizeParams::default();
        let (p, _) = op.problem(vec![s()]).unwrap();
        p.merit(&[]).unwrap()
    };
    for starts in [1, 3] {
        let op = OptimizeParams {
            vars: vec![VarSpec::from("bfl.t=1:15")],
            starts,
            ..Default::default()
        };
        let (p, _) = op.problem(vec![s()]).unwrap();
        let r = op.run(&p).unwrap();
        assert_eq!(r.result.merit0, now, "starts {starts}");
        assert!(r.result.merit > now);
        let notes = r.notes(&p, &op.var_names(&p));
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].contains("73") && notes[0].contains("15"),
            "{notes:?}"
        );
        assert!(notes[1].contains("worse"), "{notes:?}");
    }
}

/// 下限を書かない間隔は 0 で止まる（書けば負にもできる）。面の番号で書いても、ミラーの後ろでも同じ
#[test]
fn gaps_without_a_lower_limit_stop_at_zero() {
    // 焦点を通り過ぎて負の側へ向かう: 凹の面なので虚像がレンズの前にある
    let s = |m| single(m, 4.0, (-40.0, 6.0, 5.0));
    for m in [false, true] {
        let k = s(m).param("bfl.t").unwrap().index();
        for v in ["bfl.t", "bfl.t=:80", &format!("{k}.t")] {
            let (r, x, _) = run(s(m), v);
            assert!(x.abs() < 1e-9, "{m} {v}: {x}");
            assert!(r.result.merit < r.result.merit0);
        }
        let x = run(s(m), "bfl.t=-30:").1;
        assert!((x + 30.0).abs() < 1e-9, "{m}: {x}");
        // 今の値が負なら、そのまま動かす
        let x = run(single(m, 4.0, (-40.0, 6.0, -5.0)), "bfl.t").1;
        assert!(x < -30.0, "{m}: {x}");
    }
}

/// 番号 j の面の厚さを −5 mm へ引いた結果（光の進む向きの値）
fn pulled(s: &lensbench_core::System, j: usize) -> f64 {
    let name = format!("{j}.t");
    let sign = s.light_sign(s.param(&name).unwrap());
    let op: OptimizeParams = serde_json::from_value(json!({"merit": "none", "vars": [name],
        "terms": [{"type": "param", "name": name, "target": -5.0 * sign}]}))
    .unwrap();
    let (p, _) = op.problem(vec![s.clone()]).unwrap();
    sign * op.run(&p).unwrap().x[0]
}

/// 名前の無い間隔・要素の中の厚さも、番号で書いた変数は 0 で止まる
#[test]
fn numbered_gaps_without_a_name_stop_at_zero() {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 40, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}})
    };
    for (mirror, id) in [(false, "L"), (false, ""), (true, "L"), (true, "")] {
        let mut blocks = vec![
            json!({"type": "stop", "semi": 2}),
            json!({"type": "air", "t": 5}),
        ];
        if mirror {
            blocks.push(json!({"type": "mirror", "surface": {"semi": 10}, "fold": [45, 0]}));
            blocks.push(json!({"type": "air", "t": 5}));
        }
        blocks.extend([lens(id), json!({"type": "air", "t": 60})]);
        let s = system(&blocks, 4.0);
        let gaps: Vec<usize> = (1..s.surfaces.len() - 1)
            .filter(|&j| s.surfaces[j].t != 0.0)
            .collect();
        assert_eq!(gaps.len(), if mirror { 4 } else { 3 });
        for j in gaps {
            let x = pulled(&s, j);
            assert!(x.abs() < 1e-6, "{mirror} {id:?} {j}: {x}");
        }
    }
}

/// .zmx を直に開いた系と、.zmx をまるごと取り込んだプロジェクト（GUI で開いた .zmx）は、下限なしのまま
#[test]
fn numbered_gaps_of_a_zmx_have_no_lower_limit() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("tests/refs/A0/system.zmx");
    let glass = vec![root.join("tests/glass")];
    let opts = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: glass.clone(),
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&path, &opts).unwrap();
    let p = lensbench_project::zmx_project(std::slice::from_ref(&s), path.to_str().unwrap());
    let env = Env {
        step_files: None,
        base: Default::default(),
        glass_dirs: glass,
        catalog: None,
    };
    let p = Project::from_json(&p.unwrap().to_string()).unwrap();
    let wrapped = expand(&p, &env, &Default::default()).unwrap().system;
    for s in [&s, &wrapped] {
        let x = pulled(s, 2);
        assert!((x + 5.0).abs() < 1e-6, "{x}");
    }
}

/// けられの境がリングの間に落ちる評価関数には、リングが足りないことを知らせる（30 mm の光を直径 25.4 mm のレンズに）
#[test]
fn too_few_rings_for_the_clipped_beam_are_reported() {
    let lens = (77.26, 12.7, 147.0);
    let (_, _, notes) = run(single(false, 30.0, lens), "bfl.t");
    assert!(
        notes.len() == 1 && notes[0].starts_with("vignetting: 3 pupil rings"),
        "{notes:?}"
    );
    let (_, _, notes) = run(single(false, 20.0, lens), "bfl.t");
    assert!(notes.is_empty(), "{notes:?}");
}
