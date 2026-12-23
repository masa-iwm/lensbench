//! 差し替え探索の理想レンズの所と 2 枚組（見本 P22）: パネルの設定で回し、結果を入れた系が `swap --write` と同じ

use super::*;
use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
use lensbench_design::swap::{SwapSearch, SwapSpec};
use lensbench_project::{expand, Env, ExpandOpts, Project};

/// 系の面の曲率と厚さ（比べる用）
fn faces(p: &Project, env: &Env) -> Vec<(f64, f64)> {
    let x = expand(p, env, &ExpandOpts::default()).unwrap();
    x.system.surfaces.iter().map(|s| (s.c, s.t)).collect()
}

#[test]
fn swap_panel_puts_a_pair_into_the_ideal_lens() {
    let _g = serial();
    let r = root();
    let lenses = r.join("examples/lenses");
    let mut h = harness(Args {
        open: Some(r.join("examples/projects/P22_swap_ideal_pair.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![lenses.to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    // 理想レンズ L が差し替えの所に選べる
    let (sent, cands) =
        lensbench_gui_model::run_set::swap::doc::doc_project(h.state().c.d.doc.truth_ref());
    assert!(
        cands.blocks.iter().any(|b| b.0 == "L"),
        "{:?}",
        cands.blocks
    );
    // 見本の design.swap をパネルに読み、回す
    let text =
        std::fs::read_to_string(r.join("examples/projects/P22_swap_ideal_pair.json")).unwrap();
    let file: serde_json::Value = serde_json::from_str(&text).unwrap();
    let design = file["design"]["swap"].clone();
    h.state_mut().c.d.p.swap.set_spec(&design).unwrap();
    assert!(h.state().c.d.p.swap.slots[0].pair);
    let spec = h.state().c.d.p.swap.spec().unwrap();
    assert!(spec["slots"][0]["pair"].is_object(), "{spec}");
    h.state_mut()
        .c
        .msgs
        .push(Msg::Run(RunAct::Start(RunKind::Swap)));
    settle(&mut h);
    let t0 = Instant::now();
    while h.state().c.d.p.runs.running(RunKind::Swap).is_some() {
        assert!(t0.elapsed() < Duration::from_secs(60), "swap still running");
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(20));
    }
    let run = h.state().c.d.p.runs.shown(RunKind::Swap).expect("a run");
    let id = run.id;
    let Some(crate::run_data::RunResult::Swap(reply)) = run.result.result.clone() else {
        panic!("{:?}", run.error());
    };
    let row = reply.results.as_ref().expect("rows")[0].clone();
    assert!(row.lenses[0].second.is_some(), "{row:?}");
    // 結果の 1 行目を入れる
    h.state_mut()
        .c
        .msgs
        .push(Msg::Run(RunAct::Apply(id, Some(0))));
    settle(&mut h);
    let used = |h: &Harness<'static, App>| {
        let r = h.state().c.d.p.runs.get(id)?.applied.as_ref()?.row;
        r
    };
    assert_eq!(used(&h), Some(0));
    let got = h.state_mut().c.d.doc.truth();
    // swap --write と同じ: GUI が送ったプロジェクトと設定で回し、同じ組を入れたプロジェクト
    let cat = LensCatalog::load(&[lenses.join("LB")], &[&ZmxFileSource]).unwrap();
    let env = Env {
        step_files: None,
        base: r.join("examples/projects"),
        glass_dirs: vec![r.join("tests/glass")],
        catalog: None,
    };
    let p = Project::from_json(&sent.to_string()).unwrap();
    let s = SwapSearch::new(
        &p,
        &env,
        &cat,
        SwapSpec::from_json(&spec.to_string()).unwrap(),
    )
    .unwrap();
    let (want, notes) = s.fitted_project(&row).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let look = |v: &str, q: &str| cat.zmx(v, q);
    let env = Env {
        catalog: Some(&look),
        ..env
    };
    let (a, b) = (faces(&got, &env), faces(&want, &env));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        let near = |u: f64, v: f64, tol: f64| u == v || (u - v).abs() < tol;
        assert!(
            near(x.0, y.0, 1e-12) && near(x.1, y.1, 1e-9),
            "{a:?} vs {b:?}"
        );
    }
}
