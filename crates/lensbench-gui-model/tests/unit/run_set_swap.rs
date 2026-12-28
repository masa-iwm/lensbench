//! 差し替え探索の設定と JSON の行き来、結果の行を文書に入れる操作

use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
use lensbench_design::swap::{SwapSearch, SwapSpec};
use lensbench_gui_model::run_set::swap::*;
use lensbench_project::{Env, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

/// 設定の欄に書く（GUI で打つのと同じ文字）
fn put(p: &mut SwapSet, kv: &[(&str, &str)]) {
    for (k, v) in kv {
        p.set.insert(k.to_string(), v.to_string());
    }
}

#[test]
fn spec_round_trip() {
    let mut p = SwapSet::default();
    p.slots.push(SlotRow {
        block: "A".into(),
        vendor: "LB".into(),
        efl: ["50.5".into(), "".into()],
        dia: ["".into(), "25.4".into()],
        flip: true,
        parts: "LB:LA1131, LB : LA1433".into(),
        ..Default::default()
    });
    // 2 枚組の所（別の品も）
    p.slots.push(SlotRow {
        block: "B".into(),
        pair: true,
        mixed: true,
        gap: "2".into(),
        gap_range: ["0".into(), "8".into()],
        ..Default::default()
    });
    p.vars.push(VarRow {
        name: "d1.t".into(),
        lo: "0.5".into(),
        hi: "20".into(),
    });
    p.vars.push(VarRow {
        name: "G2.shift".into(),
        ..Default::default()
    });
    put(&mut p, &[("efl", "100")]);
    assert!(p.spec().unwrap().get("prescreen").is_none());
    put(&mut p, &[("prescreen", "true"), ("prescreen.keep", "500")]);
    let s = p.spec().unwrap();
    assert_eq!(s["prescreen"], json!({"keep": 500}));
    assert_eq!(s["vars"], json!(["d1.t=0.5:20", "G2.shift"]));
    assert_eq!(s["slots"][0]["filter"]["efl"], json!([50.5, null]));
    assert!(s["slots"][0].get("pair").is_none());
    assert_eq!(
        s["slots"][1]["pair"],
        json!({"same": false, "gap": 2.0, "gap_range": [0.0, 8.0]})
    );
    assert_eq!(s["efl"], json!(100.0));
    // 保存するファイル（先頭に $schema）を読み戻しても同じ。$schema は計算の設定に入れない
    let saved = lensbench_project::schema::pretty_with_schema(&s, "swap");
    let file: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        file["$schema"],
        lensbench_project::schema::url("swap").as_str()
    );
    let mut q = SwapSet::default();
    q.set_spec(&file).unwrap();
    assert_eq!(q.spec().unwrap(), s);
    assert_eq!(
        s["slots"][0]["parts"],
        json!([{"vendor": "LB", "part": "LA1131"}, {"vendor": "LB", "part": "LA1433"}])
    );
    let mut q = SwapSet::default();
    q.set_spec(&s).unwrap();
    assert_eq!(q.slots[0].parts, "LB:LA1131, LB:LA1433");
    q.slots[0].parts = p.slots[0].parts.clone();
    assert_eq!(q.slots, p.slots);
    assert_eq!(q.vars, p.vars);
    assert_eq!(q.spec().unwrap(), p.spec().unwrap());
    assert!(q.set_spec(&json!({"bad": 1})).is_err());
    // 型番の欄の誤り
    let mut r = SwapSet::default();
    r.slots.push(SlotRow {
        block: "A".into(),
        parts: "LA1131".into(),
        ..Default::default()
    });
    assert!(r.spec().is_err());
}

/// ビーム探索・近軸の前ふるいの設定も保存して読み戻せる（spec の beam・paraxial）
#[test]
fn spec_beam_and_paraxial() {
    let mut p = SwapSet::default();
    let s = p.spec().unwrap();
    assert!(s.get("beam").is_none() && s.get("paraxial").is_none());
    put(
        &mut p,
        &[("beam", "true"), ("beam.width", "8"), ("paraxial", "true")],
    );
    let s = p.spec().unwrap();
    assert_eq!(s["beam"], json!({"width": 8}));
    assert_eq!(s["paraxial"], json!({}));
    put(&mut p, &[("paraxial.efl_tol", "0.5")]);
    let s = p.spec().unwrap();
    assert_eq!(s["paraxial"], json!({"efl_tol": 0.5}));
    // 設定の型（CLI の --spec と同じ）で読める
    let d = serde_json::from_value::<lensbench_design::swap::SwapSpec>(s.clone()).unwrap();
    assert_eq!(d.beam.map(|b| (b.width, b.passes)), Some((8, 2)));
    let mut q = SwapSet::default();
    q.set_spec(&s).unwrap();
    assert_eq!(q.set, p.set);
    assert_eq!(q.spec().unwrap(), s);
}

/// Hammer の設定も保存して読み戻せる（spec の hammer）。粗いふるい・ビーム探索・Hammer は入れたらほかを切る
#[test]
fn spec_hammer() {
    let mut p = SwapSet::default();
    assert!(p.spec().unwrap().get("hammer").is_none());
    put(
        &mut p,
        &[
            ("hammer", "true"),
            ("hammer.rounds", "0"),
            ("hammer.seconds", "60"),
            ("hammer.seed", "4"),
        ],
    );
    let s = p.spec().unwrap();
    assert_eq!(
        s["hammer"],
        json!({"rounds": 0, "seconds": 60.0, "seed": 4})
    );
    let d = serde_json::from_value::<lensbench_design::swap::SwapSpec>(s.clone()).unwrap();
    let h = d.hammer.unwrap();
    assert_eq!((h.rounds, h.seconds, h.batch, h.seed), (0, 60.0, 16, 4));
    let mut q = SwapSet::default();
    q.set_spec(&s).unwrap();
    assert_eq!(q.spec().unwrap(), s);
    let before = p.set.clone();
    put(&mut p, &[("beam", "true")]);
    DESC.exclusive(&before, &mut p.set, &METHODS);
    assert!(DESC.on(&p.set, "beam") && !DESC.on(&p.set, "hammer"));
}

/// 欄の下限は設定の型のスキーマから（リング数・反復・組の上限・ビームの幅は 1 以上）。大きな乱数の種は丸めない
#[test]
fn bounds_and_big_seed() {
    for k in [
        "rings",
        "iters",
        "max_count",
        "prescreen.rings",
        "beam.width",
        "hammer.batch",
    ] {
        let s = DESC.specs().iter().find(|s| s.name == k).unwrap();
        assert_eq!(s.min, Some(1.0), "{k}");
    }
    let mut p = SwapSet::default();
    put(&mut p, &[("rings", "0")]);
    assert!(p.spec().is_err());
    let mut p = SwapSet::default();
    put(
        &mut p,
        &[("hammer", "true"), ("hammer.seed", "9007199254740993")],
    );
    assert_eq!(
        p.spec().unwrap()["hammer"]["seed"],
        json!(9007199254740993u64)
    );
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 理想レンズの所に 2 枚組を置く見本（P22）を回し、結果を文書の操作で入れた文書が `swap --write`
/// （[`SwapSearch::fitted_project`]）と同じ。理想レンズに面の厚さがあれば後ろの空気も同じ
#[test]
fn ideal_and_pair_rows_go_in_like_swap_write() {
    let cat = LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
    let env = Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let text =
        std::fs::read_to_string(root().join("examples/projects/P22_swap_ideal_pair.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for (thick, pair) in [(0.0, true), (2.5, true), (2.5, false)] {
        v["blocks"][2]["surfaces"][0]["t"] = json!(thick);
        let mut sp = v["design"]["swap"].clone();
        if !pair {
            sp["slots"][0].as_object_mut().unwrap().remove("pair");
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        let spec = SwapSpec::from_json(&sp.to_string()).unwrap();
        let s = SwapSearch::new(&p, &env, &cat, spec).unwrap();
        let mut rows = s.run(Some(2));
        lensbench_design::swap::sort_results(&mut rows);
        assert!(!rows.is_empty());
        for r in rows.iter().take(3) {
            let (want, notes) = s.fitted_project(r).unwrap();
            assert!(notes.is_empty(), "{notes:?}");
            let ops = insert_row_ops(&p, r, None)
                .expect("the document is in the combination's shape")
                .unwrap();
            let got = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
            assert_eq!(
                serde_json::to_value(&got.blocks).unwrap(),
                serde_json::to_value(&want.blocks).unwrap(),
                "thickness {thick}, pair {pair}"
            );
            assert_eq!(r.lenses[0].second.is_some(), pair);
        }
    }
}

/// 面の値を変えた玉の所でも、結果を入れた文書は `swap --write` と同じで、回したときの系になる（前の玉の上書きは残らない）
#[test]
fn a_row_on_an_edited_lens_goes_in_like_swap_write() {
    let cat = LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
    let env = Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let text = std::fs::read_to_string(root().join("examples/projects/P18_swap_two.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let k = (v["blocks"].as_array().unwrap().iter())
        .position(|b| b["id"] == "A")
        .unwrap();
    v["blocks"][k]["surface_edits"] = json!([{"surface": 0, "set": {"radius": 37.0}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let sp = json!({"slots": [{"block": "A"}], "vars": ["gap.t=0.5:20"], "iters": 5});
    let s = SwapSearch::new(
        &p,
        &env,
        &cat,
        SwapSpec::from_json(&sp.to_string()).unwrap(),
    )
    .unwrap();
    let r = &s.run(Some(1))[0];
    let (want, _) = s.fitted_project(r).unwrap();
    let ops = insert_row_ops(&p, r, None).unwrap().unwrap();
    let got = lensbench_project::doc_ops::apply(&p, &ops).unwrap();
    let blocks = |p: &Project| serde_json::to_value(&p.blocks).unwrap();
    assert_eq!(blocks(&got), blocks(&want));
    assert!(blocks(&got)[k].get("surface_edits").is_none());
}

/// 値を変えている状態で回した共通の変数・状態ごとの変数・群の移動の隣の間隔・物体距離を入れた文書は、どの状態でも回したときの
/// 系になる（同じ組を同じ設定で評価し直すと、始めの評価関数が結果の評価関数と同じ）。回さない状態は変えない。`swap --write` も同じ
#[test]
fn a_row_searched_in_states_gives_the_searched_systems() {
    let cat = LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
    let env = Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let text = std::fs::read_to_string(root().join("examples/projects/P18_swap_two.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let bs = v["blocks"].as_array_mut().unwrap();
    let k = bs.iter().position(|b| b["id"] == "B").unwrap();
    bs[k] = json!({"type": "group", "id": "G", "shift": 0.4, "blocks": [bs[k].clone()]});
    v["object_distance"] = json!(300.0);
    v["states"] = json!([
        {"name": "near", "set": {"gap": {"t": 9.0}}, "system": {"object_distance": 250.0}},
        {"name": "far"},
        {"name": "other", "set": {"gap": {"t": 1.0}}},
    ]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let both = json!({"slots": [{"block": "A"}], "vars": ["gap.t=0.5:20", "0.t=100:500"],
        "states": ["near", "far"], "state_vars": ["bfl.t=1:200"], "iters": 5});
    let one = json!({"slots": [{"block": "A"}], "vars": ["gap.t=0.5:20", "bfl.t=1:200", "0.t=100:500"],
        "state": "near", "iters": 5});
    for sp in [both, one] {
        let search = |p: &Project, sp: &serde_json::Value| {
            let spec = SwapSpec::from_json(&sp.to_string()).unwrap();
            let s = SwapSearch::new(p, &env, &cat, spec).unwrap();
            let r = s.run(Some(1)).remove(0);
            let (q, notes) = s.fitted_project(&r).unwrap();
            assert!(notes.is_empty(), "{notes:?}");
            (r, q)
        };
        let (r, written) = search(&p, &sp);
        let fit = r.fit.as_ref().unwrap();
        // 群の移動の分は、空気の値に入れない
        let gap = &fit.vars[0];
        assert!((gap.x.unwrap() - gap.own().unwrap() - 0.4).abs() < 1e-12);
        let ops = insert_row_ops(&p, &r, sp["state"].as_str()).unwrap();
        let put = lensbench_project::doc_ops::apply(&p, &ops.unwrap()).unwrap();
        for q in [&written, &put] {
            assert_eq!(q.states[2], p.states[2]);
            let mut again = sp.clone();
            let l = &r.lenses[0];
            again["slots"][0]["parts"] = json!([{"vendor": l.vendor, "part": l.part}]);
            let (x, _) = search(q, &again);
            let (a, b) = (x.fit.unwrap().merit0.unwrap(), fit.merit.unwrap());
            assert!((a - b).abs() < 1e-9 * b, "{a} {b}");
        }
        // 1 つの状態で回して書き出したプロジェクトは、状態を当てなくてもその状態の系
        if sp["state"].is_string() {
            let air = |q: &Project| serde_json::to_value(&q.blocks).unwrap()[k - 1].clone();
            assert_eq!(air(&written)["t"], json!(gap.own().unwrap()));
            assert_eq!(air(&put)["t"], air(&p)["t"]);
        }
    }
}

/// 消した状態（`mid?`）は「状態」の候補に残り、外すと無くなる
#[test]
fn a_removed_state_can_be_taken_out() {
    let c = lensbench_gui_model::run_set::swap::doc::Cands {
        states: vec!["wide".into(), "tele".into()],
        ..Default::default()
    };
    let mut p = SwapSet {
        states: ["wide", "mid?", "tele"].map(String::from).to_vec(),
        ..Default::default()
    };
    assert_eq!(p.state_cands(&c), ["wide", "tele", "mid?"]);
    p.set_state(&c, "mid?", false);
    assert_eq!(p.states, ["wide", "tele"]);
    assert_eq!(p.state_cands(&c), ["wide", "tele"]);
}

/// 何も選んでいない所から状態を選んでも、項の状態の番号は同じ名前の状態に付いて行く。1 つだけの状態の入れ替えでは変わらない
#[test]
fn term_states_follow_the_chosen_states() {
    let c = lensbench_gui_model::run_set::swap::doc::Cands {
        states: ["wide", "mid", "tele"].map(String::from).to_vec(),
        ..Default::default()
    };
    let mut p = SwapSet {
        terms: vec![lensbench_gui_model::run_set::opt::TermRow::new("spot")],
        ..Default::default()
    };
    let steps = [
        ("tele", true, ""),
        ("wide", true, "2"),
        ("mid", true, "3"),
        ("wide", false, "2"),
        ("mid", false, ""),
        ("tele", false, ""),
        ("wide", true, ""),
        // 1 つだけにした後で、また後ろに足す
        ("mid", true, ""),
        ("wide", false, "1?"),
        ("wide", true, ""),
        ("mid", false, ""),
        ("tele", true, ""),
        ("mid", true, ""),
    ];
    for (name, on, want) in steps {
        p.set_state(&c, name, on);
        assert_eq!(p.terms[0].config, want, "{name} {on}");
    }
}
