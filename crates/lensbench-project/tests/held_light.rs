//! 機構部品が保持する素子の外（保持径の外）を通った光: 素子の種類（レンズ・接合・組・フィルタ・GRIN・ミラー・裏面鏡・薄い素子・
//! BS・プリズム）と面ごとに、素子の無い所を通った光線を通過に数えない
use lensbench_core::math::{add, col, dot, norm, scale, sub};
use lensbench_core::mech::{axis, clip_landings, clip_point, frames, vignetting};
use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_project::{expand, Env, ExpandOpts, Project};

fn env() -> Env<'static> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("examples/lenses/LBP"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

/// 素子を長さ 10 の筒で保持する（保持径 25.5、外径 30.5）
const TUBE: &str = r#"{"bores": [{"z0": 0, "z1": 10, "diameter": 25.5}], "length": 10, "outer_diameter": 30.5,
    "holds": {"diameter": 25.5, "seat_z": 1}}"#;
/// 45° の素子で光軸を折る部品
const FOLD: &str = r#"{"bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 15, "outer_diameter": 30,
    "holds": {"diameter": 25.5},
    "fold": {"z": 10, "angle": 90, "exit": {"bores": [{"z0": 13, "z1": 15, "diameter": 25.4}]}}}"#;
/// 光を分ける部品（素通りの口もある）
const CUBE: &str = r#"{"bores": [{"z0": 0, "z1": 4, "diameter": 25.4}, {"z0": 34, "z1": 38, "diameter": 25.4}],
    "length": 38, "outer_diameter": 38, "holds": {"diameter": 25.5},
    "fold": {"z": 19, "angle": 90, "through": true, "exit": {"bores": [{"z0": 15, "z1": 19, "diameter": 25.4}], "length": 19}}}"#;
/// 45° の素子の表が外に出たマウント
const BEHIND: &str = r#"{"bores": [{"z0": 0, "z1": 6, "diameter": 25.5}], "length": 25.7, "outer_diameter": 29.5,
    "holds": {"diameter": 25.5, "seat_z": 6, "seat_back": true}, "incidence": 45}"#;

/// ブロック `block`（id は E）を `mech` で保持し、直径 60 の平行光を入れた系
fn system(block: &str, mech: &str, path: Option<&str>) -> System {
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 60}},
        "fields": {{"points": [[0, 0]]}},
        "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}}, {block}, {{"type": "air", "t": 60}}],
        "mechanics": [{{"name": "T", "mech": {mech}, "holds": ["E"], "seat": true}}]}}"#
    ))
    .unwrap_or_else(|e| panic!("{block}: {e}"));
    let o = ExpandOpts {
        path,
        ..Default::default()
    };
    expand(&p, &env(), &o)
        .unwrap_or_else(|e| panic!("{block}: {e}"))
        .system
}

/// 切れた光線（面の番号、0 は通った）を、保持する面を外した系（部品の壁だけ）と、もとの系で。追跡・`vignetting`・`clip_point` が
/// 光線ごとに同じことも見る。3 つ目は部品も開口も見ない追跡の交点（追跡が止まった光線は None）
#[allow(clippy::type_complexity)]
fn trace(what: &str, s: &System) -> (Vec<usize>, Vec<usize>, Vec<Option<Vec<(usize, [f64; 3])>>>) {
    let (mut px, mut py) = (Vec::new(), Vec::new());
    for i in 0..41 * 41 {
        let (x, y) = ((i % 41) as f64 / 20.0 - 1.0, (i / 41) as f64 / 20.0 - 1.0);
        if x * x + y * y <= 1.0 {
            px.push(x);
            py.push(y);
        }
    }
    let run = |s: &System| {
        s.try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap()
    };
    let edited = |f: &dyn Fn(&mut lensbench_core::Prescription)| {
        let mut c = s.clone();
        c.edit(|p| {
            f(p);
            Ok(())
        })
        .unwrap();
        c
    };
    let t = run(s);
    let walls = run(&edited(&|p| {
        for m in &mut p.mechanics {
            m.holds.clear();
        }
    }));
    let free = edited(&|p| p.mech_clip = false)
        .try_trace(FieldSel::Index(0), &px, &py, None, None, true)
        .unwrap();
    let v = vignetting(s, &s.mechanics, &[0], &[0], &px, &py).unwrap();
    let fr = frames(s, &s.mechanics).unwrap();
    let lands = clip_landings(s, &s.mechanics, &fr);
    let mut pts = Vec::new();
    for i in 0..px.len() {
        if free.rays[i].status.code() != 0 {
            pts.push(None);
            continue;
        }
        let q = points(s, &free, i);
        if free.rays[i].vig == 0 {
            let c = clip_point(&q, &s.mechanics, &fr, &lands).map_or(0, |c| c.surface);
            assert_eq!(t.rays[i].vig, c, "{what}: 光線 {i}");
            assert_eq!(c == 0, v[0].state[i] == 0, "{what}: 光線 {i}");
        }
        pts.push(Some(q));
    }
    let vig = |r: &lensbench_core::system::Trace| r.rays.iter().map(|r| r.vig).collect();
    (vig(&walls), vig(&t), pts)
}

/// 半径を書いていない素子: 通るのは、部品の壁に当たらず、素子のどの面でも保持径の中を通った光線だけ（中の光線は 1 本も余計に
/// 切らない）。斜めの素子は、最初の面へ素子の軸に沿って戻した点を部品の軸から見る
#[test]
fn light_outside_a_held_element_without_a_radius_is_clipped() {
    let lens = |id: &str, faces: &str| {
        format!(r#"{{"type": "lens", "id": "{id}", "source": {{"surfaces": [{faces}]}}}}"#)
    };
    let group = |blocks: &str| format!(r#"{{"type": "group", "id": "E", "blocks": [{blocks}]}}"#);
    let thin =
        |f: &str| format!(r#"{{"type": "surfaces", "id": "E", "surfaces": [{{"action": {f}}}]}}"#);
    let plate = |split: &str| {
        format!(
            r#"{{"type": "splitter", "id": "E", "form": "plate", "angle": [45, 0], "thickness": 5, "glass": "N-BK7",
            "split_face": "{split}"}}"#
        )
    };
    let ideal = r#"{"type": "splitter", "id": "E", "form": "ideal", "angle": [45, 0]}"#.to_string();
    let bent = r#"{"type": "mirror", "id": "E", "fold": [45, 0]}"#.to_string();
    let single = r#"{"radius": 60, "t": 5, "medium": "N-BK7"}, {}"#;
    let window = r#"{"t": 2, "medium": "N-BK7"}, {}"#;
    let kind = lensbench_core::grin::GrinKind::Grad9 {
        mat: lensbench_core::grin::Grad9Mat {
            b: 1.6,
            c: 0.01,
            k0: 0.01,
            k1: 0.0,
            k2: 0.0,
        },
        tan: [0.0, 0.0],
    };
    let grin = lens(
        "E",
        &format!(
            r#"{{"t": 4, "medium": {{"grin": {{"name": "LBG9", "profile": {}, "dt": 0.5}}}}}}, {{}}"#,
            serde_json::to_string(&kind).unwrap()
        ),
    );
    // (名前, 素子, 部品, 経路, 素子の面の数)
    let cases: Vec<(&str, String, &str, Option<&str>, usize)> = vec![
        ("lens", lens("E", single), TUBE, None, 2),
        (
            "cemented doublet",
            lens(
                "E",
                r#"{"radius": 80, "t": 4, "medium": "N-BK7"}, {"radius": -90, "t": 2, "medium": 1.67}, {"radius": -200}"#,
            ),
            TUBE,
            None,
            3,
        ),
        (
            "aspheric lens",
            lens(
                "E",
                r#"{"radius": 60, "asph": [0, 1e-7], "t": 5, "medium": "N-BK7"}, {}"#,
            ),
            TUBE,
            None,
            2,
        ),
        (
            "two lenses",
            group(&format!(
                r#"{}, {{"type": "air", "t": 1}}, {}"#,
                lens("L1", r#"{"radius": 80, "t": 4, "medium": "N-BK7"}, {}"#),
                lens("L2", window)
            )),
            TUBE,
            None,
            4,
        ),
        ("filter", lens("E", window), TUBE, None, 2),
        ("GRIN lens", grin, TUBE, None, 2),
        (
            "mirror",
            r#"{"type": "mirror", "id": "E", "surface": {"radius": -400}}"#.to_string(),
            TUBE,
            None,
            1,
        ),
        (
            "ideal lens",
            thin(r#"{"paraxial": {"f": 200}}"#),
            TUBE,
            None,
            1,
        ),
        (
            "polarizer",
            thin(r#"{"polarizer": {"axis_deg": 0}}"#),
            TUBE,
            None,
            1,
        ),
        (
            "waveplate",
            thin(r#"{"waveplate": {"retardance": 0.25, "wavelength_um": 0.5876, "axis_deg": 45}}"#),
            TUBE,
            None,
            1,
        ),
        ("fold mirror", bent.clone(), FOLD, None, 1),
        ("fold mirror, exposed", bent, BEHIND, None, 1),
        ("ideal BS, R", ideal.clone(), CUBE, Some("R"), 1),
        ("ideal BS, T", ideal, CUBE, Some("T"), 1),
        (
            "plate BS split in front, R",
            plate("front"),
            FOLD,
            Some("R"),
            1,
        ),
        (
            "plate BS split in front, T",
            plate("front"),
            CUBE,
            Some("T"),
            2,
        ),
        (
            "plate BS split on the back, R",
            plate("back"),
            FOLD,
            Some("R"),
            3,
        ),
        (
            "plate BS split on the back, T",
            plate("back"),
            CUBE,
            Some("T"),
            2,
        ),
        (
            "plate BS split on the back, R, exposed",
            plate("back"),
            BEHIND,
            Some("R"),
            3,
        ),
    ];
    for (what, block, mech, path, n) in cases {
        let s = system(&block, mech, path);
        let held = s.mechanics[0].holds.clone();
        assert_eq!(held.len(), n, "{what}: {held:?}");
        let (walls, all, pts) = trace(what, &s);
        let f = frames(&s, &s.mechanics).unwrap();
        // 素子の軸と、最初の面の頂点
        let base = s.frames().surf[held[0]].unwrap();
        let nz = col(&base.r, 2);
        let (mut leak, mut open) = (0, 0);
        for (i, q) in pts.iter().enumerate() {
            let Some(q) = q else { continue };
            // 素子の面ごとの、部品の軸からの距離
            let far = held
                .iter()
                .map(|&j| {
                    let p = q.iter().find(|x| x.0 == j).unwrap().1;
                    let p = if dot(nz, axis(&f[0])).abs() < 0.99 {
                        add(p, scale(nz, dot(sub(base.o, p), nz)))
                    } else {
                        p
                    };
                    // 折る部品は入る側・出る側のどちらの軸でも見る
                    f.iter()
                        .map(|f| {
                            let d = sub(p, f.0);
                            norm(sub(d, scale(axis(f), dot(d, axis(f)))))
                        })
                        .fold(0.0, f64::max)
                })
                .fold(0.0, f64::max);
            if (far - 12.75).abs() < 1e-3 {
                continue;
            }
            assert_eq!(
                all[i] == 0,
                walls[i] == 0 && far < 12.75,
                "{what}: 光線 {i}、素子の中心から {far}"
            );
            leak += usize::from(walls[i] == 0 && far > 12.75);
            open += usize::from(all[i] == 0);
        }
        // 壁だけでは素子の外の光が通る（この試験が見ている光線がある）
        assert!(leak > 50 && open > 50, "{what}: {leak} {open}");
    }
}

/// 端を開口が決めている素子（キューブの BS・プリズム・半径を書いたレンズ）は、開口が素子の外を切り、保持径では切らない
#[test]
fn held_elements_with_their_own_edge_are_cut_by_the_edge() {
    for (what, block, mech, path) in [
        (
            "cube BS, R",
            r#"{"type": "splitter", "id": "E", "form": "cube", "size": 18, "glass": "N-BK7", "angle": [45, 0]}"#,
            CUBE,
            Some("R"),
        ),
        (
            "cube BS, T",
            r#"{"type": "splitter", "id": "E", "form": "cube", "size": 18, "glass": "N-BK7", "angle": [45, 0]}"#,
            CUBE,
            Some("T"),
        ),
        (
            "right-angle prism",
            r#"{"type": "prism", "id": "E", "kind": "right_angle", "glass": "N-BK7", "size": 18}"#,
            FOLD,
            None,
        ),
        (
            "retro prism",
            r#"{"type": "prism", "id": "E", "kind": "right_angle", "mode": "retro", "glass": "N-BK7", "size": 18}"#,
            TUBE,
            None,
        ),
        (
            "lens with a radius",
            r#"{"type": "lens", "id": "E", "source": {"surfaces": [{"radius": 60, "t": 5, "medium": "N-BK7", "semi": 12.7}, {"semi": 12.7}]}}"#,
            TUBE,
            None,
        ),
    ] {
        let s = system(block, mech, path);
        let (walls, all, _) = trace(what, &s);
        let open = |v: &[usize]| v.iter().filter(|&&x| x == 0).count();
        // 半幅 9 の角・半径 12.7 の外は開口が切っている
        assert!(
            open(&walls) > 50 && open(&walls) < 320,
            "{what}: {}",
            open(&walls)
        );
        assert_eq!(walls, all, "{what}");
    }
}

/// 2 回反射のゴーストでも、保持した素子を通るどの回も、元の系と同じ範囲で切る。プリズムの中の直交する鏡の組は、どの回の写しにも付く
#[test]
fn ghosts_of_held_elements_are_cut_as_in_the_original_system() {
    use lensbench_analysis::ghost::{ghost_system, pairs};
    for (what, block, mech, prism) in [
        (
            "retro prism",
            r#"{"type": "prism", "id": "E", "kind": "right_angle", "mode": "retro", "glass": "N-BK7", "size": 18}"#,
            TUBE,
            true,
        ),
        // 弱いレンズ（強いとゴーストが筒の中へ集まり、外を通る光が筒の壁に当たる）
        (
            "lens",
            r#"{"type": "lens", "id": "E", "source": {"surfaces": [{"radius": 600, "t": 5, "medium": "N-BK7"}, {}]}}"#,
            TUBE,
            false,
        ),
        (
            "45° plate",
            r#"{"type": "splitter", "id": "E", "form": "plate", "thickness": 5, "glass": "N-BK7", "angle": [45, 0]}"#,
            CUBE,
            false,
        ),
    ] {
        let s = system(block, mech, (what == "45° plate").then_some("T"));
        let lands = clip_landings(&s, &s.mechanics, &frames(&s, &s.mechanics).unwrap());
        assert_eq!(lands.is_empty(), prism, "{what}");
        let pairs = pairs(&s, 1, s.image());
        assert!(!pairs.is_empty(), "{what}");
        let (mut cut, mut open) = (0, 0);
        for (a, b) in pairs {
            let g = ghost_system(&s, a, b).unwrap();
            // 鏡の組は、通るたびに 1 組（写しの全部が入る）
            let copies =
                |k: &&Option<usize>| k.is_some_and(|j| s.mirror_sets.concat().contains(&j));
            assert_eq!(
                g.sys.mirror_sets.concat().len(),
                g.origin.iter().filter(copies).count(),
                "{what} {a}-{b}"
            );
            for set in &g.sys.mirror_sets {
                let mut o: Vec<usize> = set.iter().map(|&k| g.origin[k].unwrap()).collect();
                o.sort_unstable();
                assert!(s.mirror_sets.contains(&o), "{what} {a}-{b}: {o:?}");
            }
            let (walls, all, pts) = trace(what, &g.sys);
            for i in 0..all.len() {
                let Some(pts) = &pts[i] else { continue };
                let miss = pts.iter().any(|&(k, p)| {
                    lands
                        .iter()
                        .any(|l| g.origin[k] == Some(l.surface) && l.misses(p))
                });
                if walls[i] == 0 {
                    assert_eq!(all[i] != 0, miss, "{what} {a}-{b}: 光線 {i}");
                    cut += usize::from(miss);
                    open += usize::from(!miss);
                }
            }
        }
        assert!(open > 20 && (cut > 20 || prism), "{what}: {cut} {open}");
    }
}

/// 群で保持しても、何もしない参照の面は素子でないので切らない
#[test]
fn a_held_reference_surface_does_not_clip() {
    let s = system(
        r#"{"type": "surfaces", "id": "E", "surfaces": [{"t": 1}]}"#,
        TUBE,
        None,
    );
    let (walls, all, _) = trace("dummy", &s);
    assert_eq!(walls, all);
}

/// 中空のダハ `V`（部品が保持する）を、広がる光が 1 回目は細く、2 回目（`pass`）は部品より太く通る系。2 回目の面も保持する面に
/// 入り、素子の無い所で反射した光線は通らない
#[test]
fn light_outside_a_held_prism_on_its_second_pass_is_clipped() {
    let build = |holds: &str| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 4}},
            "fields": {{"points": [[0, 0]]}}, "glass_catalogs": ["SCHOTT"],
            "blocks": [{{"type": "stop", "id": "stop"}}, {{"type": "air", "t": 60}},
              {{"type": "prism", "id": "V", "kind": "roof", "size": 20, "length": 20, "offset": [0, 3]}},
              {{"type": "air", "t": 40}},
              {{"type": "mirror", "surface": {{"radius": 12, "semi": 10}}}},
              {{"type": "air", "t": 40}},
              {{"type": "pass", "id": "P", "prism": "V"}}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "T", "mech": {{"bores": [{{"z0": 0, "z1": 20, "diameter": 25.5}}], "length": 20,
                "outer_diameter": 30.5, "holds": {{"diameter": 25.5}}}},
              "on": {{"block": "stop"}}, "offset": [0, 3, 55], "holds": [{holds}]}}]}}"#
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    let s = build(r#""V""#);
    let faces: Vec<usize> = (1..s.image())
        .filter(|&j| s.surfaces[j].comment.starts_with("V "))
        .collect();
    assert_eq!(faces.len(), 4);
    assert_eq!(s.mechanics[0].holds, faces);
    // 2 回目のブロックも書いた系と同じ（同じ面を 2 度入れない）
    assert_eq!(build(r#""V", "P""#).mechanics[0].holds, faces);

    let (wall, cut, points) = trace("roof", &s);
    let f = frames(&s, &s.mechanics).unwrap();
    let (o, z) = (f[0].0, axis(&f[0]));
    let (mut inside, mut outside, mut leaked) = (0, 0, 0);
    for (i, pts) in points.iter().enumerate() {
        let Some(pts) = pts else { continue };
        // 2 回目の 2 面の、部品の軸からの距離の大きい方
        let r = pts
            .iter()
            .filter(|q| faces[2..].contains(&q.0))
            .map(|q| {
                let d = sub(q.1, o);
                norm(sub(d, scale(z, dot(d, z))))
            })
            .fold(0.0, f64::max);
        if r > 12.76 {
            outside += 1;
            leaked += usize::from(wall[i] == 0);
            assert!(cut[i] != 0, "光線 {i} が軸から {r} のプリズムの外を通った");
        } else if cut[i] == 0 {
            inside += 1;
        }
    }
    // 部品の壁だけでは切れない光線がある
    assert!(inside > 0 && leaked > 0, "{inside} {outside} {leaked}");
}

/// 追跡 `t` の光線 i の、光の通る順の点。先頭は物体からの区間の始まり（面 0）
fn points(s: &System, t: &lensbench_core::system::Trace, i: usize) -> Vec<(usize, [f64; 3])> {
    let fr = lensbench_core::mech::frames(s, &s.mechanics).unwrap();
    let lead = lensbench_core::mech::Lead::new(s, s.mechanics.iter().zip(&fr));
    let mut q: Vec<(usize, [f64; 3])> = (t.rec.iter())
        .filter(|q| q.surf >= 1)
        .map(|q| (q.surf, q.entry(i).p))
        .collect();
    q.insert(0, (0, lead.start(t.p0[i], t.k0[i], q[0].1)));
    q
}
