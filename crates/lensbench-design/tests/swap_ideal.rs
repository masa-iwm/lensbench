//! 差し替え探索の理想レンズの所と 2 枚組

use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
use lensbench_design::swap::{Filter, Pair, PartRef, Slot, SwapSearch, SwapSpec};
use lensbench_project::{expand, Block, Env, ExpandOpts, Project};
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cat() -> LensCatalog {
    LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap()
}

fn base() -> Value {
    let path = root().join("examples/projects/P18_swap_two.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// P18 の玉 A を焦点距離 f の理想レンズ（面の厚さ t）に替えたプロジェクト
fn with_ideal(f: f64, t: f64) -> Project {
    let mut v = base();
    let mut s = json!({"action": {"paraxial": {"f": f}}});
    if t != 0.0 {
        s["t"] = json!(t);
    }
    v["blocks"][2] = json!({"type": "surfaces", "id": "A", "surfaces": [s]});
    Project::from_json(&v.to_string()).unwrap()
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn spec(slots: Vec<Slot>) -> SwapSpec {
    let mut s = SwapSpec::from_json(
        r#"{"slots": [], "vars": ["gap.t=0.5:20", "bfl.t=1:200"], "iters": 20}"#,
    )
    .unwrap();
    s.slots = slots;
    s
}

fn slot(block: &str, parts: &[&str], flip: bool, pair: Option<Pair>) -> Slot {
    Slot {
        block: block.into(),
        parts: parts
            .iter()
            .map(|p| PartRef {
                vendor: "LB".into(),
                part: (*p).into(),
            })
            .collect(),
        filter: Filter::default(),
        flip,
        pair,
    }
}

fn merits(s: &SwapSearch) -> Vec<(usize, Option<f64>)> {
    let mut v: Vec<(usize, Option<f64>)> = s
        .run(Some(2))
        .into_iter()
        .map(|r| (r.i, r.fit.and_then(|f| f.merit)))
        .collect();
    v.sort_by_key(|x| x.0);
    v
}

#[test]
fn ideal_lens_slot_matches_the_hand_placed_lens() {
    let c = cat();
    let parts = ["PCX-100", "MEN-75"];
    let slots = || {
        vec![
            slot("A", &parts, true, None),
            slot("B", &["ACH-45"], true, None),
        ]
    };
    let hand = Project::from_json(&base().to_string()).unwrap();
    let a = SwapSearch::new(&hand, &env(), &c, spec(slots())).unwrap();
    let b = SwapSearch::new(&with_ideal(100.0, 0.0), &env(), &c, spec(slots())).unwrap();
    assert_eq!(a.count(), 8);
    assert_eq!(b.count(), 8);
    let (ma, mb) = (merits(&a), merits(&b));
    assert!(ma.iter().all(|x| x.1.is_some()));
    // 同じ組で同じ評価関数（置いた後のプロジェクトが同じ）
    assert_eq!(ma, mb);
    for i in 0..a.count() {
        assert_eq!(
            serde_json::to_value(a.project(i).unwrap()).unwrap(),
            serde_json::to_value(b.project(i).unwrap()).unwrap()
        );
    }
}

#[test]
fn ideal_lens_default_filter_is_around_its_focal_length() {
    let c = cat();
    let s = SwapSearch::new(
        &with_ideal(100.0, 0.0),
        &env(),
        &c,
        spec(vec![slot("A", &[], true, None)]),
    )
    .unwrap();
    let names: Vec<(String, bool)> = s.picks[0]
        .iter()
        .map(|p| (p.lens.part.clone(), p.reversed))
        .collect();
    assert_eq!(
        names,
        [
            ("PCX-100".to_string(), false),
            ("PCX-100".to_string(), true)
        ]
    );
    // filter.efl を書けばそれに従う
    let mut sl = slot("A", &[], false, None);
    sl.filter.efl = [Some(40.0), Some(80.0)];
    let s = SwapSearch::new(&with_ideal(100.0, 0.0), &env(), &c, spec(vec![sl])).unwrap();
    let mut names: Vec<String> = s.picks[0].iter().map(|p| p.lens.part.clone()).collect();
    names.sort();
    assert_eq!(names, ["ACH-45", "BCX-50", "MEN-75"]);
}

#[test]
fn ideal_lens_thickness_becomes_air_after_the_lens() {
    let c = cat();
    let s = SwapSearch::new(
        &with_ideal(100.0, 2.5),
        &env(),
        &c,
        spec(vec![slot("A", &["PCX-100"], false, None)]),
    )
    .unwrap();
    let p = s.project(0).unwrap();
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["blocks"][2]["type"], "lens");
    assert_eq!(v["blocks"][2]["id"], "A");
    assert_eq!(v["blocks"][3], json!({"type": "air", "t": 2.5}));
    assert_eq!(v["blocks"][4]["id"], "gap");
}

#[test]
fn pair_slot_composite_focal_length_and_written_project() {
    let c = cat();
    let pair = Pair::default();
    let s = SwapSearch::new(
        &with_ideal(50.0, 0.0),
        &env(),
        &c,
        spec(vec![slot("A", &[], true, Some(pair.clone()))]),
    )
    .unwrap();
    // 合成の焦点距離が 45〜55 mm の組: PCX-100 の 2 枚（向きの 4 通り）だけ
    assert!(!s.picks[0].is_empty());
    for p in &s.picks[0] {
        let (b, _) = p.second.as_ref().unwrap();
        assert_eq!(
            (p.lens.part.as_str(), b.part.as_str()),
            ("PCX-100", "PCX-100")
        );
        assert!((45.0..=55.0).contains(&p.efl), "{}", p.efl);
    }
    // 合成の焦点距離は、置いた 2 枚だけの系（間の空気は初期値）の近軸の値
    let look = |v: &str, q: &str| c.zmx(v, q);
    let e = Env {
        catalog: Some(&look),
        ..env()
    };
    for (i, p) in s.picks[0].iter().enumerate() {
        let mut q = serde_json::to_value(s.project(i).unwrap()).unwrap();
        let blocks = q["blocks"].as_array().unwrap().clone();
        let group = blocks.iter().find(|b| b["id"] == "A").unwrap().clone();
        assert_eq!(group["type"], "group");
        let ids: Vec<&str> = group["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["A-1", "A-gap", "A-2"]);
        assert_eq!(group["blocks"][1]["t"], 1.0);
        q["blocks"] = json!([blocks[0], blocks[1], group, {"type": "air", "t": 40}]);
        let only = Project::from_json(&q.to_string()).unwrap();
        let sys = expand(&only, &e, &ExpandOpts::default()).unwrap().system;
        let efl = sys.paraxial().efl;
        assert!((efl - p.efl).abs() < 1e-9 * efl.abs(), "{efl} {}", p.efl);
    }
    // 探索: 間の空気は変数、最良の組のプロジェクトに最適化した値が入る
    let r = s.run(Some(2));
    let best = &r[0];
    let fit = best.fit.as_ref().unwrap();
    let names: Vec<&str> = fit.vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["gap.t", "bfl.t", "A-gap.t"]);
    let lens = &best.lenses[0];
    assert_eq!(lens.second.as_ref().unwrap().part, "PCX-100");
    let (p, notes) = s.fitted_project(best).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let x = |n: &str| fit.vars.iter().find(|v| v.name == n).unwrap().x.unwrap();
    let mut gaps = Vec::new();
    fn walk(bs: &[Block], out: &mut Vec<(String, f64)>) {
        for b in bs {
            match b {
                Block::Air { id, t, .. } if !id.is_empty() => out.push((id.clone(), *t)),
                Block::Group { blocks, .. } => walk(blocks, out),
                _ => {}
            }
        }
    }
    walk(&p.blocks, &mut gaps);
    for (id, t) in &gaps {
        assert_eq!(*t, x(&format!("{id}.t")), "{id}");
    }
    assert_eq!(gaps.len(), 3);
    // 書き出したプロジェクトの評価関数は探索の値と同じ
    let sys = expand(&p, &e, &ExpandOpts::default()).unwrap().system;
    let mut pr = lensbench_optim::Problem::new(vec![sys]);
    pr.add_default(
        lensbench_optim::DefaultMerit::Spot,
        3,
        lensbench_analysis::sweep::RmsRef::Centroid,
    );
    let m = pr.merit(&[]).unwrap();
    let want = fit.merit.unwrap();
    assert!((m - want).abs() < 1e-9 * want, "{m} {want}");
}

#[test]
fn different_pairs_and_errors() {
    let c = cat();
    let pr = Pair {
        same: false,
        ..Default::default()
    };
    let mut sl = slot("A", &["PCX-100", "MEN-75", "BCX-50"], false, Some(pr));
    sl.filter.efl = [Some(20.0), Some(60.0)];
    let s = SwapSearch::new(&with_ideal(50.0, 0.0), &env(), &c, spec(vec![sl])).unwrap();
    let pairs: Vec<(String, String)> = s.picks[0]
        .iter()
        .map(|p| {
            (
                p.lens.part.clone(),
                p.second.as_ref().unwrap().0.part.clone(),
            )
        })
        .collect();
    // 前後を入れ替えた組も別の組
    assert!(pairs.contains(&("PCX-100".into(), "MEN-75".into())));
    assert!(pairs.contains(&("MEN-75".into(), "PCX-100".into())));
    assert!(s.picks[0].iter().all(|p| (20.0..=60.0).contains(&p.efl)));

    let err = |p: &Project, sl: Slot| match SwapSearch::new(p, &env(), &c, spec(vec![sl])) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("no error"),
    };
    // 理想レンズでない面のブロック
    let mut v = base();
    v["blocks"][2] = json!({"type": "surfaces", "id": "A", "surfaces": [{"radius": 50}]});
    let p = Project::from_json(&v.to_string()).unwrap();
    assert!(err(&p, slot("A", &["PCX-100"], false, None)).contains("nor an ideal lens"));
    // 面の上書きのある理想レンズ
    let mut v = serde_json::to_value(with_ideal(50.0, 0.0)).unwrap();
    v["blocks"][2]["surface_edits"] = json!([{"surface": 0, "set": {"semi": 3}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    assert!(err(&p, slot("A", &["PCX-100"], false, None)).contains("surface edits"));
    // 間の空気の範囲
    let bad = Pair {
        gap: 20.0,
        ..Default::default()
    };
    assert!(err(
        &with_ideal(50.0, 0.0),
        slot("A", &["PCX-100"], false, Some(bad))
    )
    .contains("gap_range"));
    // 範囲に入る組が無い
    let mut sl = slot("A", &["BCX-50"], false, Some(Pair::default()));
    sl.filter.efl = [Some(200.0), Some(300.0)];
    assert!(err(&with_ideal(50.0, 0.0), sl).contains("no pairs"));
}

#[test]
fn ideal_lens_that_states_turn_off_or_change() {
    let c = cat();
    let err = |p: &Project| match SwapSearch::new(
        p,
        &env(),
        &c,
        spec(vec![slot("A", &["PCX-100"], false, None)]),
    ) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("no error"),
    };
    // 面の厚さのある理想レンズを外す状態: 外すと元は厚さごと消えるが、置いた後は後ろの空気が残るので断る
    let mut v = serde_json::to_value(with_ideal(100.0, 5.0)).unwrap();
    v["states"] = json!([{"name": "on"}, {"name": "off", "set": {"A": {"on": false}}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    assert!(err(&p).contains("can be turned off"), "{}", err(&p));
    // ブロックが OFF のときも
    let mut v = serde_json::to_value(with_ideal(100.0, 5.0)).unwrap();
    v["blocks"][2]["on"] = json!(false);
    v["blocks"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"type": "air", "t": 0}));
    let p = Project::from_json(&v.to_string()).unwrap();
    assert!(err(&p).contains("can be turned off"));
    // 厚さの無い理想レンズは外せてよく、外した状態の系は元の系と同じ（ブロックごと消える）
    let mut v = serde_json::to_value(with_ideal(100.0, 0.0)).unwrap();
    v["states"] = json!([{"name": "on"}, {"name": "off", "set": {"A": {"on": false}}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    let mut sp = spec(vec![slot("A", &["PCX-100"], false, None)]);
    sp.vars.clear();
    sp.states = vec!["on".into(), "off".into()];
    let s = SwapSearch::new(&p, &env(), &c, sp).unwrap();
    let look = |v: &str, q: &str| c.zmx(v, q);
    let e = Env {
        catalog: Some(&look),
        ..env()
    };
    let track = |p: &Project| {
        let sys = expand(&p.with_state("off").unwrap(), &e, &ExpandOpts::default())
            .unwrap()
            .system;
        (1..sys.image()).map(|j| sys.surfaces[j].t).sum::<f64>()
    };
    assert_eq!(track(&s.project(0).unwrap()), track(&p));
    // 理想レンズの面を変える状態は置いた玉に当たらないので断る
    let mut v = serde_json::to_value(with_ideal(100.0, 0.0)).unwrap();
    v["states"] =
        json!([{"name": "f80", "set": {"A": {"surfaces": [{"action": {"paraxial": {"f": 80}}}]}}}]);
    let p = Project::from_json(&v.to_string()).unwrap();
    assert!(err(&p).contains("state f80 changes it"), "{}", err(&p));
}
