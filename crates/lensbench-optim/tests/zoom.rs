//! ズーム軌跡: 状態ごとに群の移動を解き、焦点距離の目標と像のピントを満たすか

use lensbench_analysis::sweep::RmsRef;
use lensbench_core::System;
use lensbench_optim::zoom::{self, ZoomSpec};
use lensbench_optim::{DefaultMerit, ParaxQ};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn states() -> Vec<System> {
    let path = root().join("examples/projects/P17_zoom_three_groups.json");
    let p = Project::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let env = Env {
        step_files: None,
        base: path.parent().unwrap().to_path_buf(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    ["wide", "mid", "tele"]
        .iter()
        .map(|n| {
            expand(
                &p,
                &env,
                &ExpandOpts {
                    state: Some(n),
                    ..Default::default()
                },
            )
            .map(|x| x.system)
            .unwrap()
        })
        .collect()
}

fn spec(s: &System, targets: Vec<Option<f64>>) -> ZoomSpec {
    let moving = vec![s.param("G2.shift").unwrap(), s.param("G3.shift").unwrap()];
    ZoomSpec::new(moving, targets)
}

/// 像の項だけの評価関数（視野の重みで平均した RMS スポット）
fn image_merit(s: &System) -> f64 {
    let mut q = lensbench_optim::Problem::single(s.clone());
    q.add_default(DefaultMerit::Spot, 3, RmsRef::Centroid);
    q.merit(&[]).unwrap()
}

fn track(s: &System) -> f64 {
    (1..s.image()).map(|j| s.surfaces[j].t).sum()
}

#[test]
fn group_shift_of_a_state_is_the_unit_value() {
    // 状態の群の移動は、展開した系の `G2.shift` の値になる（状態どうしで群の位置を比べられる）
    let cs = states();
    let g2 = cs[0].param("G2.shift").unwrap();
    let g3 = cs[0].param("G3.shift").unwrap();
    assert_eq!(cs[2].get_param(g2).unwrap(), 5.0);
    assert_eq!(cs[2].get_param(g3).unwrap(), 14.0);
    // 広角の系に望遠の値を入れると望遠の系と同じ
    let s = cs[0].with_params(&[(g2, 5.0), (g3, 14.0)]).unwrap();
    for j in 1..s.surfaces.len() {
        assert!(
            (s.surfaces[j].t - cs[2].surfaces[j].t).abs() < 1e-12,
            "面 {j}"
        );
    }
}

#[test]
fn states_reach_target_efl() {
    let cs = states();
    let targets = [95.0, 110.0, 130.0];
    let sp = spec(&cs[0], targets.iter().map(|&t| Some(t)).collect());
    let r = zoom::solve(&cs, &sp).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.states.len(), 3);
    assert_eq!(r.path.len(), 3);
    for (k, p) in r.states.iter().enumerate() {
        assert_eq!(p.state, Some(k));
        assert!(
            (p.value - targets[k]).abs() < sp.target_tol * targets[k],
            "状態 {k}: EFL {} 目標 {}",
            p.value,
            targets[k]
        );
        assert_eq!(r.systems[k].paraxial().efl, p.value);
        // 全長は変わらない（群の移動は前後の間隔の付け替え）
        assert!((track(&r.systems[k]) - track(&cs[k])).abs() < 1e-9);
        // 点の像の評価関数は解いた系のもの
        let m0 = image_merit(&r.systems[k]);
        assert!((m0 - p.merit).abs() <= 1e-12 * m0, "{m0} {}", p.merit);
        // 解: 少しずらした所から解き直しても同じ所に戻る
        let g = &sp.moving;
        let s2 = r.systems[k]
            .with_params(&[(g[0], p.x[0] + 0.3), (g[1], p.x[1] - 0.5)])
            .unwrap();
        let r2 = zoom::solve(
            std::slice::from_ref(&s2),
            &ZoomSpec {
                targets: vec![Some(targets[k])],
                ..sp.clone()
            },
        )
        .unwrap();
        for q in 0..2 {
            assert!(
                (r2.states[0].x[q] - p.x[q]).abs() < 1e-4,
                "状態 {k}: {:?} {:?}",
                r2.states[0].x,
                p.x
            );
        }
    }
    // 望遠ほど G2・G3 が後ろ（光の向き）
    for k in 0..2 {
        assert!(r.states[k + 1].x[0] > r.states[k].x[0]);
        assert!(r.states[k + 1].x[1] > r.states[k].x[1]);
    }
}

#[test]
fn path_between_states_is_continuous() {
    let cs = states();
    let mut sp = spec(&cs[0], vec![Some(95.0), Some(110.0), Some(130.0)]);
    sp.steps = 3;
    let r = zoom::solve(&cs, &sp).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.path.len(), 3 + 2 * 3);
    // 状態は path の 0・4・8 番目
    for (k, i) in [0, 4, 8].iter().enumerate() {
        assert_eq!(r.path[*i].state, Some(k));
        assert_eq!(r.path[*i].x, r.states[k].x);
    }
    for (i, p) in r.path.iter().enumerate() {
        assert!((p.pos - i as f64 * 0.25).abs() < 1e-12);
        let t = p.target.unwrap();
        assert!(
            (p.value - t).abs() < sp.target_tol * t,
            "{i}: {} {t}",
            p.value
        );
    }
    // 間の点の目標は状態の値の間に等比に並ぶ
    for (a, b) in [(0, 4), (4, 8)] {
        let ta = r.path[a].target.unwrap();
        let tb = r.path[b].target.unwrap();
        let ratio = (tb / ta).powf(0.25);
        for j in a + 1..=b {
            let t = (r.path[j].target.unwrap(), r.path[j - 1].target.unwrap());
            assert!((t.0 / t.1 - ratio).abs() < 1e-12, "{j}");
        }
    }
    // 群の位置は単調で滑らか（隣の差の比が 0.4〜2.5）
    for q in 0..2 {
        let d: Vec<f64> = r.path.windows(2).map(|w| w[1].x[q] - w[0].x[q]).collect();
        for e in d.windows(2) {
            assert!(
                e[0] > 0.0 && e[1] > 0.0 && (e[1] / e[0]) < 2.5 && (e[1] / e[0]) > 0.4,
                "群 {q}: {d:?}"
            );
        }
    }
}

#[test]
fn jump_to_another_solution_is_warned() {
    // 状態 wide（70 mm）からたどった解は、100 mm の手前で状態 mid の解とは別の解に居る（G3 が 10 mm を超えてとぶ）
    let cs = states();
    for steps in [2, 9, 19, 39] {
        let mut sp = spec(&cs[0], vec![Some(70.0), Some(100.0), Some(170.0)]);
        sp.steps = steps;
        let r = zoom::solve(&cs, &sp).unwrap();
        let (a, b) = (&r.path[steps], &r.path[steps + 1]);
        assert!((b.x[1] - a.x[1]).abs() > 10.0, "{:?} {:?}", a.x, b.x);
        assert_eq!(r.warnings.len(), 1, "{steps}: {:?}", r.warnings);
        assert!(
            r.warnings[0].starts_with("between states 1 and 2 at ")
                && r.warnings[0].contains("jumps to another solution"),
            "{:?}",
            r.warnings
        );
    }
    // 滑らかなカーブには出さない（点が少なくても、G2 の動きが小さくなる所でも）
    for t in [
        [95.0, 110.0, 130.0],
        [105.0, 130.0, 175.0],
        [140.0, 160.0, 175.0],
    ] {
        for steps in [1, 2, 3, 5, 19] {
            let mut sp = spec(&cs[0], t.map(Some).to_vec());
            sp.steps = steps;
            let r = zoom::solve(&cs, &sp).unwrap();
            assert!(r.warnings.is_empty(), "{t:?} {steps}: {:?}", r.warnings);
        }
    }
}

#[test]
fn state_without_target_and_errors() {
    let cs = states();
    // 目標のない状態は像の項だけで解き、間の点の目標にはその値を使う
    let mut sp = spec(&cs[0], vec![Some(95.0), None, Some(130.0)]);
    sp.steps = 1;
    let r = zoom::solve(&cs, &sp).unwrap();
    assert!(r.states[1].target.is_none());
    let v1 = r.states[1].value;
    let t = r.path[1].target.unwrap();
    assert!((t - (95.0 * v1).sqrt()).abs() < 1e-9 * t, "{t} {v1}");
    // 目標の数・範囲の数・重み 0・動かすものなしは誤り
    let mut sp = spec(&cs[0], vec![Some(95.0)]);
    assert!(zoom::solve(&cs, &sp).is_err());
    sp.targets = vec![None; 3];
    sp.bounds = vec![vec![(0.0, 1.0)]];
    assert!(zoom::solve(&cs, &sp).is_err());
    sp.bounds.clear();
    sp.target_weight = 0.0;
    assert!(zoom::solve(&cs, &sp).is_err());
    sp.target_weight = 10.0;
    sp.moving.clear();
    assert!(zoom::solve(&cs, &sp).is_err());
    // 無限遠物体の倍率は 0 なので目標 0.1 には届かない → 警告
    let mut sp = spec(&cs[0], vec![Some(0.1), None, None]);
    sp.q = ParaxQ::Pmag;
    sp.opts.max_iter = 3;
    let r = zoom::solve(&cs, &sp).unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("pmag")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn bounds_hold() {
    let cs = states();
    let mut sp = spec(&cs[0], vec![Some(95.0), Some(110.0), Some(130.0)]);
    sp.bounds = vec![vec![(-10.0, 3.0), (-10.0, 30.0)]; cs.len()];
    let r = zoom::solve(&cs, &sp).unwrap();
    // 望遠では G2 が上限に張り付き、残りの G3 で焦点距離を合わせる
    assert_eq!(r.states[2].x[0], 3.0);
    assert!((r.states[2].value - 130.0).abs() < sp.target_tol * 130.0);
    for p in &r.states {
        assert!(p.x[0] <= 3.0 && p.x[0] >= -10.0 && p.x[1] <= 30.0);
    }
}

/// 解けない状態があっても残りを続け、その点を failed として残す
#[test]
fn failed_point_does_not_stop_the_track() {
    use lensbench_core::param::{Kind, Param};
    use lensbench_optim::zoom::PointStop;
    let mut cs = states();
    // 中間の状態の 1 面の曲率半径を、その面での近軸のマージナル光線の高さの半分に: 瞳の縁の光線が面に当たらず、
    // 像の項が評価できない
    let y1 = cs[1].paraxial().marginal.0[1].abs();
    cs[1] = cs[1]
        .with_params(&[(Param::new(1, Kind::Curv), 1.0 / (0.5 * y1))])
        .unwrap();
    let mut sp = spec(&cs[0], vec![Some(95.0), Some(110.0), Some(130.0)]);
    sp.steps = 1;
    let r = zoom::solve(&cs, &sp).unwrap();
    assert!(matches!(r.states[1].stop, PointStop::Failed(_)));
    assert_eq!(r.states[1].stop.as_str(), "failed");
    assert!(r.states[1].value.is_nan() && r.states[1].merit.is_nan());
    // 解けなかった点は解き始めの値のまま
    let x0: Vec<f64> = sp
        .moving
        .iter()
        .map(|&p| cs[1].get_param(p).unwrap())
        .collect();
    assert_eq!(r.states[1].x, x0);
    for k in [0, 2] {
        assert!(matches!(r.states[k].stop, PointStop::Solved(_)), "{k}");
        let t = r.states[k].target.unwrap();
        assert!((r.states[k].value - t).abs() < 1e-6 * t);
    }
    assert_eq!(r.path.len(), 5);
    assert!(
        r.warnings.iter().any(|w| w.contains("state 2: not solved")),
        "{:?}",
        r.warnings
    );
    // 中断は全体を止める
    let tok = lensbench_core::par::CancelToken::new();
    tok.cancel();
    let e = lensbench_core::par::with_cancel(Some(&tok), || zoom::solve(&cs, &sp));
    assert!(matches!(e, Err(lensbench_core::Error::Cancelled)));
}

/// 拡大ラグランジュ法: 重みを上げずに目標に合わせる
#[test]
fn lagrange_reaches_targets() {
    use lensbench_optim::zoom::TargetMethod;
    let cs = states();
    let mut sp = spec(&cs[0], vec![Some(95.0), Some(110.0), Some(130.0)]);
    let pen = zoom::solve(&cs, &sp).unwrap();
    sp.method = TargetMethod::Lagrange;
    let lag = zoom::solve(&cs, &sp).unwrap();
    assert!(lag.warnings.is_empty(), "{:?}", lag.warnings);
    for (a, b) in pen.states.iter().zip(&lag.states) {
        let t = b.target.unwrap();
        assert!((b.value - t).abs() <= sp.target_tol * t, "{} {t}", b.value);
        // 同じ解に近い（像の評価関数の差は小さい）
        assert!(
            (a.merit - b.merit).abs() < 1e-3 * a.merit,
            "{} {}",
            a.merit,
            b.merit
        );
    }
}

/// 設定の誤り（範囲が逆など、問題の確かめを通らない）は failed の点でなく誤りで返す
#[test]
fn config_error_is_an_error_not_a_failed_point() {
    let cs = states();
    let mut sp = spec(&cs[0], vec![Some(95.0), Some(110.0), Some(130.0)]);
    sp.bounds = vec![vec![(5.0, 1.0), (f64::NEG_INFINITY, f64::INFINITY)]; cs.len()];
    let e = zoom::solve(&cs, &sp).unwrap_err();
    assert!(e.message().unwrap_or_default().contains("range"), "{e}");
}

/// 要素の間隔は、縁まで見て下限を割らない。下限に触れない点の解は変わらず、触れる点でも焦点距離は目標に合う
#[test]
fn the_gaps_between_the_elements_keep_a_limit() {
    let cs = states();
    let semi = |j: usize| cs.iter().map(|s| s.surfaces[j].semi).fold(0.0, f64::max);
    let sp = spec(&cs[0], vec![None; 3]);
    // 動く群の前後（最後は像面の前で、光軸の上だけ）
    let moved = sp.moving.iter().map(|&p| cs[0].with_params(&[(p, 1.0)]));
    let moved: Vec<System> = moved.collect::<Result<_, _>>().unwrap();
    let gaps = cs[0].changed_gaps(&moved);
    assert_eq!(gaps.len(), 3);
    let least = |p: &zoom::ZoomPoint| {
        let ch: Vec<_> = sp.moving.iter().copied().zip(p.x.iter().copied()).collect();
        let s = cs[0].with_params(&ch).unwrap();
        let own = gaps.iter().map(|&(a, b)| {
            let edge = if b == s.image() {
                0.0
            } else {
                semi(a).min(semi(b))
            };
            s.narrowest(a, b, edge)
        });
        own.fold(f64::MAX, f64::min)
    };
    use zoom::TargetMethod::{Lagrange, Penalty};
    // 初めの組は群の間隔、次の組は像面の前が下限に触れる
    for (targets, min) in [([95.0, 97.0, 99.0], 20.0), ([130.0, 150.0, 170.0], 8.0)] {
        for (merit, method) in [
            (DefaultMerit::Spot, Lagrange),
            (DefaultMerit::Spot, Penalty),
            (DefaultMerit::Wavefront, Lagrange),
        ] {
            let mut sp = spec(&cs[0], targets.iter().map(|t| Some(*t)).collect());
            (sp.merit, sp.method, sp.steps) = (merit, method, 3);
            let free = zoom::solve(&cs, &sp).unwrap();
            sp.min_gap = min;
            let held = zoom::solve(&cs, &sp).unwrap();
            let what = format!("{targets:?} {merit:?} {method:?}");
            assert!(held.warnings.is_empty(), "{what}: {:?}", held.warnings);
            let mut seen = [0, 0];
            for (a, b) in free.path.iter().zip(&held.path) {
                let (was, now) = (least(a), least(b));
                assert!(now > min - 1e-6, "{what} {}: {now}", b.pos);
                assert!((b.value / b.target.unwrap() - 1.0).abs() < 1e-7, "{b:?}");
                if was < min - 1e-3 {
                    seen[0] += 1;
                    assert!(now < min + 1e-5, "{what} {}: {now}", b.pos);
                    assert!(b.merit > a.merit, "{} {}", b.merit, a.merit);
                } else if was > min + 1e-3 {
                    seen[1] += 1;
                    for (x, y) in a.x.iter().zip(&b.x) {
                        assert!((x - y).abs() < 1e-3, "{what} {a:?} {b:?}");
                    }
                }
            }
            assert!(seen[0] >= 2 && seen[1] >= 2, "{what}: {seen:?}");
        }
    }
    // 範囲とぶつかって守れない所は知らせる
    let mut sp = spec(&cs[0], vec![None; 3]);
    sp.bounds = vec![vec![(-1.0, 1.0), (-1.0, 1.0)]; 3];
    (sp.min_gap, sp.steps) = (30.0, 1);
    let w = zoom::solve(&cs, &sp).unwrap().warnings.join("\n");
    assert!(w.contains("state 1: the gap after surface"), "{w}");
    assert!(
        w.contains("between states 1 and 2 at 0.500: the gap after"),
        "{w}"
    );
    sp.min_gap = -1.0;
    let e = zoom::solve(&cs, &sp).unwrap_err().to_string();
    assert!(e.contains("min_gap -1 (0 or more)"), "{e}");
}

/// 縁は、面ごとに一番大きい半直径を取ってから、前後の小さい方まで見る（`motion-check` と同じ）
#[test]
fn the_edge_of_a_gap_is_the_smaller_of_the_largest_sizes() {
    use lensbench_core::param::{Kind, Param};
    let s = &states()[0];
    let p = s.param("G3.shift").unwrap();
    let moved = [s.with_params(&[(p, 1.0)]).unwrap()];
    let (from, to) = s.changed_gaps(&moved)[0];
    let sized = |a: f64, b: f64| {
        let semi = |j: usize| Param::new(j, Kind::Semi);
        s.with_params(&[(semi(from), a), (semi(to), b)]).unwrap()
    };
    let wide = [sized(9.0, 3.0), sized(3.0, 9.0)];
    let hold = lensbench_optim::gap_hold::GapHold::new(&wide[0], &moved, &wide, 100.0);
    let (at, t) = hold.short(s, 0.0).unwrap();
    assert_eq!(at, from);
    assert!((t - s.narrowest(from, to, 9.0)).abs() < 1e-12, "{t}");
    assert!((t - s.narrowest(from, to, 3.0)).abs() > 1e-2, "{t}");
}
