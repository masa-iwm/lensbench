//! 群の OFF（詰める・同じ長さの空気で残す）は、往路でも往路を戻る経路でも、群を消した並び・同じ長さの空気に替えた並びと同じ系になる
use lensbench_core::param::Kind;
use lensbench_project::rows::rows;
use lensbench_project::{expand, paths, Env, ExpandOpts, Expansion, Project};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    }
}

fn project(blocks: &str) -> Project {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 4}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {blocks}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{blocks}: {e}"))
}

fn run(p: &Project, path: &str) -> Result<Expansion, String> {
    let o = ExpandOpts {
        path: Some(path),
        ..Default::default()
    };
    expand(p, &env(), &o).map_err(|e| e.to_string())
}

fn lens(id: &str, r: f64) -> String {
    format!(
        r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{{"radius": {r}, "t": 4, "medium": "N-BK7"}}, {{}}]}}}}"#
    )
}

fn air(t: f64) -> String {
    format!(r#"{{"type": "air", "t": {t}}}"#)
}

fn back(id: &str) -> String {
    format!(
        r#"{{"type": "mirror", "id": "{id}", "back": true, "surface": {{"radius": -300, "semi": 15}}}}"#
    )
}

fn bs(id: &str, ports: &str) -> String {
    format!(
        r#"{{"type": "splitter", "id": "{id}", "form": "cube", "size": 20, "glass": "N-BK7"{ports}}}"#
    )
}

/// 群の中身と、まっすぐ通る長さ [mm]
fn contents() -> Vec<(&'static str, String, f64)> {
    let ports = |b: &str| format!(r#", "ports": {{"b": [{b}], "c": [{}]}}"#, air(9.0));
    vec![
        ("empty of elements", air(7.5), 7.5),
        ("lens", lens("X", 80.0), 4.0),
        (
            "air around a lens",
            format!("{}, {}, {}", air(2.0), lens("X", 80.0), air(3.0)),
            9.0,
        ),
        (
            "element OFF inside",
            format!(
                "{}, {}, {}",
                air(2.0),
                lens("X", 80.0).replace(r#""id": "X""#, r#""id": "X", "on": false"#),
                air(3.0)
            ),
            5.0,
        ),
        (
            "nested and moved",
            format!(
                r#"{}, {{"type": "group", "id": "H", "shift": 1.5, "tilt": [2, 1, 0], "decenter": [0.3, 0.2], "blocks": [{}, {}]}}, {}"#,
                air(2.0),
                lens("X", 80.0),
                air(3.0),
                lens("Y", -90.0)
            ),
            13.0,
        ),
        (
            "surface list",
            r#"{"type": "surfaces", "id": "X", "surfaces": [{"radius": 90, "t": 3}, {"t": 2.5}]}"#
                .into(),
            5.5,
        ),
        ("splitter", format!("{}, {}", air(2.0), bs("X", "")), 22.0),
        (
            "splitter with ports",
            format!(
                "{}, {}",
                air(2.0),
                bs("X", &ports(&format!("{}, {}", air(5.0), lens("Y", 60.0))))
            ),
            31.0,
        ),
    ]
}

/// 群を置く所（`#` が群）
fn layouts() -> Vec<(&'static str, String)> {
    let (l0, l1) = (lens("L0", 80.0), lens("L1", 90.0));
    let arms = format!(
        r#", "ports": {{"b": [{}, #, {}, {}], "c": [{}, {}], "d": [{}]}}"#,
        air(20.0),
        air(5.0),
        back("E"),
        air(30.0),
        back("F"),
        air(20.0)
    );
    vec![
        ("first", format!("#, {l1}")),
        (
            "one way",
            format!("{l0}, {}, #, {}, {l1}", air(3.0), air(4.0)),
        ),
        (
            "round trip",
            format!("{l0}, {}, #, {}, {}", air(3.0), air(4.0), back("E")),
        ),
        (
            "round trip, before every element",
            format!("#, {}, {}", l1, back("E")),
        ),
        (
            "round trip in a tilted group",
            format!(
                r#"{l0}, {{"type": "group", "id": "W", "tilt": [1, 0, 0], "decenter": [0, 1], "blocks": [{}, #, {}]}}, {}, {}"#,
                air(3.0),
                l1,
                air(4.0),
                back("E")
            ),
        ),
        ("in a port, both ways", format!("{l0}, {}", bs("B", &arms))),
        (
            "round trip through a BS",
            format!("{l0}, {}, #, {}, {}", bs("B", ""), air(4.0), back("E")),
        ),
    ]
}

/// 面ごとの形・厚さ・材質（足し算の丸めを落とす）
fn faces(e: &Expansion) -> Vec<String> {
    let r = |v: f64| {
        if v.is_finite() {
            format!("{:.9}", v + 0.0).replace("-0.000000000", "0.000000000")
        } else {
            v.to_string()
        }
    };
    (e.system.surfaces.iter())
        .map(|s| {
            format!(
                "{:?} {} {:?} {:?}",
                s.typ(),
                r(s.t),
                s.mat,
                s.is_coord_break().then(|| s.cb().map(r))
            )
        })
        .collect()
}

#[test]
fn a_group_that_is_off_is_the_same_as_no_group_or_air_of_its_length() {
    let mut n = 0;
    for (at, blocks) in layouts() {
        for (what, inside, len) in contents() {
            for shift in [0.0, 2.0] {
                for (off, same) in [("collapse", air(0.0)), ("air", air(len))] {
                    let g = format!(
                        r#"{{"type": "group", "id": "G", "on": false, "off": "{off}", "shift": {shift}, "tilt": [1, 0, 0], "blocks": [{inside}]}}"#
                    );
                    let (p, q) = (
                        project(&blocks.replace('#', &g)),
                        project(&blocks.replace('#', &same)),
                    );
                    let what = format!("{at}, {what}, {off}, shift {shift}");
                    let all = paths(&q, &env()).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert_eq!(
                        paths(&p, &env()).unwrap_or_else(|e| panic!("{what}: {e}")),
                        all,
                        "{what}"
                    );
                    for path in if all.is_empty() {
                        vec![String::new()]
                    } else {
                        all
                    } {
                        let (a, b) = (run(&p, &path), run(&q, &path));
                        let (a, b) = (
                            a.unwrap_or_else(|e| panic!("{what} {path}: {e}")),
                            b.unwrap(),
                        );
                        assert_eq!(faces(&a), faces(&b), "{what}, path {path}");
                        assert_eq!(
                            a.system.surfaces[0].t, b.system.surfaces[0].t,
                            "{what}, path {path}"
                        );
                        n += 1;
                    }
                }
            }
        }
    }
    assert!(n > 200, "{n}");
}

/// 行の間隔: 詰める OFF の群は、群を消した並びと同じ間隔になり（中の空気・移動は数えない）、内訳の和は間隔と同じ
#[test]
fn gaps_between_rows_leave_out_a_collapsed_group() {
    let gaps = |p: &Project| {
        // ON の行から次の ON の行までの間隔（先頭の前も）
        let mut v = vec![0.0];
        for (i, r) in rows(p).iter().enumerate() {
            let sum: f64 = r.after_parts.iter().map(|x| x.t).sum();
            assert_eq!(sum, r.after);
            if i == 0 {
                v[0] += r.before;
            }
            if r.on() {
                v.push(0.0);
            }
            *v.last_mut().unwrap() += r.after;
        }
        v
    };
    for (at, blocks) in layouts() {
        for (what, inside, _) in contents() {
            let of = |shift: f64| {
                format!(
                    r#"{{"type": "group", "id": "G", "on": false, "shift": {shift}, "blocks": [{inside}]}}"#
                )
            };
            let q = gaps(&project(&blocks.replace('#', &air(0.0))));
            for shift in [0.0, 2.0] {
                let p = gaps(&project(&blocks.replace('#', &of(shift))));
                assert_eq!(p, q, "{at}, {what}, shift {shift}");
            }
        }
    }
}

/// 光が合流で並びの途中に入り、往路で通っていない群を戻る
#[test]
fn a_group_kept_as_air_is_measured_on_the_way_back_when_the_way_out_did_not_pass_it() {
    let path_of = |x: &str| {
        // B0 の C の先から合流で B の口 D へ入り、反射して口 B の先の鏡で戻り、透過して口 A から x を戻る
        let b = bs(
            "B",
            &format!(
                r#", "tilt": [0, 0, 180], "ports": {{"b": [{}, {}]}}"#,
                air(10.0),
                back("E")
            ),
        );
        let ports = format!(
            r#", "ports": {{"b": [{}, {x}, {b}],
            "c": [{}, {{"type": "mirror", "id": "M1", "fold": [-45, 0]}}, {}, {{"type": "mirror", "id": "M2", "fold": [-45, 0]}}, {}, {{"type": "join", "splitter": "B", "port": "d"}}]}}"#,
            air(50.0),
            air(50.0),
            air(76.0),
            air(50.0)
        );
        project(&bs("B0", &ports))
    };
    let g = format!(
        r#"{{"type": "group", "id": "G", "on": false, "off": "air", "blocks": [{}, {}]}}"#,
        air(2.0),
        lens("X", 80.0)
    );
    let (p, q) = (path_of(&g), path_of(&air(6.0)));
    let mut n = 0;
    for path in ["TTT", "TTR", "RRT", "RRTT", "RRTR", "RTT"] {
        let (a, b) = (run(&p, path), run(&q, path));
        assert_eq!(a.as_ref().map(faces), b.as_ref().map(faces), "path {path}");
        n += usize::from(path.starts_with('R') && b.is_ok());
    }
    assert!(n > 0);
}

/// 往路を戻る経路で、群の中の空気の名前は残した間隔を指す（最適化で中の空気を変えると、OFF の状態の間隔も変わる）
#[test]
fn air_inside_a_group_kept_as_air_keeps_its_name_both_ways() {
    let p = project(&format!(
        r#"{}, {{"type": "group", "id": "G", "on": false, "off": "air", "blocks": [{{"type": "air", "id": "d", "t": 2}}, {}]}}, {}, {}"#,
        lens("L0", 80.0),
        lens("X", 80.0),
        air(4.0),
        back("E")
    ));
    let e = run(&p, "").unwrap();
    let at: Vec<usize> = (e.system.names.iter())
        .filter(|n| n.name == "d" && n.kept)
        .map(|n| n.param.index())
        .collect();
    // 名前は往路の間隔に付き、復路の間隔は往路につながっている
    let [out] = at[..] else { panic!("{at:?}") };
    let t = |j: usize| e.system.surfaces[j].t;
    let back = (e.system.pickups.iter()).find(|q| q.src == out && q.what == Kind::Thick);
    let back = back.unwrap_or_else(|| panic!("{:?}", e.system.pickups)).dst;
    assert_ne!(out, back);
    assert_eq!((t(out), t(back)), (10.0, -10.0));
}

#[test]
fn a_group_that_folds_or_returns_the_light_cannot_be_kept_as_air() {
    let two = format!(
        r#"{{"type": "mirror", "id": "M1", "fold": [45, 0]}}, {}, {{"type": "mirror", "id": "M2", "fold": [-45, 0]}}"#,
        air(10.0)
    );
    let prism = r#"{"type": "prism", "id": "P", "kind": "right_angle", "size": 10, "glass": "N-BK7", "offset": [0, 1]}"#;
    for (inside, why) in [
        (two.as_str(), "mirror"),
        (&back("M"), "mirror"),
        (prism, "prism"),
    ] {
        let of = |off: &str| {
            project(&format!(
                r#"{}, {{"type": "group", "id": "G", "on": false, "off": "{off}", "blocks": [{inside}]}}, {}"#,
                lens("L0", 80.0),
                lens("L1", 80.0)
            ))
        };
        let e = run(&of("air"), "").map(|_| ()).unwrap_err();
        assert!(
            e.contains(&format!("a block with a {why} can't be 'kept as air'")),
            "{e}"
        );
        assert_eq!(run(&of("collapse"), "").unwrap().system.surfaces.len(), 7);
    }
}
