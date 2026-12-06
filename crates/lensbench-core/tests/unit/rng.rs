//! `lensbench_core::rng` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::rng::*;

#[test]
fn same_counter_gives_same_number() {
    let r = CounterRng::new(7);
    assert_eq!(r.bits(3, 1, 0), r.bits(3, 1, 0));
    assert_eq!(r.uniform(3, 1, 0), CounterRng::new(7).uniform(3, 1, 0));
    // どの数を変えても別の数
    let b = r.bits(3, 1, 0);
    for o in [
        r.bits(4, 1, 0),
        r.bits(3, 2, 0),
        r.bits(3, 1, 1),
        CounterRng::new(8).bits(3, 1, 0),
    ] {
        assert_ne!(b, o);
    }
}

#[test]
fn uniform_in_unit_interval_and_flat() {
    let r = CounterRng::new(42);
    let n = 200_000u64;
    let mut bins = [0u32; 16];
    let (mut s, mut s2) = (0.0, 0.0);
    for i in 0..n {
        let u = r.uniform(i, (i % 5) as u32, 0);
        assert!((0.0..1.0).contains(&u));
        bins[(u * 16.0) as usize] += 1;
        s += u;
        s2 += u * u;
    }
    let nf = n as f64;
    // 平均 1/2・分散 1/12（標準誤差の 5 倍以内）
    assert!((s / nf - 0.5).abs() < 5.0 * (1.0 / 12.0f64 / nf).sqrt());
    assert!((s2 / nf - s * s / nf / nf - 1.0 / 12.0).abs() < 1e-3);
    // 16 区間のカイ二乗（自由度 15、0.1 % 点 ≈ 37.7）
    let e = nf / 16.0;
    let chi: f64 = bins.iter().map(|&b| (b as f64 - e).powi(2) / e).sum();
    assert!(chi < 37.7, "chi2 {chi}");
}

#[test]
fn neighbouring_rays_are_uncorrelated() {
    // 隣の光線の数の相関（光線の番号が連続でも並ばない）
    let r = CounterRng::new(1);
    let n = 100_000u64;
    let (mut sxy, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (x, y) = (r.uniform(i, 0, 0), r.uniform(i + 1, 0, 0));
        sxy += x * y;
        sx += x;
        sy += y;
    }
    let nf = n as f64;
    let c = (sxy / nf - sx * sy / nf / nf) * 12.0;
    assert!(c.abs() < 0.02, "corr {c}");
}
