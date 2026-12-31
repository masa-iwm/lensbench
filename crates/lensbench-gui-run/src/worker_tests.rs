//! worker の試験（worker.rs から分けた）
use super::*;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

static STARTED: AtomicBool = AtomicBool::new(false);
static LOADED: AtomicBool = AtomicBool::new(false);

/// 中断を頼まれるまで回る解析（"spin"）と、すぐ終わる要求
fn fake(
    _s: &lensbench_engine::Session,
    c: &Call,
    _t: Option<usize>,
) -> Result<(Answer, Arrays), CallErr> {
    let m = c.method();
    if m == "spin" {
        STARTED.store(true, Ordering::SeqCst);
        let t0 = Instant::now();
        while !lensbench_core::par::cancelled() {
            if t0.elapsed() > Duration::from_secs(2) {
                return Ok((Value::from("timeout").into(), Vec::new()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        return Err("cancelled".into());
    }
    // 時間のかかる系の読み込みと、それが終わっていたかを返す要求
    if m == "slowload" {
        std::thread::sleep(Duration::from_millis(100));
        LOADED.store(true, Ordering::SeqCst);
    }
    // 自分が中断を頼まれたかを返す長い計算
    if m == "hold" {
        std::thread::sleep(Duration::from_millis(200));
        return Ok((
            Value::from(lensbench_core::par::cancelled()).into(),
            Vec::new(),
        ));
    }
    if m == "slow" {
        std::thread::sleep(Duration::from_millis(300));
    }
    if m == "loaded" {
        return Ok((
            Value::from(LOADED.load(Ordering::SeqCst)).into(),
            Vec::new(),
        ));
    }
    Ok((Value::from(m).into(), Vec::new()))
}

fn wait_all(w: &mut Worker, n: usize) -> Vec<Done> {
    let t0 = Instant::now();
    let mut out = Vec::new();
    while out.len() < n && t0.elapsed() < Duration::from_secs(10) {
        match w.poll() {
            Some(d) => out.push(d),
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    out
}

fn wait_started() {
    let t0 = Instant::now();
    while !STARTED.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    STARTED.store(false, Ordering::SeqCst);
}

// 順番待ちと世代は Worker で 1 つなので、1 つのテストの中で順に確かめる
#[test]
fn refresh_calls_come_back_to_their_tags() {
    for c in Tag::refresh_calls() {
        assert_eq!(Tag::of_refresh(c.method()).method(), Some(c.method()));
    }
    assert_eq!(Tag::UserCatalog(CatOp::Edit).method(), Some("catalog_edit"));
}

/// 解析を回している間に始めた長い計算は、系を変えて解析をやめても止まらない（スレッドごとに中断の印を持つ）。
/// 実行のパネルの解析は、頼んだときだけ止まる
#[test]
fn a_long_run_does_not_take_the_token_of_an_analysis() {
    let mut w = Worker::with_call(
        (Default::default(), 0),
        Some(1),
        || {},
        true,
        Kind::Test(fake),
    );
    let hold = || Call::json("hold", Value::Null);
    let undo = || Call::json("undo", Value::Null);
    // 中断の印を持つ解析が回っている間に
    let got = |w: &mut Worker, long: Tag, change: bool| {
        w.send(Tag::Analyze(1), hold());
        std::thread::sleep(Duration::from_millis(50));
        w.send(long.clone(), hold());
        std::thread::sleep(Duration::from_millis(50));
        if change {
            w.send(Tag::Undo, undo());
        } else {
            assert_eq!(w.stop_run(long.run_kind().unwrap()), run_queue::Stop::Asked);
        }
        let v = wait_all(w, if change { 3 } else { 2 });
        let d = v.iter().find(|d| d.tag == long).unwrap();
        d.replies[0].result.clone().unwrap().0
    };
    assert_eq!(got(&mut w, Tag::Optimize, true), Value::from(false));
    let nsc = Tag::RunAnalysis(RunKind::Nsc);
    assert_eq!(got(&mut w, nsc.clone(), true), Value::from(false));
    assert_eq!(got(&mut w, nsc, false), Value::from(true));
    assert_eq!(got(&mut w, Tag::Optimize, false), Value::from(false));
}

/// 「停止」は押した種類の実行だけに効く: 待っている実行を止めても回っている実行は止まらず、止めた実行は回らない。
/// 止めた後にもう一度始めた分は回る
#[test]
fn stopping_a_waiting_run_leaves_the_running_one_alone() {
    use run_queue::Stop;
    let mut w = Worker::with_call(
        (Default::default(), 0),
        Some(1),
        || {},
        true,
        Kind::Test(fake),
    );
    let hold = || Call::json("hold", Value::Null);
    let (pst, nsc) = (RunKind::Pst, RunKind::Nsc);
    w.send(Tag::RunAnalysis(pst), hold());
    std::thread::sleep(Duration::from_millis(50));
    w.send(Tag::RunAnalysis(nsc), hold());
    assert_eq!(w.stop_run(RunKind::Optimize), Stop::Idle);
    assert_eq!(w.stop_run(nsc), Stop::Withdrawn);
    assert_eq!(w.stop_run(nsc), Stop::Idle);
    w.send(Tag::RunAnalysis(nsc), hold());
    let d = wait_all(&mut w, 3);
    let got: Vec<_> = (d.iter())
        .map(|d| {
            let v = d.replies.first().map(|r| r.result.clone().unwrap().0);
            (d.tag.run_kind().unwrap(), d.skipped, v)
        })
        .collect();
    let ran = Some(Value::from(false));
    assert_eq!(
        got,
        [
            (pst, false, ran.clone()),
            (nsc, true, None),
            (nsc, false, ran)
        ]
    );
    assert!(!w.busy());
    assert_eq!(w.stop_run(pst), Stop::Idle);
}

#[test]
fn changing_the_system_cancels_and_drops_analyses_but_not_other_jobs() {
    let mut w = Worker::with_call(
        (Default::default(), 0),
        Some(1),
        || {},
        true,
        Kind::Test(fake),
    );
    // 回っている解析は中断され、待っていた解析は回らず、どちらも捨てた扱い。系の変更は回る
    w.send_batch(Tag::Analyze(1), vec![Call::json("spin", Value::Null)]);
    w.send_batch(Tag::Analyze(2), vec![Call::json("info", Value::Null)]);
    wait_started();
    w.send_batch(Tag::Undo, vec![Call::json("undo", Value::Null)]);
    w.send_batch(Tag::Analyze(3), vec![Call::json("info", Value::Null)]);
    let d = wait_all(&mut w, 4);
    let got: Vec<(Tag, bool)> = d.iter().map(|d| (d.tag.clone(), d.skipped)).collect();
    assert_eq!(
        got,
        vec![
            (Tag::Analyze(1), true),
            (Tag::Analyze(2), true),
            (Tag::Undo, false),
            (Tag::Analyze(3), false),
        ]
    );
    assert!(!w.busy());
    // 解析でない長い要求（最適化など）は系の変更で止めない（中の解析も止めない）。
    // 別のスレッドで回るので、その間の系の変更・解析は先に終わる
    w.send_batch(Tag::Optimize, vec![Call::json("spin", Value::Null)]);
    wait_started();
    assert!(w.busy() && !w.busy_short() && !w.busy_core());
    w.send_batch(Tag::Undo, vec![Call::json("undo", Value::Null)]);
    w.send_batch(Tag::Analyze(4), vec![Call::json("info", Value::Null)]);
    let d = wait_all(&mut w, 3);
    let tags: Vec<Tag> = d.iter().map(|d| d.tag.clone()).collect();
    assert_eq!(tags, vec![Tag::Undo, Tag::Analyze(4), Tag::Optimize]);
    assert!(!d[2].skipped);
    assert_eq!(d[2].first(), Ok(&Value::from("timeout")));
    assert!(!w.busy());
    // 系の読み込みの直後に出した長い要求は、読み込みが終わってから回る（前の系で計算しない）
    w.send_batch(Tag::Load, vec![Call::json("slowload", Value::Null)]);
    w.send_batch(Tag::Zoom, vec![Call::json("loaded", Value::Null)]);
    assert!(w.busy_core() && w.busy());
    let d = wait_all(&mut w, 2);
    let tags: Vec<Tag> = d.iter().map(|d| d.tag.clone()).collect();
    assert_eq!(tags, vec![Tag::Load, Tag::Zoom]);
    assert_eq!(d[1].first(), Ok(&Value::from(true)));
    assert!(!w.busy());
}

/// カタログの Worker: 時間のかかる品の STEP の取得とカタログの一覧はそれぞれ別のスレッドで回し、その間も組合せの図の
/// 下書きとファイルを開く前の下調べは先に返る。取得と一覧も互いに待たせない
#[test]
fn slow_draft_requests_do_not_hold_the_others() {
    for (slow, quick) in [
        (Tag::CadStep(Default::default()), Tag::Lenses),
        (Tag::Lenses, Tag::CadStep(Default::default())),
        (Tag::Lenses, Tag::OpenDoc("a.json".into())),
    ] {
        let mut w = Worker::with_call(
            (Default::default(), 0),
            None,
            || {},
            false,
            Kind::Test(fake),
        );
        // 待っている下書きが無いときに出した長い要求はすぐ渡る
        w.send_batch(slow.clone(), vec![Call::json("slow", Value::Null)]);
        w.send_batch(quick.clone(), vec![Call::json("quick", Value::Null)]);
        w.send_batch(Tag::Preview, vec![Call::json("preview", Value::Null)]);
        let d = wait_all(&mut w, 3);
        let mut tags: Vec<Tag> = d.iter().map(|d| d.tag.clone()).collect();
        assert_eq!(tags.pop(), Some(slow));
        assert!(tags.contains(&quick) && tags.contains(&Tag::Preview));
        assert!(!w.busy());
    }
}

/// 前もって作った一覧を文のまま返す答え（[`Answer::Text`]）も、アプリ版の受け口では JSON の一覧になる
#[test]
fn a_prepared_lens_list_reaches_the_app_as_json() {
    let tmp = std::env::temp_dir().join(format!("lensbench-gui-prep-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let list = serde_json::json!({ "lenses": [{ "vendor": "X", "part": "PREP" }], "catalogs": [] });
    let idx = tmp.join("index.json");
    std::fs::write(&idx, list.to_string()).unwrap();
    lensbench_engine::set_prepared_lens_list(vec![tmp.clone()], Vec::new(), idx);
    let call = Call::Lenses(lensbench_engine::BrowseReq {
        lens_catalogs: vec![tmp.clone()],
        split: true,
        ..Default::default()
    });
    let answer = preview_call(&lensbench_engine::Session::default(), &call, None);
    std::fs::remove_dir_all(&tmp).ok();
    assert!(matches!(&answer, Ok((Answer::Text(_), _))));
    let (json, typed) = split_answer(answer);
    assert_eq!(json.unwrap().0, list);
    assert!(typed.is_none());
}

/// そこまでの結果を返さない実行（ズームカーブ・熱の構成・解析）は、止めると中断の印が立つ
#[test]
fn runs_without_a_partial_result_get_the_token() {
    for tag in [
        Tag::Zoom,
        Tag::FocusCurve,
        Tag::Thermal,
        Tag::RunAnalysis(RunKind::Ghost),
    ] {
        let mut w = Worker::with_call(
            (Default::default(), 0),
            Some(1),
            || {},
            true,
            Kind::Test(fake),
        );
        w.send(tag.clone(), Call::json("hold", Value::Null));
        std::thread::sleep(Duration::from_millis(50));
        let k = tag.run_kind().unwrap();
        assert!(!k.keeps_partial());
        assert_eq!(w.stop_run(k), run_queue::Stop::Asked);
        let d = wait_all(&mut w, 1);
        assert_eq!(d[0].first(), Ok(&Value::from(true)), "{tag:?}");
    }
}

/// 比べる相手の解析を取り下げると、回っていれば途中でやめ、待っていれば回さず、どちらも捨てた扱いで届く。ほかの解析と、
/// 取り下げた後に頼んだ同じパネルの解析は回る
#[test]
fn withdrawn_comparisons_do_not_hold_the_others() {
    let mut w = Worker::with_call(
        (Default::default(), 0),
        Some(1),
        || {},
        true,
        Kind::Test(fake),
    );
    let quick = || Call::json("hold", Value::Null);
    let (run, wait, other) = (Tag::Compare(1, 7), Tag::Compare(2, 7), Tag::Compare(1, 8));
    w.send(run.clone(), quick());
    w.send(wait.clone(), quick());
    w.send(other.clone(), quick());
    w.send(Tag::Analyze(1), quick());
    std::thread::sleep(Duration::from_millis(50));
    w.withdraw(|t| matches!(t, Tag::Compare(_, 7)));
    w.send(run.clone(), quick());
    let got: Vec<_> = (wait_all(&mut w, 5).iter())
        .map(|d| {
            let v = d.replies.first().map(|r| r.result.clone().unwrap().0);
            (d.tag.clone(), d.skipped, v)
        })
        .collect();
    let ran = Some(Value::from(false));
    assert_eq!(
        got,
        [
            (run.clone(), true, None),
            (wait, true, None),
            (other, false, ran.clone()),
            (Tag::Analyze(1), false, ran.clone()),
            (run, false, ran),
        ]
    );
    assert!(!w.busy());
}
