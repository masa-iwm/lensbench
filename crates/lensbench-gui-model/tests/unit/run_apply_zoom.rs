//! ズーム軌跡の結果を文書の状態に入れる操作の試験

use lensbench_design::views::ZoomView;
use lensbench_gui_model::run_apply::zoom::apply_ops;
use lensbench_gui_model::run_set::names::Sys;
use lensbench_project::Block;
use lensbench_project::Project;
use serde_json::{json, Value};

fn view(vars: &[&str], path: Value) -> ZoomView {
    serde_json::from_value(json!({
        "quantity": "efl", "merit_kind": "spot", "vars": vars, "path": path,
        "warnings": [], "notes": [],
    }))
    .unwrap()
}

fn point(state: Option<&str>, x: &[(&str, f64)]) -> Value {
    let mut p = json!({
        "pos": 0.0, "state": state, "target": null, "merit": 0.0, "stop": "converged",
        "error": null, "iterations": 1, "own": x.iter().map(|v| v.1).collect::<Vec<_>>(),
    });
    for (k, v) in x {
        p[*k] = json!(v);
    }
    p
}

/// 玉 2 枚と、その後ろの空気。状態 a・b
fn doc() -> (Project, Sys) {
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50.0, "t": 3.0, "medium": "N-BK7"}, {"radius": -50.0}]}})
    };
    let t = Project::from_json(
        &json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [lens("L1"), {"type": "air", "id": "d1", "t": 5.0}, lens("L2"), {"type": "air", "id": "back", "t": 40.0}],
            "states": [{"name": "a"}, {"name": "b"}],
        })
        .to_string(),
    )
    .unwrap();
    let mut airs = vec![None; 6];
    airs[2] = Some("d1".to_string());
    airs[4] = Some("back".to_string());
    (
        t,
        Sys {
            airs,
            ..Default::default()
        },
    )
}

fn run(t: &Project, sys: &Sys, r: &ZoomView) -> Result<Project, String> {
    let ops = apply_ops(t, sys, r)?;
    lensbench_project::doc_ops::apply(t, &ops)
}

/// 間隔は状態ごとの空気の値になる（間の点は入れない、基本の値は変わらない）
#[test]
fn gaps_go_into_the_states() {
    let (t, sys) = doc();
    let r = view(
        &["d1.t", "back.t"],
        json!([
            point(Some("a"), &[("d1.t", 6.0), ("back.t", 41.0)]),
            point(None, &[("d1.t", 6.5), ("back.t", 41.5)]),
            point(Some("b"), &[("d1.t", 7.0), ("back.t", 42.0)]),
        ]),
    );
    let p = run(&t, &sys, &r).unwrap();
    let set = |k: usize| json!(p.states[k].set);
    assert_eq!(set(0), json!({"d1": {"t": 6.0}, "back": {"t": 41.0}}));
    assert_eq!(set(1), json!({"d1": {"t": 7.0}, "back": {"t": 42.0}}));
    assert!(matches!(&p.blocks[1], Block::Air { id, t, .. } if id == "d1" && *t == 5.0));
}

/// 書けない結果は理由を返す: 面の半径、面の番号の名前（指す先が状態で変わる）、鏡の後の間隔、2 度通る空気、無い状態、解けなかった状態、ピックアップの値
#[test]
fn values_a_state_cannot_hold_are_refused() {
    let (t, sys) = doc();
    let one =
        |state: &str, name: &str, x: f64| view(&[name], json!([point(Some(state), &[(name, x)])]));
    assert!(run(&t, &sys, &one("a", "back.t", 41.0)).is_ok());
    assert!(run(&t, &sys, &one("a", "1.r", 60.0)).is_err());
    assert!(run(&t, &sys, &one("a", "4.t", 41.0)).is_err());
    assert!(run(&t, &sys, &one("a", "back.t", -41.0)).is_err());
    assert!(run(&t, &sys, &one("c", "back.t", 41.0)).is_err());
    let mut twice = sys.clone();
    twice.airs[5] = Some("back".into());
    assert!(run(&t, &twice, &one("a", "back.t", 41.0)).is_err());
    let mut failed = one("a", "back.t", 41.0);
    failed.path[0].error = Some("no ray".into());
    assert!(run(&t, &sys, &failed).unwrap_err().contains("no ray"));
    let mut v = json!(t);
    v["states"][1]["picks"] = json!([{"to": {"block": "back", "item": "t"}, "scale": 2.0}]);
    let picked = Project::from_json(&v.to_string()).unwrap();
    assert!(run(&picked, &sys, &one("a", "back.t", 41.0)).is_ok());
    assert!(run(&picked, &sys, &one("b", "back.t", 41.0)).is_err());
}
