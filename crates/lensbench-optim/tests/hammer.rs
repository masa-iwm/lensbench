//! Hammer（良い解を振っては詰める）: 局所の谷から抜けること、種で決まり並列の数によらないこと、範囲を守ること、
//! 回り・時間・中断で止まること。

use crate::global::{load, well_problem};
use lensbench_optim::hammer::trial_point;
use lensbench_optim::{dls, hammer, DlsOpts, HammerEnd, HammerOpts, Problem, Stop};

#[test]
fn hammer_escapes_local_valley() {
    let q = well_problem();
    let loc = dls(&q, &DlsOpts::default()).unwrap();
    assert!(loc.merit > 0.1);
    let o = HammerOpts {
        rounds: 6,
        batch: 4,
        seed: 2,
        ..Default::default()
    };
    let h = hammer(&q, &o).unwrap();
    assert!((h.best.x[0] - 11.0).abs() < 1e-6, "hammer {:?}", h.best.x);
    assert!(h.best.merit < 1e-8);
    assert_ne!(h.best_trial, 0);
    assert_eq!(h.end, HammerEnd::Rounds);
    assert_eq!(h.rounds, 6);
    assert_eq!(h.tried, 1 + 6 * 4);
    assert_eq!(h.failed, 0);
    assert_eq!(h.history.len(), 7);
    assert!(h.history.windows(2).all(|w| w[1] <= w[0]));
    // 今の値からの比べ
    assert_eq!(h.best.x0, loc.x0);
    assert!((h.best.merit0 - loc.merit0).abs() < 1e-12);
    // 二つの谷が残る（良い順、先頭が最良）
    assert_eq!(h.solutions.len(), 2, "{:?}", h.solutions);
    assert_eq!(h.solutions[0].start, h.best_trial);
    assert!(h.solutions[1].x[0] < 10.0);
    let j = q.configs[0].image() - 1;
    assert!((h.best.systems[0].surfaces[j].t - 11.0).abs() < 1e-6);
}

#[test]
fn hammer_is_reproducible_and_bounded() {
    let q = well_problem();
    let o = HammerOpts {
        rounds: 4,
        batch: 6,
        seed: 5,
        ..Default::default()
    };
    let a = hammer(&q, &o).unwrap();
    let b = lensbench_core::par::with_threads(Some(1), || hammer(&q, &o)).unwrap();
    assert_eq!(a.best.x, b.best.x);
    assert_eq!(a.best_trial, b.best_trial);
    assert_eq!(a.history, b.history);
    assert_eq!((a.accepted, a.restarts), (b.accepted, b.restarts));
    let sa: Vec<_> = a
        .solutions
        .iter()
        .map(|s| (s.start, s.x_start.clone()))
        .collect();
    let sb: Vec<_> = b
        .solutions
        .iter()
        .map(|s| (s.start, s.x_start.clone()))
        .collect();
    assert_eq!(sa, sb);
    // 試しの始点は範囲の中、種・回り・番号で変わる
    let x0 = q.x0().unwrap();
    for g in 1..20 {
        for k in 0..8 {
            let x = trial_point(&q, &x0, 5, g, k, 0.9);
            assert!(x[0] >= q.vars[0].lo && x[0] <= q.vars[0].hi, "{x:?}");
            // 変数が 1 つなら必ず振る
            assert_ne!(x, x0);
        }
    }
    assert_ne!(
        trial_point(&q, &x0, 5, 1, 0, 0.5),
        trial_point(&q, &x0, 6, 1, 0, 0.5)
    );
    assert_ne!(
        trial_point(&q, &x0, 5, 1, 0, 0.5),
        trial_point(&q, &x0, 5, 2, 0, 0.5)
    );
    assert_ne!(
        trial_point(&q, &x0, 5, 1, 0, 0.5),
        trial_point(&q, &x0, 5, 1, 1, 0.5)
    );
    // 範囲の無い変数は ± 幅 × 目安の大きさの中
    let mut u = q.clone();
    u.vars[0].lo = f64::NEG_INFINITY;
    u.vars[0].hi = f64::INFINITY;
    for k in 0..50 {
        let x = trial_point(&u, &x0, 1, 1, k, 0.3);
        assert!((x[0] - x0[0]).abs() <= 0.3 * x0[0].abs() + 1e-12);
    }
}

#[test]
fn hammer_stops_and_checks() {
    let q = well_problem();
    // 始める前に止めると回りを始めない（試し 0 が止めた印を見ずに終われば、それを中断の結果として返す）
    let t = lensbench_core::par::CancelToken::new();
    t.cancel();
    match lensbench_core::par::with_cancel(Some(&t), || hammer(&q, &HammerOpts::default())) {
        Ok(h) => {
            assert_eq!(h.end, HammerEnd::Cancelled);
            assert_eq!(h.rounds, 0);
        }
        Err(e) => assert!(matches!(e, lensbench_core::Error::Cancelled), "{e}"),
    }
    // 時間の上限（回りの上限なし）: 回りの終わりで止まる
    let o = HammerOpts {
        rounds: 0,
        seconds: 1e-9,
        batch: 2,
        ..Default::default()
    };
    let h = hammer(&q, &o).unwrap();
    assert_eq!(h.end, HammerEnd::Time);
    assert_eq!(h.rounds, 0);
    assert_eq!(h.tried, 1);
    assert_ne!(h.best.stop, Stop::Cancelled);
    // 進み具合の受け手から止める: 何回りか回ったところで止まり、そこまでの最良を返す
    let t = lensbench_core::par::CancelToken::new();
    let t2 = t.clone();
    let n = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n2 = n.clone();
    let f: lensbench_core::par::ProgressFn = std::sync::Arc::new(move |_e| {
        if n2.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 >= 5 {
            t2.cancel();
        }
    });
    let o = HammerOpts {
        rounds: 0,
        batch: 2,
        ..Default::default()
    };
    let h = lensbench_core::par::with_cancel(Some(&t), || {
        lensbench_core::par::with_progress(Some(f), || hammer(&q, &o))
    })
    .unwrap();
    assert_eq!(h.end, HammerEnd::Cancelled);
    assert_eq!(h.best.stop, Stop::Cancelled);
    assert!(h.tried >= 1);
    // 設定の確かめ
    for o in [
        HammerOpts {
            batch: 0,
            ..Default::default()
        },
        HammerOpts {
            keep: 0,
            ..Default::default()
        },
        HammerOpts {
            patience: 0,
            ..Default::default()
        },
        HammerOpts {
            spread: 0.0,
            ..Default::default()
        },
        HammerOpts {
            seconds: -1.0,
            ..Default::default()
        },
        HammerOpts {
            temperature: f64::NAN,
            ..Default::default()
        },
    ] {
        assert!(hammer(&q, &o).is_err());
    }
}

/// トリプレット（A0）の曲率 6 つをずらした始点から: 局所の最適化（13.3 µm）より良い谷に届き、同じ数の局所の
/// 最適化を回す多始点（global）と同じか良い所まで行く
#[test]
fn hammer_finds_better_triplet() {
    use lensbench_analysis::sweep::RmsRef;
    use lensbench_optim::{global_search, DefaultMerit, GlobalOpts};
    let s = load("A0");
    let names = ["1.c", "2.c", "3.c", "4.c", "6.c", "7.c"];
    let start = [0.03, 0.0, -0.03, 0.03, 0.02, -0.03];
    let ch: Vec<_> = names
        .iter()
        .zip(start)
        .map(|(n, v)| (s.param(n).unwrap(), v))
        .collect();
    let mut q = Problem::single(s.with_params(&ch).unwrap());
    q.add_default(DefaultMerit::Spot, 3, RmsRef::Centroid);
    q.stopped_as_vignetted = true;
    for n in names {
        let v = q.add_var(n).unwrap();
        v.lo = -0.08;
        v.hi = 0.08;
    }
    let l = dls(&q, &DlsOpts::default()).unwrap();
    let o = HammerOpts {
        rounds: 4,
        batch: 8,
        seed: 1,
        ..Default::default()
    };
    let h = hammer(&q, &o).unwrap();
    assert!(
        h.best.merit < 0.75 * l.merit,
        "hammer {} local {}",
        h.best.merit,
        l.merit
    );
    for s in &h.solutions {
        assert!(s.x.iter().all(|&c| (-0.08..=0.08).contains(&c)));
    }
    let g = global_search(
        &q,
        &GlobalOpts {
            starts: 33,
            seed: 1,
            ..Default::default()
        },
    )
    .unwrap();
    // 実測（1 スレッドでも同じ）: 局所 13.3 µm、多始点 7.13 µm、Hammer 4.89 µm
    assert!(
        h.best.merit <= g.best.merit,
        "hammer {} global {}",
        h.best.merit,
        g.best.merit
    );
}
