//! 一括実行: 組の作り方（抽選・相関・格子）、並列・逐次書き出し・再開・進み具合。

use lensbench_core::par;
use lensbench_core::param::{Kind, Param};
use lensbench_runs::{Dist, Grid, Plan, RunOpts, Sampler};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[test]
fn normal_cdf_and_ppf() {
    // 値は Python の math.erfc から
    let refs = [
        (0.0, 0.5),
        (1.0, 0.8413447460685429),
        (-1.0, 0.15865525393145707),
        (2.5, 0.9937903346742238),
        (-3.0, 0.0013498980316300957),
        (-6.0, 9.865876450377012e-10),
        (5.0, 0.9999997133484281),
    ];
    for (x, p) in refs {
        let c = lensbench_runs::norm_cdf(x);
        assert!(
            (c - p).abs() <= 1e-15 * p.max(1e-300) + 1e-16,
            "Φ({x}) = {c} ≠ {p}"
        );
        let back = lensbench_runs::norm_ppf(p);
        assert!(
            (back - x).abs() < 1e-9 * (1.0 + x.abs()),
            "Φ⁻¹({p}) = {back}"
        );
    }
}

fn p(j: usize) -> Param {
    Param::new(j, Kind::Thick)
}

#[test]
fn sampler_is_reproducible_and_correlated() {
    let vars = vec![
        (
            p(1),
            Dist::Normal {
                mean: 0.0,
                sigma: 2.0,
            },
        ),
        (
            p(2),
            Dist::Normal {
                mean: 1.0,
                sigma: 1.0,
            },
        ),
        (p(3), Dist::Uniform { lo: -1.0, hi: 3.0 }),
        (
            p(4),
            Dist::TruncNormal {
                mean: 0.0,
                sigma: 1.0,
                cut: 1.5,
            },
        ),
    ];
    let rho = 0.7;
    let corr = vec![
        vec![1.0, rho, 0.0, 0.0],
        vec![rho, 1.0, 0.0, 0.0],
        vec![0.0, 0.0, 1.0, 0.0],
        vec![0.0, 0.0, 0.0, 1.0],
    ];
    let s = Sampler::new(vars.clone(), Some(corr), 42).unwrap();
    // 同じ番号は同じ値（順序によらない）
    assert_eq!(s.draw(17), s.draw(17));
    assert_ne!(s.draw(17), s.draw(18));
    let other = Sampler::new(vars, None, 43).unwrap();
    assert_ne!(s.draw(0)[0], other.draw(0)[0]);
    let n = 40000;
    let d: Vec<Vec<f64>> = (0..n).map(|i| s.draw(i)).collect();
    let mean = |k: usize| d.iter().map(|x| x[k]).sum::<f64>() / n as f64;
    let var = |k: usize| {
        let m = mean(k);
        d.iter().map(|x| (x[k] - m).powi(2)).sum::<f64>() / n as f64
    };
    assert!(mean(0).abs() < 0.05 && (var(0).sqrt() - 2.0).abs() < 0.05);
    assert!((mean(1) - 1.0).abs() < 0.03);
    let (m0, m1) = (mean(0), mean(1));
    let cov = d.iter().map(|x| (x[0] - m0) * (x[1] - m1)).sum::<f64>() / n as f64;
    let r = cov / (var(0) * var(1)).sqrt();
    assert!((r - rho).abs() < 0.02, "相関 {r}");
    assert!(d.iter().all(|x| (-1.0..=3.0).contains(&x[2])));
    assert!((mean(2) - 1.0).abs() < 0.03);
    assert!(d.iter().all(|x| x[3].abs() <= 1.5));
    // 正定値でない相関行列は弾く
    let bad = vec![vec![1.0, 1.0], vec![1.0, 1.0]];
    assert!(Sampler::new(
        vec![(p(1), Dist::Fixed(0.0)), (p(2), Dist::Fixed(0.0))],
        Some(bad),
        1
    )
    .is_err());
    // 変数 0 個に空の相関行列を付けても空の抽選になる
    let empty = Sampler::new(Vec::new(), Some(Vec::new()), 1).unwrap();
    assert!(empty.draw(0).is_empty());
}

#[test]
fn grid_order() {
    let g = Grid::new(vec![(p(1), vec![1.0, 2.0]), (p(2), vec![10.0, 20.0, 30.0])]).unwrap();
    assert_eq!(g.count(), Some(6));
    assert_eq!(g.values(0), vec![1.0, 10.0]);
    assert_eq!(g.values(1), vec![1.0, 20.0]);
    assert_eq!(g.values(5), vec![2.0, 30.0]);
}

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("lb_runs_{name}_{}.jsonl", std::process::id()))
}

#[test]
fn run_writes_resumes_and_matches_threads() {
    let f = tmp("resume");
    let _ = std::fs::remove_file(&f);
    let task = |i: usize, s: u64| -> lensbench_core::Result<String> {
        Ok(format!("{{\"sq\":{},\"s\":{}}}", i * i, s % 1000))
    };
    // 途中で止める（7 個終えたら cancel）
    let cancel = par::CancelToken::new();
    let k = std::sync::Arc::new(AtomicUsize::new(0));
    let (c2, k2) = (cancel.clone(), k.clone());
    let cb: par::ProgressFn = std::sync::Arc::new(move |e| {
        let par::Event::Count(pr) = e else {
            panic!("{e:?}")
        };
        assert!(pr.done <= pr.total);
        if k2.fetch_add(1, Ordering::Relaxed) + 1 >= 7 {
            c2.cancel();
        }
    });
    let opts = RunOpts {
        threads: Some(1),
        out: Some(&f),
        header: "{\"what\":\"test\"}".into(),
        resume: true,
        ..Default::default()
    };
    let r = par::with_cancel(Some(&cancel), || {
        par::with_progress(Some(cb), || lensbench_runs::run(30, 5, &opts, task))
    })
    .unwrap();
    assert!(r.cancelled && r.ran == 7, "{r:?}");
    // 最後の行を途中で切る（書いている途中で止まった）
    let mut txt = std::fs::read_to_string(&f).unwrap();
    // 閉じ括弧を欠いても `}` で終わる切れ方（{"result":{"a":1}} の外側の `}` が無い）
    txt.push_str("{\"i\":29,\"seed\":1,\"result\":{\"a\":1}");
    std::fs::write(&f, txt).unwrap();
    // 4 スレッドで続きから
    let seen = Mutex::new(Vec::new());
    let opts = RunOpts {
        threads: Some(4),
        out: Some(&f),
        header: "{\"what\":\"test\"}".into(),
        resume: true,
        ..Default::default()
    };
    let r = lensbench_runs::run(30, 5, &opts, |i, s| {
        seen.lock().unwrap().push(i);
        task(i, s)
    })
    .unwrap();
    assert_eq!((r.skipped, r.ran), (7, 23));
    assert!(seen.lock().unwrap().iter().all(|&i| i >= 7));
    let (h, rows) = lensbench_runs::read_results(&f).unwrap();
    assert_eq!(h, "{\"what\":\"test\"}");
    assert_eq!(rows.len(), 30);
    for (i, s, res) in &rows {
        assert_eq!(*s, lensbench_runs::sub_seed(5, *i));
        assert_eq!(*res, format!("{{\"sq\":{},\"s\":{}}}", i * i, s % 1000));
    }
    // 全部終わっていれば何もしない
    let r = lensbench_runs::run(30, 5, &opts, task).unwrap();
    assert_eq!((r.skipped, r.ran), (30, 0));
    // 頭が違えば再開しない
    let o2 = RunOpts {
        header: "{\"what\":\"other\"}".into(),
        ..opts
    };
    assert!(lensbench_runs::run(30, 5, &o2, task).is_err());
    // 頭に改行は書けない
    let o3 = RunOpts {
        header: "{\"a\":\n1}".into(),
        ..opts
    };
    assert!(lensbench_runs::run(1, 5, &o3, task).is_err());
    std::fs::remove_file(&f).unwrap();
}

#[test]
fn run_stops_on_error() {
    let f = tmp("err");
    let opts = RunOpts {
        threads: Some(2),
        out: Some(&f),
        header: "{}".into(),
        ..Default::default()
    };
    let e = lensbench_runs::run(100, 0, &opts, |i, _| {
        if i == 3 {
            Err(lensbench_core::Error::Invalid("だめ".into()))
        } else {
            Ok("1".into())
        }
    });
    assert!(e
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains("set 3"));
    let (_, rows) = lensbench_runs::read_results(&f).unwrap();
    assert!(rows.len() < 100);
    std::fs::remove_file(&f).unwrap();
}

/// keep_going: 失敗は結果 {"error": …} の行にして続ける。結果のファイルは vfs を通す（メモリの置き場でも書ける）
#[test]
fn run_keeps_going_and_uses_vfs() {
    let fs = std::sync::Arc::new(lensbench_core::vfs::MemFs::new());
    lensbench_core::vfs::with(fs, || {
        let f = std::path::PathBuf::from("/runs/r.jsonl");
        let opts = RunOpts {
            threads: Some(2),
            out: Some(&f),
            header: "{}".into(),
            keep_going: true,
            ..Default::default()
        };
        let task = |i: usize, _| {
            if i % 10 == 3 {
                Err(lensbench_core::Error::Invalid("\"だめ\"\n".into()))
            } else {
                Ok(i.to_string())
            }
        };
        let s = lensbench_runs::run(50, 0, &opts, task).unwrap();
        assert_eq!((s.ran, s.failed), (50, 5));
        let (_, rows) = lensbench_runs::read_results(&f).unwrap();
        assert_eq!(rows.len(), 50);
        for (i, _, r) in &rows {
            let v: serde_json::Value = serde_json::from_str(r).unwrap();
            if i % 10 == 3 {
                let e = v["error"].as_str().unwrap();
                assert!(
                    e.contains(&format!("set {i}")) && e.contains("\"だめ\"\n"),
                    "{e}"
                );
            } else {
                assert_eq!(v, serde_json::json!(i));
            }
        }
        // 続きから: 全部終わっていれば何もしない
        let again = RunOpts {
            resume: true,
            ..opts
        };
        let s = lensbench_runs::run(50, 0, &again, task).unwrap();
        assert_eq!((s.skipped, s.ran), (50, 0));
        assert!(!std::path::Path::new("/runs/r.jsonl").exists());
    });
}

/// 抽選の End・円の中の組: 値の範囲・割合・形、組の約束の誤り
#[test]
fn draws_end_and_disc() {
    use lensbench_runs::{Draws, Joint};
    let disc = |normal| Dist::Disc {
        center: 1.0,
        radius: 2.0,
        normal,
    };
    let d = Draws::new(
        vec![
            Dist::End { lo: -0.5, hi: 0.25 },
            disc(None),
            Dist::Disc {
                center: 0.0,
                radius: 0.5,
                normal: None,
            },
        ],
        None,
        vec![Joint::Disc { x: 1, y: 2 }],
        3,
    )
    .unwrap();
    let n = 20000;
    let v: Vec<Vec<f64>> = (0..n).map(|i| d.draw(i)).collect();
    assert!(v.iter().all(|x| x[0] == -0.5 || x[0] == 0.25));
    let lo = v.iter().filter(|x| x[0] == -0.5).count() as f64 / n as f64;
    assert!((lo - 0.5).abs() < 0.02, "{lo}");
    // 組は楕円（中心 (1, 0)、半径 (2, 0.5)）の中で一様: 正規化した |r|² の平均は 1/2、x・y は無相関
    let (mut r2, mut sxy) = (0.0, 0.0);
    for x in &v {
        let (a, b) = ((x[1] - 1.0) / 2.0, x[2] / 0.5);
        assert!(a * a + b * b <= 1.0 + 1e-12);
        r2 += a * a + b * b;
        sxy += a * b;
    }
    assert!((r2 / n as f64 - 0.5).abs() < 0.01, "{}", r2 / n as f64);
    assert!((sxy / n as f64).abs() < 0.01);
    // 同じ番号は同じ値、種が違えば違う
    assert_eq!(d.draw(5), d.draw(5));
    let d2 = Draws::new(d.dists().to_vec(), None, d.joints().to_vec(), 4).unwrap();
    assert_ne!(d.draw(5), d2.draw(5));
    // 組にしない円の中の分布・種類の違う組・同じ変数の重なり・範囲の外は誤り
    let bad = |dists: Vec<Dist>, joints: Vec<Joint>| Draws::new(dists, None, joints, 1).is_err();
    assert!(bad(vec![disc(None)], vec![]));
    assert!(bad(
        vec![disc(None), disc(Some(2.0))],
        vec![Joint::Disc { x: 0, y: 1 }]
    ));
    assert!(bad(
        vec![disc(None), disc(None)],
        vec![Joint::Disc { x: 0, y: 0 }]
    ));
    assert!(bad(
        vec![disc(None), disc(None), disc(None)],
        vec![Joint::Disc { x: 0, y: 1 }, Joint::Disc { x: 1, y: 2 }]
    ));
    assert!(bad(
        vec![disc(None), Dist::Fixed(0.0)],
        vec![Joint::Disc { x: 0, y: 1 }]
    ));
    assert!(bad(vec![Dist::End { lo: 1.0, hi: 0.0 }], vec![]));
    assert!(bad(
        vec![disc(Some(0.0)), disc(Some(0.0))],
        vec![Joint::Disc { x: 0, y: 1 }]
    ));
}

/// 円の中の分布は半径と方位で引くので、相関を付けられない（前は方位が偏った）。組の数があふれる掃引は断る
#[test]
fn a_disc_has_no_correlation_and_huge_sweeps_are_refused() {
    use lensbench_runs::{Draws, Joint};
    let disc = || Dist::Disc {
        center: 0.0,
        radius: 1.0,
        normal: None,
    };
    let make = |a: f64, b: f64| {
        let c = vec![vec![1.0, a, b], vec![a, 1.0, 0.0], vec![b, 0.0, 1.0]];
        let n = Dist::Normal {
            mean: 0.0,
            sigma: 1.0,
        };
        Draws::new(
            vec![disc(), disc(), n],
            Some(c),
            vec![Joint::Disc { x: 0, y: 1 }],
            1,
        )
    };
    assert!(make(0.0, 0.0).is_ok());
    for (a, b) in [(0.5, 0.0), (0.0, 0.5)] {
        assert!(make(a, b)
            .unwrap_err()
            .to_string()
            .contains("disc distribution can't"));
    }
    let axis = |k: usize| (Param::new(k, Kind::Thick), vec![0.0; 1 << 16]);
    assert_eq!(
        Grid::new((0..2).map(axis).collect()).unwrap().count(),
        Some(1 << 32)
    );
    assert!(Grid::new((0..4).map(axis).collect()).is_err());
}

/// 同じ種類のタスクは、終わっていない 1 つ目を全部終えてから残りを回す（続きから回すときは、残っている中の 1 つ目）
#[test]
fn the_first_of_each_kind_runs_before_the_rest() {
    let dir = std::env::temp_dir().join(format!("lb-runs-kinds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.jsonl");
    let kinds: Vec<usize> = (0..60).map(|i| i % 7).collect();
    let order = |resume: bool| {
        let v = std::sync::Mutex::new(Vec::new());
        let o = RunOpts {
            threads: Some(4),
            out: Some(&path),
            header: "{}".into(),
            resume,
            kinds: &kinds,
            ..Default::default()
        };
        let s = lensbench_runs::run(60, 0, &o, |i, _| {
            v.lock().unwrap().push(i);
            Ok(i.to_string())
        });
        assert_eq!(s.unwrap().ran, v.lock().unwrap().len());
        v.into_inner().unwrap()
    };
    let sorted = |v: &[usize]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    let v = order(false);
    assert_eq!(sorted(&v[..7]), (0..7).collect::<Vec<_>>());
    assert_eq!(sorted(&v), (0..60).collect::<Vec<_>>());
    // 0〜9 だけ終わっているファイルの続き
    let txt = std::fs::read_to_string(&path).unwrap();
    let keep = |l: &&str| {
        let i = l.split(['"', ':', ',']).nth(3).and_then(|x| x.parse().ok());
        i.is_none_or(|i: usize| i < 10)
    };
    let part: Vec<&str> = txt.lines().filter(keep).collect();
    assert_eq!(part.len(), 11, "{part:?}");
    std::fs::write(&path, part.join("\n") + "\n").unwrap();
    let v = order(true);
    assert_eq!(v.len(), 50);
    assert_eq!(sorted(&v[..7]), (10..17).collect::<Vec<_>>());
    std::fs::remove_dir_all(&dir).ok();
}
