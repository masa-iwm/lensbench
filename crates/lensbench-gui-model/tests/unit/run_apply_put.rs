//! 実行の結果を文書に入れてよいかと、入れる物（種類によらない入口）の試験

use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::{Base, RunKind};
use lensbench_gui_model::run_apply::put::{plan, refusal, tip, Now, Put, Values};
use lensbench_gui_model::run_apply::thermal::is_now;
use lensbench_gui_model::run_result::{finished, RunResult, Runs};
use lensbench_gui_model::run_set::names::Sys;
use lensbench_project::{doc_ops, Project};
use serde_json::{json, Value};

/// 状態 a（群 G の移動 1）・b（移動は基本のまま）のある系
fn doc() -> Project {
    let lens =
        json!({"type": "lens", "id": "L1", "source": {"catalog": {"vendor": "LB", "part": "X"}}});
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "group", "id": "G", "blocks": [lens]}, {"type": "air", "id": "d", "t": 40.0}],
        "states": [{"name": "a", "set": {"G": {"shift": 1.0}}}, {"name": "b"}],
    });
    Project::from_json(&p.to_string()).unwrap()
}

/// 種類 `k` を設定 `params` で回し、結果 `r` で終わった履歴
fn ran(k: RunKind, params: Value, r: Value) -> (Runs, u64) {
    let mut runs = Runs::default();
    let base = Base::of(&doc(), &GuiView::default());
    let id = runs.begin(k, params, false, Some(base));
    let end = finished(runs.running(k).unwrap(), RunResult::read(k, &r).unwrap());
    runs.finish(k, 0.1, Ok(end));
    (runs, id)
}

fn optimized(params: Value, more: Value) -> (Runs, u64) {
    let mut r = json!({
        "names": ["G.shift"], "x0": [1.0], "x": [3.0], "own0": [1.0], "own": [3.0], "configs": [null],
        "applicable": [true], "applied": false, "merit0": 1.0, "merit": 0.1, "history": [1.0, 0.1],
        "iterations": 1, "evals": 2, "stop": "converged", "terms": [], "notes": [],
    });
    for (k, v) in more.as_object().unwrap() {
        r[k] = v.clone();
    }
    ran(RunKind::Optimize, params, r)
}

/// 始めた後に系が変わった結果・頼んだ変更が済んでいない間は、種類ごとの理由で断る。最適化だけは、見ている状態も同じでなければ
/// 断る。差し替え探索（組ごとに見る）と、入れる物の無い種類は断らない
#[test]
fn a_result_of_another_system_is_refused() {
    let (t, v) = (doc(), GuiView::default());
    let mut other = t.clone();
    other.aperture.value = 5.0;
    let in_a = GuiView {
        state: Some("a".into()),
        ..Default::default()
    };
    let at = |truth, view| Now { truth, view };
    for (k, viewed, again) in [
        (RunKind::Optimize, true, "(optimize again)"),
        (RunKind::Zoom, false, "(solve again)"),
        (RunKind::FocusCurve, false, "(solve again)"),
    ] {
        let mut runs = Runs::default();
        let id = runs.begin(k, json!({}), false, Some(Base::of(&t, &v)));
        let r = runs.get(id).unwrap();
        assert_eq!(refusal(r, at(&t, &v), false), None, "{k:?}");
        assert_eq!(refusal(r, at(&t, &in_a), false).is_some(), viewed, "{k:?}");
        for (truth, busy) in [(&other, false), (&t, true)] {
            let why = refusal(r, at(truth, &v), busy).unwrap();
            assert!(why.ends_with(again), "{k:?}: {why}");
        }
        assert!(tip(k).is_some());
    }
    for k in [RunKind::Swap, RunKind::Tolerance, RunKind::Thermal] {
        let mut runs = Runs::default();
        let id = runs.begin(k, json!({}), false, Some(Base::of(&t, &v)));
        assert_eq!(refusal(runs.get(id).unwrap(), at(&other, &v), true), None);
        assert_eq!(tip(k), None);
    }
}

/// 最適化の結果: 群の移動は、効いた状態に値が入る操作になり、ほかの値は今の系を通して書く分に残る。入れる物が無ければ理由
#[test]
fn optimized_values_become_operations_and_the_rest() {
    let (t, v) = (doc(), GuiView::default());
    let now = Now {
        truth: &t,
        view: &v,
    };
    let sys = Sys::default();
    let (runs, id) = optimized(json!({"configs": ["a", "b"]}), json!({}));
    let Some(Ok(Put::Values(x))) = plan(&runs, id, None, now, &sys, false) else {
        panic!("not values");
    };
    assert!(x.rest.is_empty());
    let w = x.writes(now, &|_| None).unwrap();
    assert!(w.base.is_empty() && w.note().is_none());
    let q = doc_ops::apply(&t, &w.ops).unwrap();
    for s in ["a", "b"] {
        let q = serde_json::to_value(q.with_state(s).unwrap().blocks).unwrap();
        assert_eq!(q[0]["shift"], 3.0, "{s}");
    }

    let radius = json!({"names": ["L1:0.c"], "x": [0.01], "own": [0.01]});
    let (runs, id) = optimized(json!({}), radius);
    let Some(Ok(Put::Values(x))) = plan(&runs, id, None, now, &sys, false) else {
        panic!("not values");
    };
    assert_eq!(x.rest, [("L1:0.c".to_string(), 0.01)]);

    let none = json!({"names": ["2.c"], "x": [0.01], "own": [0.01], "applicable": [false]});
    let (runs, id) = optimized(json!({}), none);
    let e = plan(&runs, id, None, now, &sys, false)
        .unwrap()
        .unwrap_err();
    assert_eq!(e, "Does not apply to the open system's state");
    let RunResult::Optimize(r) = runs.get(id).unwrap().result.result.clone().unwrap() else {
        unreachable!()
    };
    assert_eq!(Values::of(now, &r, &json!({}), false).unwrap_err(), e);
}

/// 結果の無い実行・行を選ばない差し替え探索・無い実行には、入れる物が無い
#[test]
fn there_is_nothing_to_put_without_a_result() {
    let (t, v) = (doc(), GuiView::default());
    let now = Now {
        truth: &t,
        view: &v,
    };
    let sys = Sys::default();
    let mut runs = Runs::default();
    let id = runs.begin(RunKind::Zoom, json!({}), false, None);
    assert!(plan(&runs, id, None, now, &sys, false).is_none());
    assert!(plan(&runs, id + 1, None, now, &sys, false).is_none());
}

/// 熱の構成を書き出せるのは、見ている状態も始めたときと同じ系だけ。断った理由は実行に残り、次に試す前に消える
#[test]
fn thermal_states_belong_to_the_system_they_were_made_from() {
    let (t, v) = (doc(), GuiView::default());
    let mut runs = Runs::default();
    let id = runs.begin(RunKind::Thermal, json!({}), false, Some(Base::of(&t, &v)));
    let is = |b: Option<&Base>| is_now(runs.get(id).unwrap(), b);
    assert!(is(Some(&Base::of(&t, &v))) && !is(None));
    let in_a = GuiView {
        state: Some("a".into()),
        ..Default::default()
    };
    assert!(!is(Some(&Base::of(&t, &in_a))));
    runs.refuse(id, "why");
    assert_eq!(runs.get(id).unwrap().note.as_deref(), Some("why"));
    runs.clear_note(id);
    assert!(runs.get(id).unwrap().note.is_none());
}
