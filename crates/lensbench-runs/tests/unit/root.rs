//! `lensbench_runs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_runs::*;

#[test]
fn crlf_results_file_reads() {
    // Windows のエディタで保存し直した CRLF のファイル（切れた最後の行は捨てる）
    let dir = std::env::temp_dir().join(format!("lb_runs_crlf_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("r.jsonl");
    let txt = format!(
        "{MAGIC}{{\"a\":1}}}}\r\n{{\"i\":1,\"seed\":5,\"result\":2}}\r\n{{\"i\":0,\"seed\":4,\"result\":1}}\r\n{{\"i\":2,"
    );
    std::fs::write(&p, txt).unwrap();
    let (h, rows) = read_results(&p).unwrap();
    assert_eq!(h, "{\"a\":1}");
    assert_eq!(rows, vec![(0, 4, "1".into()), (1, 5, "2".into())]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ziggurat 法の正規乱数: 平均・分散・4 次の積率と、累積分布（裾を含む）が標準正規分布に合う
#[test]
fn fast_normal_matches_the_standard_normal() {
    let mut r = Rng::new(11, 0);
    let n = 400_000;
    let edges = [-4.0, -3.0, -2.0, -1.0, -0.3, 0.0, 0.7, 1.5, 2.5, 3.66, 4.5];
    let mut below = [0usize; 11];
    let (mut s1, mut s2, mut s4) = (0.0, 0.0, 0.0);
    for _ in 0..n {
        let v = r.normal_fast();
        s1 += v;
        s2 += v * v;
        s4 += v * v * v * v;
        for (k, e) in edges.iter().enumerate() {
            below[k] += (v < *e) as usize;
        }
    }
    let nf = n as f64;
    assert!((s1 / nf).abs() < 0.006, "{}", s1 / nf);
    assert!((s2 / nf - 1.0).abs() < 0.01, "{}", s2 / nf);
    assert!((s4 / nf - 3.0).abs() < 0.06, "{}", s4 / nf);
    for (k, e) in edges.iter().enumerate() {
        let p = norm_cdf(*e);
        let sd = (p * (1.0 - p) / nf).sqrt();
        let got = below[k] as f64 / nf;
        assert!((got - p).abs() < 5.0 * sd + 1e-6, "x {e}: {got} vs {p}");
    }
    let mut r = Rng::new(3, 0);
    for _ in 0..1000 {
        let v = r.poisson_fast(400.0);
        assert!(v == v.round() && v >= 0.0);
    }
}

/// 枚数をまとめて引いた平均は、1 枚ずつ露光した平均と平均・分散が合う。近似が成り立たない画素は None
#[test]
fn merged_frames_match_the_frame_by_frame_mean() {
    let nz = SensorNoise {
        shot: true,
        read: 10.0,
        full_well: 10300.0,
        bits: 12,
    };
    let (n, m) = (20, 40_000);
    for &mu in &[200.0, 3000.0, 8000.0] {
        let (mut r1, mut r2) = (Rng::new(5, 0), Rng::new(6, 0));
        let (mut a1, mut a2, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0);
        for _ in 0..m {
            let x = (0..n).map(|_| nz.expose(mu, &mut r1)).sum::<f64>() / n as f64;
            let y = nz.expose_mean_merged(mu, n, &mut r2).unwrap();
            a1 += x;
            a2 += x * x;
            b1 += y;
            b2 += y * y;
        }
        let mf = m as f64;
        let (ma, mb) = (a1 / mf, b1 / mf);
        let (va, vb) = (a2 / mf - ma * ma, b2 / mf - mb * mb);
        let se = (va / mf).sqrt();
        assert!((ma - mb).abs() < 5.0 * se, "mu {mu}: mean {ma} vs {mb}");
        assert!((va / vb - 1.0).abs() < 0.04, "mu {mu}: var {va} vs {vb}");
    }
    let mut r = Rng::new(1, 0);
    // 飽和の近く・0 の近く・刻みより小さい雑音は 1 枚ずつ
    assert!(nz.expose_mean_merged(10000.0, n, &mut r).is_none());
    assert!(nz.expose_mean_merged(1.0, n, &mut r).is_none());
    let quiet = SensorNoise {
        shot: false,
        read: 1.0,
        ..nz
    };
    assert!(quiet.expose_mean_merged(5000.0, n, &mut r).is_none());
    // 丸めありで読み出し雑音が小さい（電子数が整数のまま丸める）と 1 枚ずつ
    let no_read = SensorNoise { read: 0.2, ..nz };
    assert!(no_read.expose_mean_merged(3000.0, n, &mut r).is_none());
    assert!(SensorNoise { read: 0.5, ..nz }
        .expose_mean_merged(3000.0, n, &mut r)
        .is_some());
    assert!(nz.expose_mean_merged(f64::NAN, n, &mut r).unwrap().is_nan());
    // 丸め・飽和が無ければいつでもまとめる
    let raw = SensorNoise {
        shot: true,
        read: 3.0,
        full_well: 0.0,
        bits: 0,
    };
    assert!(raw.expose_mean_merged(0.5, n, &mut r).is_some());
}

#[test]
fn poisson_has_the_right_mean_and_variance() {
    for &lam in &[0.7, 12.0, 400.0] {
        let mut r = Rng::new(7, 0);
        let n = 40000;
        let (mut s, mut s2) = (0.0, 0.0);
        for _ in 0..n {
            let v = r.poisson(lam);
            assert_eq!(v, v.round());
            s += v;
            s2 += v * v;
        }
        let m = s / n as f64;
        let var = s2 / n as f64 - m * m;
        assert!(
            (m - lam).abs() < 4.0 * (lam / n as f64).sqrt(),
            "{lam}: {m}"
        );
        assert!((var / lam - 1.0).abs() < 0.05, "{lam}: {var}");
    }
}

#[test]
fn adc_rounds_half_away_from_zero_and_clips() {
    let q = 20000.0 / 4096.0;
    let a = SensorNoise {
        full_well: 20000.0,
        bits: 12,
        ..Default::default()
    };
    let mut r = Rng::new(1, 0);
    assert_eq!(a.expose(2.5 * q, &mut r), 3.0 * q);
    assert_eq!(a.expose(2.4 * q, &mut r), 2.0 * q);
    assert_eq!(a.expose(-3.0, &mut r), 0.0);
    assert_eq!(a.expose(1e9, &mut r), 4095.0 * q);
    assert!(a.expose(f64::NAN, &mut r).is_nan());
    let fw = SensorNoise {
        full_well: 4.0,
        ..Default::default()
    };
    assert_eq!(fw.expose(5.0, &mut r), 4.0);
    assert!(SensorNoise::default().is_quiet());
    assert!(SensorNoise {
        bits: 8,
        ..Default::default()
    }
    .check()
    .is_err());
}
