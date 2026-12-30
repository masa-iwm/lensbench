//! モンテカルロ公差: 乱数・分布・統計、スレッド数によらない結果、補償、簡易設定、代理モデル。

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::param::{Kind, Param};
use lensbench_core::System;
use lensbench_design::montecarlo::{self as tolerance, Dist, LensTol, McMethod, McSpec, Tol};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_optim::{DefaultMerit, Link, Problem, Var};
use lensbench_runs::{Draws, Joint, Rng};

fn load(name: &str) -> System {
    zmx::load_with(
        &root().join("tests/refs").join(name).join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn problem(s: &System) -> Problem {
    let mut p = Problem::single(s.clone());
    p.add_default(DefaultMerit::Wavefront, 3, RmsRef::Centroid);
    p
}

/// 公差 1 つ（範囲 [lo, hi]、分布 d）の値を n 回（試行 0..n）引く
fn draw_tol(d: Dist, lo: f64, hi: f64, n: usize) -> Vec<f64> {
    let t = Tol {
        lo,
        hi,
        dist: d,
        ..Tol::pm("t", Param::new(1, Kind::Thick), 1.0)
    };
    let dr = Draws::new(vec![t.sample_dist()], None, Vec::new(), 7).unwrap();
    (0..n).map(|i| dr.draw(i)[0]).collect()
}

#[test]
fn distributions() {
    let n = 20000;
    let u = draw_tol(Dist::Uniform, -1.0, 3.0, n);
    let st = tolerance::stats(&u, &[50.0]);
    assert!(st.min >= -1.0 && st.max < 3.0);
    assert!((st.mean - 1.0).abs() < 0.03, "{}", st.mean);
    // 一様分布の標準偏差 = 幅 / √12
    assert!((st.std - 4.0 / 12f64.sqrt()).abs() < 0.02, "{}", st.std);
    let g = draw_tol(Dist::Normal { cut: 2.0 }, -2.0, 2.0, n);
    let st = tolerance::stats(&g, &[]);
    assert!(st.min >= -2.0 && st.max <= 2.0);
    assert!(st.mean.abs() < 0.03);
    // ±2σ で切った標準正規の標準偏差は 0.880
    assert!((st.std - 0.880).abs() < 0.02, "{}", st.std);
    // cut が小さくても範囲の中で偏らない（cut → 0 で一様に近づく。標準偏差 → 幅 / √12）
    let g = draw_tol(Dist::Normal { cut: 0.05 }, -1.0, 1.0, n);
    let st = tolerance::stats(&g, &[]);
    assert!(st.min >= -1.0 && st.max <= 1.0 && st.mean.abs() < 0.03);
    assert!((st.std - 2.0 / 12f64.sqrt()).abs() < 0.02, "{}", st.std);
    let e = draw_tol(Dist::End, -0.5, 0.25, n);
    assert!(e.iter().all(|&x| x == -0.5 || x == 0.25));
    let lo = e.iter().filter(|&&x| x == -0.5).count() as f64 / n as f64;
    assert!((lo - 0.5).abs() < 0.02);
    // 幅 0 は中心
    assert!(draw_tol(Dist::Normal { cut: 2.0 }, 0.3, 0.3, 5)
        .iter()
        .all(|&x| x == 0.3));
    // 同じ種・番号は同じ列、番号が違えば違う列
    assert_eq!(Rng::new(3, 5).next_u64(), Rng::new(3, 5).next_u64());
    assert_ne!(Rng::new(3, 5).next_u64(), Rng::new(3, 6).next_u64());
}

/// 隣の試行の列が 1 つずらした同じ列にならない（試行 i の k 番目と試行 i+1 の k−1 番目の相関が小さい。以前の
/// 作り方では値がそのまま一致していた）
#[test]
fn trials_independent() {
    let (trials, k) = (2000usize, 8usize);
    let dr = Draws::new(
        vec![lensbench_runs::Dist::Uniform { lo: 0.0, hi: 1.0 }; k],
        None,
        Vec::new(),
        1,
    )
    .unwrap();
    let all: Vec<Vec<f64>> = (0..trials).map(|i| dr.draw(i)).collect();
    for shift in 0..2usize {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for i in 0..trials - 1 {
            for j in shift..k {
                a.push(all[i][j]);
                b.push(all[i + 1][j - shift]);
            }
        }
        assert!(a.iter().zip(&b).all(|(x, y)| x != y));
        let n = a.len() as f64;
        let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
        let cov: f64 = a.iter().zip(&b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f64 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f64 = b.iter().map(|y| (y - mb).powi(2)).sum();
        let c = cov / (va * vb).sqrt();
        assert!(c.abs() < 0.05, "shift {shift}: {c}");
    }
    // 同じ試行の中の変数どうしも無相関
    for j in 1..k {
        let a: Vec<f64> = all.iter().map(|v| v[0]).collect();
        let b: Vec<f64> = all.iter().map(|v| v[j]).collect();
        let n = a.len() as f64;
        let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
        let cov: f64 = a.iter().zip(&b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f64 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f64 = b.iter().map(|y| (y - mb).powi(2)).sum();
        assert!((cov / (va * vb).sqrt()).abs() < 0.07, "0 と {j}");
    }
}

#[test]
fn stats_percentiles() {
    let v: Vec<f64> = (0..=10).map(|i| i as f64).collect();
    let st = tolerance::stats(&v, &[0.0, 50.0, 90.0, 95.0, 100.0]);
    assert_eq!(st.n, 11);
    assert_eq!(st.mean, 5.0);
    let p: Vec<f64> = st.percentiles.iter().map(|x| x.1).collect();
    assert_eq!(p, vec![0.0, 5.0, 9.0, 9.5, 10.0]);
}

#[test]
fn zero_tolerance_is_nominal() {
    let s = load("A0");
    let tols = vec![Tol::pm("0", Param::new(2, Kind::Thick), 0.0)];
    let mut spec = McSpec::new(problem(&s), tols);
    spec.trials = 4;
    let r = tolerance::run(&spec).unwrap();
    assert_eq!(r.trials.len(), 4);
    for t in &r.trials {
        assert_eq!(t.eval.as_ref().unwrap().merit, r.nominal.merit);
    }
    assert_eq!(r.sensitivity[0].worst(r.nominal.merit), 0.0);
}

#[test]
fn deterministic_across_threads() {
    let s = load("A0");
    let lt = LensTol::preset("commercial").unwrap();
    let tols = tolerance::simple(&s, &|_| Some(lt), &|_| None, Dist::Normal { cut: 2.0 });
    assert!(!tols.is_empty());
    let mut p = problem(&s);
    p.vars
        .push(Var::new(Param::new(s.image() - 1, Kind::Thick)));
    let mut spec = McSpec::new(p, tols);
    spec.trials = 6;
    spec.seed = 42;
    let a = lensbench_core::par::with_threads(Some(1), || tolerance::run(&spec).unwrap());
    let b = lensbench_core::par::with_threads(Some(4), || tolerance::run(&spec).unwrap());
    assert_eq!(a.nominal, b.nominal);
    assert_eq!(a.trials, b.trials);
    assert_eq!(a.sensitivity, b.sensitivity);
    // 公差があるので公称より悪くなる試行がある
    assert!(a.merits().iter().any(|&m| m > a.nominal.merit));
    // 種を変えると変わる
    spec.seed = 43;
    let c = tolerance::run(&spec).unwrap();
    assert_ne!(a.trials[0].deltas, c.trials[0].deltas);
}

#[test]
fn compensator_recovers_focus() {
    // ピントの間隔そのものの公差は、ピントの補償子で元に戻る
    let s = load("A0");
    let f = Param::new(s.image() - 1, Kind::Thick);
    let tols = vec![Tol::pm("focus", f, 0.2)];
    let p0 = problem(&s);
    let mut spec = McSpec::new(p0.clone(), tols.clone());
    spec.trials = 5;
    spec.sensitivity = false;
    let free = tolerance::run(&spec).unwrap();
    let mut p = p0;
    p.vars.push(Var::new(f));
    let mut spec = McSpec::new(p, tols);
    spec.trials = 5;
    spec.sensitivity = false;
    let comp = tolerance::run(&spec).unwrap();
    for (a, b) in free.trials.iter().zip(&comp.trials) {
        assert_eq!(a.deltas, b.deltas);
        let (ma, mb) = (
            a.eval.as_ref().unwrap().merit,
            b.eval.as_ref().unwrap().merit,
        );
        assert!(mb <= ma + 1e-12);
        assert!(
            (mb - comp.nominal.merit).abs() < 1e-3 * comp.nominal.merit.max(1e-3),
            "{mb} {}",
            comp.nominal.merit
        );
    }
}

#[test]
fn simple_set_and_relative() {
    let s = load("C0");
    let lt = LensTol {
        focal_rel: 0.01,
        decenter: 0.05,
        space: 0.1,
        ..Default::default()
    };
    let tols = tolerance::simple(&s, &|_| Some(lt), &|_| None, Dist::Uniform);
    let labels: Vec<&str> = tols.iter().map(|t| t.label.as_str()).collect();
    assert!(labels.contains(&"lens1 focal length"), "{labels:?}");
    assert!(labels.contains(&"lens1 decenter x"));
    assert!(labels.contains(&"lens1 space after"));
    // 焦点距離の公差は玉の曲率半径をすべて同じ比で変える
    let k = labels
        .iter()
        .position(|&l| l == "lens1 focal length")
        .unwrap();
    let spec = McSpec::new(problem(&s), tols.clone());
    let mut d = vec![0.0; tols.len()];
    d[k] = 0.01;
    let ps = tolerance::perturbed(&spec, &d).unwrap();
    for &p in &tols[k].params {
        let (r0, r1) = (s.get_param(p).unwrap(), ps[0].get_param(p).unwrap());
        assert!((r1 - 1.01 * r0).abs() < 1e-9 * r0.abs(), "{r0} {r1}");
    }
}

#[test]
fn disc_pairs() {
    // 隣り合う x・y の組を円の中で一様に: 大きさは公差以下、x・y の中心まわりの |r|² の平均は半径² / 2
    let s = load("C0");
    let lt = LensTol::preset("commercial").unwrap();
    let mut tols = tolerance::simple(&s, &|_| Some(lt), &|_| None, Dist::Uniform);
    let n = tolerance::pair_disc(&mut tols, None);
    // 玉ごとにくさび・偏心・傾きの 3 組
    let lenses = tols
        .iter()
        .filter(|t| t.label.ends_with("decenter x"))
        .count();
    assert!(lenses > 0);
    assert_eq!(
        n,
        3 * lenses,
        "{:?}",
        tols.iter().map(|t| (&t.label, t.dist)).collect::<Vec<_>>()
    );
    let k = tols
        .iter()
        .position(|t| t.label.ends_with("decenter x"))
        .unwrap();
    assert_eq!(
        (tols[k].dist, tols[k + 1].dist),
        (Dist::DiscX { normal: None }, Dist::DiscY { normal: None })
    );
    // 曲率・厚さなどは組にしない
    assert!(tols
        .iter()
        .filter(|t| t.label.contains("thickness"))
        .all(|t| t.dist == Dist::Uniform));
    let mut spec = McSpec::new(problem(&s), tols.clone());
    spec.trials = 0;
    let (a, b) = (tols[k].hi, tols[k + 1].hi);
    let mut r2 = 0.0;
    let m = 4000;
    let mut outside_square = 0;
    for i in 0..m {
        let d = tolerance::draw_trial(&spec, i).unwrap();
        let (x, y) = (d[k] / a, d[k + 1] / b);
        assert!(x * x + y * y <= 1.0 + 1e-12);
        if x.abs() > 0.7 && y.abs() > 0.7 {
            outside_square += 1;
        }
        r2 += x * x + y * y;
    }
    assert_eq!(outside_square, 0);
    assert!((r2 / m as f64 - 0.5).abs() < 0.02, "{}", r2 / m as f64);
    // 同じ種なら同じ
    assert_eq!(
        tolerance::draw_trial(&spec, 3).unwrap(),
        tolerance::draw_trial(&spec, 3).unwrap()
    );
    // 組にしない円の中の分布は引けない
    let lone = Draws::new(
        vec![lensbench_runs::Dist::Disc {
            center: 0.0,
            radius: 1.0,
            normal: None,
        }],
        None,
        Vec::new(),
        1,
    );
    assert!(lone.is_err());
    assert!(Draws::new(Vec::new(), None, vec![Joint::Disc { x: 0, y: 1 }], 1).is_err());
    // 組になっていないと誤り
    let mut bad = tols.clone();
    bad.swap(k, k + 1);
    let mut spec = McSpec::new(problem(&s), bad);
    spec.trials = 1;
    assert!(tolerance::run(&spec).is_err());
    let mut lone = vec![tols[k].clone()];
    lone[0].dist = Dist::DiscY { normal: None };
    let spec = McSpec::new(problem(&s), lone);
    assert!(tolerance::run(&spec).is_err());
    // x と y で分布が違う組も誤り
    let mut mixed = tols.clone();
    mixed[k + 1].dist = Dist::DiscY { normal: Some(2.0) };
    let mut spec = McSpec::new(problem(&s), mixed);
    spec.trials = 1;
    assert!(tolerance::run(&spec).is_err());
}

#[test]
fn disc_normal_pairs() {
    // 円の中の 2 次元正規分布: 大きさは公差以下、|r|/半径 ≤ 0.5（1σ、cut 2）の割合は (1 − e^{-1/2}) / (1 − e^{-2})
    let s = load("C0");
    let lt = LensTol::preset("commercial").unwrap();
    let mut tols = tolerance::simple(&s, &|_| Some(lt), &|_| None, Dist::Uniform);
    let n = tolerance::pair_disc(&mut tols, Some(2.0));
    assert!(n > 0);
    let k = tols
        .iter()
        .position(|t| t.label.ends_with("decenter x"))
        .unwrap();
    assert_eq!(
        (tols[k].dist, tols[k + 1].dist),
        (
            Dist::DiscX { normal: Some(2.0) },
            Dist::DiscY { normal: Some(2.0) }
        )
    );
    assert_eq!(tols[k].dist.name(), "disc_x:normal");
    assert_eq!(
        Dist::parse("disc_y:normal:3").unwrap(),
        Dist::DiscY { normal: Some(3.0) }
    );
    assert_eq!(
        Dist::parse("disc_x:normal:3").unwrap().name(),
        "disc_x:normal:3"
    );
    assert_eq!(
        Dist::parse("disc_x:uniform").unwrap(),
        Dist::DiscX { normal: None }
    );
    assert!(Dist::parse("disc_x:end").is_err());
    let mut spec = McSpec::new(problem(&s), tols.clone());
    spec.trials = 0;
    let (a, b) = (tols[k].hi, tols[k + 1].hi);
    let m = 20000;
    let (mut inner, mut sx, mut sy, mut sxy) = (0, 0.0, 0.0, 0.0);
    for i in 0..m {
        let d = tolerance::draw_trial(&spec, i).unwrap();
        let (x, y) = (d[k] / a, d[k + 1] / b);
        let r2 = x * x + y * y;
        assert!(r2 <= 1.0 + 1e-12);
        if r2 <= 0.25 {
            inner += 1;
        }
        sx += x * x;
        sy += y * y;
        sxy += x * y;
    }
    let want = (1.0 - (-0.5f64).exp()) / (1.0 - (-2.0f64).exp());
    let got = inner as f64 / m as f64;
    assert!((got - want).abs() < 0.01, "{got} {want}");
    // 等方（x・y の分散が同じで相関なし）
    let (vx, vy, c) = (sx / m as f64, sy / m as f64, sxy / m as f64);
    assert!((vx - vy).abs() < 0.01 && c.abs() < 0.005, "{vx} {vy} {c}");
    // 切った 2 次元正規の E[r²]: r²/σ² は自由度 2 の χ²（平均 2 の指数分布）を cut² で切ったもの。σ = 1/2
    let e = (-2.0f64).exp();
    let er2 = 0.25 * 2.0 * (1.0 - 2.0 * e / (1.0 - e));
    assert!((vx + vy - er2).abs() < 0.01, "{} {er2}", vx + vy);
    // cut が小さくても偏らない（cut → 0 で円の中の一様、E[r²] → 1/2）
    let mut rng = Rng::new(2, 0);
    let m2: f64 = (0..20000)
        .map(|_| {
            let (x, y) = lensbench_runs::disc_point(rng.uniform(), rng.uniform(), Some(0.05));
            assert!(x * x + y * y <= 1.0);
            x * x + y * y
        })
        .sum::<f64>()
        / 20000.0;
    assert!((m2 - 0.5).abs() < 0.01, "{m2}");
}

/// 光源の波長のずれ: 波長のパラメータで全媒質の屈折率が新しい波長の値になる（波長を振る解析と同じ値）
#[test]
fn wavelength_param_reindexes_media() {
    let s = load("A0");
    let nw = s.wavelengths.len();
    assert!(nw >= 3);
    let p = s.param("wave2").unwrap();
    assert_eq!(p.kind, Kind::Wave(1));
    assert_eq!(s.param_name(p), "wave2");
    assert!(s.param(&format!("wave{}", nw + 1)).is_err());
    let dl = 0.01;
    let ch: Vec<(Param, f64)> = (0..nw)
        .map(|w| (Param::new(0, Kind::Wave(w as u8)), s.wavelengths[w] + dl))
        .collect();
    let t = s.with_params(&ch).unwrap();
    for w in 0..nw {
        assert_eq!(
            t.get_param(Param::new(0, Kind::Wave(w as u8))).unwrap(),
            s.wavelengths[w] + dl
        );
        let (d, k) = s.with_wavelength(s.wavelengths[w] + dl).unwrap();
        for j in 0..s.surfaces.len() {
            let (a, b) = (t.n(j)[w], d.n(j)[k]);
            assert!((a - b).abs() < 1e-14, "面 {j} 波長 {w}: {a} {b}");
        }
    }
    // ガラスの屈折率は変わる（短い波長側へずらすと上がる）
    let j = (0..s.surfaces.len()).find(|&j| s.n(j)[1] > 1.2).unwrap();
    assert!(t.n(j)[1] < s.n(j)[1]);
    // 戻すと元の屈折率
    let back: Vec<(Param, f64)> = (0..nw)
        .map(|w| (Param::new(0, Kind::Wave(w as u8)), s.wavelengths[w]))
        .collect();
    let u = t.with_params(&back).unwrap();
    for j in 0..s.surfaces.len() {
        for w in 0..nw {
            assert!((u.n(j)[w] - s.n(j)[w]).abs() < 1e-15);
        }
    }
    // 正でない波長・最適化の変数は不正
    assert!(s.with_params(&[(p, 0.0)]).is_err());
    let mut pr = problem(&s);
    pr.vars.push(Var::new(p));
    assert!(pr.check().is_err());
}

/// 波長の公差: ピントの補償子が波長のずれの軸上色収差を吸収し、± で補償子の向きが逆になる
#[test]
fn wavelength_tolerance_with_focus() {
    let s = load("A0");
    let nw = s.wavelengths.len();
    let tol = Tol {
        label: "wave".into(),
        params: (0..nw)
            .map(|w| Param::new(0, Kind::Wave(w as u8)))
            .collect(),
        lo: -0.02,
        hi: 0.02,
        relative: false,
        dist: Dist::Uniform,
        scale: Vec::new(),
        glass: None,
        configs: None,
        irregular: false,
    };
    let mut p = problem(&s);
    p.vars
        .push(Var::new(Param::new(s.image() - 1, Kind::Thick)));
    let mut spec = McSpec::new(p, vec![tol]);
    spec.trials = 8;
    let r = tolerance::run(&spec).unwrap();
    let sn = &r.sensitivity[0];
    let (lo, hi) = (sn.lo.as_ref().unwrap(), sn.hi.as_ref().unwrap());
    let c0 = r.nominal.comp[0];
    assert!(
        (lo.comp[0] - c0) * (hi.comp[0] - c0) < 0.0,
        "{} {} {}",
        lo.comp[0],
        c0,
        hi.comp[0]
    );
    // 補償なしのずれた系より、補償した評価関数は小さい
    let unc = {
        let sys = tolerance::perturbed(&spec, &[0.02]).unwrap();
        let mut q = problem(&sys[0]);
        q.vars.clear();
        q.merit(&[]).unwrap()
    };
    assert!(hi.merit <= unc + 1e-12, "{} {}", hi.merit, unc);
    assert!(r.trials.iter().all(|t| t.eval.is_some()));
    assert!(r.trials.iter().all(|t| t.deltas[0].abs() <= 0.02));
}

/// A0 に市販の公差と最後の間隔の補償子
fn a0_spec(trials: usize) -> McSpec {
    let s = load("A0");
    let lt = LensTol::preset("commercial").unwrap();
    let tols = tolerance::simple(&s, &|_| Some(lt), &|_| None, Dist::Normal { cut: 2.0 });
    let mut p = problem(&s);
    p.vars
        .push(Var::new(Param::new(s.image() - 1, Kind::Thick)));
    let mut spec = McSpec::new(p, tols);
    spec.trials = trials;
    spec.seed = 5;
    spec
}

#[test]
fn surrogate_matches_full() {
    let mut spec = a0_spec(40);
    let a = tolerance::run(&spec).unwrap();
    spec.method = McMethod::Full;
    let b = tolerance::run(&spec).unwrap();
    assert!(b.surrogate.is_none());
    let info = a.surrogate.as_ref().unwrap();
    assert!(!info.fell_back, "{info:?}");
    assert!(info.max_err <= spec.surrogate_tol);
    assert!(info.checks.iter().any(|c| c.kind == "trial"));
    assert_eq!(a.nominal, b.nominal);
    let m0 = b.nominal.merit;
    for (x, y) in a.trials.iter().zip(&b.trials) {
        assert_eq!(x.deltas, y.deltas);
        let (mx, my) = (
            x.eval.as_ref().unwrap().merit,
            y.eval.as_ref().unwrap().merit,
        );
        // 公称からの増え方が全追跡の 3 割以内（または公称の 5 % 以内）
        assert!(
            ((mx - m0) - (my - m0)).abs() <= 0.3 * (my - m0).abs().max(0.05 * m0),
            "{mx} {my} {m0}"
        );
    }
    // 確かめた試行も代理の値のまま（分布に 2 つの求め方を混ぜない）
    for c in info.checks.iter().filter(|c| c.kind == "trial") {
        assert_eq!(c.model, a.trials[c.index].eval.as_ref().unwrap().merit);
        assert_eq!(c.full, b.trials[c.index].eval.as_ref().unwrap().merit);
        assert_ne!(c.model, c.full);
    }
    assert_eq!(a.sensitivity.len(), b.sensitivity.len());
}

/// 評価関数に効かない項（ウェイト 0 の MTF）が代理で外れたら、評価関数が合っていても全追跡に戻す。A0 を入射瞳径 4 mm にして、
/// 偏心で MTF だけが 2 次で落ちる系
#[test]
fn surrogate_falls_back_for_a_term() {
    use lensbench_design::tolerance::spec_from_json;
    let mut s = load("A0");
    s.edit(|p| {
        p.aperture.1 = 4.0;
        Ok(())
    })
    .unwrap();
    let v = serde_json::json!({
        "preset": "none", "trials": 100, "merit": "wavefront",
        "terms": [{"type": "mtf", "field": 1, "freq": 40, "dir": "tan", "weight": 0, "target": 1}],
        "tols": [
            {"param": "lens1.dy", "pm": 0.2},
            {"param": "lens2.dy", "pm": 0.2},
            {"param": "lens3.dy", "pm": 0.2},
        ],
    });
    let mut spec = spec_from_json(&v, vec![s], &Default::default()).unwrap();
    let mtf = spec.problem.terms.len() - 1;
    let a = tolerance::run(&spec).unwrap();
    let info = a.surrogate.as_ref().unwrap();
    assert!(info.fell_back, "{info:?}");
    assert_eq!(info.worst_term, Some(mtf));
    // 評価関数だけなら許す差の中
    for c in &info.checks {
        let d = (c.model - c.full).abs();
        assert!(d < 0.2 * a.nominal.merit, "{c:?}");
    }
    spec.method = McMethod::Full;
    let b = tolerance::run(&spec).unwrap();
    assert_eq!(a.trials, b.trials);
}

/// ソルブ（A0 の面 7 のマージナル光線高さ）は試行ごとに解き直し（像面が近軸の焦点に付いて行く）、結果に注意を出す。
/// ソルブを外せば厚さは公称のままで、注意も出ない
#[test]
fn solves_are_solved_again_with_a_note() {
    use lensbench_design::tolerance::{out_opts, report};
    let s = load("A0");
    assert_eq!(s.solves.len(), 1);
    let mut held = s.clone();
    held.edit_raw(|p| {
        p.solves.clear();
        Ok(())
    })
    .unwrap();
    let t7 = Param::new(7, Kind::Thick);
    let run = |s: &System| {
        let tols = vec![Tol {
            relative: true,
            ..Tol::pm("R1", Param::new(1, Kind::Radius), 0.005)
        }];
        // 2 つの構成が同じ系でも、注意は 1 度だけ
        let mut p = Problem::new(vec![s.clone(), s.clone()]);
        p.add_default(DefaultMerit::Wavefront, 3, RmsRef::Centroid);
        let mut spec = McSpec::new(p, tols);
        spec.trials = 40;
        spec.comp_mode = tolerance::CompMode::None;
        let r = tolerance::run(&spec).unwrap();
        let out = report(&spec, &r, &out_opts(&serde_json::json!({})).unwrap());
        let moved = tolerance::perturbed(&spec, &[0.005]).unwrap()[0]
            .get_param(t7)
            .unwrap()
            - s.get_param(t7).unwrap();
        let p98 = tolerance::stats(&r.merits(), &[98.0]).percentiles[0].1;
        (p98, moved, out.notes)
    };
    let (solved, moved, notes) = run(&s);
    assert!(moved.abs() > 0.01, "{moved}");
    let notes = notes.unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("the thickness solve marginal_height of surface 7 is solved again"),
        "{notes:?}"
    );
    let (fixed, moved, notes) = run(&held);
    assert_eq!((moved, notes), (0.0, None));
    assert!(fixed > 1.2 * solved, "{fixed} {solved}");
}

#[test]
fn surrogate_falls_back_to_full() {
    let mut spec = a0_spec(8);
    spec.surrogate_tol = 1e-12;
    let a = tolerance::run(&spec).unwrap();
    assert!(a.surrogate.as_ref().unwrap().fell_back);
    spec.method = McMethod::Full;
    let b = tolerance::run(&spec).unwrap();
    assert_eq!(a.trials, b.trials);
    assert_eq!(a.sensitivity, b.sensitivity);
}

/// 試行を at 回終えた知らせで止める
fn stopped_at(spec: &McSpec, at: usize) -> tolerance::McResult {
    use lensbench_core::par::{self, CancelToken, Event};
    let token = CancelToken::new();
    let stop = token.clone();
    let hear = std::sync::Arc::new(move |e: &Event| {
        if matches!(e, Event::Count(c) if c.done >= at) {
            stop.cancel();
        }
    });
    par::with_cancel(Some(&token), || {
        par::with_progress(Some(hear), || tolerance::run(spec))
    })
    .unwrap()
}

/// 代理モデルの計算を途中で止めても、終わった試行と感度が残る
#[test]
fn surrogate_stopped_keeps_finished_trials() {
    let mut spec = a0_spec(4000);
    // 知らせの数には、感度の評価（公差 1 つに 2 回）も入る
    let sens = 2 * spec.tols.len();
    let r = stopped_at(&spec, 200 + sens);
    assert!(r.cancelled);
    let n = r.trials.len();
    assert!((200..4000).contains(&n), "{n}");
    assert!(r.trials.iter().all(|t| t.eval.is_some()));
    // 公差は先に評価するので、感度は全部残る
    assert_eq!(r.sensitivity.len(), spec.tols.len());
    // 等間隔の抜き取りは済んでいて、残った試行は確かめてある
    let info = r.surrogate.as_ref().unwrap();
    assert!(!info.fell_back && !info.checks.is_empty(), "{info:?}");
    // 抜き取りの試行まで進まないうちに止めても、残す値は確かめてある
    let r = stopped_at(&spec, 1);
    assert!(!r.surrogate.as_ref().unwrap().checks.is_empty());
    // 感度だけのときも
    spec.trials = 0;
    let r = stopped_at(&spec, 1);
    assert!(r.cancelled && !r.sensitivity.is_empty());
    assert!(!r.surrogate.as_ref().unwrap().checks.is_empty());
    spec.trials = 4000;
    // 差が許容を超えたら、代理の値は残さず、全追跡で確かめた試行だけ
    spec.surrogate_tol = 1e-12;
    let r = stopped_at(&spec, 200);
    assert!(r.cancelled && r.surrogate.as_ref().unwrap().fell_back);
    assert_eq!(r.trials.len(), 50);
    spec.method = McMethod::Full;
    spec.trials = 1;
    let full = tolerance::run(&spec).unwrap();
    assert_eq!(r.trials[0], full.trials[0]);
}

/// 2 構成の A0（2 つ目は中ほどの間隔を 0.05 mm 広げた系）の、感度だけの設定。公差は params の 1 つずつ
fn a0_two_configs(var: Var, params: &[Param]) -> McSpec {
    let s = load("A0");
    let gap = Param::new(2, Kind::Thick);
    let t = s.get_param(gap).unwrap();
    let mut p = Problem::new(vec![
        s.clone(),
        s.with_params_fast(&[(gap, t + 0.05)]).unwrap(),
    ]);
    p.add_default(DefaultMerit::Wavefront, 3, RmsRef::Centroid);
    p.vars.push(var);
    let tols = params
        .iter()
        .map(|&q| Tol::pm(format!("{q:?}"), q, 0.02))
        .collect();
    let mut spec = McSpec::new(p, tols);
    spec.trials = 0;
    spec
}

/// 代理モデルのまま返した感度（評価関数と補償子の値）が、全追跡と合うか
fn sens_matches_full(mut spec: McSpec) {
    // 全追跡に戻さず、全追跡に置き換えられなかった感度も代理の値のまま比べる
    spec.surrogate_tol = 1e9;
    let a = tolerance::run(&spec).unwrap();
    assert!(!a.surrogate.as_ref().unwrap().fell_back);
    spec.method = McMethod::Full;
    let b = tolerance::run(&spec).unwrap();
    let m0 = b.nominal.merit;
    let of = |e: &Option<tolerance::Eval>| {
        let e = e.as_ref().unwrap();
        (e.merit - m0, e.comp[0])
    };
    let ends = |r: &tolerance::McResult| -> Vec<(f64, f64)> {
        r.sensitivity
            .iter()
            .flat_map(|s| [of(&s.lo), of(&s.hi)])
            .collect()
    };
    let (a, b) = (ends(&a), ends(&b));
    let most = b.iter().fold(0.0f64, |m, d| m.max(d.0.abs()));
    assert!(most > 0.005, "{most}");
    for (x, y) in a.iter().zip(&b) {
        assert!((x.0 - y.0).abs() < 0.1 * most, "{x:?} {y:?} {most}");
        // 補償子は公差（0.02 mm）の 5 % まで
        assert!((x.1 - y.1).abs() < 0.001, "{x:?} {y:?}");
    }
}

#[test]
fn surrogate_compensator_in_some_configs() {
    let last = Param::new(load("A0").image() - 1, Kind::Thick);
    sens_matches_full(a0_two_configs(
        Var::new(last).in_configs(vec![1]),
        &[last, Param::new(2, Kind::Thick), Param::new(1, Kind::Thick)],
    ));
}

#[test]
fn surrogate_compensator_with_scaled_links() {
    let last = Param::new(load("A0").image() - 1, Kind::Thick);
    let gap = Param::new(2, Kind::Thick);
    let link = |config, param, scale, part| Link {
        config,
        param,
        scale,
        part,
    };
    let tols = [last, gap, Param::new(1, Kind::Thick)];
    let tilt = |j| Param::new(j, Kind::Tx);
    for l in [
        // 動いた分だけを足す所
        link(1, last, 1.0, true),
        link(1, gap, -1.0, true),
        // 公差の無い所にも足す
        link(0, Param::new(4, Kind::Thick), 1.0, true),
    ] {
        sens_matches_full(a0_two_configs(
            Var::new(last).in_configs(vec![0]).link(l),
            &tols,
        ));
    }
    // 値を倍率つきのつないだ所（構成 2 の最後の間隔の −1 倍）から読む補償子
    let v = Var::new(gap).in_configs(Vec::new());
    sens_matches_full(a0_two_configs(v.link(link(1, last, -1.0, false)), &tols));
    // 符号が逆の傾き（値は両方 0）
    let v = Var::new(tilt(2)).in_configs(vec![0]);
    sens_matches_full(a0_two_configs(v.link(link(1, tilt(2), -1.0, false)), &tols));
}

#[test]
fn surrogate_linked_compensator() {
    let last = Param::new(load("A0").image() - 1, Kind::Thick);
    sens_matches_full(a0_two_configs(
        Var::new(last)
            .in_configs(vec![0])
            .linked(1, Param::new(1, Kind::Thick)),
        &[last, Param::new(2, Kind::Thick), Param::new(1, Kind::Thick)],
    ));
}

/// 逆感度で、公称（0）を含まない範囲は遠い端だけを、範囲の中で締める（前は近い端を 0 と間で解いて範囲を広げ、
/// 遠い端が近い端を越えると止まった）。相関係数の中心も締めた範囲のもの
#[test]
fn inverse_tightens_a_range_without_zero_inside_it() {
    use lensbench_design::montecarlo::{Inverse, InverseTarget};
    let s = load("A0");
    let q = Param::new(s.image() - 1, Kind::Thick);
    let run = |lo: f64, hi: f64, limit: f64| {
        let mut t = Tol::pm("defocus", q, 0.0);
        (t.lo, t.hi) = (lo, hi);
        let mut spec = McSpec::new(problem(&s), vec![t]);
        spec.trials = 12;
        spec.seed = 3;
        spec.inverse = Some(Inverse::new(InverseTarget::Limit(limit)));
        tolerance::run(&spec).map(|r| (r, spec.tols.clone()))
    };
    // 焦点のずれだけの評価関数（端ほど大きい向き）を、1 つの範囲の両端から
    let at = |v: f64| {
        problem(
            &s.with_params_fast(&[(q, s.get_param(q).unwrap() + v)])
                .unwrap(),
        )
        .merit(&[])
        .unwrap()
    };
    let sign = if at(1.0) > at(-1.0) { 1.0 } else { -1.0 };
    let (near, far) = (sign * 0.5, sign * 1.0);
    let limit = 0.5 * (at(near) + at(far));
    assert!(at(near) < limit && limit < at(far));
    let (r, tols) = run(near.min(far), near.max(far), limit).unwrap();
    let x = &r.inverse.as_ref().unwrap()[0];
    let (kept, moved) = if sign > 0.0 {
        (x.lo, x.hi)
    } else {
        (x.hi, x.lo)
    };
    assert_eq!(kept, near);
    assert!(
        (moved - near) * sign > 0.0 && (far - moved) * sign > 0.0,
        "{x:?}"
    );
    assert!((at(moved) - limit).abs() < 1e-6 * limit);
    assert_eq!(x.tightened, [sign < 0.0, sign > 0.0]);
    // 相関の中心は締めた範囲
    let mid = 0.5 * (x.lo + x.hi);
    let dist: Vec<f64> = r.trials.iter().map(|t| (t.deltas[0] - mid).abs()).collect();
    let m: Vec<f64> = r
        .trials
        .iter()
        .map(|t| t.eval.as_ref().unwrap().merit)
        .collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (a, b) = (mean(&dist), mean(&m));
    let cov = |u: &[f64], p: f64, v: &[f64], q: f64| {
        u.iter().zip(v).map(|(x, y)| (x - p) * (y - q)).sum::<f64>()
    };
    let want = cov(&dist, a, &m, b) / (cov(&dist, a, &dist, a) * cov(&m, b, &m, b)).sqrt();
    assert!((r.correlation(&tols)[0].1 - want).abs() < 1e-12);
    // 近い端がもう上限を超えていれば、締めようがないと言う
    let e = run(near.min(far), near.max(far), 0.5 * (at(0.0) + at(near)))
        .unwrap_err()
        .to_string();
    assert!(e.contains("leaves out 0"), "{e}");
}
