//! 面の表の値の当て先が正しいか: 全部の行の値を変えて組み直す（光束の `turn` で折り返す系と、見本の全部）

use super::*;
use lensbench_project::{Beam, TurnFace};

/// 見本のプロジェクト f を開く
fn open_sample(f: &str) -> Harness<'static, App> {
    let r = root();
    let mut h = harness_quiet(Args {
        open: Some(r.join(format!("examples/projects/{f}.json"))),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    h
}

/// 折り返しの面の並び turn の光束を足して選ぶ
fn with_turn(
    f: &str,
    path: Option<&str>,
    tilt: bool,
    turn: &[(usize, usize)],
) -> Harness<'static, App> {
    let mut h = open_sample(f);
    let c = &mut h.state_mut().c;
    let ids = c.d.doc.view().ids();
    if tilt {
        let fields = Map::from_iter([("tilt".to_string(), json!([0.5, 0.0, 0.0]))]);
        let block = ids[turn[0].0].clone();
        let op = lensbench_project::doc_ops::DocOp::SetBlock { block, fields };
        c.apply_doc_ops(&[op]).unwrap();
    }
    let p = c.d.doc.truth();
    let turn = (turn.iter())
        .map(|(k, s)| {
            serde_json::from_value::<TurnFace>(json!({"block": ids[*k], "surface": s})).unwrap()
        })
        .collect();
    let mut v = p.beams.clone();
    v.push(Beam {
        name: "turned".into(),
        path: path.map(str::to_string),
        state: None,
        role: None,
        source: None,
        turn,
        analyze: true,
    });
    let ops = lensbench_docedit::beam_doc::beam_ops(&p, &v).unwrap();
    c.apply_doc_ops(&ops).unwrap();
    settle(&mut h);
    let c = &mut h.state_mut().c;
    let mut g = c.d.doc.gui_view().clone();
    g.set_beam(&c.d.doc.truth(), "turned");
    c.apply_doc_view(&[], g).unwrap();
    settle(&mut h);
    h
}

/// 今の系の表の全部の行の欄 keys を 1 つずつ変えて組み直し、その行が打った値になるか、断って文書が変わらないことを見る。
/// 厚みを変えられた行を返す。表で変えられる欄を断るときは理由を出し、strict なら厚みは断らない。値は 1 つずつ元に戻す
fn rows_take_the_value(
    h: &mut Harness<'static, App>,
    what: &str,
    keys: &[&str],
    strict: bool,
) -> Vec<usize> {
    use lens_data::Col;
    let rows = h.state().c.d.sys.ld_rows.clone();
    let s = h.state().test_state();
    assert_eq!(s["status_error"], false, "{what}: {s}");
    let before = h.state_mut().c.d.doc.truth();
    let mut taken = Vec::new();
    for j in 1..rows.len() - 1 {
        let r = &rows[j];
        for &key in keys {
            let (col, x) = match key {
                "t" => (Col::T, r.t + if r.t < 0.0 { -0.5 } else { 0.5 }),
                "r" if r.r == 0.0 || r.r.is_infinite() => (Col::R, 80.0),
                "r" => (Col::R, r.r * 1.05),
                _ => (Col::Semi, r.semi + 0.25),
            };
            // 座標ブレークの行は間隔だけ（偏心・傾きは要素の設定で変える）
            if r.is_cb() && key != "t" {
                continue;
            }
            let at = format!("{what} surface {j} {key}");
            let c = &mut h.state_mut().c;
            let open = c.with_ld_ctx(|_, ctx| (ctx.read_only)(j, col).is_none());
            let view = c.d.doc.view();
            let spans = lens_data::elem_spans(
                &view.span_ids(),
                &c.d.sys.elem_blocks,
                view.lead_stop,
                &c.d.sys.ld_rows,
            );
            let fails = c.fails;
            c.surface_fields(&spans, j, Map::from_iter([(key.to_string(), json!(x))]));
            let told = c.fails > fails;
            if c.d.doc.truth() == before {
                assert!(
                    !open || told,
                    "{at}: the table lets it change, but nothing happened"
                );
                assert!(
                    !(open && strict && key == "t"),
                    "{at}: the table lets it change, but it was refused"
                );
                continue;
            }
            settle(h);
            let s = h.state().test_state();
            assert_eq!(s["status_error"], false, "{at}: {s}");
            let now = &h.state().c.d.sys.ld_rows;
            assert_eq!(now.len(), rows.len(), "{at}");
            let got = match key {
                "t" => now[j].t,
                "r" => now[j].r,
                _ => now[j].semi,
            };
            assert!((got - x).abs() < 1e-9, "{at}: {x} became {got}");
            if key == "t" {
                taken.push(j);
            }
            h.state_mut().c.undo(true, 1);
            settle(h);
            assert!(h.state_mut().c.d.doc.truth() == before, "{at}: undo");
        }
    }
    taken
}

/// 表の全部の行の値を変えて組み直すと、その行が打った値になるか、断って文書が変わらない。表で変えられる厚みは断らない
#[test]
fn turned_beam_rows_take_the_value_or_refuse() {
    let _g = serial();
    let mut wrong = Vec::new();
    for (f, path, tilt, turn, want) in CASES {
        let mut h = with_turn(f, *path, *tilt, turn);
        let what = format!("{f} {tilt} {turn:?}");
        let gaps = rows_take_the_value(&mut h, &what, &["t", "r", "semi"], true);
        if gaps != *want {
            wrong.push(format!("{what}: {gaps:?}, not {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 折り返しの無い見本の全部（状態・光束ごと）と、要素を傾けたものでも、打った厚みがその行に入るか断る。行の厚みに
/// 要素の後の空気のほかの分（面の並びの最後の面の厚み・群の移動・外した要素の後の空気・プリズムの入口まで）が入る形も。
/// 厚みを変えられる行は期待値と比べる
#[test]
fn plain_rows_take_the_value_or_refuse() {
    let _g = serial();
    let mut ex = crate::expect::Expect::new("row_gaps");
    let dir = root().join("examples/projects");
    let mut files: Vec<String> = (std::fs::read_dir(dir).unwrap())
        .filter_map(|e| {
            let n = e.unwrap().file_name().into_string().unwrap();
            n.strip_suffix(".json").map(str::to_string)
        })
        .collect();
    files.sort();
    assert!(files.len() >= 25, "{}", files.len());
    for f in &files {
        let mut h = open_sample(f);
        let truth = h.state_mut().c.d.doc.truth();
        let mut views: Vec<(Option<String>, Option<String>)> = (truth.states.iter())
            .map(|s| (Some(s.name.clone()), None))
            .chain(truth.beams.iter().map(|b| (None, Some(b.name.clone()))))
            .collect();
        if views.is_empty() {
            views.push((None, None));
        }
        for (i, (state, beam)) in views.iter().enumerate() {
            let c = &mut h.state_mut().c;
            let mut g = c.d.doc.gui_view().clone();
            if state.is_some() {
                g.set_state(state.clone());
            }
            if let Some(b) = beam {
                g.set_beam(&truth, b);
            }
            c.apply_doc_view(&[], g).unwrap();
            settle(&mut h);
            let what = format!("{f} {state:?} {beam:?}");
            let keys: &[&str] = if i == 0 { &["t", "r", "semi"] } else { &["t"] };
            let gaps = rows_take_the_value(&mut h, &what, keys, false);
            ex.line(format_args!("{what}"), format!("{gaps:?}"));
        }
    }
    for (f, id) in TILTED {
        let mut h = open_sample(f);
        let c = &mut h.state_mut().c;
        let fields = Map::from_iter([("tilt".to_string(), json!([0.5, 0.0, 0.0]))]);
        let op = lensbench_project::doc_ops::DocOp::SetBlock {
            block: id.to_string(),
            fields,
        };
        c.apply_doc_ops(&[op]).unwrap();
        settle(&mut h);
        let what = format!("{f} tilted {id}");
        let gaps = rows_take_the_value(&mut h, &what, &["t"], false);
        ex.line(format_args!("{what}"), format!("{gaps:?}"));
    }
    ex.check();
}

/// 傾ける見本と要素: 面の並び（自分の厚みを持つ）・絞り・カタログの玉・状態で動く群の中の玉
const TILTED: &[(&str, &str)] = &[
    ("P27_power_budget", "ND"),
    ("P5_triplet_blocks", "STO1"),
    ("P10_catalog_four", "ACH-45"),
    ("P17_zoom_three_groups", "G3"),
];

/// 見本・経路・折り返す玉を傾けるか・折り返す面（経路の要素の番号と面の番号）・厚さを変えられる行
type Case = (
    &'static str,
    Option<&'static str>,
    bool,
    &'static [(usize, usize)],
    &'static [usize],
);
const CASES: &[Case] = &[
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 0)],
        &[1, 6, 12],
    ),
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 1)],
        &[1, 6, 7, 14],
    ),
    (
        "P16_twyman_green",
        Some("TR"),
        false,
        &[(1, 1), (1, 0)],
        &[1, 6, 7, 10, 12, 18],
    ),
    ("P16_twyman_green", Some("TR"), true, &[(1, 0)], &[1, 6, 14]),
    (
        "P16_twyman_green",
        Some("TR"),
        true,
        &[(1, 1)],
        &[1, 6, 8, 16],
    ),
    // 面を直接持たない玉（ファイルの玉）
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 1), (3, 0)],
        &[1, 2, 4, 6, 7, 11],
    ),
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 0)],
        &[1, 2, 4, 6, 7, 11, 14],
    ),
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(3, 1)],
        &[1, 2, 4, 6, 7, 13, 16],
    ),
    // 折り返しの後に絞りがある（絞りより前の玉の中の 2 回反射）
    (
        "P5_triplet_blocks",
        None,
        false,
        &[(0, 1), (0, 0)],
        &[4, 6, 8, 9, 10, 11],
    ),
];

/// 同じ行の厚みを、組み直しの返事を待たずに続けて打っても、最後に打った値になる（空気だけの行・群の移動が入る行・面の並びの
/// 自分の厚みが入る行。打つ間に進む画面の数を変える）
#[test]
fn typing_again_while_loading_takes_the_last_value() {
    let _g = serial();
    for (f, state, j) in [
        ("P10_catalog_four", None, 2),
        ("P10_catalog_four", None, 9),
        ("P17_zoom_three_groups", Some("mid"), 3),
        ("P27_power_budget", None, 2),
        ("P27_power_budget", None, 7),
    ] {
        let mut h = open_sample(f);
        if state.is_some() {
            pick_state(&mut h, state);
        }
        let t0 = h.state().c.d.sys.ld_rows[j].t;
        let mut seed = 12345u64;
        let mut pick = |n: u64| {
            seed = (seed.wrapping_mul(6_364_136_223_846_793_005)).wrapping_add(1);
            (seed >> 33) % n
        };
        for i in 0..25 {
            let mut last = 0.0;
            for _ in 0..2 + pick(4) {
                last = t0 + 1.0 + pick(40) as f64 * 0.25;
                type_gap(&mut h, j, last);
                for _ in 0..pick(5) {
                    h.run_steps(1);
                    std::thread::sleep(std::time::Duration::from_millis(pick(6)));
                }
            }
            settle(&mut h);
            let got = h.state().c.d.sys.ld_rows[j].t;
            assert!(
                (got - last).abs() < 1e-9,
                "{f} {state:?} surface {j} round {i}: {last} became {got}"
            );
        }
    }
}

/// 面の表の行 j の厚みに x を打つ
fn type_gap(h: &mut Harness<'static, App>, j: usize, x: f64) {
    let c = &mut h.state_mut().c;
    let view = c.d.doc.view();
    let spans = lens_data::elem_spans(
        &view.span_ids(),
        &c.d.sys.elem_blocks,
        view.lead_stop,
        &c.d.sys.ld_rows,
    );
    c.surface_fields(&spans, j, Map::from_iter([("t".to_string(), json!(x))]));
}
