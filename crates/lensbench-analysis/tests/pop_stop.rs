//! 長い POP の伝搬の中断と進み具合

use lensbench_analysis::pop::{propagate, Beam, OutGrid, Pilot, PopMethod};
use lensbench_core::coating::C64;
use lensbench_core::par::{self, CancelToken, Event};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn gaussian(n: usize) -> Beam {
    let d = 4.0 / n as f64;
    Beam::from_fn(
        (n, n),
        (d, d),
        (0.0, 0.0),
        1.55e-3,
        1.0,
        Pilot::default(),
        |x, y| C64::new((-(x * x + y * y)).exp(), 0.0),
    )
}

/// direct は標本の 4 乗で時間がかかり、1024 では 1 行でも何秒もかかる。中断を頼んだら、行の終わりを待たずにやめる
#[test]
fn a_direct_propagation_stops_within_a_row() {
    let b = gaussian(1024);
    let stop = CancelToken::new();
    let t = stop.clone();
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        t.cancel();
        Instant::now()
    });
    let r = par::with_cancel(Some(&stop), || {
        propagate(&b, 50.0, PopMethod::Direct, OutGrid::default())
    });
    let took = h.join().unwrap().elapsed();
    assert!(matches!(r, Err(lensbench_core::Error::Cancelled)));
    assert!(took < Duration::from_millis(1000), "{took:?}");
}

/// direct は行ごとに進み具合を知らせる
#[test]
fn a_direct_propagation_tells_its_progress() {
    let b = gaussian(16);
    let most = Arc::new(AtomicUsize::new(0));
    let m = most.clone();
    let p: par::ProgressFn = Arc::new(move |e: &Event| {
        if let Event::Count(c) = e {
            assert_eq!((c.stage, c.total), ("direct", 16));
            m.fetch_max(c.done, Ordering::Relaxed);
        }
    });
    par::with_progress(Some(p), || {
        propagate(&b, 50.0, PopMethod::Direct, OutGrid::default())
    })
    .unwrap();
    assert_eq!(most.load(Ordering::Relaxed), 16);
}
