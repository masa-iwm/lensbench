//! `lensbench_combo::combo_groups` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::{Combo, ElemKind, Pick};
use lensbench_combo::combo_tree::Loc;
use lensbench_combo::sys_parts::SysParts;

use lensbench_combo::combo_groups::*;

fn lenses(n: usize) -> Combo {
    Combo::with_elems((0..n).map(|_| Pick::new(ElemKind::Lens)).collect())
}

fn locs(r: std::ops::RangeInclusive<usize>) -> Vec<Loc> {
    r.map(|i| vec![i]).collect()
}

fn paths(c: &Combo) -> Vec<String> {
    (0..c.elems().len())
        .map(|i| c.group_path(&[i]).join("/"))
        .collect()
}

#[test]
fn make_nest_and_ungroup() {
    let mut c = lenses(4);
    c.make_group(&locs(1..=3), "G1").unwrap();
    assert_eq!(paths(&c), ["", "G1", "G1", "G1"]);
    // 内へ入れ子
    c.make_group(&locs(2..=3), "G2").unwrap();
    assert_eq!(paths(&c), ["", "G1", "G1/G2", "G1/G2"]);
    // 外へ入れ子（群を全部含む範囲）
    c.make_group(&locs(0..=3), "G0").unwrap();
    assert_eq!(paths(&c), ["G0", "G0/G1", "G0/G1/G2", "G0/G1/G2"]);
    // 群の一部だけにかかる範囲は断る
    assert!(c.make_group(&locs(0..=1), "X").is_err());
    assert!(c.make_group(&locs(1..=2), "X").is_err());
    // 同じ名前・要素の名前・空・/ は断る
    assert!(c.make_group(&locs(3..=3), "G1").is_err());
    let id = c.ids()[0].clone();
    assert!(c.make_group(&locs(3..=3), &id).is_err());
    assert!(c.make_group(&locs(3..=3), " ").is_err());
    assert!(c.make_group(&locs(3..=3), "a/b").is_err());
    // 続かない要素は断る
    assert!(c.make_group(&[vec![0], vec![2]], "X").is_err());
    // 解除: 中の要素・内側の群は残り、役割・移動も消える
    // 群にしたときに役割・移動の欄もできる
    let d = c.group_mut("G1").expect("G1 def");
    d.role = "zoom".into();
    assert!(c.group_settings("G1").is_some());
    c.ungroup("G1").unwrap();
    assert_eq!(paths(&c), ["G0", "G0", "G0/G2", "G0/G2"]);
    assert!(c.groups().iter().all(|g| g.name != "G1"));
    assert!(c.ungroup("G1").is_err());
    assert_eq!(c.group_names(), ["G0", "G2"]);
    assert_eq!(c.group_choices(&[2]), ["G0", "G0/G2"]);
}

#[test]
fn path_text() {
    assert_eq!(group_path_of(" G1 / G2 /"), ["G1", "G2"]);
    assert!(group_path_of("").is_empty());
}

/// 群の欄（要素ごとの群の道）で組み直す: 続く同じ名前の要素が 1 つの群、役割は名前で引き継ぐ。
/// 要素の名前と同じ名前は群にしない
#[test]
fn set_group_path_regroups() {
    let mut c = lenses(4);
    c.make_group(&locs(1..=2), "G1").unwrap();
    c.group_mut("G1").unwrap().role = "zoom".into();
    // 後の要素を同じ群へ
    c.set_group_path(&[3], vec!["G1".into()]);
    assert_eq!(paths(&c), ["", "G1", "G1", "G1"]);
    assert_eq!(c.group("G1").unwrap().role, "zoom");
    // 真ん中を内の群へ
    c.set_group_path(&[2], vec!["G1".into(), "G2".into()]);
    assert_eq!(paths(&c), ["", "G1", "G1/G2", "G1"]);
    // 真ん中を外すと、離れた続きは群にしない（最初の続きだけ）
    c.set_group_path(&[2], Vec::new());
    assert_eq!(paths(&c), ["", "G1", "", ""]);
    let id = c.ids()[0].clone();
    c.set_group_path(&[3], vec![id]);
    assert_eq!(paths(&c), ["", "G1", "", ""]);
}

/// 群の移動の行（群を番号で指す）は、群を作る・解除する・要素を消して群が無くなると今の番号へ付け替わる
#[test]
fn group_rows_follow_group_order() {
    let mut c = lenses(4);
    c.make_group(&locs(2..=3), "G2").unwrap();
    c.mc_rank.insert("shift:0".into(), 1);
    // 前に群を作ると G2 は 1 番に
    c.make_group(&locs(0..=0), "G1").unwrap();
    assert_eq!(c.groups()[1].name, "G2");
    assert!(c.mc_rank.contains_key("shift:1"), "{:?}", c.mc_rank);
    c.ungroup("G1").unwrap();
    assert!(c.mc_rank.contains_key("shift:0"), "{:?}", c.mc_rank);
    c.remove_elem(3);
    c.remove_elem(2);
    assert!(c.groups().is_empty());
    assert!(c.mc_rank.is_empty(), "{:?}", c.mc_rank);
}

/// 入れ子の群は入れ子の群のブロックに書かれ（最後の要素の後の空気は群の外）、開き直すと同じ道に戻る。
/// 内の群の状態の移動もプロジェクトで効く
#[test]
fn nested_groups_round_trip_and_move() {
    let mut c = lenses(4);
    for i in 0..c.elems().len() {
        c.set_air_after(i, 5.0 + i as f64);
    }
    c.make_group(&locs(1..=3), "G1").unwrap();
    c.make_group(&locs(2..=3), "G2").unwrap();
    c.push_state("tele");
    c.group_mut("G2").expect("G2 def").role = "focus".into();
    c.set_state_item("tele", "G2", "shift", Some(serde_json::json!(1.5)));
    let v = c.project();
    let b = v["blocks"].as_array().unwrap();
    let g1 = b.iter().find(|x| x["id"] == "G1").expect("G1");
    assert_eq!(g1["type"], "group");
    let inner = g1["blocks"].as_array().unwrap();
    // L2・空気・G2（L3・空気・L4）。G2 の後の空気は G1 の外
    assert_eq!(inner.len(), 3, "{inner:?}");
    assert_eq!(inner[2]["type"], "group");
    assert_eq!(inner[2]["id"], "G2");
    assert_eq!(inner[2]["role"], "focus");
    assert_eq!(inner[2]["blocks"].as_array().unwrap().len(), 3);
    assert_eq!(v["states"][0]["set"]["G2"]["shift"], 1.5);
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let back = Combo::from_project(&v, &root).unwrap();
    assert_eq!(paths(&back), paths(&c));
    assert_eq!(back.group("G2").map(|g| g.role.as_str()), Some("focus"));
    // 状態 tele で G2 が 1.5 動く（前の空気が増え、後の空気が減る）
    let pr = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let (a, t) = (sys(None), sys(Some("tele")));
    let d: Vec<f64> = a
        .surfaces
        .iter()
        .zip(&t.surfaces)
        .map(|(x, y)| y.t - x.t)
        .filter(|x| x.abs() > 1e-12)
        .collect();
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(
        (d[0] - 1.5).abs() < 1e-12 && (d[1] + 1.5).abs() < 1e-12,
        "{d:?}"
    );
}

/// 入れ子の群（G1 の中に G2）を名前で引く: 最適化の変数・ズーム軌跡の解くパラメータ（`G1.shift`・`G2.shift`）と
/// 公差の群の公差（偏心・傾き）が内側・外側のどちらの群でも効き、役割は両方に付けて保存・読込で残る
#[test]
fn nested_groups_by_name_in_optimize_zoom_and_tolerance() {
    let mut c = lenses(4);
    for i in 0..c.elems().len() {
        c.set_air_after(i, 5.0 + i as f64);
    }
    c.make_group(&locs(1..=3), "G1").unwrap();
    c.make_group(&locs(2..=3), "G2").unwrap();
    c.set_state_names(&["wide", "tele"]);
    for (name, role) in [("G1", "zoom"), ("G2", "focus")] {
        c.group_mut(name).expect("group def").role = role.into();
    }
    let v = c.project();
    // 役割は入れ子の両方に付き、開き直しても残る
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let back = Combo::from_project(&v, &root).unwrap();
    let role = |n: &str| back.group(n).map(|g| g.role.clone());
    assert_eq!(role("G1").as_deref(), Some("zoom"));
    assert_eq!(role("G2").as_deref(), Some("focus"));
    let pr = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state: Option<&str>| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let s = sys(None);
    // 系の群は入れ子の範囲（G2 は G1 の中）
    let span = |n: &str| {
        let u = s.find_unit(n).unwrap_or_else(|| panic!("unit {n}"));
        s.units[u].spans.clone()
    };
    let (g1, g2) = (span("G1"), span("G2"));
    assert_eq!(g1.len(), 1);
    assert_eq!(g2.len(), 1);
    assert!(g1[0][0] < g2[0][0] && g2[0][1] <= g1[0][1], "{g1:?} {g2:?}");
    // 名前で引いた移動: 前の間隔（群の最初の面の前）に足し、後の間隔（群の最後の面）から引く
    let moved = |name: &str| -> Vec<(usize, f64)> {
        let p = s.param(name).unwrap();
        let t = s.with_params(&[(p, 1.0)]).unwrap();
        s.surfaces
            .iter()
            .zip(&t.surfaces)
            .enumerate()
            .map(|(j, (a, b))| (j, b.t - a.t))
            .filter(|x| x.1.abs() > 1e-12)
            .collect()
    };
    for (name, sp) in [("G1.shift", g1[0]), ("G2.shift", g2[0])] {
        let d = moved(name);
        assert_eq!(d.len(), 2, "{name} {d:?}");
        assert_eq!(d[0].0, sp[0] - 1, "{name} {d:?}");
        assert!((d[0].1 - 1.0).abs() < 1e-12, "{name} {d:?}");
        assert_eq!(d[1].0, sp[1], "{name} {d:?}");
        assert!((d[1].1 + 1.0).abs() < 1e-12, "{name} {d:?}");
    }
    // 最適化の変数・ズーム軌跡の解くパラメータとして読める
    let o: lensbench_design::dls_spec::OptimizeParams = lensbench_design::dls_spec::read(
        &serde_json::json!({"vars": ["G1.shift", "G2.shift=-2:2"], "merit": "none"}),
    )
    .unwrap();
    let (prob, _) = o.problem(vec![s.clone()]).unwrap();
    assert_eq!(prob.vars.len(), 2);
    let z: lensbench_design::dls_spec::ZoomParams =
        lensbench_design::dls_spec::read(&serde_json::json!({"vars": ["G1.shift", "G2.shift"]}))
            .unwrap();
    let states = [sys(Some("wide")), sys(Some("tele"))];
    z.spec(&states, &["wide".into(), "tele".into()]).unwrap();
    // 公差の群の公差は内側・外側の群の名前で引け、群ごとの偏心・傾きになる
    let spec = lensbench_design::tolerance::spec_from_json(
        &serde_json::json!({
            "preset": "none",
            "groups": {"G1": {"decenter": 0.1}, "G2": {"tilt": 0.2}},
        }),
        vec![s.clone()],
        &Default::default(),
    )
    .unwrap();
    let labels: Vec<&str> = spec.tols.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(
        labels,
        ["G2 tilt x", "G2 tilt y", "G1 decenter x", "G1 decenter y"]
    );
    let unit_of = |label: &str| {
        let t = spec.tols.iter().find(|t| t.label == label).unwrap();
        t.params[0].unit_index().map(|u| s.units[u].name.clone())
    };
    assert_eq!(unit_of("G1 decenter x").as_deref(), Some("G1"));
    assert_eq!(unit_of("G2 tilt x").as_deref(), Some("G2"));
    // 外側の群の偏心は内側の群の面も一緒に動かす
    let p = s.param("G1.dx").unwrap();
    let t = s.with_params(&[(p, 0.1)]).unwrap();
    let x = |sys: &lensbench_core::System, j: usize| sys.frames().surf[j].expect("frame").o[0];
    let j = g2[0][0];
    assert!((x(&t, j) - x(&s, j) - 0.1).abs() < 1e-9);
}

/// 内側の群が外側の群の途中にある形（G1 = L2〜L5 の中に G2 = L3〜L4）: G2 の後の間隔は G1 の中に残り、
/// `G2.shift` は G1 の中の 2 つの間隔だけを動かす（G1 の前後の間隔は変えない）。状態の移動も同じ
#[test]
fn nested_group_in_the_middle_moves_inside() {
    let mut c = lenses(5);
    for i in 0..c.elems().len() {
        c.set_air_after(i, 5.0 + i as f64);
    }
    c.make_group(&locs(1..=4), "G1").unwrap();
    c.make_group(&locs(2..=3), "G2").unwrap();
    assert_eq!(paths(&c), ["", "G1", "G1/G2", "G1/G2", "G1"]);
    c.push_state("tele");
    c.set_state_item("tele", "G2", "shift", Some(serde_json::json!(1.5)));
    let v = c.project();
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let back = Combo::from_project(&v, &root).unwrap();
    assert_eq!(paths(&back), paths(&c));
    let pr = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let sys = |state: Option<&str>| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state,
                ..Default::default()
            },
        )
        .unwrap()
        .system
    };
    let s = sys(None);
    let span = |n: &str| {
        let u = s.find_unit(n).unwrap_or_else(|| panic!("unit {n}"));
        s.units[u].spans[0]
    };
    let (g1, g2) = (span("G1"), span("G2"));
    assert!(g1[0] < g2[0] && g2[1] < g1[1], "{g1:?} {g2:?}");
    let diff = |t: &lensbench_core::System| -> Vec<(usize, f64)> {
        s.surfaces
            .iter()
            .zip(&t.surfaces)
            .enumerate()
            .map(|(j, (a, b))| (j, b.t - a.t))
            .filter(|x| x.1.abs() > 1e-12)
            .collect()
    };
    let by_name = |name: &str| {
        let p = s.param(name).unwrap();
        diff(&s.with_params(&[(p, 1.0)]).unwrap())
    };
    for (name, sp, d) in [("G1.shift", g1, 1.0), ("G2.shift", g2, 1.0)] {
        let m = by_name(name);
        assert_eq!(m.len(), 2, "{name} {m:?}");
        assert_eq!((m[0].0, m[1].0), (sp[0] - 1, sp[1]), "{name} {m:?}");
        assert!(
            (m[0].1 - d).abs() < 1e-12 && (m[1].1 + d).abs() < 1e-12,
            "{name} {m:?}"
        );
    }
    // G2 の後の間隔（G2 の最後の面）は G1 の中
    assert!(g2[1] < g1[1]);
    let m = diff(&sys(Some("tele")));
    assert_eq!(m.len(), 2, "{m:?}");
    assert_eq!((m[0].0, m[1].0), (g2[0] - 1, g2[1]), "{m:?}");
    assert!(
        (m[0].1 - 1.5).abs() < 1e-12 && (m[1].1 + 1.5).abs() < 1e-12,
        "{m:?}"
    );
}

/// 群の木はプロジェクト（群のブロック）で往復する（要素はそのまま、群は群の欄）
#[test]
fn group_tree_round_trips_in_the_project() {
    let mut c = lenses(4);
    c.make_group(&locs(1..=3), "G1").unwrap();
    c.make_group(&locs(2..=3), "G2").unwrap();
    c.group_mut("G2").unwrap().shift = 1.5;
    c.freeze_ids();
    let v = c.project();
    assert_eq!(v["blocks"][4]["id"], "G1", "{v}");
    let back = Combo::from_project(&v, std::path::Path::new("")).unwrap();
    assert_eq!(back.project(), v);
    assert_eq!(back.group("G2").map(|g| g.shift), Some(1.5));
}

/// 分岐を作る BS（群の先頭・途中）は群から出て、後の要素は口の先へ移る。組合せを読み直すときの並べ直し
/// （分岐のある BS の後の要素を口の先へ）でも同じ
#[test]
fn a_branching_splitter_leaves_its_group() {
    for first in [true, false] {
        let mut c = Combo::with_elems(vec![
            Pick::new(ElemKind::Plate),
            Pick::new(ElemKind::Splitter),
            Pick::new(ElemKind::Plate),
        ]);
        let range = if first { locs(1..=2) } else { locs(0..=1) };
        c.make_group(&range, "G").unwrap();
        c.set_branched(&[1], true);
        assert!(c.group_path(&[1]).is_empty(), "first {first}");
        assert_eq!(c.elems().len(), 2, "first {first}");
        let b = &c.project()["blocks"];
        let bs = b
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["type"] == "splitter")
            .expect("BS at the top");
        assert!(bs.get("ports").is_some(), "first {first}");
        // 群は残る（群の先頭の BS なら後ろの要素で口の先に、途中なら前の部分で）
        assert_eq!(c.group_names(), ["G"], "first {first}");
    }
    // 並べ直し: 群の先頭の分岐のある BS の後に要素が残る形
    let mut c = Combo::with_elems(vec![
        Pick::new(ElemKind::Plate),
        Pick::new(ElemKind::Splitter),
        Pick::new(ElemKind::Plate),
    ]);
    c.make_group(&locs(1..=2), "G").unwrap();
    c.get_mut(&[1])
        .unwrap()
        .ports_mut()
        .extend(vec![Default::default(); 3]);
    c.normalize();
    assert!(c.group_path(&[1]).is_empty());
    assert_eq!(c.elems().len(), 2);
    assert!(c.elems()[1].is_branched());
}

/// 分岐を作る BS のすぐ後から始まる群は、群のまま口の先へ移る（並べ直しでも）
#[test]
fn a_group_after_a_branching_splitter_moves_into_the_port() {
    let three = || {
        let mut c = Combo::with_elems(vec![
            Pick::new(ElemKind::Splitter),
            Pick::new(ElemKind::Plate),
            Pick::new(ElemKind::Plate),
        ]);
        c.make_group(&locs(1..=2), "G").unwrap();
        c
    };
    let mut c = three();
    c.set_branched(&[0], true);
    assert_eq!(c.elems().len(), 1);
    let port = usize::from(c.elems()[0].bs().arm_r);
    assert_eq!(c.group_path(&[0, port, 0]), ["G"]);
    assert_eq!(c.group_path(&[0, port, 1]), ["G"]);
    let mut c = three();
    c.get_mut(&[0])
        .unwrap()
        .ports_mut()
        .extend(vec![Default::default(); 3]);
    c.normalize();
    assert_eq!(c.elems().len(), 1);
    assert_eq!(c.group_path(&[0, port, 0]), ["G"]);
}

/// 群が BS とその後ろの要素だけなら、分岐を作ると BS は群の前へ出て、群は役割・移動のまま口の先へ移る（並べ直しでも）
#[test]
fn a_group_led_by_a_branching_splitter_moves_into_the_port() {
    let three = || {
        let mut c = Combo::with_elems(vec![
            Pick::new(ElemKind::Splitter),
            Pick::new(ElemKind::Plate),
            Pick::new(ElemKind::Plate),
        ]);
        c.make_group(&locs(0..=2), "G").unwrap();
        let g = c.group_mut("G").unwrap();
        g.role = "focus".into();
        g.shift = 1.5;
        c
    };
    let mut c = three();
    c.set_branched(&[0], true);
    let port = usize::from(c.elems()[0].bs().arm_r);
    assert!(c.group_path(&[0]).is_empty());
    assert_eq!(c.group_path(&[0, port, 0]), ["G"]);
    assert_eq!(c.group_path(&[0, port, 1]), ["G"]);
    let g = c.group("G").expect("G");
    assert_eq!((g.role.as_str(), g.shift), ("focus", 1.5));
    let mut c = three();
    c.get_mut(&[0])
        .unwrap()
        .ports_mut()
        .extend(vec![Default::default(); 3]);
    c.normalize();
    assert!(c.group_path(&[0]).is_empty());
    assert_eq!(c.group_path(&[0, port, 1]), ["G"]);
    assert_eq!(c.group("G").map(|g| g.shift), Some(1.5));
}

/// 群のブロックの表示の名前（`name`）は、開いて書き出しても残る（前は落ちた）
#[test]
fn group_label_round_trips() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let f = root.join("examples/projects/P6_states_focus_group.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["blocks"][0]["name"] = "Front group".into();
    let c = Combo::from_project(&v, f.parent().unwrap()).unwrap();
    assert_eq!(c.groups()[0].label, "Front group");
    let p = serde_json::to_value(c.to_project().unwrap()).unwrap();
    assert_eq!(p["blocks"][0]["name"], "Front group");
}
