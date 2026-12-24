//! 群に入れても入れなくても、光の通る面の並びは同じ: 往復（鏡の `back`、分岐のある BS の口 A）と合流（`join`・輪）の経路が
//! 群の外のブロックへ続く。群の id で保持した部品も、BS の id で保持したときと同じ面を保持する
use lensbench_project::{expand, paths, Env, ExpandOpts, Expansion, Project};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn project(blocks: &str, rest: &str) -> Project {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 4}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {blocks}]{rest}}}"#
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

const FORMS: [&str; 3] = ["ideal", "plate", "cube"];

fn bs(id: &str, form: &str, ports: &str) -> String {
    let angle = if form == "cube" {
        ""
    } else {
        r#", "angle": [45, 0]"#
    };
    format!(
        r#"{{"type": "splitter", "id": "{id}", "form": "{form}", "size": 25.4, "thickness": 3, "glass": "N-BK7"{angle}{ports}}}"#
    )
}

fn lens(id: &str, r: f64) -> String {
    format!(
        r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{{"radius": {r}, "t": 4, "medium": "N-BK7"}}, {{}}]}}}},
        {{"type": "air", "t": 10}}"#
    )
}

fn back(id: &str) -> String {
    format!(
        r#"{{"type": "air", "t": 50}}, {{"type": "mirror", "id": "{id}", "back": true, "surface": {{"semi": 15}}}}"#
    )
}

fn fold(id: &str, a: f64) -> String {
    format!(
        r#"{{"type": "air", "t": 50}}, {{"type": "mirror", "id": "{id}", "fold": [{a}, 0], "surface": {{"semi": 15}}}},
        {{"type": "air", "t": 50}}"#
    )
}

/// 系の種類ごとに、群（`<`〜`>`、入れ子は `<<`）を置く所の印を付けたブロックの並び
fn layouts(form: &str) -> Vec<(&'static str, String)> {
    let arms = format!(
        r#", "ports": {{"b": [{}], "c": [{}], "d": [{{"type": "air", "t": 20}}]}}"#,
        back("E"),
        back("F")
    );
    let b2 = bs("B", form, "");
    let mz = |b: &str| {
        let ports = format!(
            r#", "ports": {{"b": [{}, {b}], "c": [{}, {{"type": "join", "splitter": "B", "port": "d"}}]}}"#,
            fold("M1", 45.0),
            fold("M2", -45.0)
        );
        bs("B0", form, &ports)
    };
    let (l0, l1, l2) = (lens("L0", 80.0), lens("L1", 90.0), lens("L2", 70.0));
    // 傾けてずらした群。中の面の並びは、前の媒質（ガラス）を継ぐ
    let moved = format!(
        r#"{{"type": "group", "id": "W", "tilt": [1, 0, 0], "decenter": [0, 1], "blocks": [{l2},
        {{"type": "surfaces", "id": "S1", "surfaces": [{{"radius": 80}}]}}, {{"type": "air", "t": 4, "medium": "N-BK7"}},
        {{"type": "surfaces", "id": "S2", "surfaces": [{{"radius": -90}}]}}, {{"type": "air", "t": 3, "medium": "F2"}},
        {{"type": "surfaces", "id": "S3", "surfaces": [{{"radius": 200}}]}}, {{"type": "air", "t": 10}}]}}"#
    );
    vec![
        (
            "round trip behind a moved group",
            format!("{moved}, <{l1}, {}>", back("E")),
        ),
        (
            "round trip through a moved group inside",
            format!("{l0}, <{moved}, {l1}, <{}>>", back("E")),
        ),
        (
            "branched, behind a moved group",
            format!("{moved}, <{l1}, {}>", bs("B", form, &arms)),
        ),
        ("round trip", format!("{l0}, <{l1}, {}>, {l2}", back("E"))),
        (
            "nested round trip",
            format!("{l0}, <{l1}, <{}>, {l2}>, {}", back("E"), lens("L3", 60.0)),
        ),
        (
            "branched",
            format!("{l0}, <{l1}, {}>", bs("B", form, &arms)),
        ),
        (
            "branched, nested",
            format!("{l0}, <{l1}, <{}>>", bs("B", form, &arms)),
        ),
        (
            "mirror after the group",
            format!("{l0}, <{l1}, {b2}>, {}", back("E")),
        ),
        ("join", mz(&format!("<{b2}, {l1}>, {l0}"))),
        ("join in the middle", mz(&format!("<{l1}, {b2}>, {l0}"))),
        ("join, nested", mz(&format!("<{l2}, <{b2}>, {l1}>, {l0}"))),
        (
            "ring",
            format!(
                r#"<{b2}>, {}, {}, {}, {{"type": "join", "splitter": "B", "port": "c"}}"#,
                fold("M1", 45.0),
                fold("M2", 45.0),
                fold("M3", 45.0)
            ),
        ),
    ]
}

/// 外の群（G0）の中のブロック
fn members(what: &str) -> &'static [&'static str] {
    match what {
        "round trip" | "round trip behind a moved group" => &["L1", "E"],
        "round trip through a moved group inside" => &["W", "L1", "E"],
        "nested round trip" => &["L1", "E", "L2"],
        "branched" | "branched, nested" | "branched, behind a moved group" => {
            &["L1", "B", "E", "F"]
        }
        "join, nested" => &["L2", "B", "L1"],
        "ring" => &["B"],
        _ => &["B", "L1"],
    }
}

/// `holds` に書く id の並び
fn ids_of(what: &str) -> String {
    let v: Vec<String> = members(what).iter().map(|b| format!("{b:?}")).collect();
    v.join(", ")
}

/// 印を群にする（on が false なら外すだけ）。群の id は開く順に G0・G1…
fn grouped(blocks: &str, on: bool) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in blocks.chars() {
        match c {
            '<' if on => {
                out.push_str(&format!(r#"{{"type": "group", "id": "G{n}", "blocks": ["#));
                n += 1;
            }
            '>' if on => out.push_str("]}"),
            '<' | '>' => {}
            _ => out.push(c),
        }
    }
    out
}

/// 経路の全部。輪は、面に沿って来る経路が組めないので決めた経路だけ
fn all_paths(what: &str, p: &Project) -> Vec<String> {
    match what {
        "ring" => vec!["TT".into(), "TR".into()],
        _ if what.contains("round trip") => vec![String::new()],
        _ => paths(p, &env()).unwrap_or_else(|e| panic!("{what}: {e}")),
    }
}

/// 群の id を除いた、面ごとの出どころ
fn blocks_of(e: &Expansion) -> Vec<Vec<String>> {
    let named = |o: &lensbench_project::SurfOrigin| {
        o.blocks
            .iter()
            .filter(|b| !b.starts_with('G'))
            .cloned()
            .collect()
    };
    e.map.iter().map(named).collect()
}

#[test]
fn grouping_blocks_does_not_change_the_light_path() {
    let mut n = 0;
    for form in FORMS {
        for (what, blocks) in layouts(form) {
            let flat = project(&grouped(&blocks, false), "");
            let group = project(&grouped(&blocks, true), "");
            let all = all_paths(what, &flat);
            assert_eq!(all, all_paths(what, &group), "{form} {what}");
            for path in &all {
                let at = format!("{form} {what} {path}");
                let a = run(&flat, path).unwrap_or_else(|e| panic!("{at}: {e}"));
                let b = run(&group, path).unwrap_or_else(|e| panic!("{at}: {e}"));
                assert_eq!(a.system.surfaces, b.system.surfaces, "{at}");
                assert_eq!(blocks_of(&a), blocks_of(&b), "{at}");
                n += 1;
            }
        }
    }
    assert!(n > 60, "{n}");
}

/// 群の面は群の中のブロックの面だけ（群の外へ出てたどった面は入らない）。合流で入った群も同じ
#[test]
fn a_group_owns_only_its_own_surfaces() {
    for form in FORMS {
        for (what, blocks) in layouts(form) {
            let p = project(&grouped(&blocks, true), "");
            let inside = members(what);
            for path in all_paths(what, &p) {
                let e = run(&p, &path).unwrap();
                for (j, o) in e.map.iter().enumerate() {
                    if e.system.surfaces[j].is_coord_break() || o.blocks.is_empty() {
                        continue;
                    }
                    let own = o.blocks.iter().any(|b| inside.contains(&b.as_str()));
                    let has = o.blocks.iter().any(|b| b == "G0");
                    // 途中から入る合流では、群の番号が合わないので群の名前では引けない（保持する素子にはなる）
                    let middle = path.starts_with('R')
                        && matches!(what, "join in the middle" | "join, nested");
                    // 合流で入って別の口から出る経路は、群の一部しか通らない
                    let part = path == "RT" && what == "join";
                    if own && (middle || part) {
                        continue;
                    }
                    assert_eq!(own, has, "{form} {what} {path}: surface {j} {:?}", o.blocks);
                }
            }
        }
    }
}

/// 群の id で保持した部品は、中のブロックの id を全部書いた部品と同じ面を保持する
#[test]
fn holding_a_group_holds_every_pass_of_its_blocks() {
    let part = |holds: &str| {
        format!(
            r#", "mechanics": [{{"name": "T", "mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 25.5}}], "length": 10,
            "outer_diameter": 30.5, "holds": {{"diameter": 25.5}}}}, "on": {{"block": "stop"}}, "holds": [{holds}]}}]"#
        )
    };
    for form in FORMS {
        for (what, blocks) in layouts(form) {
            let ids = ids_of(what);
            let blocks = grouped(&blocks, true);
            let (g, own) = (
                project(&blocks, &part(r#""G0""#)),
                project(&blocks, &part(&ids)),
            );
            for path in all_paths(what, &g) {
                let held = |p: &Project| {
                    let mut v = run(p, &path).unwrap().system.mechanics[0].holds.clone();
                    v.sort_unstable();
                    v
                };
                let v = held(&g);
                assert_eq!(v, held(&own), "{form} {what} {path}");
                assert!(!v.is_empty(), "{form} {what} {path}");
            }
        }
    }
}

/// 合流の経路の、群の面の上書き: 群の初めの BS から入れば直接の経路と同じ面に当たり、途中から入る経路で BS より後の面を
/// 変えるなら誤り（番号が合わない）。通らない面だけの上書きは、その経路では当てない
#[test]
fn group_edits_on_a_joined_path() {
    let edited = |what: &str, surface: usize, path: &str| {
        let (_, blocks) = (layouts("ideal").into_iter())
            .find(|x| x.0 == what)
            .unwrap();
        let edit = format!(
            r#""id": "G0", "surface_edits": [{{"surface": {surface}, "set": {{"radius": 55}}}}]"#
        );
        let blocks = grouped(&blocks, true).replace(r#""id": "G0""#, &edit);
        run(&project(&blocks, ""), path).map(|e| {
            (0..e.map.len())
                .filter(|&j| (e.system.surfaces[j].c.abs() - 1.0 / 55.0).abs() < 1e-12)
                .map(|j| e.map[j].blocks[0].clone())
                .collect::<Vec<_>>()
        })
    };
    // 群 [BS, L1]: 面 0 が BS、1・2 が L1
    for path in ["TT", "TR", "RR"] {
        assert_eq!(edited("join", 1, path).unwrap(), ["L1"], "{path}");
    }
    assert_eq!(edited("join", 0, "RT").unwrap(), ["B"]);
    assert!(edited("join", 1, "RT").unwrap().is_empty());
    // 群 [L1, BS]: 0・1 が L1、2 が BS
    assert_eq!(edited("join in the middle", 0, "TT").unwrap(), ["L1"]);
    assert!(edited("join in the middle", 0, "RR").unwrap().is_empty());
    let e = edited("join in the middle", 2, "RR").unwrap_err();
    assert!(e.contains("enters the group in the middle"), "{e}");
}

/// 動かした群の中の BS に合流して群の後ろへ続く形は、黙って短い系にせず誤りにする
#[test]
fn a_join_out_of_a_moved_group_is_an_error() {
    let (_, blocks) = (layouts("ideal").into_iter())
        .find(|x| x.0 == "join")
        .unwrap();
    for moved in [r#""shift": 3"#, r#""decenter": [0, 1]"#] {
        let b = grouped(&blocks, true).replace(r#""id": "G0""#, &format!(r#""id": "G0", {moved}"#));
        let e = run(&project(&b, ""), "RR").unwrap_err();
        assert!(
            e.contains("can't go on to the blocks after"),
            "{moved}: {e}"
        );
    }
}

/// 戻る鏡・分岐のある BS を持つカタログの品も、品の前のブロックを戻る。品の前のブロックは品の面に入らない
#[test]
fn light_returns_through_the_blocks_before_a_catalog_item() {
    let dir = std::env::temp_dir().join(format!("lb_item_return_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("items.json");
    let arms = format!(
        r#", "ports": {{"b": [{}], "c": [{}], "d": [{{"type": "air", "t": 20}}]}}"#,
        back("E"),
        back("F")
    );
    for (what, inner, all) in [
        (
            "round trip",
            format!("{}, {}", lens("L1", 90.0), back("E")),
            &[""][..],
        ),
        (
            "branched",
            format!("{}, {}", lens("L1", 90.0), bs("B", "ideal", &arms)),
            &["TT", "TR", "RT", "RR"][..],
        ),
    ] {
        std::fs::write(
            &cat,
            format!(
                r#"{{"items": {{"X": {{"glass_catalogs": ["SCHOTT"], "blocks": [{inner}]}},
                "Y": {{"glass_catalogs": ["SCHOTT"], "blocks": [{}, {{"type": "import", "id": "U", "source": {{"user": {{"path": "items.json", "item": "X"}}}}}}]}},
                "Z": {{"glass_catalogs": ["SCHOTT"], "blocks": [{}]}}}}}}"#,
                lens("L2", 70.0),
                lens("LZ", 60.0)
            ),
        )
        .unwrap();
        let import = |id: &str, item: &str| {
            format!(
                r#"{{"type": "import", "id": "{id}", "source": {{"user": {{"path": {:?}, "item": "{item}"}}}}}}"#,
                cat.to_string_lossy()
            )
        };
        // 品の前に、ほかの品も置く（品の外の基準のフォルダで引く）
        let flat = |mid: &str| format!("{}, {}, {mid}", lens("L0", 80.0), lens("LZ", 60.0));
        let items = |item: &str| {
            format!(
                "{}, {}, {}",
                lens("L0", 80.0),
                import("Z1", "Z"),
                import("T", item)
            )
        };
        let nested = format!("{}, {inner}", lens("L2", 70.0));
        for (item, want) in [("X", inner.clone()), ("Y", nested)] {
            for path in all {
                let at = format!("{what} {item} {path}");
                let a = run(&project(&flat(&want), ""), path).unwrap();
                let b =
                    run(&project(&items(item), ""), path).unwrap_or_else(|e| panic!("{at}: {e}"));
                assert_eq!(a.system.surfaces, b.system.surfaces, "{at}");
                // 品の前のレンズの面の上書きは、品から戻る光にも効く
                let edit = |s: String| {
                    let e =
                        r#""id": "L0", "surface_edits": [{"surface": 0, "set": {"radius": 55}}]"#;
                    run(&project(&s.replace(r#""id": "L0""#, e), ""), path)
                        .unwrap_or_else(|e| panic!("{at}: {e}"))
                };
                let (c, d) = (edit(flat(&want)), edit(items(item)));
                assert_ne!(c.system.surfaces, a.system.surfaces, "{at}");
                assert_eq!(c.system.surfaces, d.system.surfaces, "{at}");
                for (x, y) in a.map.iter().zip(&b.map) {
                    let outside = x.blocks.iter().any(|q| q == "L0" || q == "LZ");
                    let own = y.blocks.iter().any(|q| q == "T");
                    assert!(!(outside && own), "{at}: {:?} {:?}", x.blocks, y.blocks);
                    // 品の中のブロックへの道（`T/L1`）も、品の外のブロックには付かない
                    let path = y.blocks.iter().any(|q| q.starts_with("T/"));
                    assert!(!(outside && path), "{at}: {:?}", y.blocks);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 面の種類・材料・曲率・厚さと、大域の位置・向きが同じ（座標の計算の丸めの差だけ許す）
fn assert_same_place(a: &Expansion, b: &Expansion, at: &str) {
    let (p, q) = (&a.system.surfaces, &b.system.surfaces);
    assert_eq!(p.len(), q.len(), "{at}");
    let (f, g) = (a.system.frames(), b.system.frames());
    for (j, (x, y)) in p.iter().zip(q).enumerate() {
        assert_eq!((&x.comment, &x.mat), (&y.comment, &y.mat), "{at}: {j}");
        assert!(
            x.c == y.c && (x.t == y.t || (x.t - y.t).abs() < 1e-12),
            "{at}: {j}"
        );
        let (Some(u), Some(v)) = (&f.surf[j], &g.surf[j]) else {
            continue;
        };
        for i in 0..3 {
            assert!((u.o[i] - v.o[i]).abs() < 1e-9, "{at}: {j}");
            for k in 0..3 {
                assert!((u.r[i][k] - v.r[i][k]).abs() < 1e-12, "{at}: {j}");
            }
        }
    }
}

/// 群をカタログの品にしても、面の並びは品を開いて書いた系と同じで、品の id で保持した部品は中の素子の面を全部（2 回目・合流も）
/// 保持する。品の外から品の中の BS に合流する形は誤り（黙って短い系にしない）
#[test]
fn a_catalog_item_keeps_the_light_path_and_is_held_as_a_whole() {
    let dir = std::env::temp_dir().join(format!("lb_item_held_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("items.json");
    let part = |holds: &str| {
        format!(
            r#", "mechanics": [{{"name": "T", "mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 25.5}}], "length": 10,
            "outer_diameter": 30.5, "holds": {{"diameter": 25.5}}}}, "on": {{"block": "stop"}}, "holds": [{holds}]}}]"#
        )
    };
    let (mut same, mut refused) = (0, 0);
    for form in FORMS {
        for (what, blocks) in layouts(form) {
            let (a, z) = (blocks.find('<').unwrap(), blocks.rfind('>').unwrap());
            let flat = |s: &str| grouped(s, false);
            let inner = flat(&blocks[a + 1..z]);
            std::fs::write(
                &cat,
                format!(
                    r#"{{"items": {{"X": {{"glass_catalogs": ["SCHOTT"], "blocks": [{inner}]}}}}}}"#
                ),
            )
            .unwrap();
            let item = format!(
                r#"{}{{"type": "import", "id": "T", "source": {{"user": {{"path": {:?}, "item": "X"}}}}}}{}"#,
                &blocks[..a],
                cat.to_string_lossy(),
                &blocks[z + 1..]
            );
            let ids = ids_of(what);
            let open = project(&flat(&blocks), &part(&ids));
            let held = project(&item, &part(r#""T""#));
            for path in all_paths(what, &open) {
                let at = format!("{form} {what} {path}");
                let x = run(&open, &path).unwrap();
                match run(&held, &path) {
                    Ok(y) => {
                        assert_same_place(&x, &y, &at);
                        let v = |e: &Expansion| {
                            let mut v = e.system.mechanics[0].holds.clone();
                            v.sort_unstable();
                            v
                        };
                        assert_eq!(v(&x), v(&y), "{at}");
                        same += 1;
                    }
                    Err(e) => {
                        // 品の外の合流は品の中の BS に入れない（品の中の合流は同じ品の中の BS だけ）
                        assert!(e.contains("no BS B is placed"), "{at}: {e}");
                        assert!(what.contains("join") || what == "ring", "{at}: {e}");
                        refused += 1;
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(same > 50 && refused > 0, "{same} {refused}");
}

/// 群の中の品に動かした群があり、後ろに BS と動かした群があって戻る系でも、往路で通った群を引ける（写した並びと、読み直した
/// 品の中身を取り違えない）
#[test]
fn a_moved_group_in_an_item_is_found_again_on_the_return() {
    let dir = std::env::temp_dir().join(format!("lb_item_moved_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("items.json");
    let moved = |id: &str, r: f64| {
        format!(
            r#"{{"type": "group", "id": "{id}", "decenter": [0.3, -0.2], "blocks": [{}]}}"#,
            lens(&format!("L{id}"), r)
        )
    };
    let inner = moved("K1", 90.0);
    std::fs::write(
        &cat,
        format!(r#"{{"items": {{"X": {{"glass_catalogs": ["SCHOTT"], "blocks": [{inner}]}}}}}}"#),
    )
    .unwrap();
    let item = format!(
        r#"{{"type": "import", "id": "T", "source": {{"user": {{"path": {:?}, "item": "X"}}}}}}"#,
        cat.to_string_lossy()
    );
    for form in FORMS {
        let rest = format!(
            r#"{{"type": "air", "t": 14}}, {}, {{"type": "air", "t": 14}}, {}, {}"#,
            bs("B", form, ""),
            moved("K2", 130.0),
            back("E")
        );
        let flat = project(&format!("{inner}, {rest}"), "");
        for depth in 0..4 {
            let b = (0..depth).fold(item.clone(), |b, k| {
                format!(r#"{{"type": "group", "id": "G{k}", "blocks": [{b}]}}"#)
            });
            let p = project(&format!("{b}, {rest}"), "");
            for path in ["TT", "TR", "RT", "RR"] {
                let at = format!("{form} {depth} {path}");
                match (run(&flat, path), run(&p, path)) {
                    (Ok(x), Ok(y)) => assert_same_place(&x, &y, &at),
                    (x, y) => assert_eq!(x.err(), y.err(), "{at}"),
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 群の中のレンズで折り返す光束（`turn`）でも、群の id で保持した部品は中のレンズの id で保持したときと同じ面を保持する
#[test]
fn a_group_is_held_on_a_turned_path() {
    let part = |holds: &str| {
        format!(
            r#", "beams": [{{"name": "g", "turn": {{"block": "L2", "surface": 1}}}}],
            "mechanics": [{{"name": "T", "mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 25.5}}], "length": 10,
            "outer_diameter": 30.5, "holds": {{"diameter": 25.5}}}}, "on": {{"block": "stop"}}, "holds": [{holds}]}}]"#
        )
    };
    let blocks = format!(
        "{}, <{}, <{}>>, {}",
        lens("L0", 80.0),
        lens("L1", 90.0),
        lens("L2", 70.0),
        lens("L3", 60.0)
    );
    let of = |on: bool, holds: &str| {
        let o = ExpandOpts {
            state: Some("g"),
            ..Default::default()
        };
        let e = expand(&project(&grouped(&blocks, on), &part(holds)), &env(), &o).unwrap();
        let mut v = e.system.mechanics[0].holds.clone();
        v.sort_unstable();
        (v, e.system.surfaces.clone())
    };
    let (ids, flat) = of(false, r#""L1", "L2""#);
    let (group, surfaces) = of(true, r#""G0""#);
    assert_eq!(flat, surfaces);
    assert_eq!(ids, group);
    // L1 の 2 面・L2 の 2 面を往路に、L2 の面 0・L1 の 2 面を復路に
    assert_eq!(ids.len(), 7);
}

/// もう一度通るプリズム（`pass`）・品の中だけで閉じる合流・品のレンズでの折り返しでも、群・品の id の保持は、中のブロックの
/// id を並べたときと同じ面
#[test]
fn groups_and_items_are_held_on_every_kind_of_second_pass() {
    let dir = std::env::temp_dir().join(format!("lb_item_second_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("items.json");
    let part = |holds: &str, rest: &str| {
        format!(
            r#", {rest} "mechanics": [{{"name": "T", "mech": {{"bores": [{{"z0": 0, "z1": 10, "diameter": 25.5}}], "length": 10,
            "outer_diameter": 30.5, "holds": {{"diameter": 25.5}}}}, "on": {{"block": "stop"}}, "holds": [{holds}]}}]"#
        )
    };
    let item = |inner: &str| {
        std::fs::write(
            &cat,
            format!(
                r#"{{"items": {{"X": {{"glass_catalogs": ["SCHOTT"], "blocks": [{inner}]}}}}}}"#
            ),
        )
        .unwrap();
        format!(
            r#"{{"type": "import", "id": "T", "source": {{"user": {{"path": {:?}, "item": "X"}}}}}}"#,
            cat.to_string_lossy()
        )
    };
    let group = |inner: &str| format!(r#"{{"type": "group", "id": "G", "blocks": [{inner}]}}"#);
    let run = |blocks: &str, rest: &str, state: Option<&str>, path: Option<&str>| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "glass_catalogs": ["SCHOTT"], "aperture": {{"type": "epd", "value": 4}},
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {blocks}]{rest}}}"#
        ))
        .map_err(|e| e.to_string())?;
        let o = ExpandOpts {
            state,
            path,
            ..Default::default()
        };
        let e = expand(&p, &env(), &o).map_err(|e| e.to_string())?;
        let mut v = e.system.mechanics[0].holds.clone();
        v.sort_unstable();
        Ok::<_, String>((v, e.system.surfaces.len()))
    };
    let prism = r#"{"type": "prism", "id": "V", "kind": "right_angle", "mode": "retro", "size": 20, "length": 20, "offset": [0, 3], "glass": "N-BK7"}"#;
    let after = r#"{"type": "air", "t": 40}, {"type": "mirror", "id": "M", "surface": {"semi": 20}}, {"type": "air", "t": 40}, {"type": "pass", "id": "P", "prism": "V"}, {"type": "air", "t": 40}"#;
    let tail = r#"{"type": "air", "t": 30}"#;
    let flat = |s: &str| format!("{s}, {after}");
    // プリズムだけの群・品、`pass` まで入れた群・品
    let want = run(&flat(prism), &part(r#""V""#, ""), None, None).unwrap();
    assert_eq!(want.0.len(), 8);
    let got = run(&flat(&group(prism)), &part(r#""G""#, ""), None, None);
    assert_eq!(got.unwrap(), want);
    let all = format!("{prism}, {after}");
    let want = run(&all, &part(r#""V", "M""#, ""), None, None).unwrap();
    let got = run(&group(&all), &part(r#""G""#, ""), None, None);
    assert_eq!(got.unwrap(), want);
    let got = run(&item(&all), &part(r#""T""#, ""), None, None);
    assert_eq!(got.unwrap(), want);
    // レンズ 1 つの品での折り返し
    let l = lens("L", 70.0);
    let turned = |b: &str| {
        let beams =
            format!(r#""beams": [{{"name": "g", "turn": {{"block": "{b}", "surface": 1}}}}],"#);
        part(&format!("{b:?}"), &beams)
    };
    let want = run(&format!("{l}, {tail}"), &turned("L"), Some("g"), None).unwrap();
    assert_eq!(want.0.len(), 3);
    let got = run(
        &format!("{}, {tail}", item(&l)),
        &turned("T"),
        Some("g"),
        None,
    );
    assert_eq!(got.unwrap(), want);
    // 合流まで全部を入れた群・品
    for (what, blocks) in layouts("ideal") {
        let (ids, paths) = match what {
            "ring" => (r#""B", "M1", "M2", "M3""#, &["TT", "TR"][..]),
            "join" | "join in the middle" => (
                r#""B0", "M1", "M2", "B", "L1", "L0""#,
                &["TT", "TR", "RT", "RR"][..],
            ),
            _ => continue,
        };
        let b = grouped(&blocks, false);
        for path in paths {
            let want = run(&b, &part(ids, ""), None, Some(path)).unwrap();
            let got = run(&group(&b), &part(r#""G""#, ""), None, Some(path)).unwrap();
            assert_eq!(got, want, "{what} {path}");
            let got = run(&item(&b), &part(r#""T""#, ""), None, Some(path)).unwrap();
            assert_eq!(got, want, "{what} {path}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
