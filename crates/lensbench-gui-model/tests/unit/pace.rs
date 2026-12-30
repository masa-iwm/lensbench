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
