//! 検出器の露光の時間（1 画素ずつの `SensorNoise::expose` と、塊ごとの列でまとめる `expose_mean_blocks`）。
//!
//!     cargo run --profile ci -p lensbench-runs --example noise_bench -- [画素数 [枚数 [スレッド数]]]
//!
//! 既定は 74.6 万画素（864²）× 20 枚、1 スレッド。読み出し 10 e⁻・12 bit・飽和 1.03 万 e⁻（模擬の既定）
use lensbench_runs::{Rng, SensorNoise};
use std::time::Instant;

fn main() {
    let a: Vec<usize> = std::env::args()
        .skip(1)
        .map(|v| v.parse().expect("number"))
        .collect();
    let (m, n, threads) = (
        a.first().copied().unwrap_or(864 * 864),
        a.get(1).copied().unwrap_or(20),
        a.get(2).copied().unwrap_or(1),
    );
    let nz = SensorNoise {
        shot: true,
        read: 10.0,
        full_well: 10300.0,
        bits: 12,
    };
    // 平均 0〜8000 e⁻ の縞（端は 0）
    let mu: Vec<f64> = (0..m)
        .map(|j| {
            let x = (j % 864) as f64 / 864.0;
            if x < 0.05 {
                0.0
            } else {
                4000.0 * (1.0 + (40.0 * x).cos())
            }
        })
        .collect();
    let t0 = Instant::now();
    let mut r = Rng::new(1, 0);
    let mut acc = vec![0.0; m];
    for _ in 0..n {
        for (o, &v) in acc.iter_mut().zip(&mu) {
            *o += nz.expose(v, &mut r);
        }
    }
    let one = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    let mut out = vec![0.0; m];
    lensbench_core::par::with_threads(Some(threads), || {
        nz.expose_mean_blocks(&mu, 1.0, n, 1, &mut out)
    });
    let blk = t1.elapsed().as_secs_f64();
    let e = (m * n) as f64;
    println!(
        "{{\"pixels\": {m}, \"frames\": {n}, \"threads\": {threads}, \"per_pixel_s\": {one:.3}, \"blocks_s\": {blk:.3}, \"per_pixel_ns\": {:.2}, \"blocks_ns\": {:.2}, \"check\": [{:.6e}, {:.6e}]}}",
        one / e * 1e9,
        blk / e * 1e9,
        acc.iter().sum::<f64>() / n as f64,
        out.iter().sum::<f64>()
    );
}
