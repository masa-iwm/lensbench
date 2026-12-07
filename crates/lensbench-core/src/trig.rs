//! まとめて計算する sin・cos（干渉の計算の位相因子 exp(iφ) 用）。
//!
//! libm の sin・cos を 1 個ずつ呼ぶ代わりに、分岐のない多項式で 8 個ずつ計算する（コンパイラが SIMD にする）。
//! - 引数の簡約: q = round(φ / (π/2))、r = φ − q·(π/2)（π/2 を 3 つに分けた Cody–Waite、fdlibm の値）。
//!   |q| < 2^20 なら q·(π/2 の上位) が丸めなしで、r の誤差は r の 1 ulp 程度。
//! - |r| ≤ π/4 の sin・cos は fdlibm の __kernel_sin・__kernel_cos と同じ係数（誤差 1〜2 ulp）。
//! - [`MAX_ARG`] < |φ| ≤ [`MAX_ARG_MED`] は π/2 を 24 ビットずつ 4 つに分けた簡約（|q| < 2^28 なら各項の積が丸めなし）。
//!   r の絶対誤差は |φ|·1e-23 程度で、φ 自体の丸め（|φ|·1e-16）より十分小さい（光路差 300 mm 程度で
//!   |φ| ≈ 2.5e6 になり、ここが libm に戻って遅かった）。|φ| ≤ MAX_ARG の値は今までと同じビット。
//! - |φ| が [`MAX_ARG_MED`] を超える・NaN・無限大を含む 8 個は libm に戻す。
//!
//! 結果は libm と最下位の数ビット違うことがある（φ の丸め誤差 |φ|·1e-16 と同程度）。
//! 浮動小数の演算の順は固定なので、スレッド数によらず同じビットになる。AVX2・FMA のある CPU では積和を融合する
//! （[`crate::fma`]。融合しない版との差は最下位の数ビット）。

// 係数は fdlibm の値をそのまま書く
#![allow(clippy::excessive_precision)]

use crate::fma::madd;
use num_complex::Complex64;

/// 多項式で計算する |φ| の上限（q·(π/2 の上位 33 ビット) が丸めなしになる範囲）。
#[doc(hidden)]
pub const MAX_ARG: f64 = 1.0e6;

/// 4 つに分けた簡約で多項式を使う |φ| の上限（q < 2^28 で q·(24 ビットの項) が丸めなし）。
#[doc(hidden)]
pub const MAX_ARG_MED: f64 = 2.0e8;

const INV_PIO2: f64 = std::f64::consts::FRAC_2_PI;
// π/2 を最も近い 24 ビットずつに分けた値（4 つ目は残りの倍精度）。和と π/2 の差は 5e-40
const MPIO2_1: f64 = 1.5707963705062866; // 0x1.921fb6p+0
const MPIO2_2: f64 = -4.371138828673793e-08; // -0x1.777a5cp-25
const MPIO2_3: f64 = -1.7151245100058819e-15; // -0x1.ee59dap-50
const MPIO2_4: f64 = 1.0562999066987428e-23; // 0x1.98a2e03707345p-77
const PIO2_1: f64 = 1.57079632673412561417e+00; // 上位 33 ビット
const PIO2_2: f64 = 6.07710050630396597660e-11; // 次の 33 ビット
const PIO2_2T: f64 = 2.02226624879595063154e-21; // 残り
const ROUND: f64 = 6755399441055744.0; // 1.5·2^52: 足して引くと最も近い整数に丸まる

const S1: f64 = -1.66666666666666324348e-01;
const S2: f64 = 8.33333333332248946124e-03;
const S3: f64 = -1.98412698298579493134e-04;
const S4: f64 = 2.75573137070700676789e-06;
const S5: f64 = -2.50507602534068634195e-08;
const S6: f64 = 1.58969099521155010221e-10;

const C1: f64 = 4.16666666666666019037e-02;
const C2: f64 = -1.38888888888741095749e-03;
const C3: f64 = 2.48015872894767294178e-05;
const C4: f64 = -2.75573143513906633035e-07;
const C5: f64 = 2.08757232129817482790e-09;
const C6: f64 = -1.13596475577881948265e-11;

const LANES: usize = 8;

/// 1 個分（|φ| ≤ MAX_ARG_MED を前提）。返り値は (sin φ, cos φ)。
/// 象限の入れ替え・符号・簡約の選択はビット演算・選択で行い、分岐なしにする（8 個まとめて SIMD になるように）。
/// F なら積和を融合する（[`crate::fma`]）。
#[inline(always)]
fn sincos_poly<const F: bool>(x: f64) -> (f64, f64) {
    let t = madd::<F>(x, INV_PIO2, ROUND);
    // t の仮数の下位ビットが q（2 の補数）
    let q = t.to_bits();
    let qf = t - ROUND;
    let r_small = madd::<F>(
        -qf,
        PIO2_2T,
        madd::<F>(-qf, PIO2_2, madd::<F>(-qf, PIO2_1, x)),
    );
    let r_med = madd::<F>(
        -qf,
        MPIO2_4,
        madd::<F>(
            -qf,
            MPIO2_3,
            madd::<F>(-qf, MPIO2_2, madd::<F>(-qf, MPIO2_1, x)),
        ),
    );
    let r = if x.abs() <= MAX_ARG { r_small } else { r_med };
    let z = r * r;
    let ps = madd::<F>(
        z,
        madd::<F>(
            z,
            madd::<F>(z, madd::<F>(z, madd::<F>(z, S6, S5), S4), S3),
            S2,
        ),
        S1,
    );
    let s = madd::<F>(r * z, ps, r);
    // cos r = 1 − z/2 + z²·P(z)。1 − z/2 の丸めを fdlibm と同じく補正する
    let hz = 0.5 * z;
    let w = 1.0 - hz;
    let pc = madd::<F>(
        z,
        madd::<F>(
            z,
            madd::<F>(z, madd::<F>(z, madd::<F>(z, C6, C5), C4), C3),
            C2,
        ),
        C1,
    );
    let c = w + madd::<F>(z * z, pc, (1.0 - w) - hz);
    // 象限: q mod 4 = 0: (s, c), 1: (c, −s), 2: (−s, −c), 3: (−c, s)
    let swap = 0u64.wrapping_sub(q & 1);
    let (sb, cb) = (s.to_bits(), c.to_bits());
    let a = (cb & swap) | (sb & !swap);
    let b = (sb & swap) | (cb & !swap);
    let sin_neg = (q & 2) << 62;
    let cos_neg = (q.wrapping_add(1) & 2) << 62;
    (f64::from_bits(a ^ sin_neg), f64::from_bits(b ^ cos_neg))
}

/// out[j] = amp[j] · exp(i φ[j])。3 つの長さは同じ（短い方に合わせる）。
/// AVX2 のある CPU では 256 ビットの命令で計算する（演算は同じなので結果は同じビット）。FMA もあれば積和を融合する
/// （[`crate::fma`]。融合しない版との差は最下位の数ビット）。
pub fn cis_scaled(phase: &[f64], amp: &[f64], out: &mut [Complex64]) {
    #[cfg(target_arch = "x86_64")]
    {
        if crate::fma::enabled() {
            // 安全: AVX2・FMA があることを確かめた
            return unsafe { cis_avx2_fma(phase, amp, out) };
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            // 安全: AVX2 があることを上で確かめた
            return unsafe { cis_avx2(phase, amp, out) };
        }
    }
    cis_impl::<false>(phase, amp, out)
}

/// [`cis_avx2_body`] の積和を融合しない版
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn cis_avx2(phase: &[f64], amp: &[f64], out: &mut [Complex64]) {
    // 安全: 呼び手が AVX2 を確かめた
    unsafe { cis_avx2_body::<false>(phase, amp, out) }
}

/// [`cis_avx2_body`] の積和を融合する版
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn cis_avx2_fma(phase: &[f64], amp: &[f64], out: &mut [Complex64]) {
    // 安全: 呼び手が AVX2・FMA を確かめた
    unsafe { cis_avx2_body::<true>(phase, amp, out) }
}

/// 一度にまとめる 8 個の組の数（AVX2 版）。多項式は 1 個ごとに長い依存の鎖なので、段ごとに多くの組を並べて
/// 待ち時間を隠す
#[cfg(target_arch = "x86_64")]
const AVX_GROUPS: usize = 4;

/// AVX2 版。[`sincos_poly`] と同じ演算を同じ順に、4 個ずつの 256 ビット命令で書いたもの（F が同じなら各値は
/// 同じビット。F なら積和を FMA の命令で融合する。呼ぶのは AVX2（F なら FMA も）を有効にした関数の中だけ）。
/// 8 個の組の分け方・libm に戻す条件・端数の扱いは [`cis_impl`] と同じ。組を [`AVX_GROUPS`] 個ずつ
/// まとめ、簡約・sin の多項式・cos の多項式・象限の段ごとに全部の組を計算する（演算の中身は変えずに、依存のない
/// 計算を並べて待ち時間を隠す）。まとめた組がすべて |φ| ≤ MAX_ARG なら 4 つに分けた簡約は計算しない
/// （選ばれない値なので結果は同じ）。
#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn cis_avx2_body<const F: bool>(phase: &[f64], amp: &[f64], out: &mut [Complex64]) {
    // 安全: 呼び手が AVX2（F なら FMA も）を有効にした関数で、組の読み書きは添字を確かめた範囲だけ
    unsafe {
        use std::arch::x86_64::*;
        // a·b + c と c − a·b（F なら融合）
        macro_rules! fm {
            ($a:expr, $b:expr, $c:expr) => {
                if F {
                    _mm256_fmadd_pd($a, $b, $c)
                } else {
                    _mm256_add_pd(_mm256_mul_pd($a, $b), $c)
                }
            };
        }
        macro_rules! fnm {
            ($a:expr, $b:expr, $c:expr) => {
                if F {
                    _mm256_fnmadd_pd($a, $b, $c)
                } else {
                    _mm256_sub_pd($c, _mm256_mul_pd($a, $b))
                }
            };
        }
        const NV: usize = AVX_GROUPS * 2;
        let n = phase.len().min(amp.len()).min(out.len());
        let (phase, amp, out) = (&phase[..n], &amp[..n], &mut out[..n]);
        let full = n / LANES * LANES;
        let abs_mask = _mm256_castsi256_pd(_mm256_set1_epi64x(i64::MAX));
        let max_arg = _mm256_set1_pd(MAX_ARG);
        let max_med = _mm256_set1_pd(MAX_ARG_MED);
        let one_i = _mm256_set1_epi64x(1);
        let two_i = _mm256_set1_epi64x(2);
        let zero_i = _mm256_setzero_si256();
        // 閉包にしない（閉包は AVX2 を有効にした関数の外でコンパイルされる）
        macro_rules! c {
            ($v:expr) => {
                _mm256_set1_pd($v)
            };
        }
        let pp = phase.as_ptr();
        let ap = amp.as_ptr();
        let op = out.as_mut_ptr() as *mut f64;
        let zero = _mm256_setzero_pd();
        let mut i = 0;
        while i < full {
            // まとめる組: 範囲内の組の 4 個ずつの先頭 pos[..nv]（範囲外・NaN を含む組はここで libm で）
            let mut pos = [0usize; NV];
            let mut x = [zero; NV];
            let mut nv = 0;
            let mut med = false;
            let mut g = 0;
            while g < AVX_GROUPS && i < full {
                // 安全: i + 8 ≤ full ≤ n
                let x0 = _mm256_loadu_pd(pp.add(i));
                let x1 = _mm256_loadu_pd(pp.add(i + 4));
                let (a0, a1) = (_mm256_and_pd(x0, abs_mask), _mm256_and_pd(x1, abs_mask));
                // 比較は NaN で偽
                let ok = _mm256_movemask_pd(_mm256_and_pd(
                    _mm256_cmp_pd::<_CMP_LE_OQ>(a0, max_med),
                    _mm256_cmp_pd::<_CMP_LE_OQ>(a1, max_med),
                )) == 0b1111;
                if ok {
                    med |= _mm256_movemask_pd(_mm256_or_pd(
                        _mm256_cmp_pd::<_CMP_GT_OQ>(a0, max_arg),
                        _mm256_cmp_pd::<_CMP_GT_OQ>(a1, max_arg),
                    )) != 0;
                    pos[nv] = i;
                    x[nv] = x0;
                    pos[nv + 1] = i + 4;
                    x[nv + 1] = x1;
                    nv += 2;
                } else {
                    for l in i..i + LANES {
                        out[l] = Complex64::from_polar(amp[l], phase[l]);
                    }
                }
                i += LANES;
                g += 1;
            }
            // 簡約（[`sincos_poly`] の 1 行ずつに対応する）
            let mut q = [zero_i; NV];
            let mut r = [zero; NV];
            for v in 0..nv {
                let xv = x[v];
                let t = fm!(xv, c!(INV_PIO2), c!(ROUND));
                q[v] = _mm256_castpd_si256(t);
                let qf = _mm256_sub_pd(t, c!(ROUND));
                let r_small = fnm!(
                    qf,
                    c!(PIO2_2T),
                    fnm!(qf, c!(PIO2_2), fnm!(qf, c!(PIO2_1), xv))
                );
                r[v] = if med {
                    let r_med = fnm!(
                        qf,
                        c!(MPIO2_4),
                        fnm!(
                            qf,
                            c!(MPIO2_3),
                            fnm!(qf, c!(MPIO2_2), fnm!(qf, c!(MPIO2_1), xv))
                        )
                    );
                    let small = _mm256_cmp_pd::<_CMP_LE_OQ>(_mm256_and_pd(xv, abs_mask), max_arg);
                    _mm256_blendv_pd(r_med, r_small, small)
                } else {
                    r_small
                };
            }
            // sin r = r + r·z·(S1 + z·(S2 + z·(S3 + z·(S4 + z·(S5 + z·S6)))))
            let mut z = [zero; NV];
            let mut sn = [zero; NV];
            for v in 0..nv {
                let (rv, zv) = (r[v], _mm256_mul_pd(r[v], r[v]));
                z[v] = zv;
                let mut ps = fm!(zv, c!(S6), c!(S5));
                ps = fm!(zv, ps, c!(S4));
                ps = fm!(zv, ps, c!(S3));
                ps = fm!(zv, ps, c!(S2));
                ps = fm!(zv, ps, c!(S1));
                sn[v] = fm!(_mm256_mul_pd(rv, zv), ps, rv);
            }
            // cos r = w + (((1 − w) − z/2) + z²·(C1 + z·(…)))、w = 1 − z/2
            let mut cs = [zero; NV];
            for v in 0..nv {
                let zv = z[v];
                let hz = _mm256_mul_pd(c!(0.5), zv);
                let w = _mm256_sub_pd(c!(1.0), hz);
                let mut pc = fm!(zv, c!(C6), c!(C5));
                pc = fm!(zv, pc, c!(C4));
                pc = fm!(zv, pc, c!(C3));
                pc = fm!(zv, pc, c!(C2));
                pc = fm!(zv, pc, c!(C1));
                cs[v] = _mm256_add_pd(
                    w,
                    fm!(
                        _mm256_mul_pd(zv, zv),
                        pc,
                        _mm256_sub_pd(_mm256_sub_pd(c!(1.0), w), hz)
                    ),
                );
            }
            // 象限（ビット演算は sincos_poly と同じ）、振幅を掛けて (re, im) の並びで書く
            for v in 0..nv {
                let (s, cc, qv) = (sn[v], cs[v], q[v]);
                let swap =
                    _mm256_castsi256_pd(_mm256_sub_epi64(zero_i, _mm256_and_si256(qv, one_i)));
                let a = _mm256_or_pd(_mm256_and_pd(cc, swap), _mm256_andnot_pd(swap, s));
                let b = _mm256_or_pd(_mm256_and_pd(s, swap), _mm256_andnot_pd(swap, cc));
                let sin_neg = _mm256_slli_epi64::<62>(_mm256_and_si256(qv, two_i));
                let cos_neg =
                    _mm256_slli_epi64::<62>(_mm256_and_si256(_mm256_add_epi64(qv, one_i), two_i));
                let sv = _mm256_xor_pd(a, _mm256_castsi256_pd(sin_neg));
                let cv = _mm256_xor_pd(b, _mm256_castsi256_pd(cos_neg));
                let k = pos[v];
                // 安全: k + 4 ≤ full ≤ n。Complex64 は (re, im) の並び（repr(C)）
                let am = _mm256_loadu_pd(ap.add(k));
                let re = _mm256_mul_pd(am, cv);
                let im = _mm256_mul_pd(am, sv);
                let lo = _mm256_unpacklo_pd(re, im); // re0 im0 re2 im2
                let hi = _mm256_unpackhi_pd(re, im); // re1 im1 re3 im3
                _mm256_storeu_pd(op.add(2 * k), _mm256_permute2f128_pd::<0x20>(lo, hi));
                _mm256_storeu_pd(op.add(2 * k + 4), _mm256_permute2f128_pd::<0x31>(lo, hi));
            }
        }
        cis_impl::<F>(&phase[full..], &amp[full..], &mut out[full..])
    }
}

/// スカラー（コンパイラのベクトル化に任せる）の版。F なら積和を融合する（呼ぶのは FMA を有効にした関数の中だけ）
#[inline(always)]
#[doc(hidden)]
pub fn cis_impl<const F: bool>(phase: &[f64], amp: &[f64], out: &mut [Complex64]) {
    let n = phase.len().min(amp.len()).min(out.len());
    let (phase, amp, out) = (&phase[..n], &amp[..n], &mut out[..n]);
    let (pc, pr) = phase.as_chunks::<LANES>();
    let (ac, ar) = amp.as_chunks::<LANES>();
    let (oc, or) = out.as_chunks_mut::<LANES>();
    for ((p, a), o) in pc.iter().zip(ac).zip(oc.iter_mut()) {
        // 範囲外・NaN を含む組は libm で（`!(|x| <= MAX)` は NaN でも真）
        let ok = p.iter().fold(true, |ok, &x| ok & (x.abs() <= MAX_ARG_MED));
        if ok {
            let mut sn = [0.0; LANES];
            let mut cs = [0.0; LANES];
            for l in 0..LANES {
                (sn[l], cs[l]) = sincos_poly::<F>(p[l]);
            }
            for l in 0..LANES {
                o[l] = Complex64::new(a[l] * cs[l], a[l] * sn[l]);
            }
        } else {
            for l in 0..LANES {
                o[l] = Complex64::from_polar(a[l], p[l]);
            }
        }
    }
    for ((&p, &a), o) in pr.iter().zip(ar).zip(or.iter_mut()) {
        *o = if p.abs() <= MAX_ARG_MED {
            let (s, c) = sincos_poly::<F>(p);
            Complex64::new(a * c, a * s)
        } else {
            Complex64::from_polar(a, p)
        };
    }
}
