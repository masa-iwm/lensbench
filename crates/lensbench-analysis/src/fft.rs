//! FFT の部品（1 次元の計画の使い回しと 2 次元の変換）。FFT を使う解析（PSF のチャープ z 変換・MTF の行の自己相関・
//! 物理光学伝搬・像の模擬の畳み込み・2 次元の OTF）はここを通す。
//!
//! - 計画（[`plan`]）は大きさと向きごとに 1 度だけ作り、プロセスの中で使い回す（作るのは数 ms〜数十 ms かかる）
//! - 2 次元の変換（[`Fft2`]）は行を並列に変換し、列は塊ごとに転置して行として並列に変換する。どの行・列も同じ計画で
//!   同じ順に計算するので、値はスレッド数・並列かどうかによらず同じビット（列を 1 本ずつ写して変換するのとも同じ）
//! - 将来の GPU の変換（像の模擬の畳み込み）はこの型の後ろに差し込む

use lensbench_core::coating::C64;
use lensbench_core::par::for_each_chunk_mut;
use rustfft::Fft;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// 大きさ n の 1 次元の FFT の計画（inverse なら逆変換、正規化なし）。作った計画は使い回す
pub fn plan(n: usize, inverse: bool) -> Arc<dyn Fft<f64>> {
    type Plans = Mutex<(
        rustfft::FftPlanner<f64>,
        HashMap<(usize, bool), Arc<dyn Fft<f64>>>,
    )>;
    static PLANS: OnceLock<Plans> = OnceLock::new();
    let m = PLANS.get_or_init(|| Mutex::new((rustfft::FftPlanner::new(), HashMap::new())));
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = g.1.get(&(n, inverse)) {
        return p.clone();
    }
    let p = if inverse {
        g.0.plan_fft_inverse(n)
    } else {
        g.0.plan_fft_forward(n)
    };
    g.1.insert((n, inverse), p.clone());
    p
}

/// 2 次元の FFT（幅 w・高さ h、行優先 [y][x]、正規化なし）
pub struct Fft2 {
    w: usize,
    h: usize,
    row: Arc<dyn Fft<f64>>,
    col: Arc<dyn Fft<f64>>,
}

/// 転置の塊の一辺（キャッシュに収まる大きさ）
const BLOCK: usize = 64;

/// 並列にする格子の大きさの下限（小さい格子は逐次の方が速い）
const PAR_MIN: usize = 1 << 14;

impl Fft2 {
    pub fn new(w: usize, h: usize, inverse: bool) -> Fft2 {
        Fft2 {
            w,
            h,
            row: plan(w, inverse),
            col: plan(h, inverse),
        }
    }

    /// 変換に要る作業のメモリ [バイト]（格子 a のほかに、転置の作業域 1 面）
    pub fn work_bytes(w: usize, h: usize) -> u64 {
        (w * h * std::mem::size_of::<C64>()) as u64
    }

    /// a（w × h）をその場で変換する。t は転置の作業域（大きさは合わせる。続けて変換するときに使い回す）
    pub fn process_with(&self, a: &mut [C64], t: &mut Vec<C64>) {
        let (w, h) = (self.w, self.h);
        assert_eq!(a.len(), w * h, "FFT grid size");
        let par = w * h >= PAR_MIN;
        let rows = |a: &mut [C64], n: usize, f: &dyn Fft<f64>| {
            if par {
                for_each_chunk_mut(a, n, |_, r| f.process(r));
            } else {
                a.chunks_exact_mut(n).for_each(|r| f.process(r));
            }
        };
        rows(a, w, &*self.row);
        t.resize(w * h, C64::new(0.0, 0.0));
        transpose(a, t, w, h, par);
        rows(t, h, &*self.col);
        transpose(t, a, h, w, par);
    }

    /// [`Self::process_with`] の作業域をその都度とる形
    pub fn process(&self, a: &mut [C64]) {
        let mut t = Vec::new();
        self.process_with(a, &mut t);
    }
}

/// src（幅 w・高さ h）を転置して dst（幅 h・高さ w）へ。塊ごとに写し、大きければ dst の行の帯を並列に
fn transpose(src: &[C64], dst: &mut [C64], w: usize, h: usize, par: bool) {
    // dst の行 x（長さ h）の帯 [x0, x0 + BLOCK) ごとに、src の列の帯を写す
    let band = |b: usize, d: &mut [C64]| {
        let x0 = b * BLOCK;
        let nx = d.len() / h;
        for y0 in (0..h).step_by(BLOCK) {
            let y1 = (y0 + BLOCK).min(h);
            for dx in 0..nx {
                let x = x0 + dx;
                let dr = &mut d[dx * h..(dx + 1) * h];
                for y in y0..y1 {
                    dr[y] = src[y * w + x];
                }
            }
        }
    };
    if par {
        for_each_chunk_mut(dst, BLOCK * h, band);
    } else {
        dst.chunks_mut(BLOCK * h)
            .enumerate()
            .for_each(|(b, d)| band(b, d));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
