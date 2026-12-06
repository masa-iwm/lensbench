//! `lensbench_core::scatter` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::rng::CounterRng;
use lensbench_core::scatter::*;

#[test]
fn abg_tis_matches_the_closed_form_for_g_2() {
    // g = 2、垂直入射: TIS = π A ln(1 + 1/B)
    for (a, b) in [(1e-3, 1e-4), (0.05, 0.01), (0.2, 1.0)] {
        let t = AbgTable::new(a, b, 2.0);
        let want = std::f64::consts::PI * a * (1.0 + 1.0 / b).ln();
        let got = t.tis_at(0.0);
        assert!((got / want - 1.0).abs() < 1e-6, "{a} {b}: {got} {want}");
    }
}

#[test]
fn abg_tis_off_axis_by_brute_force() {
    let t = AbgTable::new(0.01, 0.003, 1.5);
    for b0 in [0.3, 0.7, 0.95] {
        // 単位円の中の格子で積分
        let n = 2000;
        let h = 2.0 / n as f64;
        let mut s = 0.0;
        for i in 0..n {
            for j in 0..n {
                let x = -1.0 + (i as f64 + 0.5) * h;
                let y = -1.0 + (j as f64 + 0.5) * h;
                if x * x + y * y < 1.0 {
                    let d = (x - b0).hypot(y);
                    s += 0.01 / (0.003 + d.powf(1.5)) * h * h;
                }
            }
        }
        let got = t.tis_at(b0);
        assert!((got / s - 1.0).abs() < 2e-3, "{b0}: {got} {s}");
    }
}

#[test]
fn too_much_abg_is_an_error() {
    assert!(Scatter::abg(1.0, 0.01, 2.0).prepare().is_err());
    assert!(Scatter::abg(1e-3, 1e-4, 2.0).prepare().is_ok());
    assert!(Scatter::gauss(0.0, 0.5).prepare().is_err());
    assert!(Scatter::lambert(1.5).prepare().is_err());
}

/// 引いた点の分布が BSDF に比例する（半径の帯ごとの数を BSDF の積分と比べる）
fn check_samples(bsdf: &Bsdf, beta0: [f64; 2]) {
    let rng = CounterRng::new(5);
    let n = 400_000u64;
    let nb = 8;
    let mut bins = vec![0u64; nb];
    let mut miss = 0;
    for i in 0..n {
        let mut k = 0;
        let mut u = || {
            k += 1;
            rng.uniform(i, 0, k)
        };
        match bsdf.sample(beta0, &mut u) {
            Some(b) => {
                let r = b[0].hypot(b[1]);
                assert!(r < 1.0);
                bins[((r * nb as f64) as usize).min(nb - 1)] += 1;
            }
            None => miss += 1,
        }
    }
    assert_eq!(miss, 0);
    // BSDF の帯ごとの積分（格子）
    let m = 1200;
    let h = 2.0 / m as f64;
    let mut want = vec![0.0; nb];
    for i in 0..m {
        for j in 0..m {
            let b = [-1.0 + (i as f64 + 0.5) * h, -1.0 + (j as f64 + 0.5) * h];
            let r = b[0].hypot(b[1]);
            if r < 1.0 {
                want[((r * nb as f64) as usize).min(nb - 1)] += bsdf.value(b, beta0) * h * h;
            }
        }
    }
    let tot: f64 = want.iter().sum();
    for k in 0..nb {
        let p = want[k] / tot;
        let got = bins[k] as f64 / n as f64;
        let sigma = (p * (1.0 - p) / n as f64).sqrt();
        assert!(
            (got - p).abs() < 4.0 * sigma + 2e-3 * p,
            "band {k}: {got} vs {p} (σ {sigma})"
        );
    }
}

#[test]
fn samples_follow_the_bsdf() {
    check_samples(&Scatter::lambert(1.0).prepare().unwrap(), [0.0, 0.0]);
    check_samples(&Scatter::gauss(0.3, 1.0).prepare().unwrap(), [0.5, 0.2]);
    check_samples(
        &Scatter::abg(0.02, 0.01, 2.0).prepare().unwrap(),
        [0.4, -0.3],
    );
    check_samples(
        &Scatter::abg(0.01, 0.002, 1.3).prepare().unwrap(),
        [0.0, 0.0],
    );
}

#[test]
fn normalized_values_integrate_to_the_fraction() {
    for (s, b0) in [
        (Scatter::lambert(0.3), [0.2, 0.0]),
        (Scatter::gauss(0.4, 0.6), [0.7, 0.1]),
    ] {
        let bsdf = s.prepare().unwrap();
        let m = 1500;
        let h = 2.0 / m as f64;
        let mut tot = 0.0;
        for i in 0..m {
            for j in 0..m {
                let b = [-1.0 + (i as f64 + 0.5) * h, -1.0 + (j as f64 + 0.5) * h];
                tot += bsdf.value(b, b0) * h * h;
            }
        }
        let b = b0[0].hypot(b0[1]);
        assert!((tot - bsdf.tis(b)).abs() < 3e-3, "{s:?}: {tot}");
    }
}

#[test]
fn finish_needs_one_target() {
    let f = Finish {
        surface: Some(2),
        edge: Some(2),
        scatter: Some(Scatter::lambert(0.1)),
        ..Default::default()
    };
    assert!(f.check().is_err());
    let f = Finish {
        mech: Some("tube".into()),
        ..Default::default()
    };
    assert!(f.check().is_ok());
    let f: Finish = serde_json::from_str(
        r#"{"surface": 3, "scatter": {"model": "abg", "a": 1e-3, "b": 1e-4, "g": 2}}"#,
    )
    .unwrap();
    assert_eq!(f.at().unwrap(), FinishAt::Surface(3));
    assert!(serde_json::from_str::<Finish>(r#"{"surface": 3, "colour": 1}"#).is_err());
}
