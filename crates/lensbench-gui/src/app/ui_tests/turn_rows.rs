//! 面の表の値の当て先が正しいか: 全部の行の値を変えて組み直す（光束の `turn` で折り返す系と、見本の全部）

use super::*;
use lensbench_project::{Beam, TurnFace};

/// 見本のプロジェクト f を開く
pub(super) fn open_sample(f: &str) -> Harness<'static, App> {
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
            let open = c.with_ld_ctx(|_, _, ctx| (ctx.read_only)(j, col).is_none());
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

/// 文書を f で変える（面の表の外からの変更）
pub(super) fn change(h: &mut Harness<'static, App>, f: impl Fn(&mut Value)) {
    let c = &mut h.state_mut().c;
    let t = c.d.doc.truth();
    let mut v = serde_json::to_value(&t).unwrap();
    f(&mut v);
    let q = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let ops = lensbench_project::doc_ops::diff(&t, &q).unwrap();
    assert!(!ops.is_empty());
    c.apply_doc_ops(&ops).unwrap();
}

/// 面の表の行 j の欄 col に x を打つ（表の操作として。断られたら文書は変わらない）。当たったか
pub(super) fn type_cell(
    h: &mut Harness<'static, App>,
    j: usize,
    col: lens_data::Col,
    x: f64,
) -> bool {
    let c = &mut h.state_mut().c;
    let (fails, t) = (c.fails, c.d.doc.truth());
    c.on_ld(lens_data::Act::Edit {
        j,
        col,
        value: json!(x),
    });
    let ok = c.fails == fails;
    assert!(ok || c.d.doc.truth() == t, "refused but changed");
    ok
}

/// 要素の自分の厚み・群の移動を変えた後、組み直しが終わる前に後ろの間隔を打っても、組み直した後に打った値になる（行は
/// 変える前の系のもので、間隔のうち空気のほかの分が今の文書と違うので、そのまま当てると別の値になる）
#[test]
fn a_gap_typed_after_another_change_is_right() {
    let _g = serial();
    type Change = fn(&mut Value, f64);
    let cases: [(&str, Option<&str>, usize, Change); 2] = [
        ("P27_power_budget", None, 2, |v, x| {
            v["blocks"][2]["surfaces"][0]["t"] = json!(x);
        }),
        ("P17_zoom_three_groups", Some("mid"), 3, |v, x| {
            v["states"][1]["set"]["G2"]["shift"] = json!(x);
        }),
    ];
    for (f, state, j, edit) in cases {
        for auto in [true, false] {
            let mut h = open_sample(f);
            if state.is_some() {
                pick_state(&mut h, state);
            }
            h.state_mut().c.d.hold_build = !auto;
            let t0 = h.state().c.d.sys.ld_rows[j].t;
            for i in 0..12 {
                let other = 0.5 + 0.25 * i as f64;
                change(&mut h, |v| edit(v, other));
                if auto {
                    h.run_steps(i / 2);
                }
                let x = t0 + 2.0 + i as f64;
                assert!(type_cell(&mut h, j, lens_data::Col::T, x), "{f} {i}");
                h.state_mut().c.d.hold_build = false;
                settle(&mut h);
                h.state_mut().c.d.hold_build = !auto;
                let got = h.state().c.d.sys.ld_rows[j].t;
                assert!((got - x).abs() < 1e-9, "{f} {auto} {i}: {x} became {got}");
            }
        }
    }
}

/// 面を足した後、組み直しが終わる前に前の行の番号で打った値は、別の面に入れずに断る。表の値の変更だけなら断らない
#[test]
fn a_cell_typed_after_inserting_a_surface_is_refused() {
    let _g = serial();
    let mut h = open_sample("P17_zoom_three_groups");
    let (r, t) = (lens_data::Col::R, lens_data::Col::T);
    let a = h
        .state()
        .c
        .d
        .sys
        .ld_rows
        .iter()
        .position(|x| (x.r - 62.0).abs() < 1e-9)
        .unwrap();
    assert!(type_cell(&mut h, a, r, 63.0));
    assert!(type_cell(&mut h, a, t, 4.5));
    assert!(type_cell(&mut h, a + 1, t, 41.0));
    assert!(type_cell(&mut h, a + 1, r, -61.0));
    settle(&mut h);
    let rows = &h.state().c.d.sys.ld_rows;
    let got = [rows[a].r, rows[a].t, rows[a + 1].t, rows[a + 1].r];
    assert_eq!(got, [63.0, 4.5, 41.0, -61.0]);
    h.state_mut().c.on_ld(lens_data::Act::Ops(vec![
        json!({"op": "insert_surface", "at": a + 1}),
    ]));
    let faces = |h: &Harness<'static, App>| -> Vec<f64> {
        h.state().c.d.sys.ld_rows.iter().map(|x| x.r).collect()
    };
    type_cell(&mut h, a + 1, r, -50.0);
    settle(&mut h);
    assert!(!faces(&h).contains(&-50.0), "{:?}", faces(&h));
    let st = &h.state().c.d.status;
    assert!(st.error && st.text.contains("renumbered"), "{}", st.text);
    assert!(type_cell(&mut h, a + 2, r, -50.0));
    settle(&mut h);
    assert_eq!(h.state().c.d.sys.ld_rows[a + 2].r, -50.0);
}

/// ソルブを頼んだ返事が来る前に変えた面の値は、返事で消えない。面の値を変えた直後に頼んだソルブは、変えた文書から
/// 作り、どちらも残る
#[test]
fn a_solve_keeps_the_changes_made_around_it() {
    let _g = serial();
    let mut h = open_sample("P10_catalog_four");
    let conic = lens_data::Col::Conic;
    let solve = json!({"op": "add_solve", "surface": 2, "kind": "marginal_height"});
    let k = |h: &Harness<'static, App>, j: usize| h.state().c.d.sys.ld_rows[j].k;
    // 頼んだ直後に変える
    let ops = || lens_data::Act::Ops(vec![solve.clone()]);
    h.state_mut().c.on_ld(ops());
    assert!(type_cell(&mut h, 1, conic, -0.5));
    settle(&mut h);
    assert_eq!(k(&h, 1), -0.5);
    // 変えた直後に頼む
    assert!(type_cell(&mut h, 1, conic, -0.75));
    let fails = h.state().c.fails;
    h.state_mut().c.on_ld(ops());
    assert_eq!(h.state().c.fails, fails);
    settle(&mut h);
    assert_eq!(k(&h, 1), -0.75);
    let p = h.state_mut().c.d.doc.project().to_string();
    assert!(p.contains("marginal_height"), "{p}");
    // 返事を待たずに 2 つ目を頼むと断る（1 つ目を消さない）。返事の後は当たる
    let second = json!({"op": "add_solve", "surface": 4, "kind": "marginal_height"});
    let twice = || lens_data::Act::Ops(vec![second.clone()]);
    let n = |h: &mut Harness<'static, App>| {
        let p = h.state_mut().c.d.doc.project().to_string();
        p.matches("marginal_height").count()
    };
    let drop = json!({"op": "remove_solve", "surface": 2, "what": "t"});
    h.state_mut().c.on_ld(lens_data::Act::Ops(vec![drop]));
    settle(&mut h);
    assert_eq!(n(&mut h), 0);
    h.state_mut().c.on_ld(ops());
    let fails = h.state().c.fails;
    h.state_mut().c.on_ld(twice());
    assert_eq!(h.state().c.fails, fails + 1);
    settle(&mut h);
    assert_eq!(n(&mut h), 1);
    h.state_mut().c.on_ld(twice());
    settle(&mut h);
    assert_eq!(n(&mut h), 2);
}

/// 鏡の材料を変えられたら、組み直しが終わるまで後ろの間隔は断る（間隔の向きが変わる）
#[test]
fn a_gap_typed_after_changing_a_mirror_is_refused() {
    let _g = serial();
    for f in ["P3_fold", "P4_double_pass"] {
        let n = open_sample(f).state().c.d.sys.ld_rows.len();
        for j in 1..n - 1 {
            let mut h = open_sample(f);
            let c = &mut h.state_mut().c;
            if !c.d.sys.ld_rows[j].material.eq_ignore_ascii_case("MIRROR") {
                continue;
            }
            let fails = c.fails;
            c.on_ld(lens_data::Act::Edit {
                j,
                col: lens_data::Col::Material,
                value: json!(""),
            });
            let taken = c.fails == fails;
            assert!(!taken || !type_cell(&mut h, j, lens_data::Col::T, 12.5));
        }
    }
}

/// 傾けた要素・群の中の長さを変えた直後の、後ろの間隔は組み直してから当てる（後ろの座標の行の厚みのうち空気のほかの分が、中の長さと
/// 傾きで変わる）
#[test]
fn a_gap_typed_after_a_length_inside_a_tilted_range_waits() {
    let _g = serial();
    let t = lens_data::Col::T;
    type Change = fn(&mut Value);
    // 見本・変え方・中の長さの行・後ろの間隔の行。2 件目は、群の中に玉を 1 枚足して群を傾ける
    let cases: [(&str, Change, usize, usize); 3] = [
        (
            "P1_tilted",
            |v| v["blocks"][2]["tilt"] = json!([30, 0, 0]),
            3,
            5,
        ),
        ("P17_zoom_three_groups", tilted_pair, 5, 9),
        ("P17_zoom_three_groups", tilted_pair, 6, 9),
    ];
    for (f, edit, inner, tail) in cases {
        let mut h = open_sample(f);
        change(&mut h, edit);
        settle(&mut h);
        assert!(type_cell(&mut h, inner, t, 9.0), "{f} {inner}");
        assert!(type_cell(&mut h, tail, t, 30.0), "{f} {inner}");
        settle(&mut h);
        assert_eq!(h.state().c.d.sys.ld_rows[inner].t, 9.0);
        let got = h.state().c.d.sys.ld_rows[tail].t;
        assert!((got - 30.0).abs() < 1e-9, "{f} {inner}: {got}");
        assert!(type_cell(&mut h, tail, t, 30.0), "{f} {inner}");
        // 群の外の間隔は、続けて打てる
        assert!(type_cell(&mut h, tail, t, 31.0), "{f} {inner}");
        settle(&mut h);
        let got = h.state().c.d.sys.ld_rows[tail].t;
        assert!((got - 31.0).abs() < 1e-9, "{f} {inner}: {got}");
    }
}

/// P17 の群 G2 を玉 2 枚にして傾ける
fn tilted_pair(v: &mut Value) {
    let g = &mut v["blocks"][4];
    let mut l = g["blocks"][0].clone();
    l["id"] = json!("G2b");
    let g2 = g["blocks"].as_array_mut().unwrap();
    g2.push(json!({"type": "air", "t": 3}));
    g2.push(l);
    g["tilt"] = json!([30, 0, 0]);
}

/// 傾けた範囲の中にソルブで決まる厚みがあれば、材料を変えた直後の後ろの間隔は組み直してから当てる（ソルブの厚みが動くと、後ろの座標の
/// 行の厚みのうち空気のほかの分も変わる）
#[test]
fn a_gap_typed_after_a_change_that_moves_a_solve_in_a_tilted_range_waits() {
    let _g = serial();
    let mut h = open_sample("P7_zmx_groups");
    change(&mut h, |v| {
        let a0 = (v["blocks"].as_array_mut().unwrap().iter_mut())
            .find(|b| b["id"] == "A0")
            .unwrap();
        a0["tilt"] = json!([12, 7, 0]);
    });
    settle(&mut h);
    let c = &mut h.state_mut().c;
    let fails = c.fails;
    c.on_ld(lens_data::Act::Edit {
        j: 4,
        col: lens_data::Col::Material,
        value: json!("N-BK7"),
    });
    assert_eq!(c.fails, fails);
    let t = lens_data::Col::T;
    assert!(type_cell(&mut h, 10, t, 9.75));
    settle(&mut h);
    let got = h.state().c.d.sys.ld_rows[10].t;
    assert!((got - 9.75).abs() < 1e-9, "{got}");
}

/// 状態が反転したレンズを、その状態を選んで表で直すと、打った行だけが変わる（自作のレンズも、カタログの品の取り込みも）。
/// 面を足す・消すのも見ている所で
#[test]
fn a_lens_reversed_by_the_state_takes_values_in_the_shown_rows() {
    use lens_data::Col;
    let _g = serial();
    let tmp = |n: &str| std::env::temp_dir().join(format!("lb_{n}_{}.json", std::process::id()));
    let (f, items) = (tmp("state_reversed"), tmp("state_reversed_items"));
    let source = json!({"surfaces": [
        {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 10}, {"radius": 80, "semi": 10}]});
    let item =
        json!({"glass_catalogs": ["SCHOTT"], "blocks": [{"type": "lens", "source": source}]});
    std::fs::write(&items, json!({"items": {"M": item}}).to_string()).unwrap();
    let import = json!({"user": {"path": items.to_string_lossy(), "item": "M"}});
    let turn = json!({"reversed": true});
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 5.0}, {"type": "air", "t": 5.0},
            {"type": "lens", "id": "K", "source": source}, {"type": "air", "t": 5.0},
            {"type": "import", "id": "M", "source": import}, {"type": "air", "t": 50.0}],
        "states": [{"name": "back", "set": {"K": turn, "M": turn}}],
    });
    std::fs::write(&f, p.to_string()).unwrap();
    let mut h = harness_quiet(Args {
        open: Some(f),
        glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let to = lensbench_gui_model::state_table::McEdit::Current(Some("back".into()));
    h.state_mut().c.d.p.states.pending.push(to);
    h.state_mut().c.apply_mc_edits();
    settle(&mut h);
    let r = |h: &Harness<'static, App>| -> Vec<f64> {
        let rows = &h.state().c.d.sys.ld_rows;
        rows[2..rows.len() - 1].iter().map(|x| x.r).collect()
    };
    let near = |a: Vec<f64>, b: &[f64]| {
        let same = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "{a:?} {b:?}");
    };
    near(r(&h), &[-80.0, -50.0, -80.0, -50.0]);
    assert!(type_cell(&mut h, 2, Col::R, -60.0));
    settle(&mut h);
    near(r(&h), &[-60.0, -50.0, -80.0, -50.0]);
    assert!(type_cell(&mut h, 5, Col::R, -70.0));
    settle(&mut h);
    near(r(&h), &[-60.0, -50.0, -80.0, -70.0]);
    // 品の面の上書きは、基本の向きの同じ面に付く
    let show = |h: &mut Harness<'static, App>, st: Option<&str>| {
        let to = lensbench_gui_model::state_table::McEdit::Current(st.map(Into::into));
        h.state_mut().c.d.p.states.pending.push(to);
        h.state_mut().c.apply_mc_edits();
        settle(h);
    };
    show(&mut h, None);
    near(r(&h), &[50.0, 60.0, 70.0, 80.0]);
    show(&mut h, Some("back"));
    near(r(&h), &[-60.0, -50.0, -80.0, -70.0]);
    // 基本の向きを図と欄で反転すると、品の上書きは同じ面に付いて動き、自分で向きを書いた状態は変わらない
    for by_fig in [true, false] {
        show(&mut h, None);
        let c = &mut h.state_mut().c;
        let k = c.d.doc.view().ids().iter().position(|x| x == "M").unwrap();
        if by_fig {
            let e = lensbench_docedit::fig_edit::FigEdit::Reverse { k, faces: None };
            c.apply_fig(combo::FigAct::Edit(e));
        } else {
            let t = c.d.doc.truth();
            let d0 = lensbench_docedit::elem_doc::ElemDoc::read(&t, None, "M").unwrap();
            let mut d = d0.clone();
            d.es.reversed = !d0.es.reversed;
            c.apply_elem((d0, d));
        }
        settle(&mut h);
        let m = if by_fig { [-80.0, -70.0] } else { [70.0, 80.0] };
        near(r(&h), &[50.0, 60.0, m[0], m[1]]);
        show(&mut h, Some("back"));
        near(r(&h), &[-60.0, -50.0, -80.0, -70.0]);
    }
    // 状態の表の行は、見ている面の、基本の向きの番号と値
    {
        use lensbench_gui_model::state_table::Item;
        let c = &h.state().c;
        let (faces, rows, mc) = (c.sys_faces(), &c.d.sys.ld_rows, c.d.doc.mc_doc());
        for (j, col, surf, want) in [
            (5, Col::R, 0, json!(70.0)),
            (4, Col::R, 1, json!(80.0)),
            (4, Col::T, 0, json!(3.0)),
            (4, Col::Material, 0, json!("N-BK7")),
        ] {
            let it = faces.item(rows, &*mc, j, col).unwrap();
            let Item::Face(f) = &it else { panic!("{it:?}") };
            assert_eq!((f.id.as_str(), f.surf), ("M", surf), "{j} {col:?}");
            let now = faces.now(rows, f).unwrap();
            let same = match (now.as_f64(), want.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                _ => now == want,
            };
            assert!(same, "{j} {col:?}: {now} {want}");
            assert_eq!(faces.row_now(rows, &it).surf, Some(j), "{j} {col:?}");
        }
    }
    // K の後ろの面の前に平面を足し、その前の面を消すと、平面が先頭に残る
    let act = |h: &mut Harness<'static, App>, op: Value| {
        h.state_mut().c.on_ld(lens_data::Act::Ops(vec![op]));
        settle(h);
    };
    act(&mut h, json!({"op": "insert_surface", "at": 3}));
    assert_eq!(h.state().c.d.sys.ld_rows.len(), 8);
    let c = 1.0 / h.state().c.d.sys.ld_rows[3].r;
    assert!(c.abs() < 1e-9, "{c}");
    act(&mut h, json!({"op": "delete_surfaces", "surfaces": [2]}));
    let v = r(&h);
    assert!(
        (1.0 / v[0]).abs() < 1e-9 && (v[1] + 50.0).abs() < 1e-9,
        "{v:?}"
    );
}

/// インポートの中にある最後の面の後ろの長さは、系を読むと図の寸法と表の後ろの厚みでそろう。文書ではないので、
/// 「変更あり」にも元に戻す段にもならない。寸法を変えると空気だけが変わる
#[test]
fn the_gap_after_an_import_counts_the_length_inside_it() {
    let _g = serial();
    let tmp = |n: &str| std::env::temp_dir().join(format!("lb_{n}_{}.json", std::process::id()));
    let (f, items) = (tmp("import_tail"), tmp("import_tail_items"));
    let item = json!({"glass_catalogs": ["SCHOTT"], "blocks": [
        {"type": "lens", "source": {"surfaces": [
            {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 10}, {"radius": 80, "semi": 10}]}},
        {"type": "surfaces", "id": "S", "surfaces": [{"t": 7.0}]}]});
    std::fs::write(&items, json!({"items": {"M": item}}).to_string()).unwrap();
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 5.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 2.5}, {"type": "air", "t": 5.0},
            {"type": "import", "id": "M", "source": {"user": {"path": items.to_string_lossy(), "item": "M"}}},
            {"type": "air", "t": 20.0}],
    });
    std::fs::write(&f, p.to_string()).unwrap();
    let mut h = harness_quiet(Args {
        open: Some(f),
        glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    });
    settle(&mut h);
    let look = |h: &Harness<'static, App>| {
        let c = &h.state().c;
        let v = c.d.doc.view();
        let rows = &c.d.sys.ld_rows;
        (v.gap(0), v.gap_after(0), rows[rows.len() - 2].t)
    };
    assert_eq!(look(&h), (Some(27.0), Some(20.0), 27.0));
    assert!(!h.state().c.d.dirty());
    let c = &mut h.state_mut().c;
    let v = c.d.doc.view();
    let e = lensbench_docedit::fig_edit::FigEdit::gap(c.d.doc.gui_view(), &v, 0, 30.0);
    c.apply_fig(combo::FigAct::Edit(e));
    settle(&mut h);
    assert_eq!(look(&h), (Some(30.0), Some(23.0), 30.0));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(look(&h), (Some(27.0), Some(20.0), 27.0));
    assert!(!h.state().c.d.dirty());
}
