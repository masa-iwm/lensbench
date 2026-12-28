//! 波長の色で重ねる像（色つきの点像・スルーフォーカスの断面）: 波長の見せる色と、1 波長の点像を画素・帯に積分する所。
//!
//! 波長の色は、CIE 1931 の等色関数の近似式（Wyman・Sloan・Shirley 2013、多峰のガウス関数）から直線の sRGB にし、
//! 色域の外は白を足して中に入れる。明るさは系の波長のウェイト（相対感度）で決め、等色関数の明るさは入れない
//! （ウェイトを視感度に合わせた系で二重に掛けないため）。最後に、全部の波長が同じ所に重なると白になるように
//! チャンネルごとに合わせる: 収差の無い像は白く、色が付いて見える所は波長ごとに像がずれている所になる。

use crate::energy::Spots;
use crate::psf::{psf_covering, Psf, PHASE_STEP_WARN};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::{invalid, Result};

/// 見せる波長 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveColor {
    /// 波長の番号（0 始まり）
    pub wave: usize,
    /// 光の取り分（ウェイト / 選んだ波長のウェイトの和）
    pub share: f64,
    /// 直線の sRGB。取り分を掛けて全部の波長で足すと、白に合わせられたときは (1, 1, 1)
    pub rgb: [f64; 3],
}

/// 等色関数の近似式を使う範囲 [µm]。外側は端の色のまま（実際の色度も長い側は 0.7 µm、短い側は 0.4 µm の先でほぼ変わらない）
const LOOKUP: (f64, f64) = (0.42, 0.68);
/// 見える光とみなす範囲 [µm]
const VISIBLE: (f64, f64) = (0.38, 0.78);

/// 波長 lam [µm] の単色光の色: 直線の sRGB、いちばん大きいチャンネルを 1 に
pub fn spectral_rgb(lam: f64) -> [f64; 3] {
    let l = lam.clamp(LOOKUP.0, LOOKUP.1) * 1e3;
    let g = |mu: f64, a: f64, b: f64| {
        let t = (l - mu) / if l < mu { a } else { b };
        (-0.5 * t * t).exp()
    };
    let x =
        1.056 * g(599.8, 37.9, 31.0) + 0.362 * g(442.0, 16.0, 26.7) - 0.065 * g(501.1, 20.4, 26.2);
    let y = 0.821 * g(568.8, 46.9, 40.5) + 0.286 * g(530.9, 16.3, 31.1);
    let z = 1.217 * g(437.0, 11.8, 36.0) + 0.681 * g(459.0, 26.0, 13.8);
    let c = [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.2040 * y + 1.0570 * z,
    ];
    let low = c.iter().copied().fold(0.0, f64::min);
    let c = c.map(|v| v - low);
    let top = c.iter().copied().fold(0.0, f64::max);
    c.map(|v| v / top)
}

/// 系の波長 waves（0 始まり）の見せる色と、色についての注意
pub fn wave_colors(s: &System, waves: &[usize]) -> Result<(Vec<WaveColor>, Vec<String>)> {
    let total: f64 = waves.iter().map(|&w| s.weights[w]).sum();
    if !(total > 0.0) {
        invalid!("no weighted wavelength");
    }
    let used: Vec<usize> = (waves.iter().copied())
        .filter(|&w| s.weights[w] > 0.0)
        .collect();
    let um: Vec<f64> = used.iter().map(|&w| s.wave(w).mm() * 1e3).collect();
    let (lo, hi) = (um.iter()).fold((f64::INFINITY, 0.0f64), |a, &l| (a.0.min(l), a.1.max(l)));
    let mut notes = Vec::new();
    let raw: Vec<[f64; 3]> = if lo >= VISIBLE.0 && hi <= VISIBLE.1 {
        um.iter().map(|&l| spectral_rgb(l)).collect()
    } else {
        notes.push("some wavelengths are outside the visible range, so the colors are false colors: the shortest wavelength is blue and the longest is red".to_string());
        // 1 波長だけなら色を付けない
        let at = |l: f64| 0.45 + (l - lo) / (hi - lo) * 0.19;
        (um.iter())
            .map(|&l| {
                if hi > lo {
                    spectral_rgb(at(l))
                } else {
                    [1.0; 3]
                }
            })
            .collect()
    };
    let share: Vec<f64> = used.iter().map(|&w| s.weights[w] / total).collect();
    let sum = [0, 1, 2].map(|c| (raw.iter().zip(&share)).map(|(r, k)| r[c] * k).sum::<f64>());
    let top = sum.iter().copied().fold(0.0, f64::max);
    // どれかのチャンネルに光がほとんど無い（1 波長・赤だけなど）なら白に合わせられない: 色のまま
    let balanced = sum.iter().all(|v| *v >= BALANCE * top);
    let gain = sum.map(|v| 1.0 / if balanced { v } else { top });
    let out = (used.iter().zip(&raw).zip(&share))
        .map(|((&wave, r), &share)| WaveColor {
            wave,
            share,
            rgb: [0, 1, 2].map(|c| r[c] * gain[c]),
        })
        .collect();
    Ok((out, notes))
}

/// 白に合わせるのに要る、いちばん弱いチャンネルの光の、いちばん強いチャンネルに対する割合
const BALANCE: f64 = 0.05;

/// 点像の求め方
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    /// 回折 PSF（FFT PSF、格子は自動）
    Diffraction,
    /// 光線の密度（瞳の光線の数）
    Geometric(usize),
}

/// 瞳の円の中の n 点（ひまわりの種の並び）。面積あたりの数がそろい、格子のような向きの並びが無いので、画素や帯に
/// 数えてもしま模様が出にくい
pub fn sunflower(n: usize) -> (Vec<f64>, Vec<f64>) {
    let turn = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..n)
        .map(|k| {
            let r = ((k as f64 + 0.5) / n as f64).sqrt();
            let (s, c) = (k as f64 * turn).sin_cos();
            (r * c, r * s)
        })
        .unzip()
}

/// 1 波長の点像（光線の像面の点か、PSF の格子）
pub enum Light {
    Rays(Spots),
    Psf(Box<Psf>),
}

impl Light {
    /// 視野 f の、波長 waves ごとの点像。PSF の格子は、できるだけ主光線の像点から half [レンズ単位] まで覆う（光の広がりより
    /// 狭くはしない）。
    ///
    /// 回折で、格子の上限でも光が入りきらない波長が 1 つでもあれば、全部の波長を光線の密度にする。格子の大きさは波長に
    /// 比例するので、切れたまま重ねると、外側に長い波長だけが残って実物に無い色が出る
    pub fn of_field(
        s: &System,
        f: FieldSel,
        waves: &[usize],
        m: Method,
        half: f64,
        notes: &mut GridNotes,
    ) -> Result<Vec<Light>> {
        notes.total += waves.len();
        let n = match m {
            Method::Geometric(n) => n,
            Method::Diffraction => {
                let got = lensbench_core::par::try_map(waves, |&w| psf_covering(s, f, w, half))?;
                if got.iter().all(Option::is_some) {
                    return Ok((got.into_iter().flatten())
                        .map(|p| {
                            notes.add(&p);
                            Light::Psf(Box::new(p))
                        })
                        .collect());
                }
                notes.fallback += waves.len();
                FALLBACK_RAYS
            }
        };
        let (px, py) = sunflower(n);
        lensbench_core::par::try_map(waves, |&w| {
            Ok(Light::Rays(Spots::pupil(s, f, w, &px, &py)?))
        })
    }

    /// 主波長の主光線の像点から測った帯の境 edges（小さい順）の間に入る光の割合（1 方向の積分。along_x なら x の向きの帯）
    pub fn bands(&self, along_x: bool, edges: &[f64]) -> Result<Vec<f64>> {
        let own;
        let sp = match self {
            Light::Rays(sp) => sp,
            Light::Psf(p) => {
                own = Spots::psf(p)?;
                &own
            }
        };
        let (_, below) = sp.line_spread(sp.chief, along_x, edges);
        Ok(below.windows(2).map(|b| b[1] - b[0]).collect())
    }

    /// 光線の像面の点の [`Light::pixels`]
    pub fn rays(sp: &Spots, pixel: f64, half: usize) -> Vec<f64> {
        let side = 2 * half + 1;
        let mut img = vec![0.0; side * side];
        let c = half as f64;
        for p in &sp.pts {
            let (x, y) = ((p[0] - sp.chief.0) / pixel, (p[1] - sp.chief.1) / pixel);
            crate::imagesim::splat(&mut img, side, side, x + c, c - y, p[2] / sp.total);
        }
        img
    }

    /// 主波長の主光線の像点を中心にした (2 half + 1)² の画素（大きさ pixel）に入る光の割合（行 0 が +y）
    pub fn pixels(&self, pixel: f64, half: usize) -> Vec<f64> {
        let side = 2 * half + 1;
        match self {
            Light::Rays(sp) => Light::rays(sp, pixel, half),
            Light::Psf(p) => {
                let (n, ker) = crate::imagesim::bin_kernel(p, pixel, half);
                // 核は和が 1（格子の中の光）。格子の外の光は図に出さない
                let k = p.enclosed.min(1.0);
                let r = n / 2;
                let mut img = vec![0.0; side * side];
                for j in 0..side {
                    for i in 0..side {
                        let (a, b) = (i + r, j + r);
                        if a >= half && b >= half && a - half < n && b - half < n {
                            img[j * side + i] = k * ker[(b - half) * n + a - half];
                        }
                    }
                }
                img
            }
        }
    }
}

/// 1 波長の光線の像面の上の点と向き（像面が平らで、手前の媒質で光線がまっすぐ進む系）。像面をずらしても追い直さず、
/// 同じ物体の点から出た光線を伸ばす
pub struct Beam {
    /// 主波長の主光線から測った (x, y, dx/dz, dy/dz, 光の割合)
    rays: Vec<[f64; 5]>,
}

impl Beam {
    pub fn new(s: &System, f: FieldSel, w: usize, n: usize) -> Result<Beam> {
        let (px, py) = sunflower(n);
        let c = s.try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)?;
        let t = s.try_trace(f, &px, &py, Some(w), None, false)?;
        let amp = crate::analysis::apodized(s, f, &px, &py, &vec![1.0; n])?;
        let total: f64 = (0..n).filter(|&i| t.ok(i)).map(|i| amp[i]).sum();
        if !(total > 0.0) {
            invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no ray of the field reaches the image");
        }
        if !c.traced(0) {
            invalid!(code = lensbench_core::error::code::CHIEF_RAY_MISSED; "the chief ray doesn't reach the image");
        }
        let line = |p: [f64; 3], k: [f64; 3]| [p[0], p[1], k[0] / k[2], k[1] / k[2]];
        let o = line(c.rays[0].xyz, c.rays[0].lmn);
        let rays = (0..n)
            .filter(|&i| t.ok(i))
            .map(|i| {
                let r = line(t.rays[i].xyz, t.rays[i].lmn);
                [
                    r[0] - o[0],
                    r[1] - o[1],
                    r[2] - o[2],
                    r[3] - o[3],
                    amp[i] / total,
                ]
            })
            .collect();
        Ok(Beam { rays })
    }

    /// 像面を局所の z の向きに z ずらした所の、±half を n 本の等しい帯に分けた光の割合（[`Light::bands`] と同じ）
    pub fn bands(&self, z: f64, along_x: bool, half: f64, n: usize) -> Vec<f64> {
        let k = if along_x { 0 } else { 1 };
        let mut out = vec![0.0; n];
        for r in &self.rays {
            let at = ((r[k] + z * r[k + 2]) / half + 1.0) * 0.5 * n as f64;
            if at >= 0.0 && at < n as f64 {
                out[at as usize] += r[4];
            }
        }
        out
    }
}

/// 回折の代わりに光線の密度を使うときの光線の数
const FALLBACK_RAYS: usize = 20_000;

/// 点像ごとの、光線の密度への切り替えと瞳の標本の不足を数えて、種類ごとに 1 行の注意にする
#[derive(Debug, Clone, Copy, Default)]
pub struct GridNotes {
    total: usize,
    fallback: usize,
    /// 瞳の標本が足りない点像の数と、いちばん大きい位相差
    coarse: (usize, f64),
}

impl GridNotes {
    fn add(&mut self, p: &Psf) {
        if p.phase_step > PHASE_STEP_WARN {
            self.coarse = (self.coarse.0 + 1, self.coarse.1.max(p.phase_step));
        }
    }

    pub fn merge(&mut self, o: &GridNotes) {
        self.total += o.total;
        self.fallback += o.fallback;
        self.coarse = (self.coarse.0 + o.coarse.0, self.coarse.1.max(o.coarse.1));
    }

    pub fn lines(&self) -> Vec<String> {
        let (n, mut out) = (self.total, Vec::new());
        if self.fallback > 0 {
            let k = self.fallback;
            out.push(format!("{k} of {n} point images do not fit in the largest PSF grid, or share the field with one that does not; the ray density is used for them"));
        }
        if self.coarse.0 > 0 {
            let (k, step) = self.coarse;
            out.push(format!("{k} of {n} point images are undersampled in the pupil; the phase changes by up to {step:.2} rad between neighboring samples (use method geometric)"));
        }
        out
    }
}
