//! `lensbench_core::mem` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::par;
use std::sync::atomic::Ordering;

use lensbench_core::mem::*;

#[test]
fn shared_budget_is_split_while_others_run() {
    with_budget(Some(GIB), || {
        assert_eq!(budget(), GIB);
        shared(|| {
            assert_eq!(budget(), GIB);
            // 2 つ目が回っている間は、先の計算の見積もりも半分
            shared(|| assert_eq!(budget(), GIB / 2));
            assert_eq!(budget(), GIB);
        });
    });
}

#[test]
fn parse_sizes() {
    assert_eq!(parse("1024"), Ok(Some(1024)));
    assert_eq!(parse("512M"), Ok(Some(512 * MIB)));
    assert_eq!(parse("8G"), Ok(Some(8 * GIB)));
    assert_eq!(parse("8gb"), Ok(Some(8 * GIB)));
    assert_eq!(parse("1.5GiB"), Ok(Some(3 * GIB / 2)));
    assert_eq!(parse(" auto "), Ok(None));
    assert_eq!(parse(""), Ok(None));
    assert!(parse("x").is_err());
    assert!(parse("-1G").is_err());
    assert!(parse("0").is_err());
    assert!(parse("150%").is_err());
    if physical().is_some() {
        assert!(parse("50%").unwrap().unwrap() > 0);
    }
}

/// 文脈の予算は計算ごと: 並列の作業のスレッドにも引き継がれ、外では既定に戻る
#[test]
fn budget_is_per_computation() {
    let outer = budget();
    with_budget(Some(100 * MIB), || {
        assert_eq!(budget(), 100 * MIB);
        let v = par::with_threads(Some(3), || par::map(&[1, 2, 3, 4], |_| budget()));
        assert!(v.iter().all(|&b| b == 100 * MIB));
        // 下限より小さい指定は下限に
        with_budget(Some(1), || assert_eq!(budget(), MIN_BUDGET));
    });
    assert_eq!(budget(), outer);
}

#[test]
fn need_fails_with_the_memory_code() {
    with_budget(Some(100 * MIB), || {
        assert!(need(100 * MIB, "x").is_ok());
        let e = need(2 * GIB, "PSF pupil grid 8192²").unwrap_err();
        assert_eq!(e.code(), lensbench_core::error::code::MEMORY);
        let m = e.english();
        assert!(
            m.contains("PSF pupil grid 8192²") && m.contains("2.0 GB") && m.contains("100 MB"),
            "{m}"
        );
    });
}

#[test]
fn parallel_and_largest() {
    with_budget(Some(GIB), || {
        assert_eq!(parallel(300 * MIB), 3);
        assert_eq!(parallel(2 * GIB), 1);
        assert_eq!(parallel(0), usize::MAX);
        // n² × 16 バイト ≤ 1 GiB の n の最大は 8192
        assert_eq!(
            largest(64, 100_000, |n| (n * n) as u64 * size::C64),
            Some(8192)
        );
        assert_eq!(
            largest(64, 4096, |n| (n * n) as u64 * size::C64),
            Some(4096)
        );
        assert_eq!(largest(64, 4096, |_| 2 * GIB), None);
    });
}

/// 予算で抑えた並列: 同時に回る数が予算 / 1 つの見積もりを超えず、結果は入力の順
#[test]
fn map_within_limits_concurrency() {
    use std::sync::atomic::AtomicUsize;
    let items: Vec<usize> = (0..12).collect();
    for (per, k) in [(400 * MIB, 2usize), (2 * GIB, 1), (MIB, 12)] {
        let (now, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let v = with_budget(Some(GIB), || {
            par::with_threads(Some(4), || {
                par::map_within(&items, per, |&i| {
                    let c = now.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(c, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    now.fetch_sub(1, Ordering::SeqCst);
                    i * 2
                })
            })
        });
        assert_eq!(v, items.iter().map(|i| i * 2).collect::<Vec<_>>());
        assert!(
            peak.load(Ordering::SeqCst) <= k.min(4),
            "per {per}: peak {peak:?}"
        );
    }
}

#[test]
fn show_bytes() {
    assert_eq!(show(3 * GIB / 2), "1.5 GB");
    assert_eq!(show(512 * MIB), "512 MB");
    assert_eq!(show(2048), "2 KB");
}
