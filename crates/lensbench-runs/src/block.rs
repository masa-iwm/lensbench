//! 画素の塊ごとの乱数列で、像の露光をまとめて引く（[`SensorNoise::expose_mean_blocks`]）。
//!
//! 1 画素ずつ [`SensorNoise::expose`] を呼ぶのと分布は同じ（ショット雑音は同じ正規近似の Poisson・平均 30 未満は
//! 厳密な Poisson、読み出し雑音は正規分布、AD の丸めと切り詰めも同じ式）。違うのは乱数の引き方だけで、
//! 乱数を画素の塊（[`NOISE_BLOCK`] 画素）ごとの計数器（SplitMix64 の i 番目を直接求める）から引くので、
//! 塊の中は分岐の無いループでベクトル命令になり、塊は並列に回せる。乱数列は (種, 塊の番号, 枚, 画素) だけで決まり、
//! スレッド数・CPU（AVX2 の有無）によらず同じビット。

use super::{mix, zig_tables, Rng, SensorNoise, ZigTables, ZIG_R};

/// 乱数列の塊の画素数（列は塊ごとに決まる。変えると値が変わる）
pub const NOISE_BLOCK: usize = 2048;

/// SplitMix64 の増分
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
/// 2^52（u64 の下 52 ビットを f64 にする: 指数を 2^52 にした数から 2^52 を引く）
const TWO52: f64 = 4_503_599_627_370_496.0;

impl SensorNoise {
    /// 平均の電子数が `mu[j] × scale` の画素を `n`（0 は 1 とみなす）枚露光した平均を `out` に入れる
    /// （1 枚なら割らない）。1 枚ごとの露光は [`Self::expose`] と同じ分布で、乱数は種 `seed` から画素の塊ごとに
    /// 決まる列（スレッド数・CPU によらず同じビット）。値でない `mu × scale` はそのまま返す
    pub fn expose_mean_blocks(&self, mu: &[f64], scale: f64, n: usize, seed: u64, out: &mut [f64]) {
        self.expose_mean_blocks_on(mu, scale, n, seed, out, has_avx2());
    }

    /// [`Self::expose_mean_blocks`] without the AVX2 path (for the test that both give the same bits)
    #[doc(hidden)]
    pub fn expose_mean_blocks_portable(
        &self,
        mu: &[f64],
        scale: f64,
        n: usize,
        seed: u64,
        out: &mut [f64],
    ) {
        self.expose_mean_blocks_on(mu, scale, n, seed, out, false);
    }

    fn expose_mean_blocks_on(
        &self,
        mu: &[f64],
        scale: f64,
        n: usize,
        seed: u64,
        out: &mut [f64],
        avx2: bool,
    ) {
        assert_eq!(mu.len(), out.len(), "expose_mean_blocks: lengths differ");
        let n = n.max(1);
        let base = mix(seed ^ 0xB10C_5EED_0000_0001);
        lensbench_core::par::for_each_chunk_mut(out, NOISE_BLOCK, |b, o| {
            let s = b * NOISE_BLOCK;
            let key = mix(base.wrapping_add(b as u64));
            block(self, &mu[s..s + o.len()], scale, n, key, o, avx2);
        });
    }
}

fn has_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// 1 フレームの露光の式の値（AD の刻み・上限、飽和）
#[derive(Clone, Copy)]
struct Conv {
    shot: bool,
    read: f64,
    /// AD の刻み q と上限 2^bits − 1（bits > 0）
    ad: Option<(f64, f64)>,
    /// 飽和（bits = 0 で full_well > 0）
    fw: Option<f64>,
}

/// 0 より大きければそのまま、ほかは +0（ベクトルの max(x, 0) と同じビット）
#[inline(always)]
fn pos(x: f64) -> f64 {
    if x > 0.0 {
        x
    } else {
        0.0
    }
}

/// x < top ならそのまま、ほかは top（ベクトルの min(x, top) と同じビット）
#[inline(always)]
fn below(x: f64, top: f64) -> f64 {
    if x < top {
        x
    } else {
        top
    }
}

impl Conv {
    /// 電子数 e の AD 変換（ベクトルの版と同じ式）
    #[inline(always)]
    fn ad(&self, e: f64) -> f64 {
        if let Some((q, top)) = self.ad {
            below(pos((e / q).round()), top) * q
        } else if let Some(fw) = self.fw {
            below(pos(e), fw)
        } else {
            e
        }
    }
    /// 平均 l の画素の 1 枚（ショット雑音は平均 30 以上の正規近似、Rng::poisson_fast と同じ式。平均が正でなければ 0）
    #[inline(always)]
    fn pixel(&self, l: f64, zs: f64, zr: f64) -> f64 {
        let mut e = if self.shot {
            if l > 0.0 {
                pos((l + pos(l).sqrt() * zs).round())
            } else {
                0.0
            }
        } else {
            l
        };
        if self.read > 0.0 {
            e += self.read * zr;
        }
        self.ad(e)
    }
}

/// 1 つの塊（長さ NOISE_BLOCK 以下）
fn block(
    nz: &SensorNoise,
    mu: &[f64],
    scale: f64,
    n: usize,
    key: u64,
    out: &mut [f64],
    avx2: bool,
) {
    let m = mu.len();
    debug_assert!(m <= NOISE_BLOCK);
    // 表の外れ（楔・裾、約 1 %）と平均 30 未満の厳密な Poisson に使う、塊ごとの別の列
    let mut fb = Rng(mix(key ^ 0xFA11_BAC0_0000_0001));
    let lam: Vec<f64> = mu.iter().map(|v| v * scale).collect();
    // 正規近似の効かない画素（0 < 平均 < 30）は厳密な Poisson で引き直す。値でない画素は最後に平均をそのまま返す
    let low: Vec<u16> = if nz.shot {
        (0..m)
            .filter(|&j| lam[j] > 0.0 && lam[j] < 30.0)
            .map(|j| j as u16)
            .collect()
    } else {
        Vec::new()
    };
    let cv = Conv {
        shot: nz.shot,
        read: nz.read,
        ad: (nz.bits > 0).then(|| {
            let levels = (1u64 << nz.bits.min(63)) as f64;
            (nz.full_well / levels, levels - 1.0)
        }),
        fw: (nz.bits == 0 && nz.full_well > 0.0).then_some(nz.full_well),
    };
    let t = zig_tables();
    let (mut zs, mut zr) = (vec![0.0; m], vec![0.0; m]);
    let mut skip = vec![0.0; m];
    for &j in &low {
        skip[j as usize] = 1.0;
    }
    let mut rej = Vec::new();
    out.fill(0.0);
    let mut ctr = 0u64;
    for _ in 0..n {
        if nz.shot {
            normals(key, ctr, &mut zs, &mut fb, t, &mut rej, avx2);
            ctr += m as u64;
        }
        if nz.read > 0.0 {
            normals(key, ctr, &mut zr, &mut fb, t, &mut rej, avx2);
            ctr += m as u64;
        }
        frame(&cv, &lam, &zs, &zr, &skip, out, avx2);
        for &j in &low {
            let j = j as usize;
            let mut e = fb.poisson(lam[j]);
            if nz.read > 0.0 {
                e += nz.read * zr[j];
            }
            out[j] += cv.ad(e);
        }
    }
    if n > 1 {
        let k = n as f64;
        out.iter_mut().for_each(|o| *o /= k);
    }
    for (o, &l) in out.iter_mut().zip(&lam) {
        if !l.is_finite() {
            *o = l;
        }
    }
}

/// 1 枚の露光の式を `out` に足す（`skip` が 0 でない画素＝ショットの平均 30 未満は足さず、呼ぶ側が引き直して足す）。
/// AVX2 の版も同じ式・同じビット
fn frame(
    cv: &Conv,
    lam: &[f64],
    zs: &[f64],
    zr: &[f64],
    skip: &[f64],
    out: &mut [f64],
    avx2: bool,
) {
    // SAFETY: AVX2 があることを呼ぶ側が確かめた
    #[cfg(target_arch = "x86_64")]
    let k0 = if avx2 {
        unsafe { simd::frame(cv, lam, zs, zr, skip, out) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let k0 = {
        let _ = avx2;
        0
    };
    for j in k0..lam.len() {
        if skip[j] == 0.0 {
            out[j] += cv.pixel(lam[j], zs[j], zr[j]);
        }
    }
}

/// 計数器 `ctr` から `z.len()` 個の標準正規乱数（Ziggurat 法、[`Rng::normal_fast`] と同じ表）。表の長方形に入る値
/// （約 99 %）は分岐の無いループ（AVX2 では 4 つずつ）で決め、外れた値だけ後で楔・裾の判定（乱数は `fb` から）を
/// する。分布は厳密
fn normals(
    key: u64,
    ctr: u64,
    z: &mut [f64],
    fb: &mut Rng,
    t: &ZigTables,
    rej: &mut Vec<u32>,
    avx2: bool,
) {
    rej.clear();
    // SAFETY: AVX2 があることを呼ぶ側が確かめた
    #[cfg(target_arch = "x86_64")]
    let k0 = if avx2 {
        unsafe { simd::normals(key, ctr, z, &t.x, rej) }
    } else {
        0
    };
    #[cfg(not(target_arch = "x86_64"))]
    let k0 = {
        let _ = avx2;
        0
    };
    for (k, zk) in z.iter_mut().enumerate().skip(k0) {
        let (i, x) = draw(key, ctr + k as u64, &t.x);
        if x.abs() < t.x[i + 1] {
            *zk = x;
        } else {
            rej.push(k as u32);
        }
    }
    // 外れは番号の順に（乱数 fb を使う順が決まる）
    for &k in rej.iter() {
        let k = k as usize;
        let (i, x) = draw(key, ctr + k as u64, &t.x);
        z[k] = outside(i, x, fb, t);
    }
}

/// 計数器 c の 64 ビットの乱数から、層 i と (−x[i], x[i]) の一様な値 x
#[inline(always)]
fn draw(key: u64, c: u64, tx: &[f64; 257]) -> (usize, f64) {
    let u = mix(key.wrapping_add(c.wrapping_mul(GAMMA)));
    // 下の 8 ビットで層、上の 52 ビットで (−1, 1) の一様乱数（ビットは重ならない）。u64 から f64 への変換は
    // 指数を 2^52 にした数のビットに入れて 2^52 − 0.5 を引く（v + 0.5 で、どれも丸めなし）
    let i = (u & 0xff) as usize;
    let v = f64::from_bits(TWO52.to_bits() | (u >> 12)) - (TWO52 - 0.5);
    let s = v * TWO_M51 - 1.0;
    (i, s * tx[i])
}

/// 2^−51
const TWO_M51: f64 = 1.0 / (1u64 << 51) as f64;

/// 表の長方形の外れ: 裾（i = 0）か楔の判定（[`Rng::normal_fast`] と同じ）。楔で外れたら最初から引き直す
#[cold]
fn outside(i: usize, x: f64, fb: &mut Rng, t: &ZigTables) -> f64 {
    if i == 0 {
        loop {
            let a = -fb.uniform().ln() / ZIG_R;
            let b = -fb.uniform().ln();
            if 2.0 * b >= a * a {
                return if x < 0.0 { -(ZIG_R + a) } else { ZIG_R + a };
            }
        }
    }
    if t.f[i + 1] + (t.f[i] - t.f[i + 1]) * fb.uniform() < (-0.5 * x * x).exp() {
        return x;
    }
    fb.normal_fast()
}

/// AVX2 の版（スカラーの版と同じ式で同じビット。FMA は使わない）
#[cfg(target_arch = "x86_64")]
mod simd {
    use super::{Conv, GAMMA, TWO52, TWO_M51};
    use std::arch::x86_64::*;

    /// 64 ビットの積の下 64 ビット（AVX2 に 64 ビットの掛け算は無いので 32 ビットの積 3 つで）
    #[inline(always)]
    unsafe fn mul64(a: __m256i, b: __m256i) -> __m256i {
        // SAFETY: AVX2 は呼び出し側が確かめてから呼ぶ（mod simd の外の is_x86_feature_detected!）。ポインタは長さ n4 の内側だけ
        unsafe {
            let lo = _mm256_mul_epu32(a, b);
            let t1 = _mm256_mul_epu32(_mm256_srli_epi64::<32>(a), b);
            let t2 = _mm256_mul_epu32(a, _mm256_srli_epi64::<32>(b));
            _mm256_add_epi64(lo, _mm256_slli_epi64::<32>(_mm256_add_epi64(t1, t2)))
        }
    }

    /// lib.rs の mix（SplitMix64 の 1 段）の 4 つ分
    #[inline(always)]
    unsafe fn mix(z: __m256i) -> __m256i {
        // SAFETY: AVX2 は呼び出し側が確かめてから呼ぶ（mod simd の外の is_x86_feature_detected!）。ポインタは長さ n4 の内側だけ
        unsafe {
            let z = _mm256_add_epi64(z, _mm256_set1_epi64x(GAMMA as i64));
            let z = mul64(
                _mm256_xor_si256(z, _mm256_srli_epi64::<30>(z)),
                _mm256_set1_epi64x(0xBF58_476D_1CE4_E5B9u64 as i64),
            );
            let z = mul64(
                _mm256_xor_si256(z, _mm256_srli_epi64::<27>(z)),
                _mm256_set1_epi64x(0x94D0_49BB_1331_11EBu64 as i64),
            );
            _mm256_xor_si256(z, _mm256_srli_epi64::<31>(z))
        }
    }

    /// super::normals の速い道を 4 つずつ（外れは NaN）。済んだ個数を返す
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn normals(
        key: u64,
        ctr: u64,
        z: &mut [f64],
        tx: &[f64; 257],
        rej: &mut Vec<u32>,
    ) -> usize {
        // SAFETY: AVX2 は呼び出し側が確かめてから呼ぶ（mod simd の外の is_x86_feature_detected!）。ポインタは長さ n4 の内側だけ
        unsafe {
            let n4 = z.len() / 4 * 4;
            let keyv = _mm256_set1_epi64x(key as i64);
            let g = _mm256_set1_epi64x(GAMMA as i64);
            let mut c = _mm256_add_epi64(
                _mm256_set1_epi64x(ctr as i64),
                _mm256_set_epi64x(3, 2, 1, 0),
            );
            let four = _mm256_set1_epi64x(4);
            let (lowbyte, one) = (_mm256_set1_epi64x(0xff), _mm256_set1_epi64x(1));
            let expo = _mm256_set1_epi64x(TWO52.to_bits() as i64);
            let (half, scale, onef) = (
                _mm256_set1_pd(TWO52 - 0.5),
                _mm256_set1_pd(TWO_M51),
                _mm256_set1_pd(1.0),
            );
            let absm = _mm256_castsi256_pd(_mm256_set1_epi64x(i64::MAX));
            let mut k = 0;
            while k < n4 {
                let u = mix(_mm256_add_epi64(keyv, mul64(c, g)));
                let i = _mm256_and_si256(u, lowbyte);
                let v = _mm256_sub_pd(
                    _mm256_castsi256_pd(_mm256_or_si256(_mm256_srli_epi64::<12>(u), expo)),
                    half,
                );
                let s = _mm256_sub_pd(_mm256_mul_pd(v, scale), onef);
                let xi = _mm256_i64gather_pd::<8>(tx.as_ptr(), i);
                let xn = _mm256_i64gather_pd::<8>(tx.as_ptr(), _mm256_add_epi64(i, one));
                let x = _mm256_mul_pd(s, xi);
                let ok = _mm256_cmp_pd::<_CMP_LT_OQ>(_mm256_and_pd(x, absm), xn);
                _mm256_storeu_pd(z.as_mut_ptr().add(k), x);
                let bad = !_mm256_movemask_pd(ok) & 0xf;
                if bad != 0 {
                    for b in 0..4 {
                        if bad >> b & 1 != 0 {
                            rej.push((k + b) as u32);
                        }
                    }
                }
                c = _mm256_add_epi64(c, four);
                k += 4;
            }
            n4
        }
    }

    /// f64::round（0 から遠い方へ）と同じビット: 0 の方へ切り捨て、残りが 0.5 以上なら符号の向きに 1 足す
    #[inline(always)]
    unsafe fn round(x: __m256d) -> __m256d {
        // SAFETY: AVX2 は呼び出し側が確かめてから呼ぶ（mod simd の外の is_x86_feature_detected!）。ポインタは長さ n4 の内側だけ
        unsafe {
            let t = _mm256_round_pd::<{ _MM_FROUND_TO_ZERO | _MM_FROUND_NO_EXC }>(x);
            let d = _mm256_sub_pd(x, t);
            let absm = _mm256_castsi256_pd(_mm256_set1_epi64x(i64::MAX));
            let up = _mm256_cmp_pd::<_CMP_GE_OQ>(_mm256_and_pd(d, absm), _mm256_set1_pd(0.5));
            let sgn = _mm256_or_pd(_mm256_andnot_pd(absm, x), _mm256_set1_pd(1.0));
            _mm256_blendv_pd(t, _mm256_add_pd(t, sgn), up)
        }
    }

    /// super::Conv::pixel の 4 つずつ。済んだ個数を返す
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn frame(
        cv: &Conv,
        lam: &[f64],
        zs: &[f64],
        zr: &[f64],
        skip: &[f64],
        out: &mut [f64],
    ) -> usize {
        // SAFETY: AVX2 は呼び出し側が確かめてから呼ぶ（mod simd の外の is_x86_feature_detected!）。ポインタは長さ n4 の内側だけ
        unsafe {
            let n4 = lam.len() / 4 * 4;
            let zero = _mm256_setzero_pd();
            let read = _mm256_set1_pd(cv.read);
            let (q, top) = cv.ad.unwrap_or((1.0, 0.0));
            let (qv, topv) = (_mm256_set1_pd(q), _mm256_set1_pd(top));
            let fwv = _mm256_set1_pd(cv.fw.unwrap_or(0.0));
            let mut k = 0;
            while k < n4 {
                let l = _mm256_loadu_pd(lam.as_ptr().add(k));
                let mut e = if cv.shot {
                    let zsv = _mm256_loadu_pd(zs.as_ptr().add(k));
                    // pos(x) = max(x, 0)、below(x, top) = min(x, top)（MAXPD・MINPD は比べて 2 つ目を返す: スカラーの版と同じ）
                    let sq = _mm256_sqrt_pd(_mm256_max_pd(l, zero));
                    let gv = _mm256_max_pd(round(_mm256_add_pd(l, _mm256_mul_pd(sq, zsv))), zero);
                    _mm256_and_pd(gv, _mm256_cmp_pd::<_CMP_GT_OQ>(l, zero))
                } else {
                    l
                };
                if cv.read > 0.0 {
                    e = _mm256_add_pd(e, _mm256_mul_pd(read, _mm256_loadu_pd(zr.as_ptr().add(k))));
                }
                let o = if cv.ad.is_some() {
                    let t = _mm256_min_pd(_mm256_max_pd(round(_mm256_div_pd(e, qv)), zero), topv);
                    _mm256_mul_pd(t, qv)
                } else if cv.fw.is_some() {
                    _mm256_min_pd(_mm256_max_pd(e, zero), fwv)
                } else {
                    e
                };
                // 引き直す画素（skip ≠ 0）は足さない（+0 を足すと −0 の和の符号が変わりうるので、元の値を残す）
                let keep = _mm256_cmp_pd::<_CMP_EQ_OQ>(_mm256_loadu_pd(skip.as_ptr().add(k)), zero);
                let acc = _mm256_loadu_pd(out.as_ptr().add(k));
                let sum = _mm256_add_pd(acc, o);
                _mm256_storeu_pd(out.as_mut_ptr().add(k), _mm256_blendv_pd(acc, sum, keep));
                k += 4;
            }
            n4
        }
    }
}
