//! `lensbench_core::par` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::LockExt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use lensbench_core::par::*;

/// 印は計算ごと: 倒した印の計算だけが止まり、並列の作業のスレッドにも引き継がれる
#[test]
fn token_is_per_computation_and_reaches_workers() {
    let a = CancelToken::new();
    let b = CancelToken::new();
    a.cancel();
    with_cancel(Some(&a), || {
        assert!(check_cancel().is_err());
        let v = with_threads(Some(3), || map(&[1, 2, 3, 4], |_| cancelled()));
        assert!(v.iter().all(|&x| x));
    });
    with_cancel(Some(&b), || {
        assert!(check_cancel().is_ok());
        let v = with_threads(Some(3), || map(&[1, 2, 3, 4], |_| cancelled()));
        assert!(v.iter().all(|&x| !x));
    });
    // 印の外は頼まれない
    assert!(!cancelled());
}

/// 子の印は親が倒れると倒れ、子を倒しても親は倒れない。進み具合は作業のスレッドからも受け手に届く
#[test]
fn child_token_and_progress() {
    let a = CancelToken::new();
    let c = a.child();
    assert!(!c.is_cancelled());
    c.cancel();
    assert!(c.is_cancelled() && !a.is_cancelled());
    let c2 = a.child();
    a.cancel();
    assert!(c2.is_cancelled());
    let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n2 = n.clone();
    let p: ProgressFn = Arc::new(move |_| {
        n2.fetch_add(1, Ordering::Relaxed);
    });
    with_progress(Some(p), || {
        with_threads(Some(3), || {
            map(&[1, 2, 3, 4], |_| {
                report(&Event::Count(Count {
                    stage: "",
                    done: 1,
                    total: 4,
                    ran: 1,
                    elapsed: 0.0,
                    eta: None,
                }))
            })
        })
    });
    assert_eq!(n.load(Ordering::Relaxed), 4);
    assert!(!reporting());
}

/// with_steps: 作業のスレッドの step も数え、grow_steps で全体が増える。受け手が無ければ数えない
#[test]
fn steps_count_across_workers() {
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let p: ProgressFn = Arc::new(move |e| {
        if let Event::Count(c) = e {
            g.lock_ok().push((c.stage, c.done, c.total));
        }
    });
    with_progress(Some(p), || {
        with_steps("s", 4, || {
            with_threads(Some(3), || map(&[1, 2, 3, 4], |_| step()));
            grow_steps(2);
            step();
            step();
        })
    });
    let mut v = got.lock_ok().clone();
    v.sort();
    assert_eq!(v.len(), 6);
    assert_eq!(v.last(), Some(&("s", 6, 6)));
    assert!(v.iter().all(|x| x.0 == "s" && x.1 <= x.2));
    // 受け手が無い・数え手の外では何もしない
    with_steps("s", 1, step);
    step();
    assert!(current().steps.is_none());
}

/// try_map: 誤りが無ければ map と同じ順、誤りがあれば誤り
#[test]
fn try_map_order_and_error() {
    let v: Vec<usize> = (0..50).collect();
    let r = with_threads(Some(3), || try_map(&v, |&x| Ok::<_, String>(x * 2)));
    assert_eq!(r.unwrap(), (0..50).map(|x| x * 2).collect::<Vec<_>>());
    let r = with_threads(Some(3), || {
        try_map(&v, |&x| if x == 7 { Err(x) } else { Ok(x) })
    });
    assert_eq!(r, Err(7));
}

/// まとめ追跡の切り替えも文脈で、作業のスレッドに引き継ぎ、外では既定（使う）に戻る
#[test]
fn batch_switch_is_scoped() {
    assert!(batch_enabled());
    let v = with_batch(false, || {
        with_threads(Some(3), || map(&[1, 2, 3, 4], |_| batch_enabled()))
    });
    assert!(v.iter().all(|&x| !x));
    assert!(batch_enabled());
}
