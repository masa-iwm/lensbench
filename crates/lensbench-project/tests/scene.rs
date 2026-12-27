//! 物の場面（Scene）: 展開した系の面が場面の面と 1e-12 mm で重なる、往復・BS の経路の同じ面は 1 つ、玉の縁の形

use lensbench_core::catalog::{LensCatalog, ZmxFileSource};
use lensbench_core::material::Material;
use lensbench_core::math::{dot, norm, sub};
use lensbench_core::surface::Aperture;
use lensbench_project::scene::{expansions, ObjectKind, Scene, Shape};
use lensbench_project::{Env, Expansion, Project};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 場面の面と展開した系の面の頂点・軸が 1e-12 mm（軸は 1e-12）で一致する。場面に入らない面は空気中のダミー面だけ
fn check_frames(name: &str, sc: &Scene, xs: &[(String, Expansion)]) {
    for (i, (label, x)) in xs.iter().enumerate() {
        let s = &x.system;
        let fr = s.frames();
        // 面 j の前後の媒質（順次の進む向き。ミラー・継ぐ面は前の媒質のまま）
        let mut md = Vec::new();
        let mut before = Material::Air;
        for d in &s.surfaces {
            let after = match &d.mat {
                Material::Mirror | Material::Inherit => before.clone(),
                m => m.clone(),
            };
            md.push((before.clone(), after.clone()));
            before = after;
        }
        for j in 1..=s.image() {
            let d = &s.surfaces[j];
            if d.ignore || d.is_coord_break() {
                continue;
            }
            let Some(k) = sc.face_of(i, j) else {
                // 場面に入らない面は空気中のダミー面だけ（両側が空気で、絞り・開口・ミラーでない）
                let air = |m: &Material| matches!(m, Material::Air);
                assert!(
                    air(&md[j].0) && air(&md[j].1),
                    "{name} {label} surface {j}: not in the scene but next to {:?} | {:?}",
                    md[j].0,
                    md[j].1
                );
                assert!(
                    j != s.stop()
                        && !d.is_mirror()
                        && matches!(d.ap, Aperture::None | Aperture::Floating { .. }),
                    "{name} {label} surface {j}: a stop, an aperture or a mirror is not in the scene"
                );
                continue;
            };
            let f = fr.surf[j].unwrap();
            let g = &sc.faces[k];
            let dp = norm(sub(g.frame.o, f.o));
            assert!(
                dp < 1e-12,
                "{name} {label} surface {j}: vertex off by {dp:e} mm"
            );
            let c = dot(g.axis(), [f.r[0][2], f.r[1][2], f.r[2][2]]);
            assert!(
                1.0 - c.abs() < 1e-12,
                "{name} {label} surface {j}: axis {c}"
            );
            let r = g
                .refs
                .iter()
                .find(|r| r.system == i && r.surf == j)
                .unwrap();
            assert_eq!(r.flipped, c < 0.0, "{name} {label} surface {j}");
            assert_eq!(r.face, x.map[j].face, "{name} {label} surface {j}");
        }
        // 像面は必ず検出器
        let k = sc.face_of(i, s.image()).unwrap();
        assert_eq!(sc.objects[sc.faces[k].object].kind, ObjectKind::Detector);
    }
}

fn env_for<'a>(p: &Path, look: lensbench_project::CatalogLookup<'a>) -> Env<'a> {
    Env::for_file(p, &[root().join("tests/glass")], Some(look))
}

/// 例のプロジェクトと BS の照合の系の全部: 場面の面が展開した系と重なる
#[test]
fn scene_faces_sit_on_the_expanded_surfaces() {
    let cat = LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
    let look = |v: &str, q: &str| cat.zmx(v, q);
    let mut files = Vec::new();
    for dir in ["examples/projects", "tests/splitter"] {
        for e in std::fs::read_dir(root().join(dir)).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") && !p.ends_with("bs_refs.json") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut n = 0;
    for p in &files {
        let pr = Project::load(p).unwrap();
        let env = env_for(p, &look);
        let xs = expansions(&pr, &env).unwrap();
        let sc = Scene::from_project(&pr, &env).unwrap();
        check_frames(&p.display().to_string(), &sc, &xs);
        assert!(
            sc.notes.iter().all(|n| !n.contains("media")),
            "{}: {:?}",
            p.display(),
            sc.notes
        );
        // 経路が 2 つ以上なら、共通の幹の面は 1 つにまとまる
        if xs.len() > 1 {
            assert!(
                sc.faces.iter().any(|f| {
                    let mut v: Vec<usize> = f.refs.iter().map(|r| r.system).collect();
                    v.dedup();
                    v.len() > 1
                }),
                "{}: no face is shared between the paths",
                p.display()
            );
        }
        eprintln!(
            "{}: {} systems, {} objects ({} not closed), {} faces, notes {:?}",
            p.file_name().unwrap().to_string_lossy(),
            xs.len(),
            sc.objects.len(),
            sc.objects.iter().filter(|o| !o.closed).count(),
            sc.faces.len(),
            sc.notes
        );
        n += xs.len();
    }
    assert!(n >= files.len());
}

const HEAD: &str = r#""wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
  "aperture": {"type": "epd", "value": 4}, "object_distance": 100,"#;

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

fn project(blocks: &str, extra: &str) -> Project {
    Project::from_json(&format!("{{ {HEAD} {extra} \"blocks\": {blocks} }}")).unwrap()
}

const LENS: &str = r#"{"type": "lens", "id": "L", "source": {"surfaces": [
    { "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }, {"radius": -60, "semi": 6}]}}"#;

/// 単玉: 絞り・玉（面 2・縁の輪 1・側面 1）・検出器。縁の輪は小さい面の形の終わりから玉の半径まで、側面は 2 面の縁の間
#[test]
fn a_singlet_is_a_closed_solid() {
    let p = project(
        &format!(
            r#"[{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {LENS}, {{"type": "air", "t": 20}}]"#
        ),
        "",
    );
    let sc = Scene::from_project(&p, &env()).unwrap();
    let kinds: Vec<ObjectKind> = sc.objects.iter().map(|o| o.kind).collect();
    assert_eq!(
        kinds,
        [ObjectKind::Stop, ObjectKind::Lens, ObjectKind::Detector]
    );
    let l = &sc.objects[1];
    assert!(l.closed);
    assert_eq!(l.name, "L");
    assert_eq!(sc.regions.len(), 1);
    let x = &expansions(&p, &env()).unwrap()[0].1;
    let s = &x.system;
    let (j0, j1) = (2, 3);
    let rim = s.lens_radius(j0).max(s.lens_radius(j1));
    assert!((rim - 8.0).abs() < 1e-12, "{rim}");
    let (mut ann, mut cyl) = (Vec::new(), Vec::new());
    for &k in &l.faces {
        match sc.faces[k].shape {
            Shape::Annulus { r0, r1, z } => ann.push((r0, r1, z)),
            Shape::Cylinder { r, z0, z1 } => cyl.push((r, z0, z1)),
            Shape::Optical { .. } | Shape::Plate { .. } | Shape::Sides { .. } => {}
        }
    }
    // 面 1 は半径 6 で形が終わり、玉の半径 8 まで平ら
    assert_eq!(ann.len(), 1);
    let sag = |c: f64, r: f64| c * r * r / (1.0 + (1.0 - c * c * r * r).sqrt());
    let z1 = sag(-1.0 / 60.0, 6.0);
    assert!((ann[0].0 - 6.0).abs() < 1e-12 && (ann[0].1 - 8.0).abs() < 1e-12);
    assert!((ann[0].2 - z1).abs() < 1e-12);
    // 側面は面 0 の縁（半径 8）の z から、面 1 の縁の平らな輪（4 + z1）まで
    assert_eq!(cyl.len(), 1);
    let z0 = sag(1.0 / 40.0, 8.0);
    assert!((cyl[0].0 - 8.0).abs() < 1e-12);
    assert!(
        (cyl[0].1 - z0).abs() < 1e-12 && (cyl[0].2 - (4.0 + z1)).abs() < 1e-12,
        "{cyl:?}"
    );
    // 媒質: 面 0 は −z が空気・+z がガラス、側面の内側はガラス
    let f0 = &sc.faces[sc.face_of(0, j0).unwrap()];
    assert!(f0.minus.is_air() && f0.plus.name() == "N-BK7");
}

/// 玉を往復するダブルパス: 復路の面は往路の面にまとまり（向きは逆）、玉は 1 つ
#[test]
fn a_double_pass_keeps_one_lens() {
    let p = project(
        &format!(
            r#"[{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {LENS}, {{"type": "air", "t": 20}},
            {{"type": "mirror", "back": true, "surface": {{ "semi": 10 }} }}]"#
        ),
        "",
    );
    let xs = expansions(&p, &env()).unwrap();
    let sc = Scene::from_project(&p, &env()).unwrap();
    check_frames("double pass", &sc, &xs);
    assert!(sc.notes.is_empty(), "{:?}", sc.notes);
    let lenses: Vec<_> = sc
        .objects
        .iter()
        .filter(|o| o.kind == ObjectKind::Lens)
        .collect();
    assert_eq!(lenses.len(), 1);
    assert!(lenses[0].closed);
    assert_eq!(
        sc.objects
            .iter()
            .filter(|o| o.kind == ObjectKind::Mirror)
            .count(),
        1
    );
    let opt: Vec<_> = lenses[0]
        .faces
        .iter()
        .filter(|&&k| matches!(sc.faces[k].shape, Shape::Optical { .. }))
        .collect();
    assert_eq!(opt.len(), 2);
    for &&k in &opt {
        let f = &sc.faces[k];
        assert_eq!(f.refs.len(), 2, "{:?}", f.refs);
        assert!(f
            .refs
            .iter()
            .any(|r| r.face.as_ref().is_some_and(|x| x.back)));
    }
}

/// 光束の turn: 部分反射の面は玉の面と同じ面で、媒質は空気とガラス
#[test]
fn a_turn_is_the_lens_face() {
    let p = project(
        &format!(
            r#"[{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {LENS}, {{"type": "air", "t": 20}}]"#
        ),
        r#""beams": [{"name": "t", "path": ""}, {"name": "g", "turn": {"block": "L", "surface": 1}}],"#,
    );
    let xs = expansions(&p, &env()).unwrap();
    assert_eq!(xs.len(), 2);
    let sc = Scene::from_project(&p, &env()).unwrap();
    check_frames("turn", &sc, &xs);
    assert_eq!(
        sc.objects
            .iter()
            .filter(|o| o.kind == ObjectKind::Lens)
            .count(),
        1
    );
    let k = sc.face_of(0, 3).unwrap();
    let f = &sc.faces[k];
    assert!(f.refs.iter().any(|r| r.system == 1));
    assert!(
        f.minus.name() == "N-BK7" && f.plus.is_air(),
        "{:?} {:?}",
        f.minus,
        f.plus
    );
}

/// 理想の BS（厚みなし）の分ける面は、反射する経路では働きのある面として場面に入る（前は空気中のダミー面として外れ、
/// 鏡のように光を折る面が図に無かった）。通る経路の同じ面（分岐比の膜のダミー面）も同じ面にまとまる（非順次で
/// 分岐比の分だけ通す）。半径を持てば開口（Stop）
#[test]
fn an_ideal_splitter_face_is_in_the_scene() {
    let p = project(
        &format!(
            r#"[{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
                {{"type": "splitter", "id": "BS", "form": "ideal", "ratio": 0.5}},
                {{"type": "air", "t": 10}}, {LENS}, {{"type": "air", "t": 20}}]"#
        ),
        "",
    );
    let xs = expansions(&p, &env()).unwrap();
    assert_eq!(
        xs.len(),
        2,
        "{:?}",
        xs.iter().map(|x| &x.0).collect::<Vec<_>>()
    );
    let sc = Scene::from_project(&p, &env()).unwrap();
    check_frames("ideal", &sc, &xs);
    let planes: Vec<_> = sc
        .faces
        .iter()
        .filter(|f| sc.objects[f.object].kind == ObjectKind::Plane)
        .collect();
    assert_eq!(planes.len(), 1);
    let f = planes[0];
    assert!(f.minus.is_air() && f.plus.is_air());
    // 反射する経路の面だけが指す
    let (i, x) = xs
        .iter()
        .enumerate()
        .find(|(_, x)| x.1.system.surfaces.iter().any(|d| d.is_mirror()))
        .unwrap();
    let j = (1..x.1.system.surfaces.len())
        .find(|&j| x.1.system.surfaces[j].is_mirror())
        .unwrap();
    let k = sc.faces.iter().position(|g| std::ptr::eq(g, f)).unwrap();
    assert_eq!(sc.face_of(i, j), Some(k));
    let t = &xs[1 - i].1.system;
    let jt = (1..t.surfaces.len())
        .find(|&j| t.surfaces[j].comment == "BS split")
        .unwrap();
    assert_eq!(sc.face_of(1 - i, jt), Some(k));
    assert!(f.coat.starts_with("I."), "{}", f.coat);
}

/// 機構部品は壁の面を持つ物になる
#[test]
fn mechanics_become_walls() {
    let p = root().join("examples/projects/P19_tube_cage.json");
    let pr = Project::load(&p).unwrap();
    let cat = LensCatalog::load(&[root().join("examples/lenses/LB")], &[&ZmxFileSource]).unwrap();
    let look = |v: &str, q: &str| cat.zmx(v, q);
    let env = env_for(&p, &look);
    let xs = expansions(&pr, &env).unwrap();
    let parts = xs[0].1.system.mechanics.len();
    assert!(parts > 0);
    let sc = Scene::from_project(&pr, &env).unwrap();
    let mech: Vec<_> = sc
        .objects
        .iter()
        .filter(|o| o.kind == ObjectKind::Mech)
        .collect();
    assert_eq!(mech.len(), parts);
    assert!(mech.iter().all(|o| o
        .faces
        .iter()
        .any(|&k| matches!(sc.faces[k].shape, Shape::Cylinder { .. }))));
}

/// 像面がガラスの中: 検出器は玉にまとめず、種類が残る
#[test]
fn a_detector_in_glass_stays_a_detector() {
    let p = project(
        &format!(
            r#"[{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {LENS}, {{"type": "air", "t": 20}}]"#
        ),
        "",
    );
    // 玉の後面から像面までをガラスに
    let mut rx = expansions(&p, &env()).unwrap()[0]
        .1
        .system
        .clone()
        .into_prescription();
    let j = rx.surfaces.len() - 2;
    rx.surfaces[j].mat = rx.surfaces[j - 1].mat.clone();
    let s = rx.build().unwrap();
    let mut sc = Scene::default();
    sc.add_system("glass", &s, None).unwrap();
    sc.finish().unwrap();
    let k = sc.face_of(0, s.image()).unwrap();
    let f = &sc.faces[k];
    assert!(
        f.minus.name() == "N-BK7" || f.plus.name() == "N-BK7",
        "{:?} {:?}",
        f.minus,
        f.plus
    );
    assert_eq!(sc.objects[f.object].kind, ObjectKind::Detector);
    assert_eq!(
        sc.objects
            .iter()
            .filter(|o| o.kind == ObjectKind::Lens)
            .count(),
        1
    );
}

/// 空気中の膜の面（ND など）の板は、面を並べたブロックの id が物の名前になる。面の出どころを渡さずに系だけで作る
/// 場面（非順次の解析）でも、系の要素の名前から付ける（前は `plane1` などだった）
#[test]
fn a_coated_plane_is_named_after_its_block() {
    let p = project(
        r#"[{"type": "stop", "semi": 2}, {"type": "air", "t": 10},
            {"type": "surfaces", "id": "ND", "surfaces": [{"coating": "I.5", "semi": 4}]},
            {"type": "air", "t": 20}]"#,
        "",
    );
    let sc = Scene::from_project(&p, &env()).unwrap();
    let planes: Vec<_> = sc
        .objects
        .iter()
        .filter(|o| o.kind == ObjectKind::Plane)
        .collect();
    assert_eq!(planes.len(), 1, "{:?}", sc.objects);
    assert_eq!(planes[0].name, "ND");
    let x = &expansions(&p, &env()).unwrap()[0].1;
    let mut sc = Scene::new();
    sc.add_system("system", &x.system, None).unwrap();
    sc.finish().unwrap();
    let names: Vec<(ObjectKind, &str)> = sc
        .objects
        .iter()
        .map(|o| (o.kind, o.name.as_str()))
        .collect();
    assert!(names.contains(&(ObjectKind::Plane, "ND")), "{names:?}");
}

/// 別々の光束の系を 1 つずつ足した場面の、面の数（検出器を除く）
fn faces_of(systems: &[&str]) -> usize {
    let mut sc = Scene::default();
    for (i, b) in systems.iter().enumerate() {
        let blocks = format!(r#"[{b}, {{"type": "air", "t": 20}}]"#);
        let x = expansions(&project(&blocks, ""), &env()).unwrap();
        sc.add_system(&i.to_string(), &x[0].1.system, None).unwrap();
    }
    sc.finish().unwrap();
    (sc.faces.iter())
        .filter(|f| sc.objects[f.object].kind != ObjectKind::Detector)
        .count()
}

/// 同じ頂点でも、働きの違う面・向きの違う開口・形の違う面は 1 枚にまとめない。同じ物はまとめる
#[test]
fn different_things_at_one_place_stay_apart() {
    let behind = |s: &str| {
        format!(
            r#"{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}}, {{"type": "surfaces", "surfaces": [{s}]}}"#
        )
    };
    let count = |a: &str, b: &str| faces_of(&[&behind(a), &behind(b)]) - 1;
    // 働き: 開口の面と、同じ開口の理想レンズ・偏光の面
    let hole = r#"{"aperture": {"type": "circular", "max": 3}}"#;
    let ideal =
        r#"{"aperture": {"type": "circular", "max": 3}, "action": {"paraxial": {"f": 50}}}"#;
    let jones = r#"{"aperture": {"type": "circular", "max": 3},
        "action": {"jones": {"matrix": [1, 0, 0, 0, 0, 0, 0, 0]}}}"#;
    for (i, a) in [hole, ideal, jones].iter().enumerate() {
        for (k, b) in [hole, ideal, jones].iter().enumerate() {
            assert_eq!(count(a, b), if i == k { 1 } else { 2 }, "{a} {b}");
        }
    }
    // 開口: 軸のまわりに回した矩形は、90° なら別の開口、中心の対称な 180° なら同じ開口
    let slit = |deg: f64, dx: f64| {
        format!(
            r#"{{"coordinate_break": {{"tilt": [0, 0, {deg}]}}}},
               {{"aperture": {{"type": "rect", "hx": 1, "hy": 3, "dx": {dx}}}}}"#
        )
    };
    assert_eq!(count(&slit(0.0, 0.0), &slit(0.0, 0.0)), 1);
    assert_eq!(count(&slit(0.0, 0.0), &slit(180.0, 0.0)), 1);
    assert_eq!(count(&slit(0.0, 0.0), &slit(90.0, 0.0)), 2);
    assert_eq!(count(&slit(0.0, 0.5), &slit(180.0, 0.5)), 2);
    assert_eq!(count(&slit(0.0, 0.5), &slit(180.0, -0.5)), 1);
    // 形: 半径の決まっていない（0 の）面でも、曲率を比べる
    let film =
        |r: f64, semi: f64| format!(r#"{{"coating": "I.5", "radius": {r}, "semi": {semi}}}"#);
    for (a, b) in [(0.0, 0.0), (0.0, 4.0), (4.0, 0.0)] {
        assert_eq!(count(&film(50.0, a), &film(50.0, b)), 1);
        assert_eq!(count(&film(50.0, a), &film(-30.0, b)), 2, "{a} {b}");
    }
}
