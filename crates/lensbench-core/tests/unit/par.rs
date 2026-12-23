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

/// try_map: 誤りが出たら、回っている要素にも中断を頼み（check_cancel が誤りになる）、中断した要素の Cancelled では
/// なく最初の誤りを返す。印は呼び出しごとの子なので、外の計算は止めない
#[test]
fn try_map_cancels_running_items_on_error() {
    use lensbench_core::error::Error;
    let ended = std::sync::atomic::AtomicUsize::new(0);
    let outer = CancelToken::new();
    let r = with_cancel(Some(&outer), || {
        with_threads(Some(2), || {
            try_map(&[0, 1], |&x| -> lensbench_core::Result<usize> {
                if x == 0 {
                    // もう一方が回り始めるのを待ってから誤りにする
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    return Err(Error::Invalid("first".into()));
                }
                // 中断を頼まれるまで回る（頼まれなければ 10 秒で終わり、試験は落ちる）
                for _ in 0..10_000 {
                    check_cancel()?;
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                ended.fetch_add(1, Ordering::Relaxed);
                Ok(x)
            })
        })
    });
    assert!(
        matches!(r, Err(Error::Invalid(ref m)) if m == "first"),
        "{r:?}"
    );
    assert_eq!(ended.load(Ordering::Relaxed), 0);
    assert!(!outer.is_cancelled());
    // 外の印が倒れたときは Cancelled
    outer.cancel();
    let r = with_cancel(Some(&outer), || {
        try_map(&[0, 1], |_| -> lensbench_core::Result<()> {
            check_cancel()
        })
    });
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
}

/// try_map: 後ろの要素が先に誤りを出しても、それより前の要素（誤りも成功も）は止めず、
/// 入力の順で最も小さい番号の誤りを返す。失敗した要素より後ろは中断を頼む
#[test]
fn try_map_returns_lowest_index_error_even_when_later_item_fails_first() {
    use lensbench_core::error::Error;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    let ended = std::sync::atomic::AtomicUsize::new(0);
    let item0_done = AtomicBool::new(false);
    let outer = CancelToken::new();
    let r = with_cancel(Some(&outer), || {
        with_threads(Some(4), || {
            try_map(&[0usize, 1, 2, 3], |&x| -> lensbench_core::Result<usize> {
                match x {
                    0 => {
                        std::thread::sleep(Duration::from_millis(40));
                        if cancelled() {
                            return Err(Error::Cancelled);
                        }
                        item0_done.store(true, Ordering::Relaxed);
                        Ok(0)
                    }
                    1 => {
                        std::thread::sleep(Duration::from_millis(30));
                        Err(Error::Invalid("item 1".into()))
                    }
                    2 => Err(Error::Invalid("item 2".into())),
                    _ => {
                        for _ in 0..10_000 {
                            check_cancel()?;
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        ended.fetch_add(1, Ordering::Relaxed);
                        Ok(x)
                    }
                }
            })
        })
    });
    assert!(
        matches!(r, Err(Error::Invalid(ref m)) if m == "item 1"),
        "{r:?}"
    );
    assert_eq!(ended.load(Ordering::Relaxed), 0);
    assert!(item0_done.load(Ordering::Relaxed));
    assert!(!outer.is_cancelled());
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

/// map_or_cancel: 値と順は map と同じ。中断を頼まれたら残りの要素を始めずに誤りにする
#[test]
fn map_or_cancel_skips_the_rest() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let items: Vec<usize> = (0..1000).collect();
    let v = map_or_cancel(&items, |&i| 2 * i).unwrap();
    assert_eq!(v, items.iter().map(|&i| 2 * i).collect::<Vec<_>>());
    let (token, n) = (CancelToken::new(), AtomicUsize::new(0));
    let r = with_cancel(Some(&token), || {
        map_or_cancel(&items, |_| {
            n.fetch_add(1, Ordering::SeqCst);
            token.cancel();
        })
    });
    assert!(matches!(r, Err(lensbench_core::Error::Cancelled)));
    assert!(n.load(Ordering::SeqCst) < items.len());
}
