//! 動きに沿った公差（`along`）: 位置ごとの系・カムの誤差・位置をまたぐ補償子と、群の移動の公差がその隣の間隔の補償子と
//! 一緒にあるときの代理モデル

use std::collections::{HashMap, HashSet};

use lensbench_core::System;
use lensbench_design::montecarlo::{self, compensated, evaluate, McSpec};
use lensbench_design::tolerance::{place_along, read_spec, report, spec_from_read, OutOpts};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::{json, Value};

/// P17（面は 1 絞り、2-3 G1、4-5 G2、6-7 G3、8 像面）に、ズームの動きを入れた物
fn zoom() -> Project {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/P17_zoom_three_groups.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    v["motions"] = json!([{
        "name": "zoom", "role": "zoom", "axis": "efl",
        "at": [97.3, 104.3, 119.8, 137.1],
        "values": {"G2.shift": [0, 1.565, 3.521, 5.0], "G3.shift": [0, 4.618, 10.525, 14.0]},
    }]);
    Project::from_json(&v.to_string()).unwrap()
}

fn system(p: &Project) -> System {
    expand(p, &Env::default(), &ExpandOpts::default())
        .unwrap()
        .system
}

/// 設定 v を位置ごとの構成で組んだもの
fn along(p: &Project, v: Value) -> lensbench_core::Result<McSpec> {
    let mut base = json!({"preset": "none", "merit": "spot", "trials": 40});
    base.as_object_mut()
        .unwrap()
        .extend(v.as_object().unwrap().clone());
    let mut m = read_spec(&base)?;
    let a = place_along(&mut m, Some(p), |at| {
        Ok(system(
            &p.clone().with_positions(std::slice::from_ref(at), None)?,
        ))
    })?;
    let (systems, names) = match a {
        Some(a) => (a.systems, a.names),
        None => (vec![system(p)], Vec::new()),
    };
    let mut s = spec_from_read(m, systems, &HashMap::new(), &HashSet::new())?;
    s.comp_moved = !names.is_empty();
    s.names = names;
    Ok(s)
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} と {b}（許す差 {tol}）");
}

#[test]
fn one_position_error_moves_only_that_position() {
    let p = zoom();
    let s = along(
        &p,
        json!({"along": {"points": 3, "cam": 0.05}, "comp_mode": "none"}),
    )
    .unwrap();
    let labels: Vec<&str> = s.tols.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels.len(), 6);
    assert_eq!(labels[1], "cam G2.shift (zoom=115.498)");
    let nominal = evaluate(&s, &[0.0; 6]).unwrap();
    for (k, tol) in s.tols.iter().enumerate() {
        let mut d = [0.0; 6];
        d[k] = 0.05;
        let e = evaluate(&s, &d).unwrap();
        let at = tol.configs.as_ref().unwrap()[0];
        for c in 0..3 {
            if c != at {
                assert_eq!(e.configs[c], nominal.configs[c]);
            }
        }
        // その位置だけの系に、今の公差（群の移動）で同じずれを与えた値
        let name = ["G2.shift", "G3.shift"][k / 3];
        let mut one = along(
            &p,
            json!({"tols": [{"param": name, "pm": 0.05}], "comp_mode": "none"}),
        )
        .unwrap();
        one.problem.configs = vec![s.problem.configs[at].clone()];
        near(e.configs[at], evaluate(&one, &[0.05]).unwrap().merit, 1e-15);
        near(
            nominal.configs[at],
            evaluate(&one, &[0.0]).unwrap().merit,
            1e-15,
        );
        assert!((e.configs[at] - nominal.configs[at]).abs() > 1e-5);
    }
}

/// 物体の側の最初の面から像面までの長さ
fn length(s: &System) -> f64 {
    s.surfaces[1..s.image()].iter().map(|d| d.t).sum()
}

#[test]
fn focusing_once_moves_the_image_by_the_same_amount_everywhere() {
    let p = zoom();
    // G3 の移動は像面の前の間隔も動かす。合わせる量は、位置ごとの誤差で動いた間隔に足す
    let v = json!({"along": {"points": 3, "cam": {"G3.shift": 0.05}}});
    let s = along(&p, v).unwrap();
    assert_eq!(s.problem.vars.len(), 1);
    let d = [0.05, -0.05, 0.02];
    let e = evaluate(&s, &d).unwrap();
    let out = compensated(&s, &d, &e.comp).unwrap();
    let moved = e.comp[0] - s.problem.x0().unwrap()[0];
    assert!(moved.abs() > 1e-3, "{moved}");
    for (a, b) in out.iter().zip(&s.problem.configs) {
        near(length(a) - length(b), moved, 1e-9);
    }
    // 位置ごとに合わせ直せば、どの位置も 1 回だけのときより悪くならない
    let v = json!({"along": {"points": 3, "cam": {"G3.shift": 0.05}, "focus": "each"}});
    let each = along(&p, v).unwrap();
    assert_eq!(each.problem.vars.len(), 3);
    let f = evaluate(&each, &d).unwrap();
    for (a, b) in f.configs.iter().zip(&e.configs) {
        assert!(*a <= b + 1e-9, "{a} > {b}");
    }
}

#[test]
fn a_group_shift_adds_to_the_errors_of_the_gaps_beside_it() {
    let tols = json!([{"param": "G3.shift", "pm": 0.02}, {"param": "5.t", "pm": 0.02}, {"param": "7.t", "pm": 0.02}]);
    let s = along(&zoom(), json!({"tols": tols})).unwrap();
    let was = &s.problem.configs[0];
    let now = &montecarlo::perturbed(&s, &[0.01, 0.002, -0.004]).unwrap()[0];
    near(now.surfaces[5].t - was.surfaces[5].t, 0.012, 1e-12);
    near(now.surfaces[7].t - was.surfaces[7].t, -0.014, 1e-12);
}

/// 代理モデルで回り、試行ごとの評価と補償子が全追跡と合う
fn surrogate_agrees(mut s: McSpec) {
    let a = montecarlo::run(&s).unwrap();
    assert_eq!(a.no_surrogate, None);
    let info = a.surrogate.as_ref().expect("代理モデルの確かめ");
    assert!(!info.fell_back, "max_err = {}", info.max_err);
    s.method = montecarlo::McMethod::Full;
    let b = montecarlo::run(&s).unwrap();
    let spread = |f: &dyn Fn(&montecarlo::Eval) -> f64| {
        let v: Vec<f64> = (b.trials.iter())
            .map(|t| f(t.eval.as_ref().unwrap()))
            .collect();
        montecarlo::stats(&v, &[]).std
    };
    for (x, y) in a.trials.iter().zip(&b.trials) {
        let (x, y) = (x.eval.as_ref().unwrap(), y.eval.as_ref().unwrap());
        near(x.merit, y.merit, 0.1 * spread(&|e| e.merit));
        for k in 0..y.comp.len() {
            near(x.comp[k], y.comp[k], 0.05 * spread(&|e| e.comp[k]));
        }
        for k in 0..y.configs.len() {
            near(x.configs[k], y.configs[k], 0.1 * spread(&|e| e.configs[k]));
        }
    }
}

#[test]
fn the_surrogate_takes_a_group_shift_beside_the_focus_gap() {
    let p = zoom();
    // 状態 1 つ: G3 の移動の公差と、G3 の後ろの間隔の補償子（前は黙って全追跡に戻っていた）
    let tols = json!([{"param": "G2.shift", "pm": 0.02}, {"param": "G3.shift", "pm": 0.02}, {"param": "5.t", "pm": 0.02}]);
    surrogate_agrees(along(&p, json!({"tols": tols, "compensators": "7.t"})).unwrap());
    let v =
        |focus: &str| json!({"along": {"points": 3, "cam": 0.02, "focus": focus}, "tols": tols});
    surrogate_agrees(along(&p, v("once")).unwrap());
    // 位置ごとに合わせ直すと、残る変化が 2 次の分だけになり、代理の確かめから外れることがある。代理モデルは作れて、
    // 外れたら結果は全追跡の値になる
    let mut s = along(&p, v("each")).unwrap();
    let a = montecarlo::run(&s).unwrap();
    assert_eq!(a.no_surrogate, None);
    let info = a.surrogate.as_ref().unwrap();
    assert_eq!(info.fell_back, info.max_err > s.surrogate_tol);
    if info.fell_back {
        s.method = montecarlo::McMethod::Full;
        let b = montecarlo::run(&s).unwrap();
        for (x, y) in a.trials.iter().zip(&b.trials) {
            assert_eq!(
                x.eval.as_ref().unwrap().merit,
                y.eval.as_ref().unwrap().merit
            );
        }
    }
}

#[test]
fn the_report_has_every_position_and_the_worst_one() {
    let s = along(&zoom(), json!({"along": {"points": 5, "cam": 0.02}})).unwrap();
    let r = montecarlo::run(&s).unwrap();
    let o = OutOpts {
        percentiles: vec![90.0],
        samples: false,
        threads: None,
    };
    let r = report(&s, &r, &o);
    assert_eq!(r.configs.len(), 5);
    assert_eq!(r.configs[0].label, "zoom=97.3");
    assert_eq!(r.configs.iter().map(|c| c.worst).sum::<usize>(), 40);
    let worst = r.worst_config.unwrap();
    for c in &r.configs {
        assert!(c.stats.max.unwrap() <= worst.max.unwrap());
        assert!(c.stats.mean.unwrap() <= worst.mean.unwrap());
    }
    assert_eq!(r.tolerances[3].configs, Some(vec![4]));
}

#[test]
fn terms_and_compensators_without_a_position_go_to_every_position() {
    let v = json!({
        "along": {"points": 4, "focus": "each"}, "merit": "none",
        "terms": [{"type": "spot", "field": 1}, {"type": "spot", "field": 2, "config": 2}],
        "compensators": ["7.t=20:40", {"param": "3.t", "configs": [1]}],
        "tols": [{"param": "4.t", "pm": 0.01, "configs": [2, 3]}],
    });
    let s = along(&zoom(), v).unwrap();
    let at: Vec<usize> = s.problem.terms.iter().map(|t| t.config).collect();
    assert_eq!(at, [0, 1, 2, 3, 1]);
    assert_eq!(s.problem.vars.len(), 5);
    assert!(s.problem.vars[..4]
        .iter()
        .all(|v| (v.lo, v.hi) == (20.0, 40.0)));
    assert_eq!(s.tols[0].configs, Some(vec![1, 2]));
}

#[test]
fn bad_settings_say_why() {
    let p = zoom();
    let err = |p: &Project, v: Value| along(p, v).unwrap_err().to_string();
    let e = err(&p, json!({"along": {"cam": {"G1.shift": 0.02}}}));
    assert!(
        e.contains("cam.G1.shift") && e.contains("G2.shift, G3.shift"),
        "{e}"
    );
    assert!(err(&p, json!({"along": {"motion": "tilt"}})).contains("no motion tilt (zoom)"));
    assert!(err(&p, json!({"along": {"points": 1}})).contains("points"));
    assert!(err(&p, json!({"along": {"cam": -0.1}})).contains("0 or more"));
    let e = err(
        &p,
        json!({"tols": [{"param": "4.t", "pm": 0.01, "configs": [2]}]}),
    );
    assert!(e.contains("configs"), "{e}");
    let mut still = p.clone();
    still.motions.clear();
    assert!(err(&still, json!({"along": {}})).contains("no motions"));
}

#[test]
fn the_range_of_a_compensator_holds_for_the_adjusted_amount() {
    // カムの誤差は像面の前の間隔（7.t）も群の移動も動かす。範囲は、その分を除いた値（結果に出る値）にかかる
    let near_nominal = |param: &str, half: f64| {
        let s = along(
            &zoom(),
            json!({"along": {"points": 4}, "compensators": param}),
        )
        .unwrap();
        let x = montecarlo::run(&s).unwrap().nominal.comp[0];
        (x - half, x + half)
    };
    for (param, half) in [("7.t", 0.025), ("G3.shift", 0.02)] {
        let (lo, hi) = near_nominal(param, half);
        let c = json!([{"param": param, "lo": lo, "hi": hi}]);
        let v = json!({"along": {"points": 4, "cam": 0.05}, "compensators": c, "trials": 100});
        let mut s = along(&zoom(), v).unwrap();
        // 代理モデルの値そのものを見る（全追跡に戻さない）
        s.surrogate_tol = 1e9;
        for method in [montecarlo::McMethod::Surrogate, montecarlo::McMethod::Full] {
            s.method = method;
            let r = montecarlo::run(&s).unwrap();
            assert_eq!(r.no_surrogate, None);
            let x: Vec<f64> = (r.trials.iter())
                .map(|t| t.eval.as_ref().unwrap().comp[0])
                .collect();
            assert!(
                x.iter().all(|x| (lo - 1e-9..=hi + 1e-9).contains(x)),
                "{param} {lo}〜{hi}: {x:?}"
            );
            // 範囲の端に当たる試行がある
            let at = |b: f64| x.iter().any(|x| (x - b).abs() < 1e-9);
            assert!(at(lo) && at(hi), "{param} {lo}〜{hi}: {x:?}");
        }
    }
}

#[test]
fn a_relative_error_in_some_positions_uses_their_own_value() {
    // 位置で値の違う間隔（5.t）の比の公差。書いた 1 位置だけなら代理モデルで回り、ずれはその位置の値に比例する
    // （ずれの大きさを見るので、合わせ直さない）
    let tol = |configs: Value| json!([{"param": "5.t", "pm": 0.001, "relative": true, "configs": configs}]);
    let s = along(
        &zoom(),
        json!({"along": {"points": 3}, "comp_mode": "none", "tols": tol(json!([3]))}),
    )
    .unwrap();
    let t = |s: &System| s.surfaces[5].t;
    let now = montecarlo::perturbed(&s, &[0.001]).unwrap();
    let was = &s.problem.configs;
    assert!((t(&was[2]) - t(&was[0])).abs() > 1.0);
    for c in 0..3 {
        let d = if c == 2 { 0.001 * t(&was[2]) } else { 0.0 };
        near(t(&now[c]) - t(&was[c]), d, 1e-12);
    }
    surrogate_agrees(s);
    // 値の違う位置にまたがると、1 つの列にできないので全追跡になり、理由が出る
    let s = along(
        &zoom(),
        json!({"along": {"points": 3}, "tols": tol(json!([1, 3]))}),
    )
    .unwrap();
    assert!(montecarlo::run(&s).unwrap().no_surrogate.is_some());
}

/// 面の不規則性（向き・項の割合を試行ごとに引く）を、動きに沿って、カムの誤差・書いた位置だけの公差と一緒に
#[test]
fn irregularities_go_with_positions_and_cam_errors() {
    let tols = json!([
        {"param": "3.irr", "pm": 0.5},
        {"param": "5.irr", "pm": 0.6, "configs": [2]},
        {"param": "5.irr", "pm": 0.1, "configs": [1, 3], "zernike": {"order": "standard", "from": 5, "to": 11}},
    ]);
    for (cam, comp) in [(0.0, "none"), (0.02, "optimize")] {
        let v = json!({"along": {"points": 3, "cam": cam}, "comp_mode": comp, "tols": tols, "trials": 60});
        surrogate_agrees(along(&zoom(), v).unwrap());
    }
    // 書いた位置だけが変わる（向きの補助は後ろに並ぶ）
    let one = json!({"along": {"points": 3}, "comp_mode": "none", "tols": [tols[1]]});
    let s = along(&zoom(), one).unwrap();
    assert_eq!(s.tols.len(), 2);
    let was = evaluate(&s, &[0.0, 0.0]).unwrap();
    let now = evaluate(&s, &[0.6, 40.0]).unwrap();
    assert_eq!(
        (now.configs[0], now.configs[2]),
        (was.configs[0], was.configs[2])
    );
    assert!((now.configs[1] - was.configs[1]).abs() > 1e-6);
    // 効かない位置の面には、誤差の項も足さない
    let has = |c: usize| s.problem.configs[c].surfaces[5].figure_error.is_some();
    assert_eq!([has(0), has(1), has(2)], [false, true, false]);
    // その位置だけの系に、今の公差で同じずれを与えた値
    let mut alone = along(
        &zoom(),
        json!({"comp_mode": "none", "tols": [{"param": "5.irr", "pm": 0.6}]}),
    )
    .unwrap();
    alone.problem.configs = vec![s.problem.configs[1].clone()];
    near(
        now.configs[1],
        evaluate(&alone, &[0.6, 40.0]).unwrap().merit,
        1e-15,
    );
}
