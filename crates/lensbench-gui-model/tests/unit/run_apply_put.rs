//! 実行の結果を文書に入れてよいかと、入れる物（種類によらない入口）の試験

use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::{Base, RunKind};
use lensbench_gui_model::run_apply::locks;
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
    assert!(
        e.contains("open state (Base)") && e.contains("optimize again"),
        "{e}"
    );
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

/// ロックした要素に入れる結果: 中身（面の値・ガラス）は回す前に断り、位置（群の移動・偏心・後ろの間隔）は「位置も」のロックの
/// ときだけ断る。回した後にロックしても同じで、差し替えの組は断らない
#[test]
fn locks_stop_contents_and_places_separately() {
    let t = doc();
    let at = |ids: &[&str], place: bool| {
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        GuiView {
            lock_place: ids.iter().filter(|_| place).cloned().collect(),
            locked: ids,
            ..Default::default()
        }
    };
    let sys = Sys {
        faces: vec![None, Some(("L1".into(), 0))],
        points: vec![None, Some("L1:0".into()), None],
        ..Default::default()
    };
    let why = |v: &GuiView, k, p: Value| locks::refusal(Now { truth: &t, view: v }, &sys, k, &p);
    let opt = |v: &GuiView, p| why(v, RunKind::Optimize, p);
    let contents = Some("The contents of L1 are locked (surfaces and glass)".to_string());
    let (open, inside) = (at(&[], false), at(&["L1", "G"], false));
    let all = at(&["L1", "G"], true);
    for p in [
        json!({"vars": ["L1:0.c"]}),
        json!({"vars": ["G.shift", {"name": "L1:0.k = 0"}]}),
        json!({"vars": ["1.c"]}),
        json!({"vars": [], "glass": {"surfaces": [1]}}),
        json!({"vars": [], "glass": {"surfaces": ["L1:0"]}}),
    ] {
        assert_eq!(opt(&open, p.clone()), None, "{p}");
        assert_eq!(opt(&inside, p.clone()), contents, "{p}");
        assert_eq!(why(&inside, RunKind::Swap, p), None);
    }
    for (name, of) in [("L1.decenter/0", "L1"), ("G.shift", "G")] {
        let p = json!({"vars": [name]});
        for k in [RunKind::Optimize, RunKind::Zoom] {
            assert_eq!(why(&inside, k, p.clone()), None, "{name}");
            let e = why(&all, k, p.clone());
            assert_eq!(e, Some(format!("The position of {of} is locked")));
        }
    }
    // 取り込みの中の面は、外側の要素のロックで止まる
    let inner = opt(&at(&["T"], false), json!({"vars": ["T/L:0.c"]}));
    let e = "The contents of T are locked (surfaces and glass)";
    assert_eq!(inner.as_deref(), Some(e));
    let gap = json!({"vars": ["d.t"]});
    assert_eq!(opt(&inside, gap.clone()), None);
    let e = opt(&all, gap).unwrap();
    assert!(e.starts_with("d.t: The gap after an element"), "{e}");

    let radius = json!({"names": ["L1:0.c"], "x": [0.01], "own": [0.01]});
    let (runs, id) = optimized(json!({"vars": ["L1:0.c"]}), radius);
    let now = Now {
        truth: &t,
        view: &inside,
    };
    let e = plan(&runs, id, None, now, &sys, false).unwrap();
    assert_eq!(e.err(), contents);
}

/// 位置もロックした要素の後の間隔は、どの腕の状態を見ていても断る（並べた状態の計算では、見ていない腕の空気も変わる）
#[test]
fn a_locked_place_holds_the_gap_in_an_arm_out_of_view() {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P26_arm_stops.json"
    );
    let mut t = Project::from_json(&std::fs::read_to_string(p).unwrap()).unwrap();
    let see = |t: &Project, lock: &str, place: bool, state: &str, var: &str| {
        let mut view = GuiView {
            state: Some(state.into()),
            ..Default::default()
        };
        view.set_lock(lock, true, place);
        let p = json!({"vars": [var], "configs": ["test arm", "reference arm"]});
        let now = Now {
            truth: t,
            view: &view,
        };
        locks::refusal(now, &Sys::default(), RunKind::Optimize, &p)
    };
    // 空気に名前が無いとき（付ける名前）と、付けた後
    for named in [false, true] {
        for state in ["test arm", "reference arm"] {
            for (lock, var) in [("STOP_REF", "STOP_REF_air.t"), ("TEST", "TEST_air.t")] {
                let e = see(&t, lock, true, state, var).unwrap_or_default();
                let why = format!("{var}: The gap after an element");
                assert!(e.starts_with(&why), "{named} {state}: {e}");
                assert_eq!(see(&t, lock, false, state, var), None);
                assert_eq!(see(&t, "BS", true, state, var), None);
            }
        }
        for id in ["STOP_REF", "TEST"] {
            let ops = lensbench_docedit::doc_edit::name_air_ops(&t, id).unwrap().0;
            t = lensbench_project::doc_ops::apply(&t, &ops).unwrap();
        }
    }
    // 口の先の頭の空気は、BS の後ろの空気
    let mut v = serde_json::to_value(&t).unwrap();
    for port in ["b", "c"] {
        v["blocks"][1]["ports"][port][0]["id"] = json!(format!("head_{port}"));
    }
    let t = Project::from_json(&v.to_string()).unwrap();
    for state in ["test arm", "reference arm"] {
        for var in ["head_b.t", "head_c.t"] {
            assert!(see(&t, "BS", true, state, var).is_some(), "{state} {var}");
            assert_eq!(see(&t, "BS", false, state, var), None);
        }
    }
}
