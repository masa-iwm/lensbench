//! 値を動かしている間の解析の回し方

use lensbench_gui_model::pace::*;
use serde_json::{json, Map, Value};

/// 回折 MTF の要求だけ、点数も上限も書いていなければ上限を足す
#[test]
fn mtf_requests_cap_the_automatic_points() {
    let mut a = Map::new();
    cap_mtf_points("mtf", &mut a);
    assert_eq!(a.get("n_max"), Some(&json!(GUI_MTF_N_MAX)));
    for given in [json!({"n": 64}), json!({"n_max": 1024})] {
        let mut a = given.as_object().unwrap().clone();
        cap_mtf_points("mtf", &mut a);
        assert_eq!(Value::Object(a), given);
    }
    let mut a = Map::new();
    cap_mtf_points("mtf-focus", &mut a);
    assert!(a.is_empty());
}

/// 軽い解析は世代ごとに 1 回本来の格子で、重い FFT 系は粗い格子で回す。結果の無い解析・粗くできない重い解析は待つ
#[test]
fn while_moving_runs_each_panel_once_per_system() {
    let mut t = DocTiming::default();
    let no = || -> bool { panic!("asked about a light analysis") };
    assert_eq!(t.while_moving(1, 7, Some(LIGHT_MS), no), Some(Grid::Full));
    assert_eq!(t.while_moving(1, 7, Some(LIGHT_MS), no), None);
    assert!(t.ran(1, 7) && !t.ran(1, 8));
    assert_eq!(t.while_moving(1, 8, None, no), None);
    let heavy = Some(LIGHT_MS + 1.0);
    assert_eq!(t.while_moving(1, 8, heavy, || false), None);
    assert_eq!(t.while_moving(1, 8, heavy, || true), Some(Grid::Coarse));
    assert_eq!(t.while_moving(1, 8, heavy, || true), None);
    // 下書きを出しただけの解析は、止まってから本来の格子で回す
    assert!(!t.ran(1, 8));
    t.rested(1);
    assert!(!t.ran(1, 7));
    // 系が変われば、また 1 回ずつ
    assert_eq!(t.while_moving(1, 7, Some(1.0), no), Some(Grid::Full));
    assert_eq!(t.while_moving(2, 7, Some(1.0), no), Some(Grid::Full));
    assert_eq!(t.while_moving(2, 8, heavy, || true), Some(Grid::Coarse));
}

/// 指定のない格子・上限より大きい格子だけ粗くし、何も粗くしなければ下書きにしない
#[test]
fn coarse_args_only_when_it_coarsens() {
    let m = |v: Value| v.as_object().unwrap().clone();
    let a = coarse_args("psf", &m(json!({ "field": 1 })), || None).unwrap();
    assert_eq!(a["pupil"], json!(COARSE_GRID));
    let a = coarse_args(
        "huygens-mtf",
        &m(json!({ "pupil": 32, "image": 256 })),
        || None,
    )
    .unwrap();
    assert_eq!(
        (a["pupil"].clone(), a["image"].clone()),
        (json!(32), json!(64))
    );
    assert!(coarse_args("mtf", &m(json!({ "n": 32 })), || None).is_none());
    assert!(coarse_args("psf", &m(json!({ "pupil": 64 })), || None).is_none());
    assert!(coarse_args("spot", &Map::new(), || None).is_none());
    assert!(has_coarse("encircled") && !has_coarse("wavefront"));
    // 前回の自動の点数が上限以下なら粗くしない（A0 の mtf は視野ごとに 32〜49）。上限より大きければ粗くする
    let auto = |n: u64| json!({ "mtf": [{ "field": 1, "pupil": 32 }, { "field": 2, "pupil": n }] });
    assert!(coarse_args("mtf", &Map::new(), || auto_points("mtf", &auto(49))).is_none());
    let a = coarse_args("mtf", &Map::new(), || auto_points("mtf", &auto(301))).unwrap();
    assert_eq!(a["n"], json!(COARSE_GRID));
    let psf = json!({ "sampling": [{ "field": 1, "pupil": 48 }] });
    assert!(coarse_args("psf", &Map::new(), || auto_points("psf", &psf)).is_none());
    // 自動の点数を書かない解析は今までどおり
    assert!(coarse_args("encircled", &Map::new(), || auto_points("encircled", &psf)).is_some());
}

/// 計測の 1 行: 本来の結果は変更からの時間も、粗い格子の下書きはそのことを出す
#[test]
fn the_timing_line_tells_a_draft() {
    assert_eq!(took(12.4, None, false), "Computed in 12 ms");
    let after = "Computed in 12 ms, 1500 ms after the change";
    assert_eq!(took(12.4, Some(1500.2), false), after);
    assert_eq!(took(8.0, Some(20.0), true), "Coarse grid in 8 ms");
}
