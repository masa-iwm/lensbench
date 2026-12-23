//! 中断を頼んだ解析が、終わりまで回らずにすぐ戻る。GUI の計算のスレッドは 1 本で、系を変えると回っている解析に中断を
//! 頼み、戻るまで次の読み込みを待つ（戻るのが遅い解析は、そのまま操作の待ちになる）
use lensbench_analysis::analysis::{mtf_with, MtfMethod};
use lensbench_core::error::Error;
use lensbench_core::par::{with_cancel, CancelToken};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::{Result, Waves};
use lensbench_formats::zmx;
use std::time::{Duration, Instant};

/// f を回し、かかる時間の 1 割で中断を頼む: (頼んでから戻るまで, 全部回す時間)
fn wait_after_cancel(f: impl Fn() -> Result<()>) -> (Duration, Duration) {
    let t0 = Instant::now();
    f().unwrap();
    let full = t0.elapsed();
    let token = CancelToken::new();
    let (r, end, asked) = std::thread::scope(|sc| {
        let h = sc.spawn(|| {
            std::thread::sleep(full / 10);
            token.cancel();
            Instant::now()
        });
        let r = with_cancel(Some(&token), &f);
        let end = Instant::now();
        (r, end, h.join().unwrap())
    });
    match r {
        Err(Error::Cancelled) => (end.saturating_duration_since(asked), full),
        // 終わりまで回った（中断を見ていない）
        r => {
            r.unwrap();
            (full, full)
        }
    }
}

/// 戻るまでが全部回す時間の 3 割より短い（区切りの無い計算なら残りの 9 割を待つ。混んだ機械の揺れは 3 回の最小で除く）
fn stops_soon(name: &str, f: impl Fn() -> Result<()>) {
    let w: Vec<_> = (0..3).map(|_| wait_after_cancel(&f)).collect();
    assert!(
        w.iter().any(|(wait, full)| *wait < *full * 3 / 10),
        "{name}: {w:?}"
    );
}

/// 像面を 10 mm ずらした A0（OPD の傾きが大きい系）
fn defocused() -> System {
    let root = crate::common::root();
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    s.edit_raw(|r| {
        let k = r.surfaces.len() - 3;
        r.surfaces[k].t += 10.0;
        Ok(())
    })
    .unwrap();
    s
}

/// 瞳の点数の多い回折 MTF（FFT の道と、周波数 1 つだけの補間の求積）
#[test]
fn diffraction_mtf_stops_soon() {
    let s = defocused();
    let run = |freqs: &[f64], n: usize, method: MtfMethod| {
        mtf_with(
            &s,
            FieldSel::Index(2),
            Waves::One(1),
            Some(n),
            freqs,
            method,
        )
        .map(|_| ())
    };
    stops_soon("fft", || run(&[30.0], 2048, MtfMethod::Fft));
    stops_soon("interp", || run(&[30.0], 3072, MtfMethod::Interp));
}
