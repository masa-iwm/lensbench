//! `lensbench_core::trig` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use num_complex::Complex64;

use lensbench_core::par::with_fma;
use lensbench_core::trig::*;

fn check(xs: &[f64], tol: f64) {
    let amp = vec![1.0; xs.len()];
    let mut out = vec![Complex64::new(0.0, 0.0); xs.len()];
    cis_scaled(xs, &amp, &mut out);
    for (&x, o) in xs.iter().zip(&out) {
        let (s, c) = x.sin_cos();
        // φ 自体の丸め（|φ|·2^-53）は libm との差に含めて許す
        let t = tol * (1.0 + x.abs());
        assert!(
            (o.re - c).abs() <= t && (o.im - s).abs() <= t,
            "x={x}: {o} vs ({c}, {s})"
        );
    }
}

#[test]
fn matches_libm_small_and_large() {
    // 象限の境目・0・負・端数
    let mut xs: Vec<f64> = (-40..=40)
        .map(|i| i as f64 * std::f64::consts::FRAC_PI_4)
        .collect();
    xs.extend((0..2000).map(|i| -3.0 + i as f64 * 0.003_1));
    check(&xs, 2.5e-16);
    // 干渉の計算で出る大きさ（k ≈ 7500 /mm × 光路差 数十 mm）
    let mut st = 0x2545_f491_4f6c_dd1du64;
    let big: Vec<f64> = (0..5000)
        .map(|_| {
            st ^= st << 13;
            st ^= st >> 7;
            st ^= st << 17;
            ((st >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0 * MAX_ARG
        })
        .collect();
    check(&big, 2.5e-16);
}

#[test]
fn medium_range_matches_libm() {
    // 光路差 数百 mm の位相から MAX_ARG_MED まで。8 個の組に MAX_ARG 以下と以上が混ざっても
    // それぞれの簡約で計算する
    let mut st = 0x9e37_79b9_7f4a_7c15u64;
    let mut xs: Vec<f64> = (0..20000)
        .map(|i| {
            st ^= st << 13;
            st ^= st >> 7;
            st ^= st << 17;
            let u = (st >> 11) as f64 / (1u64 << 53) as f64;
            // 対数で一様に 1e5〜MAX_ARG_MED、符号は交互
            let x = 1e5 * (MAX_ARG_MED / 1e5).powf(u);
            if i % 2 == 0 {
                x
            } else {
                -x
            }
        })
        .collect();
    // 象限の境目の近く
    xs.extend((0..200).map(|i| (1_000_000 + 37 * i) as f64 * std::f64::consts::FRAC_PI_4));
    let amp = vec![1.0; xs.len()];
    let mut out = vec![Complex64::new(0.0, 0.0); xs.len()];
    cis_scaled(&xs, &amp, &mut out);
    let mut worst = 0.0f64;
    for (&x, o) in xs.iter().zip(&out) {
        let (s, c) = x.sin_cos();
        worst = worst.max((o.re - c).abs()).max((o.im - s).abs());
    }
    // 簡約の誤差（|φ|·1e-23 程度）と多項式の 1〜2 ulp
    assert!(worst < 1.5e-15, "最大の差 {worst}");
    // MAX_ARG 以下は今までの簡約と同じビット（1 個ずつ計算した値と一致）
    let small: Vec<f64> = xs.iter().map(|x| x * 1e-3).collect();
    let mut a = vec![Complex64::new(0.0, 0.0); small.len()];
    cis_scaled(&small, &amp, &mut a);
    for (&x, o) in small.iter().zip(&a) {
        let mut one = [Complex64::new(0.0, 0.0)];
        cis_scaled(&[x], &[1.0], &mut one);
        assert_eq!(*o, one[0]);
    }
}

/// スカラーの版。融合するかはこの CPU で cis_scaled が選ぶ版に合わせる（融合する版をソフトの FMA で）
fn scalar(xs: &[f64], amp: &[f64], out: &mut [Complex64]) {
    if lensbench_core::fma::enabled() {
        cis_impl::<true>(xs, amp, out)
    } else {
        cis_impl::<false>(xs, amp, out)
    }
}

#[test]
fn same_bits_with_and_without_avx2() {
    let mut xs: Vec<f64> = (0..1003)
        .map(|i| (i as f64 * 0.618_034).fract() * 2e3 - 1e3)
        .collect();
    xs.extend((0..1003).map(|i| (i as f64 * 0.618_034).fract() * 4e8 - 2e8));
    let amp: Vec<f64> = (0..xs.len()).map(|i| 0.5 + i as f64 * 1e-3).collect();
    let mut a = vec![Complex64::new(0.0, 0.0); xs.len()];
    let mut b = a.clone();
    cis_scaled(&xs, &amp, &mut a);
    scalar(&xs, &amp, &mut b);
    assert_eq!(a, b);
    // 融合しない版どうし（FMA のない CPU・Web 版）
    with_fma(false, || cis_scaled(&xs, &amp, &mut a));
    cis_impl::<false>(&xs, &amp, &mut b);
    assert_eq!(a, b);
}

/// 積和を融合する版としない版の差は最下位の数ビット（数値の約束の相対 1e-12 に十分入る）
#[test]
fn fused_and_unfused_agree_to_a_few_ulps() {
    let mut xs: Vec<f64> = (0..4003)
        .map(|i| (i as f64 * 0.618_034).fract() * 2e3 - 1e3)
        .collect();
    xs.extend((0..1003).map(|i| (i as f64 * 0.618_034).fract() * 4e8 - 2e8));
    let amp = vec![1.0; xs.len()];
    let mut a = vec![Complex64::new(0.0, 0.0); xs.len()];
    let mut b = a.clone();
    cis_impl::<true>(&xs, &amp, &mut a);
    cis_impl::<false>(&xs, &amp, &mut b);
    let worst = a
        .iter()
        .zip(&b)
        .map(|(x, y)| (x - y).norm())
        .fold(0.0, f64::max);
    assert!(worst < 2e-15, "最大の差 {worst}");
}

/// AVX2 版（x86_64 だけにある）と cis_impl のビット一致（融合する・しないが同じ版どうし）を、いろいろな組・端数で
#[cfg(target_arch = "x86_64")]
#[test]
fn avx2_groups_match_scalar_bits() {
    // 組の全部が MAX_ARG 以下・MAX_ARG を超える値が混ざる・libm に戻る、の組をいろいろな端数の長さで
    let mut st = 0x1234_5678_9abc_def1u64;
    let mut ys: Vec<f64> = (0..4099)
        .map(|i| {
            st ^= st << 13;
            st ^= st >> 7;
            st ^= st << 17;
            let u = (st >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            match (i / 8) % 5 {
                0 => u * 20.0,
                1 => u * 2.0 * MAX_ARG,
                2 => u * 2.0 * MAX_ARG_MED,
                3 => u * 1e10,
                _ => (i as f64) * std::f64::consts::FRAC_PI_4,
            }
        })
        .collect();
    ys[77] = f64::NAN;
    ys[1000] = f64::INFINITY;
    ys[1001] = -0.0;
    let amp: Vec<f64> = (0..ys.len()).map(|i| 0.25 + i as f64 * 1e-3).collect();
    for len in [0, 1, 7, 8, 9, 63, 64, 65, ys.len()] {
        let mut a = vec![Complex64::new(0.0, 0.0); len];
        let mut b = a.clone();
        for fma in [true, false] {
            with_fma(fma, || {
                cis_scaled(&ys[..len], &amp[..len], &mut a);
                scalar(&ys[..len], &amp[..len], &mut b);
            });
            for (x, y) in a.iter().zip(&b) {
                assert!(
                    x.re.to_bits() == y.re.to_bits() && x.im.to_bits() == y.im.to_bits()
                        || (x.re.is_nan() && y.re.is_nan()),
                    "{x} vs {y}"
                );
            }
        }
    }
}

#[test]
fn out_of_range_and_nan_fall_back() {
    let xs = [
        1.0,
        2.0e6,
        -3.0e9,
        0.5,
        1e300,
        2.0,
        3.0,
        4.0,
        5.0,
        f64::NAN,
        1e7,
    ];
    let amp = vec![2.0; xs.len()];
    let mut out = vec![Complex64::new(0.0, 0.0); xs.len()];
    cis_scaled(&xs, &amp, &mut out);
    for (&x, o) in xs.iter().zip(&out) {
        let w = Complex64::from_polar(2.0, x);
        if x.is_nan() {
            assert!(o.re.is_nan() && o.im.is_nan());
        } else if x.abs() > MAX_ARG_MED {
            assert_eq!(*o, w);
        } else {
            assert!((o - w).norm() < 2e-15, "x={x}: {o} vs {w}");
        }
    }
}
