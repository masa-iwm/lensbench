//! カタログレンズの差し替え探索

use lensbench_analysis::sweep::RmsRef;
use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
use lensbench_core::par;
use lensbench_core::param::{Kind, Param};
use lensbench_design::swap::{self, Filter, PartRef, Slot, SwapSearch, SwapSpec};
use lensbench_optim::{DefaultMerit, DlsOpts};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cat() -> LensCatalog {
    LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap()
}

fn project() -> (Project, PathBuf) {
    let path = root().join("examples/projects/P18_swap_two.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    (p, path.parent().unwrap().to_path_buf())
}

fn env(base: PathBuf) -> Env<'static> {
    Env {
        step_files: None,
        base,
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn spec(slots: Vec<Slot>) -> SwapSpec {
    SwapSpec::from_json(r#"{"slots": [], "vars": ["gap.t=0.5:20", "bfl.t=1:200"], "iters": 20}"#)
        .map(|mut s| {
            s.slots = slots;
            s
        })
        .unwrap()
}

fn slot(block: &str) -> Slot {
    Slot {
        block: block.into(),
        parts: Vec::new(),
        filter: Filter::default(),
        flip: false,
        pair: None,
    }
}

#[test]
fn air_gaps_map_to_surface_thickness() {
    let (p, dir) = project();
    let c = cat();
    let look = |v: &str, q: &str| c.zmx(v, q);
    let e = Env {
        step_files: None,
        catalog: Some(&look),
        ..env(dir)
    };
    let (s, gaps) = expand(&p, &e, &ExpandOpts::default())
        .map(|x| (x.system, x.gaps))
        .unwrap();
    let ids: Vec<&str> = gaps.iter().map(|g| g.0.as_str()).collect();
    assert_eq!(ids, ["gap", "bfl"]);
    // 面 1 は絞り、2〜3 が PCX、4〜6 が ACH（貼り合わせ）。gap は面 3 の後、bfl は最後の面の後
    assert_eq!(gaps[0].1, 3);
    assert_eq!(s.surfaces[3].t, 3.0);
    assert_eq!(gaps[1].1, s.image() - 1);
    assert_eq!(s.surfaces[s.image() - 1].t, 30.0);
    assert!(gaps.iter().all(|g| g.2 == 1.0));
    assert_eq!(
        format!(
            "{:?}",
            expand(&p, &e, &ExpandOpts::default())
                .map(|x| x.system)
                .unwrap()
                .surfaces
        ),
        format!("{:?}", s.surfaces)
    );
}

#[test]
fn candidates_are_filtered_by_efl_and_diameter() {
    let c = cat();
    let g = vec![root().join("tests/glass")];
    let all = swap::candidates(&c, &Filter::default(), &g);
    assert_eq!(all.len(), 5);
    let pos = swap::candidates(
        &c,
        &Filter {
            efl: [Some(40.0), Some(120.0)],
            ..Default::default()
        },
        &g,
    );
    let names: Vec<&str> = pos.iter().map(|l| l.part.as_str()).collect();
    assert!(
        pos.iter().all(|l| l.efl >= 40.0 && l.efl <= 120.0),
        "{pos:?}"
    );
    assert!(names.contains(&"PCX-100") && names.contains(&"ACH-45") && !names.contains(&"BCC-32"));
    let d0 = pos[0].diameter;
    let narrow = swap::candidates(
        &c,
        &Filter {
            diameter: [Some(d0), Some(d0)],
            vendor: Some("lb".into()),
            ..Default::default()
        },
        &g,
    );
    assert!(narrow.iter().all(|l| l.diameter == d0) && !narrow.is_empty());
    let none = swap::candidates(
        &c,
        &Filter {
            vendor: Some("XX".into()),
            ..Default::default()
        },
        &g,
    );
    assert!(none.is_empty());
}

#[test]
fn candidate_summaries_are_shared_between_slots_and_independent_of_threads() {
    use lensbench_core::par;
    let (p, dir) = project();
    let c = cat();
    let g = vec![root().join("tests/glass")];
    let f = Filter {
        efl: [Some(40.0), None],
        ..Default::default()
    };
    let one = par::with_threads(Some(1), || swap::candidates(&c, &f, &g));
    let four = par::with_threads(Some(4), || swap::candidates(&c, &f, &g));
    assert_eq!(one, four);
    assert!(!one.is_empty());
    // 所ごとの候補は、所ごとに求めた候補と同じ（絞り込みの違う所・型番で選ぶ所が混ざっても）
    let mut a = slot("A");
    a.filter = f.clone();
    a.flip = true;
    let mut b = slot("B");
    b.filter.diameter = [Some(one[0].diameter), Some(one[0].diameter)];
    let fb = b.filter.clone();
    let mk = |t| {
        par::with_threads(Some(t), || {
            SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a.clone(), b.clone()])).unwrap()
        })
    };
    let s1 = mk(1);
    let s4 = mk(4);
    assert_eq!(s1.picks, s4.picks);
    let la: Vec<_> = s1.picks[0]
        .iter()
        .step_by(2)
        .map(|k| k.lens.clone())
        .collect();
    assert_eq!(la, one);
    let lb: Vec<_> = s1.picks[1].iter().map(|k| k.lens.clone()).collect();
    assert_eq!(lb, swap::candidates(&c, &fb, &g));
}

#[test]
fn search_ranks_combinations_and_matches_a_direct_optimization() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    a.flip = true;
    let mut b = slot("B");
    b.parts = vec![
        PartRef {
            vendor: "LB".into(),
            part: "ACH-45".into(),
        },
        PartRef {
            vendor: "LB".into(),
            part: "BCX-50".into(),
        },
    ];
    let s = SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a, b])).unwrap();
    let na = s.picks[0].len();
    assert_eq!(na % 2, 0);
    assert_eq!(s.count(), na * 2);
    // 組の番号: 最後の所が速く回る
    assert_eq!(s.combo(0), [0, 0]);
    assert_eq!(s.combo(1), [0, 1]);
    assert_eq!(s.combo(2), [1, 0]);
    let r = vals(s.run(None));
    assert_eq!(r.len(), s.count());
    let m: Vec<f64> = r.iter().filter_map(|x| x["merit"].as_f64()).collect();
    assert!(m.len() >= s.count() / 2, "{r:?}");
    assert!(m.windows(2).all(|w| w[0] <= w[1]));
    // 最適化で評価関数は下がり、範囲を守る
    for x in &r {
        if let Some(mm) = x["merit"].as_f64() {
            assert!(mm <= x["merit0"].as_f64().unwrap());
            let v = &x["vars"];
            assert_eq!(v[0]["name"], "gap.t");
            let g = v[0]["x"].as_f64().unwrap();
            assert!((0.5..=20.0).contains(&g));
        }
    }
    // スレッド数によらず同じ
    let r1 = vals(s.run(Some(1)));
    assert_eq!(r, r1);
    // 先頭の組を、差し替えたプロジェクトを直接最適化したものと比べる
    let best = &r[0];
    let i = best["i"].as_u64().unwrap() as usize;
    let q = s.project(i).unwrap();
    let look = |v: &str, pt: &str| c.zmx(v, pt);
    let e = Env {
        step_files: None,
        catalog: Some(&look),
        ..env(dir)
    };
    let (sys, gaps) = expand(&q, &e, &ExpandOpts::default())
        .map(|x| (x.system, x.gaps))
        .unwrap();
    assert_eq!(gaps[1].1, sys.image() - 1);
    let mut pr = lensbench_optim::Problem::single(sys.clone());
    pr.vars
        .push(lensbench_optim::Var::new(Param::new(gaps[0].1, Kind::Thick)).bounds(0.5, 20.0));
    pr.vars
        .push(lensbench_optim::Var::new(Param::new(gaps[1].1, Kind::Thick)).bounds(1.0, 200.0));
    pr.add_default(DefaultMerit::Spot, 3, RmsRef::Centroid);
    // 差し替え探索の既定のヤコビアン（jac "forward"）と同じ
    pr.jac = lensbench_optim::JacMode::Forward;
    let d = lensbench_optim::dls(
        &pr,
        &DlsOpts {
            max_iter: 20,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(best["merit"].as_f64().unwrap(), d.merit);
    for (k, l) in best["lenses"].as_array().unwrap().iter().enumerate() {
        let pk = &s.picks[k][s.combo(i)[k]];
        assert_eq!(l["part"], pk.lens.part.as_str());
        assert_eq!(l["reversed"], pk.reversed);
    }
}

#[test]
fn prescreen_keeps_the_best_coarse_combinations_with_the_same_results() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    a.flip = true;
    let mut b = slot("B");
    b.filter.efl = [Some(40.0), None];
    let full =
        SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a.clone(), b.clone()])).unwrap();
    // ふるいなしなら頭に prescreen を書かない（前に書いた JSONL の続きから回せる）
    assert!(!full.header().contains("prescreen"));
    let n = full.count();
    assert!(n >= 8, "{n}");
    let keep = n / 2;
    let mut sp = spec(vec![a, b]);
    sp.prescreen = Some(lensbench_design::swap::Prescreen { rings: 2, keep });
    let s = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    let idx = s.screened(None);
    assert!(idx.len() <= keep && !idx.is_empty());
    assert!(idx.windows(2).all(|w| w[0] < w[1]));
    // スレッド数によらない
    assert_eq!(idx, s.screened(Some(1)));
    // 残った組の結果は、ふるいなしの同じ組の結果と同じ
    let r = vals(s.run(None));
    assert_eq!(r.len(), idx.len());
    let rf = vals(full.run(None));
    for x in &r {
        let y = rf.iter().find(|y| y["i"] == x["i"]).unwrap();
        assert_eq!(x, y);
    }
    // ふるいなしの最良の組は残る
    assert_eq!(r[0], rf[0]);
}

#[test]
fn prescreen_is_written_and_resumed() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    a.flip = true;
    let mut b = slot("B");
    b.filter.efl = [Some(40.0), None];
    let mut sp = spec(vec![a, b]);
    sp.prescreen = Some(swap::Prescreen { rings: 2, keep: 3 });
    let s_spec = sp.clone();
    let s = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    let mem = vals(s.run(None));
    let tmp = std::env::temp_dir().join(format!("lb-swap-pre-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("r.jsonl");
    let pre = swap::screen_path(&f);
    assert_eq!(pre, tmp.join("r.pre.jsonl"));
    let _ = std::fs::remove_file(&f);
    let _ = std::fs::remove_file(&pre);
    let (screen, main) = (
        std::sync::Arc::new(AtomicUsize::new(0)),
        std::sync::Arc::new(AtomicUsize::new(0)),
    );
    let (sc, mc) = (screen.clone(), main.clone());
    let cb: par::ProgressFn = std::sync::Arc::new(move |e| {
        let par::Event::Count(pr) = e else { return };
        let c = if pr.stage == swap::SwapStage::Screen.name() {
            &sc
        } else {
            &mc
        };
        // 知らせは並行の作業者から前後して届くので、最後でなく最大を取る
        c.fetch_max(pr.ran, Relaxed);
    });
    let with_cb = |f: &dyn Fn() -> lensbench_core::Result<Vec<swap::SwapResult>>| {
        par::with_progress(Some(cb.clone()), f)
    };
    let r = with_cb(&|| s.run_to(Some(&f), true, None))
        .map(vals)
        .unwrap();
    assert_eq!(r, mem);
    assert_eq!(screen.load(Relaxed), s.count());
    assert_eq!(main.load(Relaxed), 3);
    let lines = std::fs::read_to_string(&pre).unwrap().lines().count();
    assert_eq!(lines, 1 + s.count());
    // 本番の結果を消して回し直すと、一段目は書いた値を使い、本番だけ回す
    std::fs::remove_file(&f).unwrap();
    screen.store(0, Relaxed);
    main.store(0, Relaxed);
    let r2 = with_cb(&|| s.run_to(Some(&f), true, None))
        .map(vals)
        .unwrap();
    assert_eq!(r2, mem);
    assert_eq!(screen.load(Relaxed), 0, "一段目は回さない");
    assert_eq!(main.load(Relaxed), 3);
    // keep を変えると二段目は続きから回せない（誤りの文は二段目だけ回し直す方法を言う）。r.jsonl を消せば一段目は使い回す
    let (p2, dir2) = project();
    let mut sp = s_spec.clone();
    sp.prescreen = Some(swap::Prescreen { rings: 2, keep: 4 });
    let s4 = SwapSearch::new(&p2, &env(dir2), &c, sp).unwrap();
    let e = with_cb(&|| s4.run_to(Some(&f), true, None)).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .contains("rerun only the second stage"),
        "{e}"
    );
    std::fs::remove_file(&f).unwrap();
    screen.store(0, Relaxed);
    let r4 = with_cb(&|| s4.run_to(Some(&f), true, None)).unwrap();
    assert_eq!(r4.len(), 4);
    assert_eq!(screen.load(Relaxed), 0, "一段目は回さない");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn beam_search_finds_the_best_with_fewer_evaluations() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.flip = true;
    let mut b = slot("B");
    b.flip = true;
    let full =
        SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a.clone(), b.clone()])).unwrap();
    let rf = vals(full.run(None));
    let mut sp = spec(vec![a.clone(), b.clone()]);
    sp.beam = Some(swap::Beam {
        width: 2,
        passes: 2,
    });
    let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp).unwrap();
    assert!(s.uses_beam());
    let (r, evaluated, stopped, why) = s.beam_run(None);
    assert!(why.is_none());
    assert!(!stopped);
    let n = full.count();
    assert!(evaluated < n, "{evaluated} {n}");
    let r = vals(r);
    assert!(!r.is_empty() && r.len() < n);
    // 各組の結果は総当たりのその組の結果と同じ。最良も同じ（この例では）
    for x in &r {
        assert_eq!(x, rf.iter().find(|y| y["i"] == x["i"]).unwrap());
    }
    assert_eq!(r[0], rf[0]);
    // スレッド数によらない。run・run_to もビーム探索
    let (r1, e1, _, _) = s.beam_run(Some(1));
    assert_eq!(vals(r1), r);
    assert_eq!(e1, evaluated);
    assert_eq!(vals(s.run(None)), r);
    let tmp = std::env::temp_dir().join(format!("lb-swap-beam-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("r.jsonl");
    assert_eq!(s.run_to(Some(&f), true, None).map(vals).unwrap(), r);
    assert_eq!(s.run_to(Some(&f), true, None).map(vals).unwrap(), r);
    let _ = std::fs::remove_dir_all(&tmp);
    // 最初の所でどの候補も評価できなければ、結果は空で理由を返す（run_to は誤り）
    let mut sp = spec(vec![a.clone(), b.clone()]);
    sp.vars = vec!["nosuch.t".into()];
    sp.beam = Some(swap::Beam {
        width: 2,
        passes: 2,
    });
    let s5 = SwapSearch::new(&p, &env(dir.clone()), &c, sp).unwrap();
    let (r5, _, _, why) = s5.beam_run(None);
    assert!(r5.is_empty());
    let why = why.unwrap();
    assert!(why.contains("no candidate of place A"), "{why}");
    assert_eq!(String::from(s5.run_to(None, true, None).unwrap_err()), why);
    // ふるいとは同時に使えない・幅 0 は誤り
    let mut sp = spec(vec![a.clone(), b.clone()]);
    sp.beam = Some(swap::Beam {
        width: 2,
        passes: 2,
    });
    sp.prescreen = Some(swap::Prescreen { rings: 2, keep: 3 });
    assert!(SwapSearch::new(&p, &env(dir.clone()), &c, sp).is_err());
    let mut sp = spec(vec![a, b]);
    sp.beam = Some(swap::Beam {
        width: 0,
        passes: 2,
    });
    assert!(SwapSearch::new(&p, &env(dir), &c, sp).is_err());
}

#[test]
fn efl_target() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    let mut sp = spec(vec![a]);
    sp.vars = vec!["gap.t=0.5:40".into(), "bfl.t=1:200".into()];
    sp.efl = Some(40.0);
    sp.iters = 40;
    let s = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    let r = vals(s.run(None));
    let best = &r[0];
    let efl = best["efl"].as_f64().unwrap();
    assert!((efl - 40.0).abs() < 0.05, "{best}");
    // 像だけの評価関数も出す（目標がなければ merit と同じ）
    assert!(best["image_merit"].as_f64().unwrap() > 0.0);
    let s0 = SwapSearch::new(
        &p,
        &env(root().join("examples/projects")),
        &c,
        spec(vec![slot("A")]),
    )
    .unwrap();
    let x = s0.eval(0).unwrap().to_value();
    assert_eq!(x["image_merit"], x["merit"]);
}

#[test]
fn run_to_file_and_resume() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    let s = SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a])).unwrap();
    let mem = vals(s.run(None));
    let tmp = std::env::temp_dir().join(format!("lb-swap-run-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("r.jsonl");
    let _ = std::fs::remove_file(&f);
    let r = s.run_to(Some(&f), true, None).map(vals).unwrap();
    assert_eq!(r, mem);
    // 最後の行を途中で切り、1 行消して再開すると、残りだけ回して同じ結果
    let txt = std::fs::read_to_string(&f).unwrap();
    let lines: Vec<&str> = txt.lines().collect();
    assert_eq!(lines.len(), 1 + s.count());
    let keep = lines[..lines.len() - 1].join("\n") + "\n" + &lines[lines.len() - 1][..10];
    std::fs::write(&f, keep).unwrap();
    let ran = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let r2c = ran.clone();
    let cb: par::ProgressFn = std::sync::Arc::new(move |e| {
        if let par::Event::Count(pr) = e {
            r2c.fetch_max(pr.ran, std::sync::atomic::Ordering::Relaxed);
        }
    });
    let r2 = par::with_progress(Some(cb), || s.run_to(Some(&f), true, Some(1)))
        .map(vals)
        .unwrap();
    assert_eq!(r2, mem);
    assert_eq!(ran.load(std::sync::atomic::Ordering::Relaxed), 1);
    // 設定が違えば頭が違い、再開できない（resume false なら書き直す）
    let mut b = slot("A");
    b.filter.efl = [Some(40.0), None];
    let mut sp = spec(vec![b]);
    sp.iters = 5;
    let s3 = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    assert!(s3.run_to(Some(&f), true, None).is_err());
    let r3 = s3.run_to(Some(&f), false, None).map(vals).unwrap();
    assert_eq!(r3.len(), s3.count());
}

#[test]
fn var_object_form_matches_short_form() {
    use lensbench_design::swap::VarSpec;
    let a = SwapSpec::from_json(
        r#"{"slots": [], "vars": ["gap.t=0.5:20", "bfl.t=:200", "x.t"], "state_vars": [{"name": "G2.shift", "min": -10}]}"#,
    )
    .unwrap();
    let b = SwapSpec::from_json(
        r#"{"slots": [], "vars": [{"name": "gap.t", "min": 0.5, "max": 20}, {"name": "bfl.t", "max": 200}, {"name": "x.t"}], "state_vars": ["G2.shift=-10:"]}"#,
    )
    .unwrap();
    for (x, y) in a
        .vars
        .iter()
        .zip(&b.vars)
        .chain(a.state_vars.iter().zip(&b.state_vars))
    {
        assert_eq!(x.parts().unwrap(), y.parts().unwrap());
    }
    // 短い形はそのまま文字で書き戻す（結果のファイルの頭が前と同じ）
    assert_eq!(serde_json::to_value(&a.vars).unwrap()[0], "gap.t=0.5:20");
    assert_eq!(VarSpec::from("d1.t").name(), "d1.t");
    assert!(SwapSpec::from_json(r#"{"slots": [], "vars": [{"min": 1}]}"#).is_err());
    assert!(SwapSpec::from_json(r#"{"slots": [], "vars": [{"name": "x.t", "mn": 1}]}"#).is_err());
}

#[test]
fn errors() {
    let (p, dir) = project();
    let c = cat();
    let e = env(dir);
    // 無いブロック・玉でないブロック・候補なし・同じ所 2 回・多すぎる
    assert!(SwapSearch::new(&p, &e, &c, spec(vec![slot("X")])).is_err());
    assert!(SwapSearch::new(&p, &e, &c, spec(vec![slot("gap")])).is_err());
    let mut a = slot("A");
    a.filter.efl = [Some(1e4), None];
    assert!(SwapSearch::new(&p, &e, &c, spec(vec![a])).is_err());
    assert!(SwapSearch::new(&p, &e, &c, spec(vec![slot("A"), slot("A")])).is_err());
    // rings・iters・max_count の 0 は始める前に止める（スキーマの x-min は注記だけ）
    for f in [
        (|s: &mut SwapSpec| s.rings = 0) as fn(&mut SwapSpec),
        |s| s.iters = 0,
        |s| s.max_count = 0,
    ] {
        let mut sp = spec(vec![slot("A")]);
        f(&mut sp);
        let e = String::from(SwapSearch::new(&p, &e, &c, sp).err().expect("0 is refused"));
        assert!(e.contains("must be 1 or more"), "{e}");
    }
    let mut sp = spec(vec![slot("A"), slot("B")]);
    sp.max_count = 10;
    let e2 = SwapSearch::new(&p, &e, &c, sp).err().expect("too many");
    assert!(e2.to_string().contains("raise Max sets"), "{e2}");
    assert!(SwapSpec::from_json(r#"{"slots": [], "unknown": 1}"#).is_err());
    // 変数の誤りは組の結果の error に
    let mut sp = spec(vec![slot("A")]);
    sp.vars = vec!["nothere.t".into()];
    let s = SwapSearch::new(&p, &e, &c, sp).unwrap();
    let r = s.eval(0).unwrap().to_value();
    assert!(r["error"].as_str().is_some(), "{r}");
}

/// 評価関数に足す項（片側の条件 min・max）と出発点
#[test]
fn terms_with_bounds_and_starts() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.filter.efl = [Some(40.0), None];
    let base = {
        let mut sp = spec(vec![a.clone()]);
        sp.vars = vec!["gap.t=0.5:40".into(), "bfl.t=1:200".into()];
        sp.iters = 40;
        sp
    };
    let run = |sp: SwapSpec, i: usize| {
        let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp).unwrap();
        s.eval(i).unwrap().to_value()
    };
    let free = run(base.clone(), 0);
    let efl0 = free["efl"].as_f64().unwrap();
    // 満たしている片側の条件は効かない（同じ解）
    let mut sp = base.clone();
    sp.terms = vec![mt(
        serde_json::json!({"type": "paraxial", "q": "efl", "max": efl0 + 50.0, "weight": 1e4}),
    )];
    let r = run(sp, 0);
    assert!(
        (r["efl"].as_f64().unwrap() - efl0).abs() < 1e-6,
        "{r} {free}"
    );
    assert!(
        (r["image_merit"].as_f64().unwrap() - free["image_merit"].as_f64().unwrap()).abs() < 1e-9
    );
    // 破っている条件は境界まで押し戻す（目標の等号と違い、内側へは引かない）
    let mut sp = base.clone();
    sp.terms = vec![mt(
        serde_json::json!({"type": "paraxial", "q": "efl", "min": efl0 + 3.0, "weight": 1e6}),
    )];
    let r = run(sp, 0);
    let e = r["efl"].as_f64().unwrap();
    assert!(e > efl0 + 3.0 - 1e-3 && e < efl0 + 3.0 + 0.05, "{r}");
    // 出発点: すべてから最適化して最も小さい解。結果に番号
    let mut sp = base.clone();
    sp.starts = vec![
        [("gap.t".to_string(), 0.5)].into_iter().collect(),
        [("gap.t".to_string(), 30.0)].into_iter().collect(),
    ];
    let r = run(sp.clone(), 0);
    let m = r["merit"].as_f64().unwrap();
    assert!(r["start"].as_u64().unwrap() < 2, "{r}");
    for st in &sp.starts {
        let mut one = sp.clone();
        one.starts = vec![st.clone()];
        let ri = run(one, 0);
        assert!(m <= ri["merit"].as_f64().unwrap() + 1e-12, "{r} {ri}");
    }
    // vars にない変数の出発点はエラー
    let mut bad = base.clone();
    bad.starts = vec![[("nope.t".to_string(), 1.0)].into_iter().collect()];
    assert!(run(bad, 0)["error"].as_str().unwrap().contains("nope.t"));
    // 目標のない項に min は書けない
    let _ = base;
    let e = lensbench_design::merit_term::MeritTerm::from_value(
        &serde_json::json!({"type": "spot", "min": 0.1}),
    )
    .unwrap_err();
    assert!(e.contains("can't use min or max"), "{e}");
}

/// 状態をまたいだ探索: 状態ごとの変数と、状態ごとの結果
#[test]
fn states_with_per_state_vars() {
    let path = root().join("examples/projects/P17_zoom_three_groups.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let dir = path.parent().unwrap().to_path_buf();
    let c = cat();
    let mut g1 = slot("G1");
    g1.filter.efl = [Some(30.0), Some(200.0)];
    let mut sp = spec(vec![g1]);
    sp.vars = vec![];
    sp.states = vec!["wide".into(), "tele".into()];
    sp.state_vars = vec!["G2.shift=-10:30".into(), "G3.shift=-10:30".into()];
    sp.iters = 20;
    let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp.clone()).unwrap();
    assert!(s.count() > 0);
    let r = s.eval(0).unwrap().to_value();
    assert!(r.get("error").is_none(), "{r}");
    let vars = r["vars"].as_array().unwrap();
    assert_eq!(vars.len(), 4, "{r}");
    assert_eq!(vars[0]["state"], "wide");
    assert_eq!(vars[2]["state"], "tele");
    let st = r["states"].as_array().unwrap();
    assert_eq!(st.len(), 2);
    // 全体の像の評価関数は状態ごとの値から（項の重みが同じなら二乗平均）
    let m: Vec<f64> = st
        .iter()
        .map(|x| x["image_merit"].as_f64().unwrap())
        .collect();
    let all = r["image_merit"].as_f64().unwrap();
    assert!(
        (all - ((m[0] * m[0] + m[1] * m[1]) / 2.0).sqrt()).abs() < 1e-9 * all.max(1.0),
        "{r}"
    );
    // state と states は同時に使えない、state_vars だけも不可
    let mut bad = sp.clone();
    bad.state = Some("wide".into());
    assert!(SwapSearch::new(&p, &env(dir.clone()), &c, bad).is_err());
    let mut bad = sp;
    bad.states.clear();
    assert!(SwapSearch::new(&p, &env(dir), &c, bad).is_err());
}

/// 後ろの玉を外して空気が合わさる状態では、共通の変数の間隔の中身が違うので断る（面の番号は同じ）
#[test]
fn a_common_air_merged_in_one_state_is_refused() {
    let (p, dir) = project();
    let mut v = serde_json::to_value(&p).unwrap();
    v["states"] =
        json!([{"name": "both"}, {"name": "front", "set": {"B": {"on": false, "off": "air"}}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let c = cat();
    let run = |vars: &[&str], state_vars: &[&str]| {
        let mut sp = spec(vec![slot("A")]);
        sp.vars = vars.iter().map(|x| (*x).into()).collect();
        sp.state_vars = state_vars.iter().map(|x| (*x).into()).collect();
        sp.states = vec!["both".into(), "front".into()];
        let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp).map_err(|e| e.to_string())?;
        s.problem(0).map(|_| ()).map_err(|e| e.to_string())
    };
    let e = run(&["gap.t=0.5:20"], &[]).unwrap_err();
    assert!(e.contains("another surface or gap in state front"), "{e}");
    run(&[], &["gap.t=0.5:20"]).unwrap();
}

/// 有効径の条件: 差し替えた玉の面で瞳の縁の光線が半径の内側
#[test]
fn clear_aperture_terms_keep_rays_inside() {
    let (p, dir) = project();
    let c = cat();
    let mut sp = spec(vec![slot("A")]);
    sp.clear_aperture = true;
    let s = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    for i in 0..s.count() {
        let r = s.eval(i).unwrap().to_value();
        if r.get("error").is_some() {
            continue;
        }
        let (sys, pr) = s.problem(i).unwrap();
        // 有効径の項が足されている（視野 3 × 面 × 4 本）
        assert!(pr.terms.len() > 3, "{}", pr.terms.len());
        let u = sys.units.iter().find(|u| u.name == "A").unwrap();
        let x: Vec<f64> = r["vars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["x"].as_f64().unwrap())
            .collect();
        let fin = pr.systems(&x).unwrap().remove(0);
        for j in u.spans[0][0]..=u.spans[0][1] {
            let semi = fin.surfaces[j].semi;
            for f in 0..fin.fields.len() {
                let t = fin
                    .try_trace(
                        lensbench_core::FieldSel::Index(f),
                        &[0.0, 0.0],
                        &[1.0, -1.0],
                        None,
                        Some(j),
                        false,
                    )
                    .unwrap();
                for ray in &t.rays {
                    if ray.status.is_ok() {
                        assert!(
                            ray.xyz[1].abs() <= semi * (1.0 + 1e-3),
                            "面 {j} 視野 {f}: {} > {semi}",
                            ray.xyz[1]
                        );
                    }
                }
            }
        }
    }
}

/// 有効径の条件と焦点距離の目標は罰金で、値を薄めない: 有効径の条件を満たす組の値と順位は、条件のあるなしで変わらない
#[test]
fn satisfied_conditions_do_not_change_the_merit() {
    let (p, dir) = project();
    let c = cat();
    let run = |clear: bool, efl: Option<f64>| {
        let mut sp = spec(vec![slot("A")]);
        sp.clear_aperture = clear;
        sp.efl = efl;
        let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp).unwrap();
        let n = |i| {
            let (sys, _) = s.problem(i).unwrap();
            let u = sys.units.iter().find(|u| u.name == "A").unwrap();
            u.spans[0][1] - u.spans[0][0] + 1
        };
        let all = (0..s.count()).map(|i| (n(i), s.eval(i).unwrap().fit.unwrap()));
        all.collect::<Vec<_>>()
    };
    let (off, on) = (run(false, None), run(true, None));
    let mut faces = Vec::new();
    for ((n, a), (_, b)) in off.iter().zip(&on) {
        // 条件を破っていれば、値は像だけの値より大きくなる（小さくはならない）
        assert!(b.merit >= b.image_merit, "{b:?}");
        if b.merit == b.image_merit {
            let (a, b) = (a.merit.unwrap(), b.merit.unwrap());
            assert!((a - b).abs() <= 1e-9 * a, "{n}: {a} {b}");
            faces.push(*n);
        }
    }
    faces.sort_unstable();
    faces.dedup();
    assert!(faces.len() > 1, "面の数の違う玉がない: {faces:?}");
    // 焦点距離の目標も分母に入らない
    for (_, f) in run(true, Some(off[0].1.efl.unwrap())) {
        assert!(f.merit >= f.image_merit, "{f:?}");
    }
}

/// 有効径の条件は、半直径を固定したカタログの玉（浮動開口でける）でも評価できる（けられた光線も面までの位置は出る）
#[test]
fn clear_aperture_with_fixed_semi_diameters() {
    let tmp = std::env::temp_dir().join(format!("lensbench-swap-fixed-{}", std::process::id()));
    let dir = tmp.join("LB");
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(root().join("examples/lenses/LB"))
        .unwrap()
        .flatten()
    {
        let txt = lensbench_core::glass::read_text(&e.path()).unwrap();
        // DIAM 値 0 … → DIAM 値 1 …（固定）
        let fixed: Vec<String> = txt
            .lines()
            .map(|l| {
                let t: Vec<&str> = l.split_whitespace().collect();
                if t.first() == Some(&"DIAM")
                    && t.get(1).is_some_and(|v| *v != "0")
                    && t.get(2) == Some(&"0")
                {
                    format!("  DIAM {} 1 0 0 1 \"\"", t[1])
                } else {
                    l.to_string()
                }
            })
            .collect();
        std::fs::write(dir.join(e.file_name()), fixed.join("\r\n")).unwrap();
    }
    let c = LensCatalog::load(std::slice::from_ref(&dir), &[&ZmxFileSource]).unwrap();
    let (p, pdir) = project();
    let mut sp = spec(vec![slot("A")]);
    sp.clear_aperture = true;
    let s = SwapSearch::new(&p, &env(pdir), &c, sp).unwrap();
    let mut ok = 0;
    for i in 0..s.count() {
        let r = s.eval(i).unwrap().to_value();
        if r.get("error").is_none() {
            ok += 1;
            let (sys, pr) = s.problem(i).unwrap();
            let x: Vec<f64> = r["vars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["x"].as_f64().unwrap())
                .collect();
            let fin = pr.systems(&x).unwrap().remove(0);
            let u = sys.units.iter().find(|u| u.name == "A").unwrap();
            for j in u.spans[0][0]..=u.spans[0][1] {
                // 半直径を固定した面は浮動開口
                assert!(matches!(
                    fin.surfaces[j].ap,
                    lensbench_core::surface::Aperture::Floating { .. }
                ));
                let semi = fin.surfaces[j].semi;
                for f in 0..fin.fields.len() {
                    let t = fin
                        .try_trace(
                            lensbench_core::FieldSel::Index(f),
                            &[0.0, 0.0],
                            &[1.0, -1.0],
                            None,
                            Some(j),
                            false,
                        )
                        .unwrap();
                    for ray in &t.rays {
                        if ray.status.is_ok() {
                            assert!(
                                ray.xyz[1].abs() <= semi * (1.0 + 1e-3),
                                "面 {j}: {} > {semi}",
                                ray.xyz[1]
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(ok > 0);
    std::fs::remove_dir_all(&tmp).ok();
}

/// 結果を JSON の値に（試験は鍵で見る）
fn vals(v: Vec<lensbench_design::swap::SwapResult>) -> Vec<serde_json::Value> {
    v.iter().map(|x| x.to_value()).collect()
}

/// 同じ形の候補（型番違いの同じ玉）は 1 回だけ最適化し、結果を使い回す。結果はまとめないときと同じ
#[test]
fn same_shaped_candidates_share_one_fit() {
    let tmp = std::env::temp_dir().join(format!("lb-swap-same-{}", std::process::id()));
    let dir = tmp.join("LB");
    std::fs::create_dir_all(&dir).unwrap();
    let src = root().join("examples/lenses/LB");
    for (from, to) in [
        ("PCX-100", "PCX-100"),
        ("PCX-100", "PCX-100B"),
        ("BCX-50", "BCX-50"),
        ("ACH-45", "ACH-45"),
    ] {
        std::fs::copy(
            src.join(format!("{from}.zmx")),
            dir.join(format!("{to}.zmx")),
        )
        .unwrap();
    }
    let c = LensCatalog::load(std::slice::from_ref(&dir), &[&ZmxFileSource]).unwrap();
    let (p, pdir) = project();
    let mut sl = slot("A");
    sl.flip = true;
    sl.parts = ["PCX-100", "PCX-100B", "BCX-50", "ACH-45"]
        .iter()
        .map(|q| PartRef {
            vendor: "LB".into(),
            part: q.to_string(),
        })
        .collect();
    let s = SwapSearch::new(&p, &env(pdir.clone()), &c, spec(vec![sl.clone()])).unwrap();
    assert_eq!(s.count(), 8);
    assert!(s.distinct_count() <= 6, "{}", s.distinct_count());
    let r = s.run(Some(2));
    // 結果を覚えるのは仲間のいる代表の組だけ: PCX-100 と PCX-100B の向きごとの 2 つ（仲間のいない BCX-50・ACH-45 は覚えない）
    assert_eq!(s.cached_fit_count(), 2);
    let fit = |part: &str, rev: bool| {
        r.iter()
            .find(|x| x.lenses[0].part == part && x.lenses[0].reversed == rev)
            .map(|x| (x.fit.clone(), x.error.clone()))
            .unwrap()
    };
    let rev0 = s.picks[0][0].reversed;
    assert!(
        fit("PCX-100", rev0).0.is_some(),
        "{:?}",
        fit("PCX-100", rev0)
    );
    assert_eq!(fit("PCX-100", rev0), fit("PCX-100B", rev0));
    assert_eq!(fit("PCX-100", !rev0), fit("PCX-100B", !rev0));
    // 型番が 1 つずつなら、まとめずに解いた結果と同じ
    for part in ["PCX-100B", "BCX-50"] {
        let mut one = sl.clone();
        one.parts.retain(|q| q.part == part);
        let s1 = SwapSearch::new(&p, &env(pdir.clone()), &c, spec(vec![one])).unwrap();
        for x in s1.run(Some(1)) {
            assert_eq!((x.fit, x.error), fit(part, x.lenses[0].reversed));
        }
    }
    std::fs::remove_dir_all(&tmp).ok();
}

/// 同じ形の候補が何本もある探索を、組より多い・少ないスレッドで回しても止まらず、逐次と同じ結果（同じ代表の組を、その組の
/// 最適化の並列を待つスレッドが拾うと、自分で自分を待って止まっていた）
#[test]
fn many_same_shaped_candidates_do_not_wait_for_themselves() {
    let tmp = std::env::temp_dir().join(format!("lb-swap-many-{}", std::process::id()));
    let dir = tmp.join("LB");
    std::fs::create_dir_all(&dir).unwrap();
    let src = root().join("examples/lenses/LB");
    // もう片方のブロックのレンズ
    std::fs::copy(src.join("ACH-45.zmx"), dir.join("ACH-45.zmx")).unwrap();
    let mut parts = Vec::new();
    for k in 0..12 {
        for from in ["PCX-100", "BCX-50"] {
            let part = format!("{from}-{k}");
            std::fs::copy(
                src.join(format!("{from}.zmx")),
                dir.join(format!("{part}.zmx")),
            )
            .unwrap();
            let vendor = "LB".into();
            parts.push(PartRef { vendor, part });
        }
    }
    let c = LensCatalog::load(std::slice::from_ref(&dir), &[&ZmxFileSource]).unwrap();
    // 波長が多く、光線も多いと、最適化の中が並列になる
    let (p, pdir) = project();
    let mut v = serde_json::to_value(&p).unwrap();
    v["wavelengths"] = (0..8)
        .map(|k| json!({ "um": 0.5 + 0.02 * f64::from(k) }))
        .collect();
    let p = Project::from_json(&v.to_string()).unwrap();
    let mut sl = slot("A");
    sl.flip = true;
    sl.parts = parts;
    let run = |threads: usize| {
        let mut sp = spec(vec![sl.clone()]);
        (sp.rings, sp.iters) = (12, 4);
        let s = SwapSearch::new(&p, &env(pdir.clone()), &c, sp).unwrap();
        assert!(s.distinct_count() <= 4 && s.count() == 48);
        vals(s.run(Some(threads)))
    };
    let one = run(1);
    assert!(one.iter().all(|v| v["error"].is_null()), "{}", one[0]);
    // 別のスレッドで回し、止まったら試験を落とす
    for threads in (0..40).map(|k| [4, 8][k % 2]) {
        let v = std::thread::scope(|sc| {
            let (tx, rx) = std::sync::mpsc::channel();
            let run = &run;
            sc.spawn(move || _ = tx.send(run(threads)));
            let v = rx.recv_timeout(std::time::Duration::from_secs(120));
            if v.is_err() {
                eprintln!("the search with {threads} threads doesn't end");
                std::process::exit(1);
            }
            v.unwrap()
        });
        assert_eq!(v, one, "{threads}");
    }
    std::fs::remove_dir_all(&tmp).ok();
}

/// 近軸の前ふるい: 変数の範囲の角で焦点距離が目標に届かない組は最適化せずに誤り、届く組の結果は前ふるいなしと同じ
#[test]
fn paraxial_prescreen_drops_unreachable_combinations() {
    let (p, dir) = project();
    let c = cat();
    let mk = |px: bool| {
        let mut sp = spec(vec![slot("A")]);
        sp.vars = vec!["gap.t=5:10".into(), "bfl.t=1:200".into()];
        sp.efl = Some(32.0);
        sp.iters = 20;
        if px {
            sp.paraxial = Some(lensbench_design::swap::Paraxial { efl_tol: Some(2.0) });
        }
        SwapSearch::new(&p, &env(dir.clone()), &c, sp).unwrap()
    };
    let (s0, s1) = (mk(false), mk(true));
    let n = s0.count();
    let (mut dropped, mut kept) = (0, 0);
    for i in 0..n {
        let (a, b) = (
            s0.eval(i).unwrap().to_value(),
            s1.eval(i).unwrap().to_value(),
        );
        match b["error"].as_str() {
            Some(e) => {
                assert!(e.contains("paraxial"), "{e}");
                dropped += 1;
                // 落ちた組は前ふるいなしでも目標から外れている
                let efl = a["efl"].as_f64().unwrap();
                assert!((efl - 32.0).abs() >= 2.0, "{a}");
            }
            None => {
                kept += 1;
                assert_eq!(a, b);
            }
        }
    }
    assert!(dropped > 0 && kept > 0, "dropped {dropped} kept {kept}");
}

#[test]
fn paraxial_prescreen_errors() {
    let (p, dir) = project();
    let c = cat();
    let e = env(dir);
    let px = Some(lensbench_design::swap::Paraxial { efl_tol: None });
    // efl の目標が要る
    let mut sp = spec(vec![slot("A")]);
    sp.vars = vec!["gap.t=0.5:40".into()];
    sp.paraxial = px.clone();
    assert!(SwapSearch::new(&p, &e, &c, sp.clone()).is_err());
    // 範囲のない変数・厚さでない変数
    sp.efl = Some(40.0);
    assert!(SwapSearch::new(&p, &e, &c, sp.clone()).is_ok());
    sp.vars = vec!["gap.t".into()];
    assert!(SwapSearch::new(&p, &e, &c, sp.clone()).is_err());
    sp.vars = vec!["A.c1=-0.1:0.1".into()];
    assert!(SwapSearch::new(&p, &e, &c, sp.clone()).is_err());
    // 負の許し
    sp.vars = vec!["gap.t=0.5:40".into()];
    sp.paraxial = Some(lensbench_design::swap::Paraxial {
        efl_tol: Some(-1.0),
    });
    assert!(SwapSearch::new(&p, &e, &c, sp).is_err());
    assert!(SwapSpec::from_json(r#"{"slots": [], "paraxial": {"tol": 1}}"#).is_err());
}

#[test]
fn hammer_search_finds_the_best_and_is_reproducible() {
    let (p, dir) = project();
    let c = cat();
    let mut a = slot("A");
    a.flip = true;
    let mut b = slot("B");
    b.flip = true;
    let full =
        SwapSearch::new(&p, &env(dir.clone()), &c, spec(vec![a.clone(), b.clone()])).unwrap();
    let rf = vals(full.run(None));
    let n = full.count();
    let mut sp = spec(vec![a.clone(), b.clone()]);
    sp.hammer = Some(swap::SwapHammer {
        rounds: 4,
        batch: 4,
        seed: 6,
        ..Default::default()
    });
    let s = SwapSearch::new(&p, &env(dir.clone()), &c, sp.clone()).unwrap();
    assert!(s.uses_beam() && s.uses_hammer());
    let (r, run, stopped, why) = s.hammer_run(None);
    assert!(why.is_none(), "{why:?}");
    assert!(!stopped);
    assert_eq!(run.end, "rounds");
    assert_eq!(run.rounds, 4);
    assert_eq!(run.tried, 1 + 4 * 4);
    assert!(run.evaluated <= run.tried && run.evaluated == r.len());
    assert!(run.history.windows(2).all(|w| w[1] <= w[0]));
    let r = vals(r);
    // 各組の結果は総当たりのその組の結果と同じ。この例（種 6）では 100 組のうち 17 組の評価で総当たりの最良に届く
    // （種 1〜7 の 4 回り × 8 試しでは 7 つのうち 5 つが最良、残りは 2 位と 8 位）
    for x in &r {
        assert_eq!(x, rf.iter().find(|y| y["i"] == x["i"]).unwrap());
    }
    assert_eq!(r[0], rf[0], "evaluated {} of {n}", run.evaluated);
    // スレッド数によらない。beam_run・run・run_to も Hammer
    let (r1, run1, _, _) = s.hammer_run(Some(1));
    assert_eq!(vals(r1), r);
    assert_eq!(
        run1,
        SwapHammerRunCmp::from(&run).with_elapsed(run1.elapsed)
    );
    assert_eq!(vals(s.beam_run(Some(2)).0), r);
    assert_eq!(vals(s.run(None)), r);
    let tmp = std::env::temp_dir().join(format!("lb-swap-hammer-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("r.jsonl");
    assert_eq!(s.run_to(Some(&f), true, None).map(vals).unwrap(), r);
    let _ = std::fs::remove_dir_all(&tmp);
    // 時間の上限（回りの上限なし）: 回りの終わりで止まる
    let mut sp2 = sp.clone();
    sp2.hammer = Some(swap::SwapHammer {
        rounds: 0,
        seconds: 1e-9,
        ..Default::default()
    });
    let s2 = SwapSearch::new(&p, &env(dir.clone()), &c, sp2).unwrap();
    let (r2, run2, stopped2, _) = s2.hammer_run(None);
    assert_eq!(
        (run2.end.as_str(), run2.rounds, r2.len(), stopped2),
        ("time", 0, 1, false)
    );
    // 止める: 中断の印を立てて回すと、評価したところまでで止まる
    let t = par::CancelToken::new();
    t.cancel();
    let (_, run3, stopped3, _) = par::with_cancel(Some(&t), || s.hammer_run(None));
    assert!(stopped3);
    assert_eq!(run3.end, "cancelled");
    // ビーム探索・ふるいとは同時に使えない、batch 0 は誤り
    let mut sp4 = sp.clone();
    sp4.beam = Some(swap::Beam {
        width: 2,
        passes: 2,
    });
    assert!(SwapSearch::new(&p, &env(dir.clone()), &c, sp4).is_err());
    let mut sp5 = sp.clone();
    sp5.prescreen = Some(swap::Prescreen { rings: 2, keep: 3 });
    assert!(SwapSearch::new(&p, &env(dir.clone()), &c, sp5).is_err());
    let mut sp6 = sp.clone();
    sp6.hammer.as_mut().unwrap().batch = 0;
    assert!(SwapSearch::new(&p, &env(dir), &c, sp6).is_err());
    // 回りも時間も上限なし（中断まで）は、止める手段の無い呼び手（CLI・Python）だけが断る
    let mut sp7 = sp;
    sp7.check_stops().unwrap();
    let h = sp7.hammer.as_mut().unwrap();
    (h.rounds, h.seconds) = (0, 0.0);
    assert!(sp7
        .check_stops()
        .unwrap_err()
        .to_string()
        .contains("never stop"));
    sp7.hammer.as_mut().unwrap().seconds = 5.0;
    sp7.check_stops().unwrap();
}

/// 経過の時間を除いて Hammer の記録を比べる
struct SwapHammerRunCmp(swap::SwapHammerRun);

impl SwapHammerRunCmp {
    fn from(r: &swap::SwapHammerRun) -> Self {
        SwapHammerRunCmp(r.clone())
    }
    fn with_elapsed(mut self, e: f64) -> swap::SwapHammerRun {
        self.0.elapsed = e;
        self.0
    }
}

/// 項の JSON を読む（試験用）
fn mt(v: serde_json::Value) -> lensbench_design::merit_term::MeritTerm {
    lensbench_design::merit_term::MeritTerm::from_value(&v).unwrap()
}

/// 途中で止めた組は、最適化しきっていない解を結果にしない・覚えない（続きから回すと、止めずに回したときと同じ結果）
#[test]
fn a_cancelled_combination_leaves_no_result() {
    let (p, dir) = project();
    let c = cat();
    let mut sp = spec(vec![slot("A")]);
    sp.vars = vec!["gap.t=0.5:40".into(), "bfl.t=1:200".into()];
    sp.efl = Some(40.0);
    sp.iters = 40;
    let s = SwapSearch::new(&p, &env(dir), &c, sp).unwrap();
    let t = par::CancelToken::new();
    t.cancel();
    assert!(par::with_cancel(Some(&t), || s.eval(0)).is_none());
    let tmp = std::env::temp_dir().join(format!("lb-swap-cancel-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let f = tmp.join("r.jsonl");
    let _ = par::with_cancel(Some(&t), || s.run_to(Some(&f), false, None));
    let done = std::fs::read_to_string(&f).unwrap_or_default();
    // 頭の行だけで、組の行は無い
    assert!(done.lines().count() <= 1, "{done}");
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(s.eval(0).unwrap().to_value()["merit"].is_number());
}

/// 面の値を変えた玉を差し替えると、候補は市販の形のまま比べる（変えていない玉の所と同じ順位・同じ値）。書き出しにも
/// 前の玉の上書きは残らない。前面の絞りは残る
#[test]
fn an_edited_lens_does_not_shape_the_candidates() {
    let (p, dir) = project();
    let c = cat();
    let mut v = serde_json::to_value(&p).unwrap();
    let at = |v: &serde_json::Value, id: &str| {
        let bs = v["blocks"].as_array().unwrap();
        bs.iter().position(|b| b["id"] == id).unwrap()
    };
    let k = at(&v, "A");
    v["blocks"][k]["surface_edits"] = json!([{"surface": 0, "set": {"radius": 37.0}}]);
    v["blocks"][k]["surface_ops"] =
        json!([{"op": "add_solve", "surface": 1, "kind": "marginal_height", "value": 0}]);
    let edited = Project::from_json(&v.to_string()).unwrap();
    let run = |p: &Project, sp: SwapSpec| {
        let e = env(dir.clone());
        let s = SwapSearch::new(p, &e, &c, sp).unwrap();
        let mut rows = s.run(None);
        swap::sort_results(&mut rows);
        let (best, _) = s.fitted_project(&rows[0]).unwrap();
        (rows, serde_json::to_value(&best.blocks).unwrap())
    };
    let want = run(&p, spec(vec![slot("A")]));
    assert!(want.0.len() > 1 && want.0[0].fit.is_some());
    let got = run(&edited, spec(vec![slot("A")]));
    assert_eq!(got.0, want.0);
    assert_eq!(got.1, want.1);
    assert!(got.1[k].get("surface_edits").is_none() && got.1[k].get("surface_ops").is_none());
    // 2 枚組にも置ける
    let mut pair = slot("A");
    pair.pair = Some(Default::default());
    let mut sp = spec(vec![pair]);
    sp.iters = 3;
    assert_eq!(run(&edited, sp.clone()).0, run(&p, sp).0);
}

/// 回す状態がレンズの中身（面の値・品・向き）を変えると、候補がその値で上書きされるので断る。回さない状態は構わない
#[test]
fn a_state_that_changes_the_lens_itself_is_refused() {
    let (p, dir) = project();
    let c = cat();
    let mut v = serde_json::to_value(&p).unwrap();
    v["states"] = json!([
        {"name": "base"},
        {"name": "bent", "set": {"A": {"surface_edits": [{"surface": 0, "set": {"radius": 37.0}}]}}},
        {"name": "turned", "set": {"A": {"reversed": true}}},
        {"name": "picked", "picks": [{"to": {"block": "A", "surface": 0, "field": "radius"}, "from": "bent"}]},
        {"name": "moved", "set": {"A": {"decenter": [0.1, 0.0]}}},
    ]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let new = |states: &[&str], state: Option<&str>| {
        let mut sp = spec(vec![slot("A")]);
        sp.states = states.iter().map(|x| x.to_string()).collect();
        sp.state = state.map(Into::into);
        let e = env(dir.clone());
        SwapSearch::new(&p, &e, &c, sp)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    for bad in ["bent", "turned", "picked"] {
        for r in [new(&["base", bad], None), new(&[], Some(bad))] {
            let e = r.unwrap_err();
            assert!(
                e.contains(&format!("state {bad} changes the lens itself")),
                "{e}"
            );
        }
    }
    new(&["base", "moved"], None).unwrap();
}

/// 物体面から最初の面までの長さ（`0.t`）を変数にした結果は、書き出すプロジェクトの物体距離に入り、回したときの系になる
#[test]
fn the_object_gap_is_written_to_the_object_distance() {
    let (mut p, dir) = project();
    p.object_distance = Some(300.0);
    let front = lensbench_project::rows::front(&p).unwrap();
    let c = cat();
    let e = env(dir);
    let mut sp = spec(vec![slot("A")]);
    sp.vars = vec!["0.t=100:500".into(), "gap.t=0.5:20".into()];
    let s = SwapSearch::new(&p, &e, &c, sp).unwrap();
    let r = s.eval(0).unwrap();
    let vars = &r.fit.as_ref().unwrap().vars;
    let x = vars[0].x.unwrap();
    assert!((x - 300.0 - front).abs() > 1e-6, "the gap did not move");
    let (q, notes) = s.fitted_project(&r).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert!((q.object_distance.unwrap() + front - x).abs() < 1e-9);
}

/// 奇数枚のミラーの後ろの空気も、範囲・出発点・結果を光の進む向きの長さで書く
#[test]
fn gaps_after_a_mirror_are_in_the_direction_of_light() {
    let (p, dir) = project();
    let c = cat();
    let with = |at: serde_json::Value| {
        let mut v = serde_json::to_value(&p).unwrap();
        let b = v["blocks"].as_array_mut().unwrap();
        let k = b.iter().position(|b| b["id"] == "A").unwrap();
        for (i, x) in at.as_array().unwrap().iter().enumerate() {
            b.insert(k + i, x.clone());
        }
        Project::from_json(&v.to_string()).unwrap()
    };
    let air = json!({"type": "air", "id": "front", "t": 40});
    let straight = with(json!([air]));
    let mirrored = with(json!([{"type": "mirror", "surface": {"semi": 30}, "fold": [45, 0]}, air]));
    let run = |p: &Project, vars: &[&str], starts: &[f64]| {
        let mut sp = spec(vec![slot("A")]);
        sp.vars = vars.iter().map(|v| (*v).into()).collect();
        sp.starts = (starts.iter())
            .map(|x| [("bfl.t".to_string(), *x)].into_iter().collect())
            .collect();
        let s = SwapSearch::new(p, &env(dir.clone()), &c, sp).unwrap();
        let r = s.eval(0).unwrap();
        let (q, notes) = s.fitted_project(&r).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let v = &r
            .fit
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", r.error))
            .vars[0];
        let q = serde_json::to_value(&q).unwrap();
        let written = (q["blocks"].as_array().unwrap().iter())
            .find(|b| b["id"] == "bfl")
            .map(|b| b["t"].as_f64().unwrap());
        assert_eq!(written, v.own());
        v.own().unwrap()
    };
    // 折り曲げただけなので、最良の後ろの間隔は同じ
    let want = run(&straight, &["bfl.t=1:200"], &[]);
    assert!(want > 1.0 && want < 200.0, "{want}");
    for starts in [&[][..], &[20.0], &[60.0, 5.0]] {
        let x = run(&mirrored, &["bfl.t=1:200"], starts);
        assert!((x - want).abs() < 1e-3 * want, "{starts:?}: {x} {want}");
    }
    let hi = want / 2.0;
    let x = run(&mirrored, &[&format!("bfl.t=1:{hi}")], &[2.0]);
    assert!((x - hi).abs() < 1e-9, "{x} {hi}");
    // 発散する系では、下限を書かない間隔は 0 で止まる
    for p in [&straight, &mirrored] {
        let mut stopped = 0;
        let mut sp = spec(vec![slot("A"), slot("B")]);
        sp.vars = vec!["bfl.t".into()];
        let s = SwapSearch::new(p, &env(dir.clone()), &c, sp).unwrap();
        for i in 0..s.count() {
            let r = s.eval(i).unwrap();
            if let Some(f) = &r.fit {
                let x = f.vars[0].own().unwrap();
                assert!(x >= 0.0, "{r:?}");
                stopped += usize::from(x == 0.0);
            }
        }
        assert!(stopped > 0);
    }
}
