//! フォーカスカーブの実行の試験: 設定の欄と計算に渡す JSON、結果の表と図、文書に入れる操作

use lensbench_design::views::FocusView;
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_model::run_apply::focus::apply_ops;
use lensbench_gui_model::run_out::{focus::parts, Cell, Grid, Part};
use lensbench_gui_model::run_set::focus::{
    gap_note, params, saved, sheet::VarSheet, var_names, zoom_text,
};
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::sets::Sets;
use lensbench_project::motions::Motion;
use lensbench_project::{FocusSaved, FocusVarRow, Project};
use serde_json::{json, Value};

fn row(name: &str, ratio: &str) -> FocusVarRow {
    FocusVarRow {
        name: name.into(),
        ratio: ratio.into(),
        ..Default::default()
    }
}

/// 欄の字が計算の設定になる: 比のある行は linked、空の遠い方は無限遠、並びを書けば範囲は使わない。足りない物・数でない
/// 字は理由を言う
#[test]
fn settings_become_params() {
    assert!(saved(&FocusSaved::default()).is_none());
    let mut s = FocusSaved::default();
    assert!(params(&s).unwrap_err().contains("moves for focusing"));
    s.vars = vec![row("G2.shift", ""), row("", ""), row("G4.shift", "-0.5")];
    s.vars[0].hi = "20".into();
    assert!(params(&s).unwrap_err().contains("nearest object distance"));
    s.near = "300".into();
    let p = params(&s).unwrap();
    assert_eq!(p["vars"], json!([{"name": "G2.shift", "hi": 20.0}]));
    assert_eq!(p["linked"], json!([{"name": "G4.shift", "ratio": -0.5}]));
    assert_eq!((&p["near"], &p["far"]), (&json!(300.0), &Value::Null));
    assert!(p.get("state").is_none() && p.get("distances").is_none());
    // 間隔の下限が効くのは、比の無い量が 2 つ以上のときだけ
    assert!(gap_note(&s).is_some());
    s.vars[1].name = "G3.shift".into();
    s.min_gap = 0.5;
    assert!(gap_note(&s).is_none());
    assert_eq!(params(&s).unwrap()["min_gap"], 0.5);
    s.distances = "inf, 2000,500".into();
    s.zoom = "50, 100".into();
    s.state = "wide".into();
    let p = params(&s).unwrap();
    assert_eq!(p["distances"], json!([null, 2000.0, 500.0]));
    assert_eq!(p["zoom"], json!([50.0, 100.0]));
    assert!(p.get("near").is_none() && p["state"] == "wide");
    s.distances = "300 mm".into();
    let e = params(&s).unwrap_err();
    assert!(
        e.contains("Object distances") && e.contains("300 mm"),
        "{e}"
    );
    let back: FocusSaved = serde_json::from_value(saved(&s).unwrap()).unwrap();
    assert_eq!(back, s);
    // 読めない設定は、足りない物より先に数の誤りを言う（保存する形はそのまま）
    let mut sets = Sets::default();
    sets.load(RunKind::FocusCurve, &saved(&s).unwrap()).unwrap();
    assert!(sets.view().params(RunKind::FocusCurve, &[]).is_err());
    assert_eq!(sets.view().design()["focus_curve"], saved(&s).unwrap());
}

/// 動かす量の表: 比を書いた行の範囲は使わない。候補は群の移動と名前のある間隔だけ
#[test]
fn the_table_of_moving_values() {
    let sys = Sys {
        units: vec!["G2".into()],
        ..Default::default()
    };
    let mut vars = vec![row("G2.shift", "")];
    let mut t = VarSheet {
        vars: &mut vars,
        sys: &sys,
        doc: None,
        names: var_names(&sys),
    };
    assert_eq!(t.names.len(), 1, "{:?}", t.names);
    assert!(t.cell(0, 1).ro.is_none());
    t.set(0, 1, "-3").unwrap();
    t.set(0, 3, " 0.5 ").unwrap();
    assert!(t.set(0, 3, "x").is_err());
    assert!(t.cell(0, 1).ro.is_some() && t.cell(0, 0).ro.is_none());
    assert_eq!((vars[0].lo.as_str(), vars[0].ratio.as_str()), ("-3", "0.5"));
}

fn motion(name: &str, role: &str) -> Value {
    json!({"name": name, "role": role, "axis": "object_distance", "at": [null, 300.0],
        "values": {"G2.shift": [0.0, 1.5]}})
}

fn view(zooms: &[Option<f64>]) -> FocusView {
    let p = |at: Value, x: f64, table: bool| {
        json!({"at": at, "in_table": table, "values": [2.0 + x], "pmag": null, "efl": 50.0,
            "half_angle": 20.0, "breathing": -0.01 * x, "total_track": 80.0, "wfno": null,
            "illumination": 0.4, "merit": 0.002, "defocus": 1e-5})
    };
    let curve = |z: &Option<f64>| {
        json!({"zoom": z, "points": [p(Value::Null, 0.0, true), p(json!(600.0), 0.7, false),
            p(json!(300.0), 1.5, true)]})
    };
    let spread = match zooms.len() {
        1 => json!({}),
        _ => json!({"G2.shift": 0.25}),
    };
    serde_json::from_value(
        json!({"motion": motion("focus", "focus"), "moved": ["G2.shift"],
        "zoom": null, "curves": zooms.iter().map(curve).collect::<Vec<_>>(),
        "zoom_spread": spread, "skipped": 0, "notes": []}),
    )
    .unwrap()
}

fn grid(p: &Part) -> &Grid {
    match p {
        Part::Grid(g) => g,
        _ => panic!("not a table: {p:?}"),
    }
}

/// 結果の表は表の点だけで、無限遠は ∞、無い値は —。図の横軸は物体距離の逆数、縦は一番遠い点からの動き
#[test]
fn results_of_one_curve() {
    let p = parts(&view(&[None]), (1000.0, "µm"));
    let g = grid(&p[0]);
    assert_eq!(g.rows.len(), 2);
    let texts = |r: &[Cell]| -> Vec<String> {
        let one = |c: &Cell| match c {
            Cell::Text(t) => t.clone(),
            c => panic!("{c:?}"),
        };
        r.iter().map(one).collect()
    };
    assert_eq!(texts(&g.rows[0])[..2], ["∞", "2"]);
    assert_eq!(
        texts(&g.rows[1]),
        ["300", "3.5", "—", "50", "-1.5", "80", "—", "40", "2", "0.01"]
    );
    assert_eq!(g.head.len(), 10);
    let Part::Plot(m) = &p[1] else {
        panic!("no plot")
    };
    assert_eq!(m.lines.len(), 1);
    let last = m.lines[0].points[1];
    assert!(
        (last[0] - 1000.0 / 300.0).abs() < 1e-12 && last[1] == 1.5,
        "{last:?}"
    );
    let Part::Plot(b) = &p[2] else {
        panic!("no plot")
    };
    assert!((b.lines[0].points[1][1] + 1.5).abs() < 1e-12);
    // 点の間の確かめは畳む
    let Some(Part::Fold {
        parts: between,
        open: false,
        ..
    }) = p.last()
    else {
        panic!("{:?}", p.last())
    };
    assert_eq!(grid(&between[0]).rows.len(), 1);
}

/// ズームの位置ごとの表は畳み、図は両端を入れた 5 つまで
#[test]
fn results_of_a_zoom() {
    let z: Vec<_> = (0..9).map(|k| Some(50.0 + 10.0 * k as f64)).collect();
    let p = parts(&view(&z), (1000.0, "µm"));
    let folds = p.iter().filter(|x| matches!(x, Part::Fold { .. })).count();
    assert_eq!(folds, 10);
    let Some(Part::Plot(m)) = p.iter().find(|x| matches!(x, Part::Plot(_))) else {
        panic!("no plot")
    };
    let names: Vec<_> = m.lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        [50, 70, 90, 110, 130].map(|z| format!("G2.shift ({z})"))
    );
    assert_eq!(m.title.as_deref(), Some("5 of 9 zoom positions"));
    assert!(p
        .iter()
        .any(|x| matches!(x, Part::Line { text, .. } if text.contains("0.25 mm"))));
}

fn doc(motions: Value) -> Project {
    let lens = json!({"type": "lens", "id": "L1", "source": {"surfaces": [
        {"radius": 50.0, "t": 3.0, "medium": "N-BK7"}, {"radius": -50.0}]}});
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [{"type": "group", "id": "G2", "blocks": [lens]}, {"type": "air", "id": "back", "t": 40.0}],
        "motions": motions,
    });
    Project::from_json(&p.to_string()).unwrap()
}

/// 文書に入れると、フォーカスの動きを（名前が違っても）置き換え、ズームの動きは残す
#[test]
fn the_curve_replaces_the_focus_motion() {
    let r = view(&[None]);
    let mut zoom = motion("zoom", "zoom");
    zoom["axis"] = json!("free");
    zoom["at"] = json!([0.0, 1.0]);
    zoom["values"] = json!({"back.t": [40.0, 45.0]});
    let names = |m: Value| -> Vec<Motion> {
        let t = doc(m);
        let t = lensbench_project::doc_ops::apply(&t, &apply_ops(&t, &r)).unwrap();
        t.motions
    };
    assert_eq!(names(json!([])), std::slice::from_ref(&r.motion));
    let old = names(json!([motion("old", "focus"), zoom]));
    assert_eq!(
        (old.len(), &old[0], old[1].name.as_str()),
        (2, &r.motion, "zoom")
    );
    assert_eq!(zoom_text(&doc(json!([]))), None);
    let t = zoom_text(&doc(json!([zoom]))).unwrap();
    assert!(t.contains("zoom (0 to 1)"), "{t}");
}

/// 解けなかった理由は、表より先に注意の色で出す（表の下に出すと、空の表だけが見える）
#[test]
fn notes_come_before_the_table() {
    let r = FocusView {
        notes: vec!["no focus".into()],
        ..view(&[None])
    };
    let p = parts(&r, (1.0, "mm"));
    assert!(
        matches!(&p[0], Part::Line { text: t, look: lensbench_gui_model::run_out::Look::Warn, .. } if t == "no focus"),
        "{:?}",
        p[0]
    );
    assert!(p.len() > 1);
}
