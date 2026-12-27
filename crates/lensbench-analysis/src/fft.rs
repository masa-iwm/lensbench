//! FFT の部品（1 次元の計画の使い回しと 2 次元の変換）。FFT を使う解析（PSF のチャープ z 変換・MTF の行の自己相関・
//! 物理光学伝搬・イメージシミュレーションの畳み込み・2 次元の OTF）はここを通す。
//!
//! - 計画（[`plan`]）は大きさと向きごとに 1 度だけ作り、プロセスの中で使い回す（作るのは数 ms〜数十 ms かかる）
//! - 2 次元の変換（[`Fft2`]）は行を並列に変換し、列は塊ごとに転置して行として並列に変換する。どの行・列も同じ計画で
//!   同じ順に計算するので、値はスレッド数・並列かどうかによらず同じビット（列を 1 本ずつ写して変換するのとも同じ）
//! - 将来の GPU の変換（イメージシミュレーションの畳み込み）はこの型の後ろに差し込む

use lensbench_core::coating::C64;
use lensbench_core::par::{current_threads, for_each_chunk_mut, sequential};
use rustfft::Fft;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// m 以上の最小の 2・3・5 の積だけの整数（rustfft が速い長さ。例: 2·865 = 1730 → 1800）
pub fn smooth_len(m: usize) -> usize {
    let mut p = m.max(1);
    loop {
        let mut r = p;
        for f in [2, 3, 5] {
            while r.is_multiple_of(f) {
                r /= f;
            }
        }
        if r == 1 {
            return p;
        }
        p += 1;
    }
}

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

/// 転置の内側の小塊（L1 キャッシュの行・列の局所性用）
const TILE: usize = 16;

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
        lensbench_core::mem::area(w, h).saturating_mul(std::mem::size_of::<C64>() as u64)
    }

    /// a（w × h）をその場で変換する。t は転置の作業域（大きさは合わせる。続けて変換するときに使い回す）
    pub fn process_with(&self, a: &mut [C64], t: &mut Vec<C64>) {
        let (w, h) = (self.w, self.h);
        assert_eq!(a.len(), w * h, "FFT grid size");
        let par = w * h >= PAR_MIN && !sequential();
        let rows = |a: &mut [C64], n: usize, f: &dyn Fft<f64>| {
            let sl = f.get_inplace_scratch_len();
            if par {
                let nt = current_threads().max(1);
                let nrows = a.len() / n;
                let chunk_rows = (nrows / (nt * 4)).max(1);
                for_each_chunk_mut(a, chunk_rows * n, |_, chunk| {
                    let mut scratch = vec![C64::new(0.0, 0.0); sl];
                    for r in chunk.chunks_exact_mut(n) {
                        f.process_with_scratch(r, &mut scratch);
                    }
                });
            } else {
                let mut scratch = vec![C64::new(0.0, 0.0); sl];
                for r in a.chunks_exact_mut(n) {
                    f.process_with_scratch(r, &mut scratch);
                }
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

    /// n × n の正方の格子 src を p × p（p ≥ n）にゼロ詰めした順方向 2 次元 FFT の結果を、
    /// 転置された向き（`t[ix * p + iy]` = 元の (iy, ix)）で返す。
    /// 行 n..p のゼロの帯を飛ばし、p × p の帯ごとの転置と列の FFT を組にしてキャッシュに載せる
    pub fn forward_padded_transposed(src: &[C64], n: usize, p: usize) -> Vec<C64> {
        assert_eq!(src.len(), n * n, "square FFT input size");
        assert!(n <= p, "padded FFT size must be at least n");
        let fft = plan(p, false);
        let scratch_len = fft.get_inplace_scratch_len();
        let par = p * p >= PAR_MIN && !sequential();

        // 行 0..n だけ埋めれば残りの行 n..p は 0 のまま
        let mut rows = vec![C64::new(0.0, 0.0); n * p];
        if n > 0 {
            let run_rows = |j0: usize, chunk: &mut [C64]| {
                let mut scratch = vec![C64::new(0.0, 0.0); scratch_len];
                for (dj, row) in chunk.chunks_exact_mut(p).enumerate() {
                    let j = j0 + dj;
                    row[..n].copy_from_slice(&src[j * n..j * n + n]);
                    fft.process_with_scratch(row, &mut scratch);
                }
            };
            if par {
                let nt = current_threads().max(1);
                let chunk_rows = (n / (nt * 4)).max(1);
                for_each_chunk_mut(&mut rows, chunk_rows * p, |c, chunk| {
                    run_rows(c * chunk_rows, chunk);
                });
            } else {
                run_rows(0, &mut rows);
            }
        }

        // n × p を p × p の転置の帯に写しながら、そのまま各行（元の列）を FFT する
        let mut t = vec![C64::new(0.0, 0.0); p * p];
        let band = |b: usize, d: &mut [C64]| {
            let i0 = b * BLOCK;
            let nx = d.len() / p;
            for j0 in (0..n).step_by(BLOCK) {
                let j1 = (j0 + BLOCK).min(n);
                for dx0 in (0..nx).step_by(TILE) {
                    let dx1 = (dx0 + TILE).min(nx);
                    for j in j0..j1 {
                        let sr = &rows[j * p + i0 + dx0..j * p + i0 + dx1];
                        for (k, &v) in sr.iter().enumerate() {
                            d[(dx0 + k) * p + j] = v;
                        }
                    }
                }
            }
            let mut scratch = vec![C64::new(0.0, 0.0); scratch_len];
            for row in d.chunks_exact_mut(p) {
                fft.process_with_scratch(row, &mut scratch);
            }
        };
        if par {
            for_each_chunk_mut(&mut t, BLOCK * p, band);
        } else {
            t.chunks_mut(BLOCK * p)
                .enumerate()
                .for_each(|(b, d)| band(b, d));
        }
        t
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
            for dx0 in (0..nx).step_by(TILE) {
                let dx1 = (dx0 + TILE).min(nx);
                for y in y0..y1 {
                    let sr = &src[y * w + x0 + dx0..y * w + x0 + dx1];
                    for (k, &v) in sr.iter().enumerate() {
                        d[(dx0 + k) * h + y] = v;
                    }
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
