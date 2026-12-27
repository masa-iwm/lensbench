//! `lensbench_analysis::psf` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

mod tests {

    use lensbench_core::coating::C64;

    use lensbench_core::pupil::cell_frac;

    use lensbench_analysis::psf::*;

    #[test]
    fn diffraction_limit_ends() {
        assert!((diffraction_limit(0.0) - 1.0).abs() < 1e-15);
        assert_eq!(diffraction_limit(1.0), 0.0);
        // 負の周波数は絶対値で（v ≤ −1 で NaN にならない）
        assert_eq!(diffraction_limit(-1.0), 0.0);
        assert_eq!(diffraction_limit(-2.5), 0.0);
        assert_eq!(diffraction_limit(-0.5), diffraction_limit(0.5));
        assert!((diffraction_limit(0.5) - 0.391_002_218_955_6).abs() < 1e-12);
    }

    /// チャープ z 変換が直接の和 Σ x[n]·exp(−2πi α (n + n0)(m + m0)) と丸めの範囲で合う
    #[test]
    fn czt_matches_the_direct_sum() {
        for &(alpha, n_in, n_out) in &[
            (0.0137, 64usize, 33usize),
            (0.25, 7, 12),
            (1.0 / 96.0, 96, 200),
        ] {
            let (n0, m0) = (0.5 - 0.5 * n_in as f64, -0.5 * (n_out as f64 - 1.0));
            let x: Vec<C64> = (0..n_in)
                .map(|n| {
                    let t = n as f64;
                    C64::new((0.37 * t).cos(), (0.11 * t * t).sin())
                })
                .collect();
            let got = Czt::new(alpha, n_in, n0, n_out, m0).apply(&x);
            assert_eq!(got.len(), n_out);
            for (m, g) in got.iter().enumerate() {
                let mut want = C64::new(0.0, 0.0);
                for (n, v) in x.iter().enumerate() {
                    let ph =
                        -2.0 * std::f64::consts::PI * alpha * (n as f64 + n0) * (m as f64 + m0);
                    want += v * C64::new(ph.cos(), ph.sin());
                }
                assert!(
                    (g - want).norm() < 1e-12 * n_in as f64,
                    "α={alpha} m={m}: {g} vs {want}"
                );
            }
        }
    }

    #[test]
    fn cell_fraction_sums_to_pi() {
        let n = 64;
        let h = 2.0 / n as f64;
        let mut a = 0.0;
        for iy in 0..n {
            for ix in 0..n {
                let cx = -1.0 + h * (ix as f64 + 0.5);
                let cy = -1.0 + h * (iy as f64 + 0.5);
                a += cell_frac(cx, cy, h).0 * h * h;
            }
        }
        assert!((a - std::f64::consts::PI).abs() < 2e-4, "{a}");
    }
}
mod perp_tests {

    use lensbench_analysis::psf::*;

    #[test]
    fn perp_jacobian_divides_by_cos_for_a_tilted_chief_ray() {
        // 軸上（k = ẑ）は J の対角のまま
        let jm = [[0.1, 0.0], [0.0, 0.2]];
        let [[a, _], [_, b]] = perp_jacobian(jm, [0.0, 0.0, 1.0]);
        assert!((a - 0.1).abs() < 1e-15 && (b - 0.2).abs() < 1e-15);
        // y-z 面で傾いた主光線: y は 1/cos、x はそのまま
        let t: f64 = 0.35;
        let [[a, _], [_, b]] = perp_jacobian(jm, [0.0, t.sin(), t.cos()]);
        assert!((a - 0.1).abs() < 1e-15);
        assert!((b - 0.2 / t.cos()).abs() < 1e-14);
        // 基底は直交で k に垂直
        let k = [0.2, -0.3, (1.0f64 - 0.13).sqrt()];
        let (e1, e2) = perp_basis(k);
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for (u, v) in [(e1, k), (e2, k), (e1, e2)] {
            assert!(dot(u, v).abs() < 1e-15);
        }
        assert!(e1[0] > 0.9 && e2[1] > 0.9);
    }
}
