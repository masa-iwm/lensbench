//! `lensbench_analysis::fft` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;
use std::sync::Arc;

use lensbench_analysis::fft::*;

/// 列を 1 本ずつ写して変換する素の 2 次元 FFT
fn naive(a: &mut [C64], w: usize, h: usize, inverse: bool) {
    let (r, c) = (plan(w, inverse), plan(h, inverse));
    for row in a.chunks_exact_mut(w) {
        r.process(row);
    }
    let mut col = vec![C64::new(0.0, 0.0); h];
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        c.process(&mut col);
        for y in 0..h {
            a[y * w + x] = col[y];
        }
    }
}

#[test]
fn matches_the_column_by_column_transform_bit_for_bit() {
    for &(w, h) in &[(8, 8), (96, 70), (200, 300), (130, 129)] {
        let a: Vec<C64> = (0..w * h)
            .map(|i| C64::new((i as f64 * 0.37).sin(), (i as f64 * 0.11).cos()))
            .collect();
        for inv in [false, true] {
            let (mut x, mut y) = (a.clone(), a.clone());
            Fft2::new(w, h, inv).process(&mut x);
            naive(&mut y, w, h, inv);
            assert!(x.iter().zip(&y).all(|(p, q)| p == q), "{w}x{h} {inv}");
            // 逐次の指定の中でも同じ
            let mut z = a.clone();
            lensbench_core::with_threads(Some(1), || Fft2::new(w, h, inv).process(&mut z));
            assert_eq!(x, z);
        }
    }
}

#[test]
fn plans_are_reused() {
    assert!(Arc::ptr_eq(&plan(48, false), &plan(48, false)));
    assert!(!Arc::ptr_eq(&plan(48, false), &plan(48, true)));
}
