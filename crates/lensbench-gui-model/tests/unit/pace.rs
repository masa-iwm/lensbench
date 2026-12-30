//! 値を動かしている間の解析の回し方

use lensbench_gui_model::pace::*;
use serde_json::{json, Map, Value};
use web_time::{Duration, Instant};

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
    // 焦点・視野の掃引は、求め方が受け付ける格子だけ
    let keys = |cmd: &str, v: Value| {
        let a = coarse_args(cmd, &m(v.clone()), || None).unwrap_or_default();
        let new = a.keys().filter(|k| v.get(k.as_str()).is_none());
        new.cloned().collect::<Vec<_>>()
    };
    for cmd in ["mtf-field", "mtf-focus", "mtf-map"] {
        assert_eq!(keys(cmd, json!({})), ["n"]);
        assert_eq!(keys(cmd, json!({ "method": "geometric" })), ["n"]);
        let huygens = keys(cmd, json!({ "method": "huygens" }));
        assert_eq!(huygens, ["pupil", "image"]);
    }
    for cmd in ["encircled", "line-spread"] {
        assert_eq!(keys(cmd, json!({})), ["pupil", "image"]);
        assert_eq!(keys(cmd, json!({ "method": "geometric" })), ["n"]);
    }
    // 格子の効かない量の表は下書きにしない
    assert_eq!(keys("iris-table", json!({})), ["n"]);
    assert!(keys("iris-table", json!({ "quantity": "spot" })).is_empty());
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

/// 粗くできる解析の全部を、受け付ける設定の組（選ぶ設定とチェックの 2 つずつ）ごとに、下書きの引数で実際に回せる
#[test]
fn drafts_run_with_every_accepted_setting() {
    use lensbench_analysis::registry::{Analyses, Cx, ParamTy};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opts = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opts);
    let s = s.unwrap();
    let cx = Cx::new(&s);
    let mut drafted = Vec::new();
    for a in Analyses::builtin().iter() {
        let cmd = a.meta().name;
        if !has_coarse(cmd) {
            continue;
        }
        let base = match cmd {
            "mtf-focus" | "mtf-field" => json!({ "freqs": [20.0], "points": 2, "wave": 1 }),
            "mtf-map" => json!({ "freqs": [20.0], "nx": 2, "ny": 1, "wave": 1 }),
            "iris-table" => json!({ "points": 2, "f_numbers": [8.0], "wave": 1 }),
            "mtf" | "huygens-mtf" => json!({ "field": 1, "freq_steps": 2, "wave": 1 }),
            _ => json!({ "field": 1, "wave": 1 }),
        };
        let mut picks: Vec<Vec<(String, Value)>> = Vec::new();
        for p in a.params() {
            let values = match p.ty {
                ParamTy::Choice => p.choices.iter().map(|c| json!(c)).collect(),
                ParamTy::Flag => vec![json!(false), json!(true)],
                _ => continue,
            };
            picks.push(values.into_iter().map(|v| (p.name.clone(), v)).collect());
        }
        let mut sets = Vec::new();
        for (i, x) in picks.iter().enumerate() {
            for y in &picks[i + 1..] {
                sets.extend(x.iter().flat_map(|u| y.iter().map(move |v| [u, v])));
            }
        }
        for set in sets {
            let mut p = base.clone();
            for (k, v) in set {
                p[k] = v.clone();
            }
            let args = request_args(cmd, &mut p);
            let Some(draft) = coarse_args(cmd, &args, || None) else {
                continue;
            };
            let Err(e) = a.run_json(&cx, &Value::Object(draft.clone())) else {
                drafted.push(cmd);
                continue;
            };
            // 下書きの前から受け付けない組は見ない
            assert!(
                a.run_json(&cx, &Value::Object(args)).is_err(),
                "{cmd} {draft:?}: {e}"
            );
        }
    }
    drafted.dedup();
    let all = Analyses::builtin().iter().map(|a| a.meta().name);
    assert_eq!(drafted, all.filter(|c| has_coarse(c)).collect::<Vec<_>>());
}

/// 計測の 1 行: 本来の結果は変更からの時間も、粗い格子の下書きはそのことを出す
#[test]
fn the_timing_line_tells_a_draft() {
    assert_eq!(took(12.4, None, false), "Computed in 12 ms");
    let after = "Computed in 12 ms, 1500 ms after the change";
    assert_eq!(took(12.4, Some(1500.2), false), after);
    assert_eq!(took(8.0, Some(20.0), true), "Coarse grid in 8 ms");
}

fn no() -> bool {
    false
}

/// スライダーを動かしている間: 重い解析も時間の割合の中で回し、同じ位置では 1 回だけ。軽い解析は位置ごとに回す
#[test]
fn sliding_runs_heavy_analyses_at_a_bounded_rate() {
    let mut t = DocTiming::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let full = Some(Grid::Full);
    assert_eq!(t.while_sliding(1, 7, Some(1.0), no, at(0)), full);
    assert_eq!(t.while_sliding(1, 8, Some(100.0), no, at(0)), full);
    assert_eq!(t.while_sliding(1, 8, Some(100.0), no, at(0)), None);
    assert!(t.ran(1, 8));
    // 1 つの位置で使う時間の上限を超える分は、次の位置へ回す
    assert_eq!(t.while_sliding(1, 9, Some(TURN_MS), no, at(0)), None);
    // 結果の無いパネルは待つ
    assert_eq!(t.while_sliding(1, 10, None, no, at(0)), None);
    // 同じ重い解析は、前回の計算時間の 4 倍を空ける
    assert_eq!(t.while_sliding(2, 8, Some(100.0), no, at(399)), None);
    assert_eq!(t.while_sliding(2, 7, Some(1.0), no, at(399)), full);
    assert_eq!(t.while_sliding(2, 9, Some(TURN_MS), no, at(399)), full);
    assert_eq!(t.while_sliding(3, 8, Some(100.0), no, at(400)), full);
    // 粗くできる重い解析は下書きで。止まったら本来の格子でも回す
    let coarse = t.while_sliding(4, 11, Some(900.0), || true, at(500));
    assert_eq!(coarse, Some(Grid::Coarse));
    assert!(!t.ran(4, 11));
    // 下書きの間隔は、下書きの計算時間から
    t.finished(11, 50.0, true);
    let next = |t: &mut DocTiming, gen, ms| t.while_sliding(gen, 11, Some(900.0), || true, at(ms));
    assert_eq!(next(&mut t, 5, 699), None);
    assert_eq!(next(&mut t, 6, 700), Some(Grid::Coarse));
}

/// 次の位置は、今の位置で頼んだ解析が終わるまで待つ。上限を過ぎたら 1 度だけ「やめる」を返し、回っていた解析だけを
/// しばらく試さない（待っていただけの解析は次の位置で回す）
#[test]
fn sliding_waits_for_the_analyses_of_a_position() {
    let mut t = DocTiming::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let hold = HOLD.as_millis() as u64;
    let full = Some(Grid::Full);
    assert_eq!(t.holds(1, |_| true, at(0)), Hold::Free);
    for id in [7, 8, 9] {
        assert_eq!(t.while_sliding(1, id, Some(1.0), no, at(0)), full);
    }
    assert_eq!(t.holds(1, |_| true, at(hold - 1)), Hold::Wait);
    // 1 つ終われば、次の解析の分をまた待つ
    assert_eq!(t.holds(1, |id| id != 7, at(hold)), Hold::Wait);
    assert_eq!(t.holds(1, |id| id != 7, at(2 * hold - 1)), Hold::Wait);
    assert_eq!(t.holds(1, |id| id != 7, at(2 * hold)), Hold::Over);
    assert_eq!(t.holds(1, |_| true, at(2 * hold)), Hold::Free);
    // やめた解析は、この位置で止まれば回し直す。動かしている間はこの位置では頼まない
    assert!(t.ran(1, 7) && !t.ran(1, 8) && !t.ran(1, 9));
    assert_eq!(t.while_sliding(1, 9, Some(1.0), no, at(2 * hold)), None);
    // 次の位置: 回っていた 8 だけ間を空け、続けて終わらなければ倍にする
    let retry = RETRY.as_millis() as u64;
    let end = 2 * hold;
    assert_eq!(t.while_sliding(2, 9, Some(1.0), no, at(end)), full);
    assert_eq!(
        t.while_sliding(2, 8, Some(1.0), no, at(end + retry - 1)),
        None
    );
    assert_eq!(t.while_sliding(3, 8, Some(1.0), no, at(end + retry)), full);
    let end = end + retry + hold;
    assert_eq!(t.holds(3, |_| true, at(end)), Hold::Over);
    assert_eq!(
        t.while_sliding(4, 8, Some(1.0), no, at(end + 2 * retry - 1)),
        None
    );
    assert_eq!(
        t.while_sliding(5, 8, Some(1.0), no, at(end + 2 * retry)),
        full
    );
    // 終われば、また位置ごとに回す
    t.finished(8, 1.0, false);
    assert_eq!(t.holds(5, |_| false, at(end + 2 * retry)), Hold::Free);
    assert_eq!(
        t.while_sliding(6, 8, Some(1.0), no, at(end + 2 * retry)),
        full
    );
}
