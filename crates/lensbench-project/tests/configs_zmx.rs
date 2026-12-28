//! 経路・状態ごとの系を 1 つのマルチコンフィグの .zmx にまとめる: 読み戻した各構成が元の系と同じに追跡できる。

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_formats::zmx;
use lensbench_formats::zmx_write;
use lensbench_project::{expand, paths, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn project(name: &str) -> Project {
    let t = std::fs::read_to_string(root().join("examples/projects").join(name)).unwrap();
    Project::from_json(&t).unwrap()
}

const PX: [f64; 5] = [0.0, 0.7, -0.5, 0.3, 0.0];
const PY: [f64; 5] = [0.0, 0.2, 0.6, -0.9, -1.0];

/// 像面の光線（像面の局所の位置・方向と光路長、けられ・エラーの有無）を比べる
fn same_trace(a: &System, b: &System, tol: f64, what: &str) {
    assert_eq!(a.fields.len(), b.fields.len());
    for f in 0..a.fields.len() {
        for w in 0..a.wavelengths.len() {
            let t0 = a
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            let t1 = b
                .try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false)
                .unwrap();
            for i in 0..PX.len() {
                let (r0, r1) = (&t0.rays[i], &t1.rays[i]);
                assert_eq!(
                    (r0.status.surf().is_some(), r0.vig != 0),
                    (r1.status.surf().is_some(), r1.vig != 0),
                    "{what} F{f} W{w} {i}"
                );
                if r0.status.surf().is_some() || r0.vig != 0 {
                    continue;
                }
                for k in 0..3 {
                    assert!(
                        (r0.p[k] - r1.p[k]).abs() < tol && (r0.k[k] - r1.k[k]).abs() < tol,
                        "{what} F{f} W{w} {i} {:?} {:?} / {:?} {:?}",
                        r0.p,
                        r1.p,
                        r0.k,
                        r1.k
                    );
                }
                assert!(
                    (r0.opl - r1.opl).abs() < tol,
                    "{what} {} {}",
                    r0.opl,
                    r1.opl
                );
            }
        }
    }
}

fn round_trip(systems: &[System], names: &[String], tag: &str) {
    let dir = std::env::temp_dir().join(format!("lb_cfgzmx_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("multi.zmx");
    zmx_write::save_configs(&p, systems, names).unwrap();
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let back = zmx::load_configs(&p, &opt, &[]).unwrap();
    assert_eq!(back.len(), systems.len());
    for (k, (a, b)) in systems.iter().zip(&back).enumerate() {
        // 展開した系は半直径を固定した玉の面に既に浮動開口を持つ（.zmx の読込と同じ）ので、そのまま比べる
        same_trace(a, b, 1e-9, &names[k]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn splitter_paths_round_trip() {
    let p = project("P16_twyman_green.json");
    let ps = paths(&p, &env()).unwrap();
    assert_eq!(ps, ["TT", "TR", "RT", "RR"]);
    let ss: Vec<System> = ps
        .iter()
        .map(|q| {
            expand(
                &p,
                &env(),
                &ExpandOpts {
                    path: Some(q),
                    ..Default::default()
                },
            )
            .map(|x| (x.system, x.notes))
            .unwrap()
            .0
        })
        .collect();
    round_trip(&ss, &ps, "p16");
}

#[test]
fn states_round_trip() {
    // 状態で玉を抜き差しする（面の数が変わる）系
    let p = project("P6_states_focus_group.json");
    let names: Vec<String> = p.state_names().iter().map(|x| x.to_string()).collect();
    assert!(names.len() >= 2);
    let ss: Vec<System> = names
        .iter()
        .map(|n| {
            lensbench_project::expand(
                &p.with_state(n).unwrap(),
                &env(),
                &lensbench_project::ExpandOpts::default(),
            )
            .map(|x| x.system)
            .unwrap()
        })
        .collect();
    round_trip(&ss, &names, "p6");
}

/// 機構部品で切る系: 開口のダミー面を足しても、構成の表の面の番号と、構成ごとの部品の位置がずれない。書けなかった
/// ものの注意は、全部の構成に出るものは 1 度だけ、ほかは構成の番号を付けて返す
#[test]
fn mechanical_parts_round_trip() {
    let state = |air: f64, plate: f64| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}},
            "fields": {{"points": [[0, 0], [0, 2]]}},
            "blocks": [{{"type": "stop", "id": "stop", "semi": 6}}, {{"type": "air", "t": {air}}},
              {{"type": "surfaces", "id": "L", "surfaces": [{{"semi": 12}}]}}, {{"type": "air", "t": 50}}],
            "mechanics": [
              {{"name": "A", "mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": 8.5}}], "length": 2, "outer_diameter": 30}},
                "on": {{"block": "stop"}}, "offset": [0, 0, {plate}]}},
              {{"name": "B", "mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": 7}}], "length": 2, "outer_diameter": 30}},
                "on": {{"block": "L"}}, "offset": [0, 0, 5], "tilt": [{}, 0, 0]}}]}}"#,
            if air > 20.0 { 3.0 } else { 0.0 }
        ))
        .unwrap();
        expand(&p, &env(), &ExpandOpts::default()).unwrap().system
    };
    // 傾いた部品の無い 2 つの系は、読み戻しても同じ光線が切れる
    let ss = [state(20.0, 3.0), state(15.0, 6.0)];
    assert!(ss.iter().all(|s| s
        .try_trace(FieldSel::Index(0), &PX, &PY, None, None, false)
        .unwrap()
        .rays
        .iter()
        .any(|r| r.vig != 0)));
    round_trip(&ss, &["near".into(), "far".into()], "mech");
    // 傾いた部品の穴の端は書けない: その構成の番号を付けた注意
    let p = std::env::temp_dir().join(format!("lb_cfgnotes_{}.zmx", std::process::id()));
    let notes = zmx_write::save_configs(&p, &[state(20.0, 3.0), state(25.0, 3.0)], &[]).unwrap();
    let _ = std::fs::remove_file(&p);
    let n = |t: &str| notes.iter().filter(|n| n.contains(t)).count();
    assert_eq!(n("were written as circular apertures"), 1, "{notes:?}");
    assert_eq!(
        n("configuration 2: the bore end 0 of mechanical part B was not written"),
        1,
        "{notes:?}"
    );
    assert_eq!(n("configuration 1"), 0, "{notes:?}");
    assert_eq!(n("write a system file"), 1, "{notes:?}");
}

#[test]
fn different_system_values_become_rows_or_are_refused() {
    let p = project("P16_twyman_green.json");
    let a = expand(
        &p,
        &env(),
        &ExpandOpts {
            path: Some("TR"),
            ..Default::default()
        },
    )
    .map(|x| (x.system, x.notes))
    .unwrap()
    .0;
    let mut b = expand(
        &p,
        &env(),
        &ExpandOpts {
            path: Some("RT"),
            ..Default::default()
        },
    )
    .map(|x| (x.system, x.notes))
    .unwrap()
    .0;
    b.edit_raw(|rx| {
        rx.wavelengths[0] = 0.55;
        Ok(())
    })
    .unwrap();
    // 波長の違いは WAVE の行になる
    let txt = zmx_write::write_configs(&[a.clone(), b.clone()], &[]).unwrap();
    assert!(txt.lines().any(|l| l.starts_with("WAVE ")), "no WAVE row");
    // 波長の数の違いは行が無いので、違うものの名前を挙げて断る
    b.edit_raw(|rx| {
        rx.wavelengths.push(0.6);
        rx.weights.push(1.0);
        Ok(())
    })
    .unwrap();
    let e = zmx_write::write_configs(&[a, b], &[])
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .to_string();
    assert!(
        e.contains("configuration 2") && e.contains("wavelength"),
        "{e}"
    );
}

#[path = "../examples/bs_configs.rs"]
#[allow(dead_code)]
mod bs_configs;

/// OpticStudio との照合（tests/bs_configs/cfg_refs.json、make_cfg_refs.py で作成）: examples/bs_configs.rs で書いた
/// マルチコンフィグの .zmx を OpticStudio で構成ごとに追跡した像面の局所の位置・方向・光路長が、lensbench の各経路・状態の系と同じ
#[test]
fn configs_match_opticstudio() {
    let f = root().join("tests/bs_configs/cfg_refs.json");
    let Ok(txt) = std::fs::read_to_string(&f) else {
        panic!("{} がない（make_cfg_refs.py で作る）", f.display());
    };
    let refs: serde_json::Value = serde_json::from_str(&txt).unwrap();
    let g = |v: &serde_json::Value| v.as_f64().unwrap();
    let (mut wp, mut wd, mut wl) = (0.0f64, 0.0f64, 0.0f64);
    let mut n = 0;
    for (name, file, states) in bs_configs::CASES {
        let (names, ss) = bs_configs::systems(&root(), file, states);
        let case = &refs["cases"][name];
        let cfgs = case["configs"].as_array().unwrap();
        assert_eq!(cfgs.len(), ss.len(), "{name}");
        for (k, (s, c)) in ss.iter().zip(cfgs).enumerate() {
            for r in c["unpol"].as_array().unwrap() {
                let w = r["wave"].as_u64().unwrap() as usize - 1;
                let fi = r["field"].as_u64().unwrap() as usize - 1;
                let tr = s
                    .try_trace(
                        FieldSel::Index(fi),
                        &[g(&r["px"])],
                        &[g(&r["py"])],
                        Some(w),
                        None,
                        false,
                    )
                    .unwrap();
                let t = tr.rays[0];
                let (err, vig) = (r["err"].as_u64().unwrap(), r["vig"].as_u64().unwrap());
                // けられ・エラーの面の番号はまとめた系の番号なので、有無だけ比べる
                assert_eq!(
                    (t.status.surf().is_some(), t.vig != 0),
                    (err != 0, vig != 0),
                    "{name} {} {r}",
                    names[k]
                );
                if err != 0 || vig != 0 {
                    continue;
                }
                for i in 0..3 {
                    wp = wp.max((t.xyz[i] - g(&r["xyz"][i])).abs());
                    wd = wd.max((tr.parity * t.lmn[i] - g(&r["lmn"][i])).abs());
                }
                // 無限遠の物体の軸外の視野は、光路長を数え始める面が違う（lensbench は入射の平面波に垂直な面、
                // OpticStudio は光軸に垂直な面）ので比べない（P7）
                let off_axis = g(&r["hx"]) != 0.0 || g(&r["hy"]) != 0.0;
                if !(s.surfaces[0].t.is_infinite() && off_axis) {
                    wl = wl.max((t.opl - g(&r["opl"])).abs());
                }
                n += 1;
            }
        }
    }
    println!("{n} 本: 位置 {wp:.2e} mm、方向 {wd:.2e}、光路長 {wl:.2e} mm");
    assert!(n > 0);
    assert!(wp < 1e-11 && wd < 1e-11 && wl < 1e-9, "{wp} {wd} {wl}");
}

/// マルチコンフィグの行は OpticStudio が書く形（値の後に 0 0 0 1 1 倍率 オフセット 0 "" 0）。倍率を落とすと OpticStudio は
/// エラーを出さずに値を読み違える（IGNR が 0.01 に、THIC が 0 に）
#[test]
fn mce_rows_have_opticstudio_layout() {
    let p = project("P16_twyman_green.json");
    let ss: Vec<System> = ["TR", "RT"]
        .iter()
        .map(|q| {
            expand(
                &p,
                &env(),
                &ExpandOpts {
                    path: Some(q),
                    ..Default::default()
                },
            )
            .map(|x| (x.system, x.notes))
            .unwrap()
            .0
        })
        .collect();
    let txt = zmx_write::write_configs(&ss, &[]).unwrap();
    let rows: Vec<&str> = txt.lines().filter(|l| l.starts_with("IGNR ")).collect();
    assert!(!rows.is_empty());
    for r in rows {
        let t: Vec<&str> = r.split_whitespace().collect();
        assert_eq!(t.len(), 14, "{r}");
        assert_eq!(
            &t[4..],
            ["0", "0", "0", "1", "1", "1", "0", "0", "\"\"", "0"],
            "{r}"
        );
    }
}

/// 面の同じさは値で比べる（Debug の文字列でなく）: 曲率の −0 と 0 は同じ面で、構成ごとの面に分かれない
#[test]
fn negative_zero_is_the_same_surface() {
    let p = project("P6_states_focus_group.json");
    let names: Vec<String> = p.state_names().iter().map(|x| x.to_string()).collect();
    let mk = |n: &str| {
        expand(&p.with_state(n).unwrap(), &env(), &ExpandOpts::default())
            .unwrap()
            .system
    };
    let a = mk(&names[0]);
    let mut b = a.clone();
    let j = (1..b.image()).find(|&j| b.surfaces[j].c == 0.0).unwrap();
    use lensbench_core::param::{Kind, Param};
    b.set_param(Param::new(j, Kind::Curv), -0.0).unwrap();
    assert!(b.surfaces[j].c.is_sign_negative());
    let one = zmx_write::write(&a).unwrap();
    let two = zmx_write::write_configs(&[a, b], &[]).unwrap();
    let surfs = |t: &str| t.lines().filter(|l| l.starts_with("SURF ")).count();
    assert_eq!(surfs(&one), surfs(&two), "同じ面の並びのまま");
}

/// 半直径を固定した玉の面の縁の外の光線は、プロジェクトでも .zmx に書いて読み直しても同じようにけられる
/// （P19 の視野 3。.zmx の読込・OpticStudio は固定の半直径の玉の面に浮動開口を足す）
#[test]
fn lens_edge_vignetting_survives_a_zmx_round_trip() {
    let p = project("P19_tube_cage.json");
    let mut s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    // 機構部品は .zmx に書かないので、部品でけない系で比べる（玉の縁のけられだけ）
    s.edit(|r| {
        r.mech_clip = false;
        Ok(())
    })
    .unwrap();
    let dir = std::env::temp_dir().join(format!("lb_p19zmx_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p19.zmx");
    zmx_write::save(&f, &s).unwrap();
    let opt = zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let back = zmx::load_with(&f, &opt).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    same_trace(&s, &back, 1e-9, "P19");
    // 視野 3 の瞳の縁の光線は玉の縁でけられる
    let t = s
        .try_trace(FieldSel::Index(2), &[0.0], &[1.0], Some(0), None, false)
        .unwrap();
    assert!(t.rays[0].vig != 0);
}

/// BS の口の先で往路を戻る鏡の後のブロックは、経路によらず読むときに誤り（どの経路でも通らない）
#[test]
fn blocks_after_a_mirror_going_back_in_a_branch_are_refused() {
    let t =
        std::fs::read_to_string(root().join("examples/projects/P16_twyman_green.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
    // 口 c（参照の鏡）の後に空気: 既定の経路はそこへ行かないが、読むときに誤り
    v["blocks"][2]["ports"]["c"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"type": "air", "t": 2}));
    let e = Project::from_json(&v.to_string()).unwrap_err().to_string();
    assert!(e.contains("mirror M_REF goes back in a BS branch"), "{e}");
    // 群の中の戻る鏡の後（群の外の同じ口の先）も同じ
    let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
    let c = v["blocks"][2]["ports"]["c"].take();
    v["blocks"][2]["ports"]["c"] = serde_json::json!([{"type": "group", "id": "arm", "blocks": c},
        {"type": "air", "t": 2}]);
    let e = Project::from_json(&v.to_string()).unwrap_err().to_string();
    assert!(e.contains("mirror M_REF"), "{e}");
}

/// f tan θ でない射影の近軸像高の視野は、状態ごとに同じ主光線の角度へ直して書く（焦点距離の違うズームでは角度も状態ごとに
/// 違う）。注意にそう書き、1 つの系でもマルチコンフィグでも読み戻すと同じ光線になる
#[test]
fn projected_image_heights_are_written_as_angles() {
    let mut p = project("P17_zoom_three_groups.json");
    p.projection = lensbench_core::projection::Projection::Theta;
    p.fields.kind = lensbench_core::system::FieldKind::ParaxialImageHeight;
    p.fields.points = vec![[0.0, 0.0], [0.0, 3.0], [2.0, -1.0]];
    let names: Vec<String> = p.state_names().iter().map(|x| x.to_string()).collect();
    assert!(names.len() >= 2);
    let ss: Vec<System> = names
        .iter()
        .map(|n| {
            let q = p.with_state(n).unwrap();
            expand(&q, &env(), &ExpandOpts::default()).unwrap().system
        })
        .collect();
    let f = |s: &System| s.image_height_per_slope().abs();
    let last = ss.len() - 1;
    assert!((f(&ss[0]) / f(&ss[last]) - 1.0).abs() > 0.1, "not a zoom");
    round_trip(&ss, &names, "projection");
    round_trip(&ss[..1], &names[..1], "projection1");
    let angle = |s: &System| {
        let (a, off) = s.projected_fields_as_angles().unwrap().unwrap();
        assert!(off.is_empty());
        a.fields[1].y
    };
    assert!((angle(&ss[0]) / angle(&ss[last]) - 1.0).abs() > 0.1);
    let notes = zmx_write::write_notes(&ss[0]).join("\n");
    assert!(
        notes.contains("(projection f θ) were written as angle fields"),
        "{notes}"
    );
    // 角度の視野なら値はそのままで、射影方式だけ書けないと知らせる
    p.fields.kind = lensbench_core::system::FieldKind::Angle;
    let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
    let notes = zmx_write::write_notes(&s).join("\n");
    assert!(
        notes.contains("the projection f θ can't be written"),
        "{notes}"
    );
}

/// 角度の視野に直すと正規化視野 1 の画角が変わる斜めの視野では、近軸主光線のソルブを値にして書く（残すと、読み戻したときに
/// 別の主光線で解き直して間隔が変わる）。y 軸の上の視野では変わらないので残す
#[test]
fn chief_ray_solves_of_projected_fields_keep_the_surfaces() {
    use lensbench_core::projection::Projection;
    use lensbench_core::solves::{Solve, SolveKind};
    use lensbench_core::system::{Field, FieldType};
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let base = zmx::load_with(&root().join("tests/refs/A4/system.zmx"), &opt).unwrap();
    let with = |p: Projection, xy: [f64; 2], height: f64| {
        let mut s = base.clone();
        s.edit(|r| {
            r.projection = p;
            r.field_type = FieldType::ParH;
            r.fields = vec![Field::xy(0.0, 0.0), Field::xy(xy[0], xy[1])];
            r.solves = vec![Solve {
                surf: 7,
                kind: SolveKind::ChiefHeight { height },
            }];
            Ok(())
        })
        .unwrap();
        s
    };
    let note = |s: &System| {
        zmx_write::write_notes(s)
            .iter()
            .any(|n| n.contains("solves of surfaces 7 were written as values"))
    };
    for p in [Projection::Theta, Projection::Stereographic] {
        for (xy, fixed) in [
            ([0.0, 12.0], false),
            ([9.0, 12.0], true),
            ([-15.0, 15.0], true),
        ] {
            let s = with(p.clone(), xy, 3.0);
            let txt = zmx_write::write(&s).unwrap();
            let back = zmx::build(&zmx::parse_text(&txt).unwrap(), &opt, &[], None).unwrap();
            let what = format!("{} {xy:?}", p.formula());
            same_trace(&s, &back, 1e-9, &what);
            assert_eq!(back.solves.is_empty(), fixed, "{what}");
            assert_eq!(note(&s), fixed, "{what}");
            // 状態をまとめて書くとき（状態で条件の値が違う）も同じ
            let two = [s, with(p.clone(), xy, 2.0)];
            round_trip(&two, &["a".into(), "b".into()], "chief");
        }
    }
}
