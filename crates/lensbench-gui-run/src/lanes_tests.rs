//! 順番待ちの試験: 溜めた要求も数え、捨てた返事は使う物と分ける
use super::*;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ask(pool: Pool, tag: Tag) -> Ask {
    let c = Call::json("no_such_method", json!({}));
    let calls = Calls::One(c);
    Ask::Calc { pool, tag, calls }
}

fn lanes() -> (Lanes, Worker) {
    let e = || Arc::new(lensbench_engine::Session::default());
    (Lanes::new(&e(), 0, || {}), Worker::catalog(e(), || {}))
}

fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let t0 = Instant::now();
    loop {
        if let Some(x) = f() {
            return x;
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn requests_not_sent_yet_count_as_waiting() {
    let (l, _) = lanes();
    let none = Queued::default();
    assert!(!l.busy(none) && !l.busy_draft(none));
    let empty = Ask::Calc {
        pool: Pool::Main,
        tag: Tag::Refresh,
        calls: Calls::Each(Vec::new()),
    };
    assert_eq!(Queued::of([&empty, &Ask::DropQueued]), none);
    let q = |tag| Queued::of([&ask(Pool::Main, tag)]);
    // 長い計算・解析・ほかの要求
    let of = |q| (l.pending(q), l.busy_short(q), l.busy_core(q));
    assert_eq!(of(q(Tag::Optimize)), (1, false, false));
    assert_eq!(of(q(Tag::Analyze(1))), (1, true, false));
    assert_eq!(of(q(Tag::Load)), (1, true, true));
    let q = |tag| Queued::of([&ask(Pool::Draft, tag)]);
    assert!(l.busy_draft(q(Tag::Preview)) && !q(Tag::Preview).catalog());
    assert!(
        !l.busy_draft(q(Tag::Folders(Vec::new(), Vec::new())))
            && q(Tag::Folders(Vec::new(), Vec::new())).catalog()
    );
    assert!(!l.busy(q(Tag::Preview)));
}

#[test]
fn answers_of_the_system_before_the_change_are_dropped() {
    let (mut l, mut cat) = lanes();
    l.send(ask(Pool::Main, Tag::Analyze(7)), &mut cat);
    l.send(ask(Pool::Main, Tag::Compare(8, 1)), &mut cat);
    // 系を変える要求の前に出した解析は捨てる
    let load = ask(Pool::Main, Tag::Load);
    assert!(load.changes_system());
    l.send(load, &mut cat);
    assert!(matches!(wait(|| l.poll()), Back::Dropped(Tag::Analyze(7))));
    assert!(matches!(wait(|| l.poll()), Back::Compare(d) if d.skipped));
    assert!(matches!(wait(|| l.poll()), Back::Take(d) if d.tag == Tag::Load));
    l.send(ask(Pool::Main, Tag::Analyze(9)), &mut cat);
    assert!(matches!(wait(|| l.poll()), Back::Take(d) if d.tag == Tag::Analyze(9)));
    assert!(!l.busy(Queued::default()));
}

/// カードの解析をやめると、そのカードの分だけ取り下げた扱いで届き、頼み直した分とほかのカードは回る。
/// その後に系が変わって捨てた分は、取り下げた物と分ける
#[test]
fn a_stopped_card_is_not_asked_again() {
    let (mut l, mut cat) = lanes();
    let card = |id| ask(Pool::Main, Tag::Analyze(id));
    l.send(card(7), &mut cat);
    l.send(card(8), &mut cat);
    l.send(Ask::StopCard(7), &mut cat);
    l.send(card(7), &mut cat);
    assert!(matches!(
        wait(|| l.poll()),
        Back::Withdrawn(Tag::Analyze(7))
    ));
    assert!(matches!(wait(|| l.poll()), Back::Take(d) if d.tag == Tag::Analyze(8)));
    assert!(matches!(wait(|| l.poll()), Back::Take(d) if d.tag == Tag::Analyze(7)));
    l.send(card(7), &mut cat);
    l.send(ask(Pool::Main, Tag::Load), &mut cat);
    assert!(matches!(wait(|| l.poll()), Back::Dropped(Tag::Analyze(7))));
}

#[test]
fn a_figure_that_cannot_be_drawn_is_not_returned() {
    let (mut l, mut cat) = lanes();
    l.send(ask(Pool::Draft, Tag::Preview), &mut cat);
    l.send(ask(Pool::Draft, Tag::OpenDoc("a.json".into())), &mut cat);
    let DraftBack::Other(d) = wait(|| l.poll_draft()) else {
        panic!("a figure");
    };
    assert!(d.tag == Tag::OpenDoc("a.json".into()) && d.error().is_some());
    assert!(!l.busy_draft(Queued::default()));
    // カタログの要求は、文書の列に入らない
    l.send(
        ask(Pool::Draft, Tag::Folders(Vec::new(), Vec::new())),
        &mut cat,
    );
    assert!(!l.busy_draft(Queued::default()) && cat.busy());
}
