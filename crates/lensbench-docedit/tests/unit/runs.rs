//! 実行の履歴（`runs`）の試験: 始める・終わる・見る・比べる、文書への反映と戻す、別の窓への写し

use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::{
    compare, plan_text, Base, Outdated, Progress, RunKind, RunState, Runs, Summary, KEEP,
};
use lensbench_project::{doc_ops, Project};
use serde_json::{json, Value};

type R = Runs<Option<u32>>;

/// 間隔 t1・t2 の文書
fn doc(t1: f64, t2: f64) -> Project {
    let v = json!({
        "format": "lensbench-project",
        "format_version": 2,
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [
            {"type": "air", "id": "a", "t": t1},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 50}}}]},
            {"type": "air", "id": "b", "t": t2},
        ]
    });
    Project::from_json(&v.to_string()).unwrap()
}

fn done(r: &mut R, k: RunKind, x: u32) -> u64 {
    r.begin(k, json!({}), false, None);
    r.finish(k, 1.5, Ok((Some(x), Summary::default(), false)))
        .unwrap()
}

#[test]
fn a_run_goes_from_running_to_its_result() {
    let mut r = R::default();
    assert!(r.is_empty() && r.running(RunKind::Optimize).is_none());
    let a = r.begin(RunKind::Optimize, json!({"iters": 5}), false, None);
    assert_eq!(r.running(RunKind::Optimize).map(|x| x.id), Some(a));
    // ほかの種類の終わりは受けない
    assert_eq!(
        r.finish(RunKind::Swap, 1.0, Ok((None, Summary::default(), false))),
        None
    );
    let s = Summary::default();
    assert_eq!(
        r.finish(RunKind::Optimize, 2.0, Ok((Some(7), s, true))),
        Some(a)
    );
    let x = r.get(a).unwrap();
    assert_eq!((x.result, x.secs), (Some(7), Some(2.0)));
    assert_eq!(x.state, RunState::Stopped);
    let b = r.begin(RunKind::Optimize, json!({}), false, None);
    r.finish(RunKind::Optimize, 0.1, Err("no".into()));
    assert_eq!(r.get(b).unwrap().error(), Some("no"));
    // 前の結果は残る
    assert_eq!(r.get(a).unwrap().result, Some(7));
    assert_eq!(r.list().len(), 2);
}

#[test]
fn the_shown_run_is_the_last_unless_one_is_chosen() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    let s = done(&mut r, RunKind::Swap, 2);
    let b = done(&mut r, RunKind::Optimize, 3);
    let shown = |r: &R, k| r.shown(k).map(|x| x.id);
    assert_eq!(shown(&r, RunKind::Optimize), Some(b));
    assert_eq!(shown(&r, RunKind::Swap), Some(s));
    r.show(a);
    assert_eq!(shown(&r, RunKind::Optimize), Some(a));
    r.compare_with(Some(b));
    assert_eq!(r.versus(RunKind::Optimize).map(|x| x.id), Some(b));
    // 違う種類の実行は並べない（結果の数も設定も別の物）
    assert!(r.versus(RunKind::Swap).is_none());
    // 見ている実行は自分と比べない
    r.show(b);
    assert!(r.versus(RunKind::Optimize).is_none());
    // 消した実行は見ない
    r.show(a);
    r.remove(a);
    assert_eq!(shown(&r, RunKind::Optimize), Some(b));
    // 始めると新しい実行を見る。回っている実行は消えない
    let c = r.begin(RunKind::Optimize, json!({}), false, None);
    r.remove(c);
    r.clear();
    assert_eq!(shown(&r, RunKind::Optimize), Some(c));
    assert_eq!(r.list().len(), 1);
}

#[test]
fn checks_and_old_runs_leave_the_history() {
    let mut r = R::default();
    r.begin(RunKind::Optimize, json!({}), true, None);
    r.finish(
        RunKind::Optimize,
        0.1,
        Ok((Some(0), Summary::default(), false)),
    );
    // 確かめだけの実行は次を始めると消える
    let a = done(&mut r, RunKind::Optimize, 1);
    assert_eq!(r.list().iter().map(|x| x.id).collect::<Vec<_>>(), [a]);
    // 反映したままの実行は数を超えても残る
    r.applied(a, doc(1.0, 2.0), None);
    for i in 0..KEEP as u32 + 5 {
        done(&mut r, RunKind::Zoom, i);
    }
    assert_eq!(r.list().len(), KEEP);
    assert!(r.get(a).is_some());
}

#[test]
fn applying_and_reverting_keeps_later_edits() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    let before = doc(1.0, 2.0);
    assert!(r.revert_ops(a, &before).is_err(), "not applied yet");
    r.applied(a, before.clone(), None);
    // 当たる値の返事を待っている間は戻せない
    assert!(r.revert_ops(a, &before).is_err());
    r.settle(&doc(1.5, 2.0));
    assert!(r.last_applied(a));
    // 反映の後に別の間隔を変えた: 戻しても残る
    let now = doc(1.5, 9.0);
    let ops = r.revert_ops(a, &now).unwrap();
    let back = doc_ops::apply(&now, &ops).unwrap();
    assert_eq!(
        serde_json::to_value(&back.blocks).unwrap(),
        serde_json::to_value(doc(1.0, 9.0).blocks).unwrap()
    );
    r.reverted(a, &now, &back);
    assert!(r.get(a).unwrap().applied.is_none());
}

#[test]
fn applied_results_revert_from_the_last() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    let b = done(&mut r, RunKind::Optimize, 2);
    let (d0, d1, d2) = (doc(1.0, 2.0), doc(1.5, 2.0), doc(1.5, 3.0));
    r.applied(a, d0.clone(), None);
    r.settle(&d1);
    r.applied(b, d1.clone(), None);
    r.settle(&d2);
    assert!(r.revert_ops(a, &d2).is_err(), "b was applied after a");
    assert!(r.revert_ops(b, &d2).is_ok());
    // 元に戻す（Ctrl+Z）で反映の前の文書に戻れば印が外れる
    r.follow(&d1);
    assert!(r.get(b).unwrap().applied.is_none());
    assert!(r.last_applied(a));
    r.follow(&d0);
    assert!(!r.any_applied());
    // 続けて別の行を入れた: 戻す先は最初の反映の前
    let s = done(&mut r, RunKind::Swap, 3);
    r.applied(s, d0.clone(), Some(0));
    r.settle(&d1);
    r.applied(s, d1, Some(2));
    r.settle(&d2);
    assert_eq!(r.get(s).unwrap().applied.as_ref().unwrap().row, Some(2));
    let ops = r.revert_ops(s, &d2).unwrap();
    assert!(doc_ops::apply(&d2, &ops).unwrap() == d0);
}

/// フォーカスの動きは文書に 1 つなので、「適用済み」は最後に入れたフォーカスカーブだけ。戻せば前のものに戻る
#[test]
fn only_the_last_focus_curve_is_marked_as_applied() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::FocusCurve, 1);
    let b = done(&mut r, RunKind::FocusCurve, 2);
    let (d0, d1, d2) = (doc(1.0, 2.0), doc(1.5, 2.0), doc(1.5, 3.0));
    r.applied(a, d0, None);
    r.settle(&d1);
    assert!(r.applied_text(a).unwrap().1 && r.applied_text(b).is_none());
    r.applied(b, d1.clone(), None);
    r.settle(&d2);
    let (t, on) = r.applied_text(a).unwrap();
    assert!(!on && t.contains(&format!("#{b}")), "{t}");
    assert!(r.applied_text(b).unwrap().1);
    r.follow(&d1);
    assert!(r.applied_text(a).unwrap().1);
}

#[test]
fn the_base_is_the_document_and_the_open_state() {
    let v = GuiView::default();
    let b = Base::of(&doc(1.0, 2.0), &v);
    assert!(b.is(&doc(1.0, 2.0), &v));
    assert!(!b.is(&doc(1.0, 2.5), &v));
    let mut w = v.clone();
    w.state = Some("tele".into());
    assert!(!b.is(&doc(1.0, 2.0), &w));
    // 選択・錠など、系を変えない見え方は見ない
    let mut w = v;
    w.locked = vec!["L".into()];
    assert!(b.is(&doc(1.0, 2.0), &w));
    // 空気に名前が付いただけなら同じ系。名前と一緒に値も変われば別
    let unnamed = |t: f64| {
        let mut p = doc(1.0, t);
        if let Some(lensbench_project::Block::Air { id, .. }) = p.blocks.last_mut() {
            id.clear();
        }
        p
    };
    let v = GuiView::default();
    let b = Base::of(&unnamed(2.0), &v);
    assert!(b.is(&doc(1.0, 2.0), &v));
    assert!(!b.is(&doc(1.0, 2.5), &v));
}

/// 系を変えると前の結果に印が付き、戻すと消える。反映したままの結果と、状態によらないズーム軌跡の見え方の違いには付けない。
/// 違う系から始めた実行を比べると、そのことが分かる
#[test]
fn results_of_an_earlier_system_are_marked() {
    let (v, mut tele) = (GuiView::default(), GuiView::default());
    tele.state = Some("tele".into());
    let mut r = R::default();
    let start = |r: &mut R, k: RunKind, t: f64| {
        let id = r.begin(k, json!({}), false, Some(Base::of(&doc(1.0, t), &v)));
        r.finish(k, 1.0, Ok((Some(1), Summary::default(), false)));
        id
    };
    let a = start(&mut r, RunKind::Tolerance, 2.0);
    let z = start(&mut r, RunKind::Zoom, 2.0);
    let marks = |r: &mut R, p: &Project, v: &GuiView| {
        r.mark_outdated(p, v);
        [a, z].map(|i| r.get(i).unwrap().outdated)
    };
    assert_eq!(marks(&mut r, &doc(1.0, 2.0), &v), [None, None]);
    let rev = r.rev();
    r.mark_outdated(&doc(1.0, 2.0), &v);
    assert_eq!(r.rev(), rev, "nothing changed");
    let old = Some(Outdated::System);
    assert_eq!(marks(&mut r, &doc(1.0, 2.5), &v), [old, old]);
    assert!(r.rev() > rev);
    // 計算に使わない所だけの違いには付けない
    let edited = |k: &str, v: Value| {
        let mut p = serde_json::to_value(doc(1.0, 2.0)).unwrap();
        p[k] = v;
        Project::from_json(&p.to_string()).unwrap()
    };
    let mut noted = serde_json::to_value(&doc(1.0, 2.0).blocks).unwrap();
    noted[1]["surfaces"][0]["comment"] = json!("front");
    for (k, x) in [
        ("name", json!("renamed")),
        (
            "parts",
            json!([{"part": "X1", "price": 10.0, "note": "ordered"}]),
        ),
        ("blocks", noted),
    ] {
        let p = edited(k, x);
        assert_ne!(p, doc(1.0, 2.0), "{k}");
        assert_eq!(marks(&mut r, &p, &v), [None, None], "{k}");
    }
    let p = edited("wavelengths", json!([{"um": 0.6}]));
    assert_eq!(marks(&mut r, &p, &v), [old, old]);
    let view = Some(Outdated::View);
    assert_eq!(marks(&mut r, &doc(1.0, 2.0), &tele), [view, None]);
    // 反映したままの文書では、反映した結果だけが今のもの
    r.applied(z, doc(1.0, 2.0), None);
    r.settle(&doc(1.0, 3.0));
    assert_eq!(marks(&mut r, &doc(1.0, 3.0), &v), [old, None]);
    assert_eq!(marks(&mut r, &doc(1.0, 3.5), &v), [old, old]);
    // 比べる
    let b = start(&mut r, RunKind::Tolerance, 2.0);
    let c = start(&mut r, RunKind::Tolerance, 3.5);
    let differ = |x, y| compare(r.get(x).unwrap(), r.get(y).unwrap()).systems;
    assert!(!differ(a, b) && differ(a, c));
}

#[test]
fn leaving_a_document_keeps_the_running_run() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    let b = r.begin(RunKind::Swap, json!({}), false, None);
    let old = r.leave();
    assert_eq!(r.list().iter().map(|x| x.id).collect::<Vec<_>>(), [b]);
    assert_eq!(old.list().iter().map(|x| x.id).collect::<Vec<_>>(), [a]);
    let c = done(&mut r, RunKind::Optimize, 2);
    assert!(c > b, "ids don't repeat");
    let rev = r.rev();
    r.rejoin(old);
    assert_eq!(r.list().iter().map(|x| x.id).collect::<Vec<_>>(), [a, b]);
    assert!(r.rev() > rev);
    assert_eq!(done(&mut r, RunKind::Zoom, 3), c + 1);
}

#[test]
fn progress_reads_what_the_calculation_reports() {
    let k = RunKind::Optimize;
    assert_eq!(Progress::read(k, &Value::Null, &json!({})), None);
    let p = Progress::read(k, &json!([4.0, 2.0, 1.0]), &json!({})).unwrap();
    assert_eq!((p.done, p.total, p.history.len()), (2, None, 3));
    assert_eq!(p.fraction(), None);
    assert_eq!(p.text(k, &json!({})), "Iteration 2: merit 1.000000e0");
    let g = json!({"starts": 8});
    let p = Progress::read(k, &json!([4.0, 2.0]), &g).unwrap();
    assert_eq!(p.fraction(), Some(0.125));
    assert_eq!(p.text(k, &g), "Start 1 of 8: best merit 2.000000e0");
    let p = Progress::read(RunKind::Tolerance, &json!([3, 12]), &json!({})).unwrap();
    assert_eq!(p.fraction(), Some(0.25));
    assert_eq!(p.text(RunKind::Tolerance, &json!({})), "3 / 12");
    assert_eq!(
        p.text(RunKind::Swap, &json!({})),
        "Set 3/12",
        "the count of sets"
    );
    // 全体の数がまだ 0
    let p = Progress::read(RunKind::Swap, &json!([0, 0]), &json!({})).unwrap();
    assert_eq!(p.fraction(), None);
}

#[test]
fn plans_say_how_much_is_computed() {
    let p = json!({"vars": [{}, {}], "iters": 20, "starts": 4});
    assert_eq!(
        plan_text(RunKind::Optimize, &p),
        "2 variables, up to 20 iterations × 4 start points"
    );
    assert_eq!(
        plan_text(RunKind::Tolerance, &json!({"trials": 50})),
        "50 trials"
    );
    assert_eq!(
        plan_text(RunKind::Thermal, &json!({"temps": [-20.0, 60.0]})),
        "2 temperatures"
    );
}

/// 熱の構成の要点: 焦点のずれは構成 1 からで、符号つきの一番大きいもの。像が無限遠（null）なら出さない
#[test]
fn thermal_summary_takes_the_largest_focus_shift() {
    let at = |t: f64, f: Value| json!({"temperature": t, "pressure": 1.0, "efl": 50.0, "focus": f});
    let r = json!({"configs": [at(20.0, json!(0.5)), at(-20.0, json!(0.2)), at(60.0, json!(0.6))]});
    let s = Summary::of(RunKind::Thermal, &r, (1.0, ""));
    assert_eq!(s.metrics[0].0, "Largest focus shift");
    assert!((s.metrics[0].1 + 0.3).abs() < 1e-12, "{:?}", s.metrics);
    assert_eq!((s.metrics[1].1, s.values.len()), (3.0, 6));
    assert_eq!(s.metrics.len(), 2);
    let mut h = r.clone();
    h["housing_tce"] = json!(23.6);
    let s = Summary::of(RunKind::Thermal, &h, (1.0, ""));
    assert_eq!(s.metrics[2].1, 23.6);
    let r = json!({"configs": [at(20.0, Value::Null), at(60.0, Value::Null)]});
    let s = Summary::of(RunKind::Thermal, &r, (1.0, ""));
    assert_eq!(s.metrics.len(), 1);
}

/// フォーカスカーブの要点は像の評価の最大・ブリージングの最大・表の点の数と、一番近い物体距離での位置
#[test]
fn focus_curve_summary_tells_the_nearest_position() {
    let p = |at: Value, x: f64, merit: f64, b: f64, table: bool| json!({"at": at, "in_table": table, "values": [x], "merit": merit, "breathing": b});
    let curve = |z: Value, k: f64| {
        json!({"zoom": z, "points": [p(Value::Null, 0.0, 0.001, 0.0, true),
            p(json!(600.0), k, 0.004, -0.01, false), p(json!(300.0), 2.0 * k, 0.002, -0.03, true)]})
    };
    let of = |c: Value| {
        let r = json!({"moved": ["G2.shift"], "curves": c});
        Summary::of(RunKind::FocusCurve, &r, (1000.0, "µm"))
    };
    let s = of(json!([curve(Value::Null, 1.0)]));
    let m: Vec<_> = (s.metrics.iter()).map(|m| (m.0.as_str(), m.1)).collect();
    assert_eq!(
        m,
        [
            ("Worst image merit", 4.0),
            ("Largest breathing", 3.0),
            ("Points", 2.0)
        ]
    );
    assert_eq!(
        s.values,
        [("G2.shift (object at 300 mm)".to_string(), json!(2.0))]
    );
    let s = of(json!([curve(json!(50.0), 1.0), curve(json!(100.0), 2.0)]));
    assert_eq!(
        s.values[1],
        (
            "G2.shift (zoom 100, object at 300 mm)".to_string(),
            json!(4.0)
        )
    );
}

/// フォーカスカーブは、ズームの動きが変わったら前のシステムの結果。フォーカスの動きを入れただけなら違わない
#[test]
fn a_focus_curve_is_outdated_by_the_zoom_motion() {
    let with = |m: Value| {
        let mut p = serde_json::to_value(doc(1.0, 2.0)).unwrap();
        p["motions"] = m;
        Project::from_json(&p.to_string()).unwrap()
    };
    let motion = |role: &str, x: f64| {
        json!({"name": role, "role": role, "axis": "free", "at": [0.0, 1.0],
            "values": {if role == "zoom" { "b.t" } else { "a.t" }: [1.0, x]}})
    };
    let v = GuiView::default();
    let mut r = R::default();
    let start = |r: &mut R, k: RunKind| {
        let base = Base::of(&with(json!([motion("zoom", 500.0)])), &v);
        let id = r.begin(k, json!({}), false, Some(base));
        r.finish(k, 1.0, Ok((Some(1), Summary::default(), false)));
        id
    };
    let ids = [RunKind::FocusCurve, RunKind::Zoom].map(|k| start(&mut r, k));
    let mut marks = |m: Value| {
        r.mark_outdated(&with(m), &v);
        ids.map(|i| r.get(i).unwrap().outdated)
    };
    let old = Some(Outdated::System);
    let zoom = motion("zoom", 500.0);
    assert_eq!(marks(json!([zoom, motion("focus", 300.0)])), [None, None]);
    assert_eq!(marks(json!([motion("zoom", 400.0)])), [old, None]);
    assert_eq!(marks(json!([])), [old, None]);
}

/// 当てた後に動きを足しただけなら、当てた結果は前のシステムの結果にならない。値を変えれば前の結果
#[test]
fn a_motion_added_after_applying_keeps_the_result() {
    let v = GuiView::default();
    let mut r = R::default();
    let (was, mut now) = (doc(1.0, 2.0), doc(1.0, 3.0));
    let id = r.begin(RunKind::Zoom, json!({}), false, Some(Base::of(&was, &v)));
    r.finish(RunKind::Zoom, 1.0, Ok((Some(1), Summary::default(), false)));
    r.applied(id, was, None);
    r.settle(&now);
    let m = json!([{"name": "zoom", "role": "zoom", "axis": "free", "at": [0.0, 1.0], "values": {"b.t": [1.0, 2.0]}}]);
    now.motions = serde_json::from_value(m).unwrap();
    r.mark_outdated(&now, &v);
    assert_eq!(r.get(id).unwrap().outdated, None);
    now.aperture.value *= 0.5;
    r.mark_outdated(&now, &v);
    assert_eq!(r.get(id).unwrap().outdated, Some(Outdated::System));
}

/// 解析の種類: 名前から引け、要点は検出したパワー・PST の最大・一番強いゴースト（計算できない値は飛ばす）
#[test]
fn analysis_kinds_and_their_summaries() {
    assert_eq!(RunKind::of_analysis("pst"), Some(RunKind::Pst));
    assert_eq!(RunKind::of_analysis("zoom"), None);
    let of = |k, r: Value| Summary::of(k, &r, (1.0, ""));
    let s = of(
        RunKind::Nsc,
        json!({"budget": {"detected_w": 0.8, "absorbed_w": 0.1, "escaped_w": 0.1}, "path_count": 4,
            "detectors": [{"label": "image", "power_w": 0.8}]}),
    );
    assert_eq!(s.metrics[0], ("Detected power".into(), 0.8, "W".into()));
    assert_eq!(s.values, [("Power on image".to_string(), json!(0.8))]);
    let s = of(
        RunKind::Pst,
        json!({"angles": [{"angle_deg": 0.0, "pst": 1e-3}, {"angle_deg": 5.0, "pst": 2e-3}]}),
    );
    assert_eq!((s.metrics[0].1, s.metrics[1].1), (2e-3, 2.0));
    let g = json!({"ghosts": [{"intensity": 1e-4}, {"intensity": null}, {"intensity": 3e-4}]});
    let s = of(RunKind::Ghost, g);
    assert_eq!((s.metrics[0].1, s.metrics[1].1), (3e-4, 3.0));
    assert!(s.values.is_empty());
}

/// スクリプトの要点は画面の側が数えた数で、題は流した .py か、開いた束のフォルダの名前
#[test]
fn script_summary_and_title() {
    let of = |r: Value| Summary::of(RunKind::Script, &r, (1.0, "")).metrics;
    let m = of(json!({"results": 2, "systems": 1, "jobs": 0, "jobs_failed": 0}));
    assert_eq!(m, [("Results".to_string(), 2.0, String::new())]);
    let m = of(json!({"results": 2, "systems": 1, "jobs": 3, "jobs_failed": 1}));
    assert_eq!((m.len(), m[2].0.as_str(), m[2].1), (3, "Failed jobs", 1.0));
    let mut r = R::default();
    r.begin(RunKind::Script, json!({"script": "mc.py"}), false, None);
    let opened = json!({"script": "mc.py", "opened": "runs/s1"});
    r.begin(RunKind::Script, opened, false, None);
    r.begin(RunKind::Swap, json!({}), false, None);
    let t: Vec<String> = r.list().iter().map(|x| x.title()).collect();
    assert_eq!(t, ["#1 mc.py", "#2 s1", "#3 Lens swap"]);
}

#[test]
fn comparison_lines_up_metrics_values_and_changed_settings() {
    let mut r = R::default();
    let mut run = |params: Value, merit: f64, names: Value, x: Value| {
        let v = json!({"merit": merit, "merit0": 2.0, "iterations": 3, "names": names, "x": x, "own": x});
        let s = Summary::of(RunKind::Optimize, &v, (1000.0, "µm"));
        r.begin(RunKind::Optimize, params, false, None);
        r.finish(RunKind::Optimize, 1.0, Ok((None, s, false)))
            .unwrap()
    };
    let a = run(
        json!({"iters": 5, "terms": [{"type": "ray", "weight": 1.0}]}),
        0.5,
        json!(["a.t", "b.t"]),
        json!([1.0, 2.0]),
    );
    let b = run(
        json!({"iters": 5, "terms": [{"type": "ray", "weight": 2.0}], "qr": true}),
        0.25,
        json!(["b.t"]),
        json!([3.0]),
    );
    let c = compare(r.get(a).unwrap(), r.get(b).unwrap());
    assert_eq!(
        c.metrics[0],
        ("Merit [µm]".into(), Some(json!(500.0)), Some(json!(250.0)))
    );
    assert_eq!(
        c.values,
        [
            ("a.t".to_string(), Some(json!(1.0)), None),
            ("b.t".to_string(), Some(json!(2.0)), Some(json!(3.0))),
        ]
    );
    assert_eq!(
        c.settings,
        [
            (
                "terms[0].weight".to_string(),
                Some(json!(1.0)),
                Some(json!(2.0))
            ),
            ("qr".to_string(), None, Some(json!(true))),
        ]
    );
}

#[test]
fn a_copy_leaves_the_results_and_documents_out() {
    let mut r = R::default();
    let a = r.begin(
        RunKind::Swap,
        json!({"top": 3}),
        false,
        Some(Base::of(&doc(1.0, 2.0), &GuiView::default())),
    );
    let s = Summary::of(RunKind::Swap, &json!({"count": 4, "done": 4}), (1.0, ""));
    r.finish(RunKind::Swap, 1.0, Ok((Some(9), s, false)));
    r.applied(a, doc(1.0, 2.0), Some(1));
    r.settle(&doc(1.5, 2.0));
    let v = serde_json::to_value(&r).unwrap();
    assert!(!v.to_string().contains("blocks"), "{v}");
    let mut w: R = serde_json::from_value(v).unwrap();
    let x = w.get(a).unwrap();
    assert_eq!(x.result, None);
    assert_eq!(x.applied.as_ref().unwrap().row, Some(1));
    assert_eq!(x.summary, r.get(a).unwrap().summary);
    assert_eq!(w.rev(), r.rev());
    // 結果を入れても版は進まない
    for (_, x) in w.results_mut() {
        *x = Some(9);
    }
    assert_eq!(w.rev(), r.rev());
}

/// 値の一部が入った後に残りが断られたら、入った一部だけを戻す操作になり、印が外れて理由が残る
#[test]
fn a_half_applied_result_is_taken_back() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    r.applied(a, doc(1.0, 2.0), None);
    r.half_applied(&doc(1.5, 2.0));
    assert!(r.revert_ops(a, &doc(1.5, 2.0)).is_err());
    // 返事を待つ間に変えた別の間隔は残る
    let now = doc(1.5, 3.0);
    let ops = r.give_up(&now, "refused");
    let back = lensbench_project::doc_ops::apply(&now, &ops).unwrap();
    assert!(back == doc(1.0, 3.0));
    let x = r.get(a).unwrap();
    assert!(x.applied.is_none() && x.note.as_deref() == Some("refused"));
    // 一部も入っていなければ戻す物は無く、待っていなければ何もしない
    r.applied(a, doc(1.0, 2.0), None);
    r.half_applied(&doc(1.0, 2.0));
    r.follow(&doc(1.0, 2.0));
    assert!(r.get(a).unwrap().applied.is_some());
    assert!(r.give_up(&doc(1.0, 2.0), "refused").is_empty());
    assert!(r.give_up(&doc(1.0, 2.0), "refused").is_empty());
}

/// 待つ間に反映した所そのものを変えていて、入った一部を戻せない: 印と理由を残す（黙って適用していないことにしない）
#[test]
fn a_half_applied_result_that_cannot_be_taken_back_stays_marked() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    r.applied(a, doc(1.0, 2.0), None);
    r.half_applied(&doc(1.5, 2.0));
    assert!(r.give_up(&doc(1.7, 2.0), "refused").is_empty());
    let x = r.get(a).unwrap();
    let note = x.note.as_deref().unwrap_or_default();
    assert!(x.applied.is_some());
    assert!(
        note.starts_with("refused\n") && note.contains("use Undo"),
        "{note}"
    );
    // 後の変更を戻せば、入った一部も戻せる
    let half = doc(1.5, 2.0);
    let ops = r.revert_ops(a, &half).unwrap();
    assert!(doc_ops::apply(&half, &ops).unwrap() == doc(1.0, 2.0));
}

/// 状態 states を持つ文書
fn with_states(t1: f64, states: Value) -> Project {
    let mut v = serde_json::to_value(doc(t1, 2.0)).unwrap();
    v["states"] = states;
    Project::from_json(&v.to_string()).unwrap()
}

/// before → after と反映した実行を、文書 now で戻した文書
fn reverted(before: &Project, after: &Project, now: &Project) -> Result<Project, String> {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    r.applied(a, before.clone(), None);
    r.settle(after);
    let ops = r.revert_ops(a, now)?;
    Ok(doc_ops::apply(now, &ops).unwrap())
}

/// 反映した値を後から変えていれば断り、後の変更を消さない。反映より前の文書に一度に戻っていても、反映の前の値を書かない
#[test]
fn reverting_never_drops_a_later_edit() {
    let (b, a) = (doc(1.0, 2.0), doc(1.5, 2.0));
    assert!(reverted(&b, &a, &doc(9.0, 2.0)).is_err());
    assert!(reverted(&doc(2.0, 2.0), &a, &b).is_err());
    assert!(reverted(&b, &a, &doc(1.5, 7.0)).unwrap() == doc(1.0, 7.0));
}

/// 状態の値の反映は、ほかの状態を変えた・状態を足した・消した後でも戻せて、その変更が残る
#[test]
fn reverting_state_values_keeps_the_other_states() {
    let s = |n: &str, t: f64| json!({ "name": n, "set": { "a": { "t": t } } });
    let b = with_states(1.0, json!([s("w", 1.0), s("t", 3.0)]));
    let a = with_states(1.0, json!([s("w", 1.5), s("t", 3.0)]));
    let now = with_states(1.0, json!([s("new", 5.0), s("w", 1.5), s("t", 4.0)]));
    let want = with_states(1.0, json!([s("new", 5.0), s("w", 1.0), s("t", 4.0)]));
    assert!(reverted(&b, &a, &now).unwrap() == want);
    let now = with_states(1.0, json!([s("w", 1.5)]));
    assert!(reverted(&b, &a, &now).unwrap() == with_states(1.0, json!([s("w", 1.0)])));
    // 反映した状態そのものを変えた・消したなら断る
    let now = with_states(1.0, json!([s("w", 2.0), s("t", 3.0)]));
    assert!(reverted(&b, &a, &now).is_err());
    let now = with_states(1.0, json!([s("t", 3.0)]));
    assert!(reverted(&b, &a, &now).is_err());
}

/// 反映がブロックを入れ替えても、後の別の所の変更は残る。入れ替えたブロックを変えていれば断る
#[test]
fn reverting_a_replaced_block_keeps_edits_elsewhere() {
    let with = |id: &str, f: f64, t2: f64| {
        let mut v = serde_json::to_value(doc(1.0, t2)).unwrap();
        v["blocks"][1] = json!({ "type": "surfaces", "id": id,
            "surfaces": [{ "action": { "paraxial": { "f": f } } }] });
        Project::from_json(&v.to_string()).unwrap()
    };
    let (b, a) = (with("L", 50.0, 2.0), with("M", 60.0, 2.5));
    assert!(reverted(&b, &a, &a).unwrap() == b);
    let mut now = a.clone();
    now.aperture.value = 3.0;
    let mut want = b.clone();
    want.aperture.value = 3.0;
    assert!(reverted(&b, &a, &now).unwrap() == want);
    assert!(reverted(&b, &a, &with("M", 70.0, 2.5)).is_err());
}

/// 同じ実行の別の組を続けて入れた: 間に変えた所は、戻しても残る
#[test]
fn a_second_row_keeps_the_edit_between() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Swap, 1);
    r.applied(a, doc(1.0, 2.0), Some(0));
    r.settle(&doc(1.5, 2.0));
    assert!(*r.before_of(a, &doc(1.5, 2.0)).unwrap() == doc(1.0, 2.0));
    assert!(r.before_of(a, &doc(1.5, 7.0)).is_none());
    r.applied(a, doc(1.5, 7.0), Some(1));
    r.settle(&doc(1.6, 7.0));
    let now = doc(1.6, 7.0);
    let ops = r.revert_ops(a, &now).unwrap();
    assert!(doc_ops::apply(&now, &ops).unwrap() == doc(1.0, 7.0));
}

/// 残りの返事を待つ間に文書を替えて戻った: 入っていた一部を元に戻せる。遅れた返事は替えた先の文書を変えない
#[test]
fn leaving_while_values_are_pending_stays_revertible() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    r.applied(a, doc(1.0, 2.0), None);
    r.half_applied(&doc(1.5, 2.0));
    let old = r.leave();
    assert!(r.give_up(&doc(3.0, 3.0), "late").is_empty());
    r.rejoin(old);
    let now = doc(1.5, 2.0);
    let ops = r.revert_ops(a, &now).unwrap();
    assert!(doc_ops::apply(&now, &ops).unwrap() == doc(1.0, 2.0));
}

/// 2 つ反映した後、両方の前の文書へ一度に戻ったら、両方の印が外れる
#[test]
fn going_back_past_two_results_clears_both() {
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    r.applied(a, doc(1.0, 2.0), None);
    r.settle(&doc(1.5, 2.0));
    let b = done(&mut r, RunKind::Swap, 2);
    r.applied(b, doc(1.5, 2.0), Some(0));
    r.settle(&doc(1.5, 3.0));
    r.follow(&doc(1.0, 2.0));
    assert!(!r.any_applied());
}

/// 元に戻した反映を、やり直すと印も戻る。反映を戻すボタンの後も、元に戻す・やり直すに合わせて印が付いて外れる
#[test]
fn redoing_puts_the_mark_back() {
    let row = |r: &R, id| r.get(id).unwrap().applied.as_ref().map(|a| a.row);
    let mut r = R::default();
    let a = done(&mut r, RunKind::Optimize, 1);
    let s = done(&mut r, RunKind::Swap, 2);
    let docs = [doc(1.0, 2.0), doc(1.5, 2.0), doc(1.6, 2.0), doc(1.7, 2.0)];
    r.applied(a, docs[0].clone(), None);
    r.settle(&docs[1]);
    // 同じ実行の別の組を続けて入れる
    for k in [0, 1] {
        r.applied(s, docs[k + 1].clone(), Some(k));
        r.settle(&docs[k + 2]);
    }
    let want = [
        (None, None),
        (Some(None), None),
        (Some(None), Some(Some(0))),
        (Some(None), Some(Some(1))),
    ];
    for k in [2, 1, 0, 1, 2, 3, 0, 3] {
        r.follow(&docs[k]);
        assert_eq!((row(&r, a), row(&r, s)), want[k], "{k}");
    }
    // やり直した後も、後のものから戻せる
    assert!(r.last_applied(s) && !r.last_applied(a));
    // 後で別の所を変えてから、反映を戻すボタンで戻す
    let edited = doc(1.7, 9.0);
    r.follow(&edited);
    let ops = r.revert_ops(s, &edited).unwrap();
    let back = doc_ops::apply(&edited, &ops).unwrap();
    r.reverted(s, &edited, &back);
    r.follow(&back);
    assert_eq!((row(&r, a), row(&r, s)), want[1]);
    r.follow(&edited);
    assert_eq!((row(&r, a), row(&r, s)), want[3]);
    r.follow(&back);
    assert_eq!((row(&r, a), row(&r, s)), want[1]);
}

/// もう一度反映を試す前に、前に断った理由を消す。値は要素の物だけ、光の進む向きで書いたものを出す
#[test]
fn a_retry_clears_the_old_reason() {
    let mut r = R::default();
    let id = r.begin(RunKind::Optimize, json!({}), false, None);
    r.get_mut(id).unwrap().note = Some("old".into());
    r.clear_note(id);
    assert_eq!(r.get(id).unwrap().note, None);
    let v =
        json!({"merit": 1.0, "names": ["bfl.t", "7.t"], "x": [-60.0, -5.0], "own": [60.0, 5.0]});
    let s = Summary::of(RunKind::Optimize, &v, (1.0, ""));
    assert_eq!(
        s.values,
        [
            ("bfl.t".to_string(), json!(60.0)),
            ("7.t".to_string(), json!(-5.0))
        ]
    );
}
