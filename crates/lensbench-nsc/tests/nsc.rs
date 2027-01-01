//! 非順次の追跡: 決まった経路の枝が順次の展開（ゴースト・光束の turn・BS の経路）と光線 1 本ずつ一致する、
//! エネルギーの収支、モンテカルロと決まった分岐、スレッド数で同じ値

use lensbench_analysis::ghost::{ghost_system, pairs};
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::math::V3;
use lensbench_core::system::{FieldSel, Launch, PolIn, RecSel};
use lensbench_core::System;
use lensbench_nsc::{system_source, Budget, DetectorSpec, End, NscOpts, Split, StartRay, Tracer};
use lensbench_project::raypath::{EventKind, RayPath};
use lensbench_project::scene::{expansions, ObjectKind, Scene};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str) -> System {
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt)
        .unwrap()
}

/// 系 1 つの場面
fn scene_of(s: &System) -> Scene {
    let mut sc = Scene::new();
    sc.add_system("system", s, None).unwrap();
    sc.finish().unwrap();
    sc
}

/// 大きな検出器（ゴーストの枝が像面の半直径の外に落ちても数える）
fn wide() -> NscOpts {
    NscOpts {
        detector: DetectorSpec {
            half: Some([1e3, 1e3]),
            pixels: [8, 8],
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 順次の系の経路を場面の面の出来事の列に直す。to_face は系の面 → 場面の面。場面に面の無い面（空気中のダミー）・
/// 絞り・働きの無い面（同じ媒質の間で膜の無い面）は非順次で出来事にならないので除く
fn expected(
    sc: &Scene,
    path: &RayPath,
    to_face: impl Fn(usize) -> Option<usize>,
) -> Vec<(usize, EventKind)> {
    path.0
        .iter()
        .filter_map(|e| {
            let f = to_face(e.surf)?;
            let face = &sc.faces[f];
            if sc.objects[face.object].kind == ObjectKind::Stop {
                return None;
            }
            let kind = sc.objects[face.object].kind;
            if kind == ObjectKind::Lens && face.same_media() && face.coat.is_empty() {
                return None;
            }
            Some((f, e.kind))
        })
        .collect()
}

/// 物体の座標系の (Ex, Ey) を方向 k に垂直な面へ射影した電場（順次の偏光追跡の入力と同じ）の |E|²
fn e0_power(s: &System, k: V3, j: [C64; 2]) -> f64 {
    let r = s.frames().obj.r;
    let v: [C64; 3] = [0, 1, 2].map(|c| j[0] * r[c][0] + j[1] * r[c][1]);
    let kk = lensbench_core::math::normalize(k);
    let jk = v[0] * kk[0] + v[1] * kk[1] + v[2] * kk[2];
    (0..3).map(|c| (v[c] - jk * kk[c]).norm_sqr()).sum()
}

/// 光源の光線（視野ごとの瞳の点）
fn rays_of(s: &System) -> Vec<(V3, V3)> {
    let w = s.primary;
    let pts = [(0.0, 0.0), (0.7, 0.0), (0.0, -0.6), (-0.4, 0.5), (0.3, 0.3)];
    let mut v = Vec::new();
    for f in 0..s.fields.len() {
        let (hx, hy) = s.field_sel_norm(FieldSel::Index(f), w).unwrap();
        let spec = s.object_spec(hx, hy).unwrap();
        for &(x, y) in &pts {
            if let Some(q) = s.aim_pupil(spec, [x, y], w) {
                let (p, k) = s.pupil_ray(spec, q);
                v.push((lensbench_nsc::back_off(s, spec, p, k), k));
            }
        }
    }
    v
}

/// 順次の系 seq（経路 want）と非順次の枝を、光線ごと・偏光 x・y ごとに比べる。比べた数を返す
#[allow(clippy::too_many_arguments)]
fn compare(
    label: &str,
    tr: &Tracer,
    seq: &System,
    coat: &Coatings,
    want: &[(usize, EventKind)],
    rays: &[(V3, V3)],
    pos_tol: f64,
    pow_tol: f64,
) -> usize {
    let w = seq.primary;
    let mut n = 0;
    let r = seq.frames().obj.r;
    for (i, &(p, k)) in rays.iter().enumerate() {
        for j in [
            [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
            [C64::new(0.0, 0.0), C64::new(1.0, 0.0)],
        ] {
            let t = seq
                .trace_pol_launch(
                    &Launch::Rays { p: &[p], k: &[k] },
                    w,
                    PolIn::new(&[j], coat).no_phase(),
                    RecSel::Off,
                )
                .unwrap();
            let ro = &t.trace.rays[0];
            if !ro.status.is_ok() || ro.vig != 0 {
                continue;
            }
            let p_seq: f64 =
                t.e[0][0].iter().map(|z| z.norm_sqr()).sum::<f64>() / e0_power(seq, k, j);
            let st = StartRay::polarized(p, k, j, &r, 1.0);
            let mut out = Vec::new();
            tr.trace(&st, i as u64, false, &mut out);
            let br: Vec<_> = out
                .iter()
                .filter(|b| {
                    let ev: Vec<(usize, EventKind)> =
                        b.hits.iter().map(|h| (h.face, h.kind)).collect();
                    lensbench_nsc::seq::same_events(&ev, want)
                })
                .collect();
            // 縁・機構部品などで順次と違う所に当たった枝は無いことがある（順次の追跡は縁を見ない）
            let Some(b) = br.first() else {
                continue;
            };
            assert_eq!(
                br.len(),
                1,
                "{label} ray {i}: {} branches with the same path",
                br.len()
            );
            let End::Detected { x, y, .. } = b.end else {
                panic!("{label}: not detected")
            };
            let (dx, dy) = (x - ro.xyz[0], y - ro.xyz[1]);
            assert!(
                dx.abs() < pos_tol && dy.abs() < pos_tol,
                "{label} ray {i} {j:?}: position off by ({dx:e}, {dy:e}) mm"
            );
            for c in 0..3 {
                let d = b.k[c] - ro.k[c];
                assert!(
                    d.abs() < 1e-11,
                    "{label} ray {i} {j:?}: direction off by {d:e}"
                );
            }
            let rel = (b.power - p_seq).abs() / p_seq.max(1e-300);
            assert!(
                rel < pow_tol,
                "{label} ray {i} {j:?}: power {} vs {} (rel {rel:e})",
                b.power,
                p_seq
            );
            n += 1;
        }
    }
    n
}

/// 2 回反射の枝がゴーストの展開（ghost_system）と位置 1e-9 mm・パワー 1e-9 で一致する（A0・F0 の全組）
#[test]
fn double_bounces_match_the_ghost_systems() {
    for name in ["A0", "F0"] {
        let s = load(name);
        let coat = Coatings::for_system(&s).unwrap();
        let sc = scene_of(&s);
        let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
        let rays = rays_of(&s);
        let mut total = 0;
        let ps = pairs(&s, 1, s.image());
        assert!(!ps.is_empty());
        for (a, b) in ps {
            let g = ghost_system(&s, a, b).unwrap();
            let path = RayPath::sequential(&g.sys, None).unwrap();
            let want = expected(&sc, &path, |j| g.origin[j].and_then(|o| sc.face_of(0, o)));
            assert_eq!(
                want.iter().filter(|e| e.1.reflects()).count(),
                2,
                "{name} {a} {b}"
            );
            let gc = Coatings::for_system(&g.sys).unwrap();
            total += compare(
                &format!("{name} ghost {a} {b}"),
                &tr,
                &g.sys,
                &gc,
                &want,
                &rays,
                1e-9,
                1e-9,
            );
        }
        // ほとんどの組・光線で比べている
        eprintln!("{name}: {total} branches compared");
        assert!(total > 100, "{name}: only {total} branches compared");
        // 反射の無い枝は元の系そのもの
        let path = RayPath::sequential(&s, None).unwrap();
        let want = expected(&sc, &path, |j| sc.face_of(0, j));
        let n = compare(
            &format!("{name} direct"),
            &tr,
            &s,
            &coat,
            &want,
            &rays,
            1e-9,
            1e-9,
        );
        assert!(n > 0);
    }
}

fn env() -> Env<'static> {
    Env {
        step_files: None,
        base: root().join("tests/refs"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    }
}

/// プロジェクトの場面の、展開ごとの経路の枝が展開した系と一致する。比べた数を返す
fn project_paths(label: &str, p: &Project, env: &Env, coat: Option<&Coatings>) -> usize {
    let xs = expansions(p, env).unwrap();
    let sc = Scene::from_project(p, env).unwrap();
    let systems: Vec<&System> = xs.iter().map(|x| &x.1.system).collect();
    let own = Coatings::for_system(systems[0]).unwrap();
    let coat = coat.unwrap_or(&own);
    let tr = Tracer::new(&sc, &systems, coat, &wide()).unwrap();
    let mut n = 0;
    for (i, (name, x)) in xs.iter().enumerate() {
        let s = &x.system;
        let path = RayPath::sequential(s, None).unwrap();
        let want = expected(&sc, &path, |j| sc.face_of(i, j));
        let rays = rays_of(s);
        let m = compare(
            &format!("{label} {name}"),
            &tr,
            s,
            coat,
            &want,
            &rays,
            1e-9,
            1e-9,
        );
        assert!(m > 0, "{label} {name}: nothing compared");
        n += m;
    }
    n
}

/// 反射 1 回の枝が光束の turn（玉の面での部分反射で戻る）と一致する
#[test]
fn single_reflections_match_the_turned_beams() {
    for surf in [0, 1] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "glass_catalogs": ["SCHOTT"],
              "aperture": {{"type": "epd", "value": 4}}, "object_distance": 100,
              "fields": {{"type": "angle", "points": [[0, 0], [0, 2]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}}],
              "beams": [{{"name": "g", "turn": {{"block": "L", "surface": {surf}}}}}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        project_paths(&format!("turn {surf}"), &p, &env(), None);
    }
}

/// 視野を斜めにした（光線が BS の面に斜めに入る）p
fn oblique(p: &Project) -> Project {
    let mut v: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
    v["fields"] = serde_json::json!({"type": "angle", "points": [[0, 0], [0.2, 0.3], [-0.5, 0.1]]});
    Project::from_json(&v.to_string()).unwrap()
}

/// 大域の座標に置いた BS（`at`）・合流で入る BS の面でも、斜めの光線の屈折が順次の系と同じ（面の両側の媒質を
/// 光の進む向きで決める。鏡の回数の偶奇では合わない）。媒質の食い違いの注意も出ない
#[test]
fn placed_and_joined_bs_refract_oblique_rays() {
    let f = root().join("examples/projects/P20_mach_zehnder.json");
    let env = Env::for_file(&f, &[root().join("tests/glass")], None);
    let mut cases = vec![("P20".to_string(), Project::load(&f).unwrap(), env)];
    for (s, port, r_loop) in [(1.0, "c", true), (-1.0, "d", false)] {
        cases.push((
            format!("ring {port}"),
            crate::fixtures::ring(s, port, r_loop),
            self::env(),
        ));
    }
    for (label, p, env) in cases {
        let p = oblique(&p);
        let sc = Scene::from_project(&p, &env).unwrap();
        let media: Vec<&String> = sc.notes.iter().filter(|n| n.contains("media")).collect();
        assert!(media.is_empty(), "{label}: {media:?}");
        assert!(project_paths(&label, &p, &env, None) > 0, "{label}");
    }
}

/// 反射 2 回以上の枝が、turn を並べた光束（玉の中の 2 回反射・玉をまたぐゴースト・4 回）と一致する
#[test]
fn multiple_reflections_match_the_turn_lists() {
    for turns in [
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}]"#,
        r#"[{"block": "M", "surface": 0}, {"block": "L", "surface": 1}]"#,
        r#"[{"block": "M", "surface": 1}, {"block": "L", "surface": 0}]"#,
        r#"[{"block": "M", "surface": 0}, {"block": "L", "surface": 1},
            {"block": "M", "surface": 1}, {"block": "M", "surface": 0}]"#,
        r#"[{"block": "L", "surface": 1}, {"block": "L", "surface": 0}, {"block": "M", "surface": 0}]"#,
    ] {
        let txt = format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "glass_catalogs": ["SCHOTT"],
              "aperture": {{"type": "epd", "value": 4}}, "object_distance": 100,
              "fields": {{"type": "angle", "points": [[0, 0], [0, 2]]}},
              "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 10}},
              {{"type": "lens", "id": "L", "source": {{"surfaces": [
                 {{ "radius": 40, "t": 4, "medium": "N-BK7", "semi": 8 }}, {{"radius": -60, "semi": 8}}]}}}},
              {{"type": "air", "t": 8}},
              {{"type": "lens", "id": "M", "source": {{"surfaces": [
                 {{ "radius": 30, "t": 3, "medium": "N-BK7", "semi": 8 }}, {{"radius": 80, "semi": 8}}]}}}},
              {{"type": "air", "t": 20}}],
              "beams": [{{"name": "g", "turn": {turns}}}]}}"#
        );
        let p = Project::from_json(&txt).unwrap();
        // 並べた turn の数だけ鏡で折り返す
        let x = expand(
            &p,
            &env(),
            &ExpandOpts {
                state: Some("g"),
                ..Default::default()
            },
        )
        .unwrap();
        let mirrors = x.system.surfaces.iter().filter(|d| d.is_mirror()).count();
        assert_eq!(mirrors, p.beams[0].turn.len(), "{turns}");
        assert!(project_paths(turns, &p, &env(), None) > 0, "{turns}");
    }
}

/// BS の経路の枝が tests/splitter の系（BS の経路ごとの展開）と一致する
#[test]
fn splitter_branches_match_the_bs_paths() {
    let mut n = 0;
    for e in std::fs::read_dir(root().join("tests/splitter"))
        .unwrap()
        .flatten()
    {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "json") && !p.ends_with("bs_refs.json") {
            let pr = Project::load(&p).unwrap();
            let env = Env::for_file(&p, &[root().join("tests/glass")], None);
            let c = Coatings {
                file: lensbench_core::coating::CoatingFile::load(
                    &root().join("tests/splitter/LBBS.DAT"),
                )
                .unwrap(),
                ..Default::default()
            };
            n += project_paths(&p.display().to_string(), &pr, &env, Some(&c));
        }
    }
    assert!(n > 0);
}

/// 六角柱の BS の透過・反射の腕（T・R）と往復（TT・TR・RT・RR）が、順次の展開と同じ所・向き・パワーで届く: 傾きの軸と
/// 符号、キューブに近い角と大きな角、膜のある面、斜めの視野。どの光線も抜けない
#[test]
fn hex_splitter_branches_match_the_bs_paths() {
    let c = Coatings {
        file: lensbench_core::coating::CoatingFile::load(&root().join("tests/splitter/LBBS.DAT"))
            .unwrap(),
        ..Default::default()
    };
    // 口 D の先は、斜めに戻る光が絞り・ほかの経路の像面に当たらない長さ
    let arms = r#", "ports": {
        "b": [{"type": "air", "t": 20}, {"type": "mirror", "back": true, "surface": {"semi": 20}, "tilt": [0.3, 0, 0]}],
        "c": [{"type": "air", "t": 23}, {"type": "mirror", "back": true, "surface": {"semi": 20}}],
        "d": [{"type": "air", "t": 12}]}"#;
    let ratio = r#""ratio": 0.3"#;
    let coated = r#""coat": "BS3", "ar": "AR2""#;
    for (angle, face) in [
        ("[56.25, 0]", ratio),
        ("[56.25, 0]", coated),
        ("[-56.25, 0]", coated),
        ("[0, 56.25]", coated),
        ("[0, -56.25]", coated),
        // この膜では RR の片方の偏光が閾値より弱いので、分岐比で
        ("[50, 0]", ratio),
        ("[67.5, 0]", coated),
    ] {
        for (ports, after, paths) in [("", r#", {"type": "air", "t": 30}"#, 2), (arms, "", 4)] {
            let p = Project::from_json(&format!(
                r#"{{"wavelengths": [{{"um": 0.5875618}}], "glass_catalogs": ["SCHOTT"],
                  "aperture": {{"type": "epd", "value": 9}},
                  "fields": {{"type": "angle", "points": [[0, 0], [1, 0.5], [-0.5, 1]]}},
                  "blocks": [{{"type": "stop", "semi": 6}}, {{"type": "air", "t": 10}},
                  {{"type": "splitter", "id": "BS", "form": "hex", "size": 10, "glass": "N-BK7", "angle": {angle}, {face}{ports}}}{after}]}}"#
            ))
            .unwrap();
            let label = format!("hex {angle} {face}");
            assert_eq!(expansions(&p, &env()).unwrap().len(), paths, "{label}");
            // 経路 × 視野 3 × 瞳 5 点 × 偏光 x・y
            let n = project_paths(&label, &p, &env(), Some(&c));
            assert_eq!(n, paths * 3 * 5 * 2, "{label}");
        }
    }
}

/// BS の面で折り返す光束（`turn` の `face`）の枝が非順次の枝と同じ所・向き・光路長を通る: キューブの外からの反射
/// （入口の面 a・戻りで入る面 b）、中からの反射の後の口（経路の次の文字で A・D・C）、平板の裏の中からの反射（T で
/// C の側、R でもう 1 往復して B の側）、分けない表を外から返す平板
#[test]
fn bs_face_turns_match_the_branches() {
    let cases = [
        (
            "mich_RT",
            r#"[{"name": "a", "turn": {"block": "BS", "face": "a"}},
                {"name": "bTT", "path": "TT", "turn": {"block": "BS", "face": "b"}},
                {"name": "bTR", "path": "TR", "turn": {"block": "BS", "face": "b"}},
                {"name": "cRT", "path": "RT", "turn": {"block": "BS", "face": "c"}},
                {"name": "cRR", "path": "RR", "turn": {"block": "BS", "face": "c"}},
                {"name": "b1", "path": "TR", "turn": {"block": "BS", "face": "b", "pass": 1}},
                {"name": "d1", "path": "TRTT", "turn": {"block": "BS", "face": "d", "pass": 1}}]"#,
        ),
        (
            "plate_T",
            r#"[{"name": "TT", "path": "TT", "turn": {"block": "BS", "face": "back"}},
                {"name": "TR", "path": "TR", "turn": {"block": "BS", "face": "back"}}]"#,
        ),
        (
            "plate_back_R",
            r#"[{"name": "front", "turn": {"block": "BS", "face": "front"}}]"#,
        ),
    ];
    let c = Coatings {
        file: lensbench_core::coating::CoatingFile::load(&root().join("tests/splitter/LBBS.DAT"))
            .unwrap(),
        ..Default::default()
    };
    for (name, beams) in cases {
        let f = root().join(format!("tests/splitter/{name}.json"));
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("path");
        v["beams"] = serde_json::from_str(beams).unwrap();
        let p = Project::from_json(&v.to_string()).unwrap();
        let env = Env::for_file(&f, &[root().join("tests/glass")], None);
        for b in &p.beams {
            let x = expand(
                &p,
                &env,
                &ExpandOpts {
                    state: Some(&b.name),
                    ..Default::default()
                },
            )
            .unwrap();
            // 分ける面でない BS の面の部分反射が 1 つ
            let turned = x
                .system
                .surfaces
                .iter()
                .filter(|d| d.is_mirror() && d.reflect.is_some() && d.comment.ends_with("face"))
                .count();
            assert_eq!(turned, 1, "{name} {}", b.name);
        }
        assert!(project_paths(name, &p, &env, Some(&c)) > 0, "{name}");
    }
}

fn check_budget(label: &str, b: &Budget, tol: f64) {
    let r = b.residual() / b.source;
    assert!(
        r.abs() < tol,
        "{label}: residual {r:e} of the source ({b:?})"
    );
}

/// エネルギーの収支（検出 + 吸収 + 外へ + 閾値で捨てた + 上限で止めた = 光源）が 1e-12
#[test]
fn the_energy_budget_closes() {
    for name in ["A0", "F0", "C0"] {
        let s = load(name);
        let coat = Coatings::for_system(&s).unwrap();
        let sc = scene_of(&s);
        let tr = Tracer::new(&sc, &[&s], &coat, &NscOpts::default()).unwrap();
        let src = system_source(
            &s,
            &[0, s.fields.len() - 1],
            9,
            s.primary,
            1.0,
            None,
            &|_, x, _| vec![1.0; x.len()],
        )
        .unwrap();
        let r = tr.run(&src).unwrap();
        check_budget(name, &r.budget, 1e-12);
        assert!((r.budget.source - 1.0).abs() < 1e-12);
        let det: f64 = r.detectors.iter().map(|d| d.total()).sum();
        // 検出器の矩形の外（像面の半直径の外）の枝は数えないので、画素の和は検出の和以下
        assert!(det <= r.budget.detected * (1.0 + 1e-12));
        let paths: f64 = r.paths.iter().map(|p| p.power).sum();
        assert!(
            (paths - r.budget.detected).abs() < 1e-12,
            "{name}: {paths} vs {}",
            r.budget.detected
        );
        eprintln!(
            "{name}: {} paths, detected {:.6}, absorbed {:.3e}, escaped {:.3e}, discarded {:.3e}",
            r.paths.len(),
            r.budget.detected,
            r.budget.absorbed,
            r.budget.escaped,
            r.budget.discarded
        );
    }
}

/// モンテカルロは決まった分岐と画素ごとに 3σ 以内、スレッド数 1・4 で同じ値
#[test]
fn monte_carlo_agrees_with_the_deterministic_split() {
    let s = load("A0");
    let coat = Coatings::for_system(&s).unwrap();
    let sc = scene_of(&s);
    let det = NscOpts {
        detector: DetectorSpec {
            half: None,
            pixels: [8, 8],
            ..Default::default()
        },
        ..Default::default()
    };
    let mc = NscOpts {
        split: Split::MonteCarlo { seed: 11 },
        ..det.clone()
    };
    let src = system_source(&s, &[0], 41, s.primary, 1.0, None, &|_, x, _| {
        vec![1.0; x.len()]
    })
    .unwrap();
    let a = Tracer::new(&sc, &[&s], &coat, &det)
        .unwrap()
        .run(&src)
        .unwrap();
    // 光線を増やしてばらつきを小さく（同じ光線を何度も撃つ: 乱数は光線の番号ごと）
    let many: Vec<StartRay> = (0..20).flat_map(|_| src.iter().copied()).collect();
    let tm = Tracer::new(&sc, &[&s], &coat, &mc).unwrap();
    let m1 = lensbench_core::par::with_threads(Some(1), || tm.run(&many).unwrap());
    let m4 = lensbench_core::par::with_threads(Some(4), || tm.run(&many).unwrap());
    assert_eq!(m1, m4);
    let d4 = lensbench_core::par::with_threads(Some(4), || {
        Tracer::new(&sc, &[&s], &coat, &det)
            .unwrap()
            .run(&src)
            .unwrap()
    });
    assert_eq!(a, d4);
    let k = 20.0;
    let (pa, pm) = (&a.detectors[0], &m1.detectors[0]);
    let mut checked = 0;
    for q in 0..pa.power.len() {
        let want = pa.power[q];
        let got = pm.power[q] / k;
        // モンテカルロの枝 1 本のパワーは光源の光線 1 本のパワー（unit）の程度で、画素に入る本数はポアソン:
        // 期待値 want·k / unit 本、σ(got) = √(want · unit / k)
        let unit = 1.0 / src.len() as f64;
        let sigma = (want * unit / k).sqrt() + 1e-12;
        assert!(
            (got - want).abs() < 3.0 * sigma.max(want * 1e-6),
            "pixel {q}: mc {got} vs {want} (σ {sigma})"
        );
        if want > 0.0 {
            checked += 1;
        }
    }
    assert!(checked > 4);
}

/// 空気中の絞りは開口の外を遮る有限の板: 最初に当たるのが板の中（開口の外）なら吸収、開口の中と板の外径（システムの面の
/// 半直径の最大）の外は素通り
#[test]
fn the_stop_is_a_finite_plate() {
    let s = load("A0");
    let coat = Coatings::for_system(&s).unwrap();
    let sc = scene_of(&s);
    let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
    let fi = sc
        .faces
        .iter()
        .position(|f| sc.objects[f.object].kind == ObjectKind::Stop)
        .expect("a stop");
    let f = &sc.faces[fi];
    let semi = f.refs[0].surf;
    let semi = s.surfaces[semi].semi;
    let big = s
        .surfaces
        .iter()
        .filter(|d| !d.ignore)
        .map(|d| d.semi.max(d.mech_semi.unwrap_or(0.0)))
        .fold(0.0, f64::max);
    let col = |c: usize| -> V3 { [f.frame.r[0][c], f.frame.r[1][c], f.frame.r[2][c]] };
    let (ex, ez) = (col(0), col(2));
    let start = |rad: f64| -> V3 { [0, 1, 2].map(|a| f.frame.o[a] + ex[a] * rad - ez[a] * 1e-3) };
    let hit_stop = |rad: f64| {
        let st = StartRay::polarized(
            start(rad),
            ez,
            [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
            &f.frame.r,
            1.0,
        );
        let mut out = Vec::new();
        tr.trace(&st, 0, true, &mut out);
        // 光源の光線が最初に当たる所（反射して戻った枝は見ない）
        out.iter().any(|b| {
            b.hits
                .first()
                .is_some_and(|h| h.face == fi && h.kind == EventKind::Absorb)
        })
    };
    assert!(big > semi * 1.01, "A0: plate {big} vs aperture {semi}");
    assert!(
        hit_stop(0.5 * (semi + big)),
        "inside the plate, outside the aperture"
    );
    assert!(!hit_stop(0.5 * semi), "inside the aperture");
    assert!(!hit_stop(big * 1.5), "outside the plate");
}

/// 経路ごとの画素の和は検出器の画素の和に一致し、図に描く枝は経路の表と同じ出来事の列で光源の始点から始まる
#[test]
fn path_pixels_and_polylines_agree_with_the_table() {
    let s = load("A0");
    let coat = Coatings::for_system(&s).unwrap();
    let sc = scene_of(&s);
    let tr = Tracer::new(&sc, &[&s], &coat, &NscOpts::default()).unwrap();
    let src = system_source(
        &s,
        &[0, s.fields.len() - 1],
        9,
        s.primary,
        1.0,
        None,
        &|_, x, _| vec![1.0; x.len()],
    )
    .unwrap();
    let r = tr.run(&src).unwrap();
    let d = &r.detectors[0];
    let mut sum = vec![0.0; d.power.len()];
    for p in &r.paths {
        let inside: f64 = p.pixels.iter().map(|x| x.1).sum();
        assert!(inside <= p.power * (1.0 + 1e-12));
        assert!(p.pixels.windows(2).all(|w| w[0].0 < w[1].0));
        for &(q, w) in &p.pixels {
            sum[q] += w;
        }
    }
    for (a, b) in sum.iter().zip(&d.power) {
        assert!((a - b).abs() <= 1e-12 * b.abs().max(1e-12), "{a} vs {b}");
    }
    let ids = lensbench_nsc::spread(src.len(), 20);
    assert!(!ids.is_empty() && ids.len() <= 20);
    let lines = tr.polylines(&src, &ids).unwrap();
    assert!(!lines.is_empty());
    for l in &lines {
        assert!(r.paths.iter().any(|p| p.events == l.events));
        assert_eq!(l.pts.len(), l.events.len() + 1);
        assert!(ids.iter().any(|&i| src[i].p == l.pts[0]));
        assert_eq!(l.events.last().unwrap().1, EventKind::Detect);
    }
    // 番号の同じ光線は run と同じ枝（2 回反射の枝も出る）
    assert!(lines
        .iter()
        .any(|l| l.events.iter().filter(|e| e.1.reflects()).count() == 2));
}

fn load_path(rel: &str) -> System {
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root().join(rel), &opt).unwrap()
}

/// 自動の半直径の系（端の視野の瞳の縁の光線が面の開口の円にちょうど当たる）: 面と縁の継ぎ目で閉じ込められず、
/// 像面の半直径ちょうどの既定の検出器にも届く（反射の無い光は大きな検出器と同じ値）
#[test]
fn rays_at_the_edge_of_a_face_are_not_trapped() {
    for rel in [
        "tests/surftypes_os/O3/system.zmx",
        "tests/surftypes_os/I7/system.zmx",
        "tests/surftypes_os/I4/system.zmx",
        "tests/refs/Z1/system.zmx",
    ] {
        let s = load_path(rel);
        let coat = Coatings::for_system(&s).unwrap();
        let sc = scene_of(&s);
        let last = s.fields.len() - 1;
        let src = system_source(&s, &[last], 5, s.primary, 1.0, None, &|_, x, _| {
            vec![1.0; x.len()]
        })
        .unwrap();
        let t0 = std::time::Instant::now();
        let r = Tracer::new(&sc, &[&s], &coat, &NscOpts::default())
            .unwrap()
            .run(&src)
            .unwrap();
        let dt = t0.elapsed().as_secs_f64();
        check_budget(rel, &r.budget, 1e-12);
        assert_eq!(r.budget.truncated, 0.0, "{rel}");
        let w = Tracer::new(&sc, &[&s], &coat, &wide())
            .unwrap()
            .run(&src)
            .unwrap();
        // 反射の無い経路（順次の光）は、像面の半直径ちょうどの既定の検出器でも全部数える。反射した枝は像面の外にも落ちる
        let direct = |r: &lensbench_nsc::NscResult| -> f64 {
            r.paths
                .iter()
                .filter(|p| p.reflections() == 0)
                .map(|p| p.power)
                .sum()
        };
        assert!(
            (direct(&r) - direct(&w)).abs() < 1e-12,
            "{rel}: direct light {} with the default detector, {} with a wide one",
            direct(&r),
            direct(&w)
        );
        eprintln!("{rel}: {dt:.3} s, detected {:.6}", r.budget.detected);
    }
}

/// 合流で同じ BS へ戻る輪（サニャック・リング共振器）の枝が、輪の経路ごとの展開と一致する
#[test]
fn ring_branches_match_the_ring_paths() {
    for (s, port, r_loop) in [(1.0, "c", true), (-1.0, "d", false)] {
        let p = crate::fixtures::ring(s, port, r_loop);
        project_paths(&format!("ring {port}"), &p, &env(), None);
    }
}

/// プリズムの見本のプロジェクト: 絞りの後ろ 20 mm にプリズム、後ろの空気 back（戻る形では絞りより手前で止める）
fn prism_project(prism: &str, back: f64) -> Project {
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5875618}}],
          "aperture": {{"type": "epd", "value": 4}},
          "fields": {{"type": "angle", "points": [[0, 0], [0, 1.5], [1, -0.7]]}},
          "blocks": [{{"type": "stop", "semi": 2}}, {{"type": "air", "t": 20}},
            {prism}, {{"type": "air", "t": {back}}}]}}"#
    );
    Project::from_json(&txt).unwrap()
}

/// 立体として置いたプリズム（面の本当の形で切り、中実は閉じる面で閉じる）を非順次で追った枝が、順次の展開と光線
/// 1 本ずつ位置 1e-9 mm・パワー 1e-9 で一致する。順の区画で切った（clip）ものは、順次で通った光線が全部同じ経路で届く
#[test]
fn prisms_as_solids_match_the_sequential_passes() {
    let cases = [
        (
            "hollow corner cube",
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "offset": [0.37, 4], "roll": 10, "clip": true}"#,
            10.0,
        ),
        (
            "solid corner cube",
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "glass": "N-BK7", "offset": [0.37, 4], "roll": 10, "order": "acb", "clip": true}"#,
            10.0,
        ),
        (
            "roof",
            r#"{"type": "prism", "kind": "roof", "size": 6, "length": 8, "offset": [0, 3], "clip": true}"#,
            10.0,
        ),
        (
            "retro right angle",
            r#"{"type": "prism", "kind": "right_angle", "mode": "retro", "size": 6, "length": 8, "glass": "N-BK7", "offset": [0, 3], "clip": true}"#,
            10.0,
        ),
        (
            "fold",
            r#"{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7"}"#,
            30.0,
        ),
        (
            "knife edge",
            r#"{"type": "prism", "kind": "knife_edge", "size": 10, "offset": [0, -4]}"#,
            30.0,
        ),
        (
            "hypotenuse mirror",
            r#"{"type": "prism", "kind": "hypotenuse_mirror", "size": 10, "length": 12}"#,
            30.0,
        ),
    ];
    for (label, prism, back, glrs) in cases.iter().map(|&(l, p, b)| (l, p, b, false)).chain([(
        "solid corner cube with glrs",
        cases[1].1,
        10.0,
        true,
    )]) {
        let mut p = prism_project(prism, back);
        if glrs {
            // 大域の基準の面をプリズムの後ろの空気に（場面の大域の座標が展開の座標と違う）
            let mut v: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
            v["blocks"][3]["id"] = "A9".into();
            v["glrs"] = serde_json::json!({"block": "A9", "surface": 0});
            p = Project::from_json(&v.to_string()).unwrap();
        }
        let env = env();
        let xs = expansions(&p, &env).unwrap();
        let sc = Scene::from_project(&p, &env).unwrap();
        assert!(sc.notes.is_empty(), "{label}: {:?}", sc.notes);
        let s = &xs[0].1.system;
        let coat = Coatings::for_system(s).unwrap();
        let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
        let want = expected(&sc, &RayPath::sequential(s, None).unwrap(), |j| {
            sc.face_of(0, j)
        });
        let rays = rays_of(s);
        // 順次で像面まで届く光線（偏光 2 つずつ比べる）
        let ok = rays
            .iter()
            .filter(|&&(p, k)| {
                let t = s.trace_launch(
                    &Launch::Rays { p: &[p], k: &[k] },
                    s.primary,
                    None,
                    RecSel::Off,
                );
                t.rays[0].status.is_ok() && t.rays[0].vig == 0
            })
            .count();
        assert!(ok > 5, "{label}: {ok} rays");
        let n = compare(label, &tr, s, &coat, &want, &rays, 1e-9, 1e-9);
        assert_eq!(n, 2 * ok, "{label}");
    }
}

/// 中実のプリズムは閉じた 1 つの立体（順次の系に無い端の面・側面も）、中空は鏡が 1 枚ずつ。端の面へ向かう光線は
/// 端の面に当たる（立体の外へ抜けない）
#[test]
fn solid_prisms_are_closed() {
    let env = env();
    let count = |prism: &str| {
        let p = prism_project(prism, 30.0);
        let sc = Scene::from_project(&p, &env).unwrap();
        let mut v: Vec<(ObjectKind, usize, bool)> = sc
            .objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Lens | ObjectKind::Mirror))
            .map(|o| (o.kind, o.faces.len(), o.closed))
            .collect();
        v.sort_by_key(|x| x.1);
        v
    };
    assert_eq!(
        count(
            r#"{"type": "prism", "kind": "corner_cube", "size": 12, "glass": "N-BK7", "offset": [0.3, 0.2]}"#
        ),
        [(ObjectKind::Lens, 5, true)]
    );
    assert_eq!(
        count(r#"{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7"}"#),
        [(ObjectKind::Lens, 5, true)]
    );
    assert_eq!(
        count(r#"{"type": "prism", "kind": "corner_cube", "size": 12, "offset": [0.3, 0.2]}"#),
        [(ObjectKind::Mirror, 1, true); 3]
    );
    // 直角プリズム（稜の長さ 10）の入口の x = 4 へ、x へ 40° 傾けて入れる: 斜面の前に端の面 x = 5 に当たり、
    // 入射角 90° − asin(sin 40° / 1.5168) = 64.9° は臨界角 41.2° を超えるので全反射する
    let p = prism_project(
        r#"{"type": "prism", "kind": "right_angle", "size": 10, "glass": "N-BK7"}"#,
        30.0,
    );
    let xs = expansions(&p, &env).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
    let t = 40f64.to_radians();
    let k = [t.sin(), 0.0, t.cos()];
    let p0 = [4.0 - 2.0 * k[0] / k[2], 0.0, 20.0 - 2.0];
    let r = s.frames().obj.r;
    let mut out = Vec::new();
    for st in StartRay::unpolarized(p0, k, &r, 1.0) {
        tr.trace(&st, 0, true, &mut out);
    }
    let main = out
        .iter()
        .max_by(|a, b| a.power.total_cmp(&b.power))
        .unwrap();
    let ends: Vec<usize> = main.hits.iter().map(|h| h.face).collect();
    let side = main
        .hits
        .iter()
        .position(|h| sc.faces[h.face].refs.is_empty())
        .unwrap_or_else(|| panic!("no end face: {ends:?}"));
    assert_eq!(main.hits[side].kind, EventKind::Tir, "{ends:?}");
    assert!(
        (main.hits[side].p[0] - 5.0).abs() < 1e-9,
        "{:?}",
        main.hits[side].p
    );
}

/// 中空のコーナーキューブの主光線（光軸をずらさない）は 3 枚の鏡の稜を通って頂点に当たる。同じ点で 2 枚の鏡の間を
/// 行き来して出来事の数の上限で止まらず、入りと逆向きに戻る
#[test]
fn hollow_corner_cube_chief_ray_returns() {
    let env = env();
    for prism in [
        r#"{"type": "prism", "kind": "corner_cube", "size": 12}"#,
        r#"{"type": "prism", "kind": "roof", "size": 6, "length": 8}"#,
    ] {
        let p = prism_project(prism, 10.0);
        let xs = expansions(&p, &env).unwrap();
        let sc = Scene::from_project(&p, &env).unwrap();
        let s = &xs[0].1.system;
        let coat = Coatings::for_system(s).unwrap();
        let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
        // 絞りの後ろ 15 mm（像面とプリズムの間）から光軸に沿って
        let k = [0.0, 0.0, 1.0];
        let r = s.frames().obj.r;
        let mut out = Vec::new();
        for st in StartRay::unpolarized([0.0, 0.0, 15.0], k, &r, 1.0) {
            tr.trace(&st, 0, true, &mut out);
        }
        let main = out
            .iter()
            .max_by(|a, b| a.power.total_cmp(&b.power))
            .unwrap();
        assert!(
            !matches!(main.end, End::Truncated),
            "{prism}: {:?}",
            main.end
        );
        assert!(main.hits.len() < 10, "{prism}: {} events", main.hits.len());
        assert!(main.k[2] < -1.0 + 1e-12, "{prism}: {:?}", main.k);
    }
}

/// 遅延線（例題 P25）: もう 1 度通った V ブロック（`pass`）の面は場面で 1 回目の面にまとまり、非順次の枝が順次の展開と
/// 光線ごとに一致する
#[test]
fn delay_line_scene_matches_the_passes() {
    let f = root().join("examples/projects/P25_delay_line.json");
    let p = Project::from_json(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let env = Env::for_file(&f, &[root().join("tests/glass")], None);
    let sc = Scene::from_project(&p, &env).unwrap();
    assert!(sc.notes.is_empty(), "{:?}", sc.notes);
    // V ブロックの鏡 2 枚（4 回の反射）と直角プリズムミラーの立体 1 つ
    let kinds: Vec<(ObjectKind, usize)> = sc
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Lens | ObjectKind::Mirror))
        .map(|o| (o.kind, o.faces.len()))
        .collect();
    assert_eq!(
        kinds,
        [
            (ObjectKind::Mirror, 1),
            (ObjectKind::Mirror, 1),
            (ObjectKind::Lens, 5)
        ]
    );
    // 小さな検出器（大きな検出器では、像面の近くを通る行きの光が先に当たる）
    let xs = expansions(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let small = NscOpts {
        detector: DetectorSpec {
            half: Some([3.0, 3.0]),
            pixels: [8, 8],
            ..Default::default()
        },
        ..Default::default()
    };
    let tr = Tracer::new(&sc, &[s], &coat, &small).unwrap();
    let want = expected(&sc, &RayPath::sequential(s, None).unwrap(), |j| {
        sc.face_of(0, j)
    });
    let rays = rays_of(s);
    let n = compare("P25", &tr, s, &coat, &want, &rays, 1e-9, 1e-9);
    assert_eq!(n, 2 * rays.len(), "{n}");
}

/// 穴あきの鏡（円形の開口の最小の半径、穴は中心から 7 mm ずれる）: 非順次では穴に入った光線は鏡で反射せず素通りし、
/// 穴の外は反射する。順次の追跡では穴に当たった光線はけられる
#[test]
fn a_hole_in_a_mirror_passes_light() {
    let p = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 20},
          "fields": {"points": [[0, 0]]},
          "blocks": [{"type": "stop", "semi": 12}, {"type": "air", "t": 50},
            {"type": "mirror", "surface": {"radius": -200, "semi": 12.7,
              "aperture": {"type": "circular", "min": 1.5, "max": 12.7, "hole_dy": 7}}},
            {"type": "air", "t": -40}]}"#,
    )
    .unwrap();
    let env = env();
    let xs = expansions(&p, &env).unwrap();
    let s = &xs[0].1.system;
    // 順次: 瞳の y 0.7（高さ 7 mm）は穴でけられ、y 0・−0.7 は通る
    let t = s
        .try_trace(
            FieldSel::Index(0),
            &[0.0, 0.0, 0.0],
            &[0.0, 0.7, -0.7],
            None,
            None,
            false,
        )
        .unwrap();
    assert!(t.ok(0) && !t.ok(1) && t.ok(2));
    // 非順次: 鏡の面の前から軸に平行に打つ
    let coat = Coatings::for_system(s).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
    let fi = sc
        .faces
        .iter()
        .position(|f| sc.objects[f.object].kind == ObjectKind::Mirror)
        .expect("a mirror");
    let f = &sc.faces[fi];
    let col = |c: usize| -> V3 { [f.frame.r[0][c], f.frame.r[1][c], f.frame.r[2][c]] };
    let (ey, ez) = (col(1), col(2));
    let first_on_mirror = |y: f64| {
        let o: V3 = [0, 1, 2].map(|a| f.frame.o[a] + ey[a] * y - ez[a] * 5.0);
        let st = StartRay::polarized(
            o,
            ez,
            [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
            &f.frame.r,
            1.0,
        );
        let mut out = Vec::new();
        tr.trace(&st, 0, true, &mut out);
        out.iter().any(|b| {
            b.hits
                .first()
                .is_some_and(|h| h.face == fi && h.kind == EventKind::Reflect)
        })
    };
    assert!(first_on_mirror(0.0), "outside the hole");
    assert!(first_on_mirror(-7.0), "the other side");
    assert!(!first_on_mirror(7.0), "through the hole");
    assert!(!first_on_mirror(7.0 + 1.4), "near the edge of the hole");
    assert!(first_on_mirror(7.0 + 1.6), "just outside the hole");
}

/// 面の半径で変わる光学濃度: 非順次でも透過の枝と鏡の反射に 10^(−OD(r)) が掛かり（順次と同じ）、Fresnel の
/// 反射の枝には掛からない。掛からなかった分は吸収に入り、収支が閉じる。直す前は nsc が density を読まず、OD 2 の板で
/// transmission の 100 倍の光が検出器に着いた
#[test]
fn surface_density_dims_the_nsc_paths() {
    let plate = |dens: &str| {
        format!(
            r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 8}},
              "fields": {{"points": [[0, 0]]}},
              "blocks": [{{"type": "stop", "semi": 6}}, {{"type": "air", "t": 5}},
                {{"type": "lens", "source": {{"surfaces": [
                  {{"medium": "N-BK7", "t": 2, "semi": 6{dens}}}, {{"semi": 6}}]}}}},
                {{"type": "air", "t": 10}}]}}"#
        )
    };
    let mirror = |dens: &str| {
        format!(
            r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 8}},
              "fields": {{"points": [[0, 0]]}},
              "blocks": [{{"type": "stop", "semi": 6}}, {{"type": "air", "t": 20}},
                {{"type": "mirror", "surface": {{"semi": 6{dens}}}}}, {{"type": "air", "t": -10}}]}}"#
        )
    };
    let table = r#", "density": [[0, 1], [4, 3]]"#;
    // 表の外（4 mm より外）は端の値
    let od = |r: f64| (1.0 + 0.5 * r).min(3.0);
    let env = env();
    // 面 kind の前 5 mm から軸に平行に、高さ y で打った枝
    let run =
        |txt: &str, kind: ObjectKind, y: f64| -> (Vec<lensbench_nsc::Branch>, Budget, usize) {
            let p = Project::from_json(txt).unwrap();
            let xs = expansions(&p, &env).unwrap();
            let s = &xs[0].1.system;
            let coat = Coatings::for_system(s).unwrap();
            let sc = Scene::from_project(&p, &env).unwrap();
            let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
            let fi = sc
                .faces
                .iter()
                .position(|f| sc.objects[f.object].kind == kind)
                .expect("the face");
            let f = &sc.faces[fi];
            let col = |c: usize| -> V3 { [f.frame.r[0][c], f.frame.r[1][c], f.frame.r[2][c]] };
            let (ey, ez) = (col(1), col(2));
            let o: V3 = [0, 1, 2].map(|a| f.frame.o[a] + ey[a] * y - ez[a] * 5.0);
            let st = StartRay::polarized(
                o,
                ez,
                [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
                &f.frame.r,
                1.0,
            );
            let mut out = Vec::new();
            let b = tr.trace(&st, 0, true, &mut out);
            (out, b, fi)
        };
    let direct = |bs: &[lensbench_nsc::Branch]| -> f64 {
        bs.iter()
            .filter(|b| matches!(b.end, End::Detected { .. }))
            .filter(|b| b.hits.iter().all(|h| h.kind != EventKind::Reflect))
            .map(|b| b.power)
            .sum()
    };
    let first_reflect = |bs: &[lensbench_nsc::Branch], fi: usize| -> f64 {
        bs.iter()
            .filter(|b| {
                b.hits.len() == 1 && b.hits[0].face == fi && b.hits[0].kind == EventKind::Reflect
            })
            .map(|b| b.power)
            .sum()
    };
    for y in [0.0, 2.0, 5.0] {
        let want = 10f64.powf(-od(y));
        let (b0, _, fi) = run(&plate(""), ObjectKind::Lens, y);
        let (b1, bud, _) = run(&plate(table), ObjectKind::Lens, y);
        let (d0, d1) = (direct(&b0), direct(&b1));
        assert!(d0 > 0.9, "{d0}");
        assert!(
            (d1 / d0 / want - 1.0).abs() < 1e-12,
            "plate y {y}: {} vs {want}",
            d1 / d0
        );
        let (r0, r1) = (first_reflect(&b0, fi), first_reflect(&b1, fi));
        assert!(
            r0 > 0.03 && (r1 - r0).abs() < 1e-15,
            "front reflection {r0} {r1}"
        );
        assert!(
            bud.absorbed > 0.5 && bud.residual().abs() < 1e-12,
            "{bud:?}"
        );
        // 鏡: 反射の出来事のパワー
        let (m0, _, mi) = run(&mirror(""), ObjectKind::Mirror, y);
        let (m1, _, _) = run(&mirror(table), ObjectKind::Mirror, y);
        let (p0, p1) = (first_reflect(&m0, mi), first_reflect(&m1, mi));
        assert!(
            p0 > 0.5 && (p1 / p0 / want - 1.0).abs() < 1e-12,
            "mirror y {y}: {p0} {p1}"
        );
    }
}

/// 機構部品の壁: 後ろがふさがったミラーのホルダは、開いた側からの光だけ通す（順次の追跡と同じ）。光軸を折る部品は、
/// 穴の並びが折れる点の手前までしか無くても光を通す（折れる点の先を詰まった壁としない）。
/// 素子を受ける保持径より細い縁は、素子の前にあれば光を切り、後ろにあれば切らない
#[test]
fn mounts_absorb_the_same_light_as_the_sequential_trace() {
    let detected = |epd: f64, mirror: &str, mech: &str| {
        let seat = if mech.contains("\"on\"") {
            ""
        } else {
            r#", "holds": ["M"], "seat": true"#
        };
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": {epd}}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop", "semi": 13}}, {{"type": "air", "t": 60}},
              {{"type": "mirror", "id": "M", {mirror}}}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "H", {mech}{seat}}}]}}"#
        ))
        .unwrap();
        let env = Env {
            step_files: None,
            base: PathBuf::from("."),
            glass_dirs: Vec::new(),
            catalog: None,
        };
        let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
        let sc = scene_of(&s);
        let coat = Coatings::for_system(&s).unwrap();
        let src = system_source(&s, &[0], 41, s.primary, 1.0, None, &|_, x, _| {
            vec![1.0; x.len()]
        })
        .unwrap();
        let r = Tracer::new(&sc, &[&s], &coat, &wide())
            .unwrap()
            .run(&src)
            .unwrap();
        // 順次の追跡で通る割合（非順次の光源と同じ 41 × 41 の瞳の格子）
        let g: Vec<(f64, f64)> = (0..41 * 41)
            .map(|i| ((i % 41) as f64 / 20.0 - 1.0, (i / 41) as f64 / 20.0 - 1.0))
            .filter(|(x, y)| x * x + y * y <= 1.0)
            .collect();
        let (px, py): (Vec<f64>, Vec<f64>) = g.into_iter().unzip();
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        let pass = t.rays.iter().filter(|r| r.vig == 0).count() as f64 / px.len() as f64;
        let power: f64 = r.detectors[0].power.iter().sum();
        // 鏡の反射率（膜なしの既定の金属）で割ると同じ割合
        assert!(
            (power / 0.943 - pass).abs() < 0.03,
            "{mech}: {power} {pass}"
        );
        pass
    };
    let holder = |reversed: bool| {
        format!(
            r#""mech": {{"bores": [{{"z0": 10, "z1": 15, "diameter": 25.5}}], "length": 15, "outer_diameter": 30,
            "holds": {{"diameter": 25.4, "seat_z": 10}}}}, "reversed": {reversed}"#
        )
    };
    let flat = r#""surface": {"semi": 12.7}"#;
    assert_eq!(detected(20.0, flat, &holder(false)), 0.0);
    assert_eq!(detected(20.0, flat, &holder(true)), 1.0);
    // 縁（径 18）が素子の前・後ろ
    let lip = |reversed: bool| {
        format!(
            r#""mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": 18}}, {{"z0": 2, "z1": 9, "diameter": 25.5}}], "length": 9, "outer_diameter": 30,
            "holds": {{"diameter": 25.4, "seat_z": 2}}}}, "reversed": {reversed}"#
        )
    };
    let cut = detected(24.0, flat, &lip(false));
    assert!((0.5..0.62).contains(&cut), "{cut}");
    assert_eq!(detected(24.0, flat, &lip(true)), 1.0);
    // 保持径の無い部品の縁の端が、ミラーの面に重なる
    let bare = r#""mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 10}], "length": 3, "outer_diameter": 30}, "on": {"block": "M"}"#;
    assert_eq!(detected(20.0, flat, bare), 1.0);
    let fold = r#""mech": {"bores": [{"z0": 0, "z1": 3, "diameter": 25.4}], "length": 30, "outer_diameter": 30,
        "holds": {"diameter": 25.5},
        "fold": {"z": 15, "angle": 90, "exit": {"bores": [{"z0": 13, "z1": 15, "diameter": 25.4}], "length": 15}}}"#;
    let mirror = r#""fold": [45, 0], "surface": {"semi": 12.7}"#;
    assert_eq!(detected(10.0, mirror, fold), 1.0);
}

/// 角の部品は四隅まで光を止める。側面に接する穴の部品は四隅だけが残る。順次の追跡で通る割合と同じ
#[test]
fn square_parts_absorb_to_their_corners() {
    let part = |bores: &str, length: f64, offset: [f64; 3], tilt: [f64; 3]| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 20}},
            "fields": {{"points": [[0, 0]]}},
            "blocks": [{{"type": "stop", "id": "stop", "semi": 13}}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "P", "mech": {{"bores": [{bores}], "length": {length}, "outer_diameter": 30,
              "outline": "square"}}, "on": {{"block": "stop"}}, "offset": {offset:?}, "tilt": {tilt:?}}}]}}"#
        ))
        .unwrap();
        let env = Env {
            step_files: None,
            base: PathBuf::from("."),
            glass_dirs: Vec::new(),
            catalog: None,
        };
        let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
        let sc = scene_of(&s);
        let coat = Coatings::for_system(&s).unwrap();
        let src = system_source(&s, &[0], 41, s.primary, 1.0, None, &|_, x, _| {
            vec![1.0; x.len()]
        })
        .unwrap();
        let r = Tracer::new(&sc, &[&s], &coat, &wide())
            .unwrap()
            .run(&src)
            .unwrap();
        let power: f64 = r.detectors[0].power.iter().sum();
        let g: Vec<(f64, f64)> = (0..41 * 41)
            .map(|i| ((i % 41) as f64 / 20.0 - 1.0, (i / 41) as f64 / 20.0 - 1.0))
            .filter(|(x, y)| x * x + y * y <= 1.0 + 1e-12)
            .collect();
        let (px, py): (Vec<f64>, Vec<f64>) = g.into_iter().unzip();
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        let pass = t.rays.iter().filter(|r| r.vig == 0).count() as f64 / px.len() as f64;
        assert!((power - pass).abs() < 1e-9, "{bores}: {power} {pass}");
        pass
    };
    let none = [0.0; 3];
    // 穴の無い板の角（部品の中心から 21.2 mm）が光の真ん中に来る置き方: 角の 1/4 だけ切る
    let corner = part("", 3.0, [15.2, 15.2, 20.0], none);
    assert!((0.7..0.8).contains(&corner), "{corner}");
    // 軸まわりに回した板、傾けた長い板（光が側面に当たる）
    part("", 3.0, [15.2, 15.2, 20.0], [0.0, 0.0, 30.0]);
    part("", 25.0, [18.0, 14.0, 10.0], [8.0, -12.0, 0.0]);
    // 側面に接する穴（径 = 一辺 30）は四隅だけが残る
    let bore = r#"{"z0": 0, "z1": 25, "diameter": 30}"#;
    let ring = part(bore, 25.0, [14.13, 14.07, 10.0], none);
    assert!(ring > 0.8 && ring < 1.0, "{ring}");
    part(bore, 25.0, [14.13, 14.07, 10.0], [8.0, -12.0, 0.0]);
}

/// 物体と先頭の面の間の穴（レンズを入れた筒の前の縁）は、順次の追跡と同じ光線を切る（無限遠・有限の物体）
#[test]
fn a_bore_in_front_of_the_first_surface_absorbs_the_same_light() {
    let run = |object: &str, field: f64, d: f64| {
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "epd", "value": 10}}, {object}
            "fields": {{"points": [[0, {field}]]}},
            "blocks": [{{"type": "lens", "id": "L", "source": {{"surfaces": [
                {{"radius": 60, "t": 4, "medium": "N-BK7", "semi": 12.7}}, {{"radius": -60, "semi": 12.7}}]}}}},
              {{"type": "air", "t": 5}}, {{"type": "stop", "id": "stop", "semi": 13}}, {{"type": "air", "t": 60}}],
            "mechanics": [{{"name": "F", "mech": {{"bores": [{{"z0": 0, "z1": 3, "diameter": {d}}}], "length": 3,
              "outer_diameter": 40}}, "on": {{"block": "L"}}, "offset": [0, 0, -40]}}]}}"#
        ))
        .unwrap();
        let s = expand(&p, &env(), &ExpandOpts::default()).unwrap().system;
        let coat = Coatings::for_system(&s).unwrap();
        let src = system_source(&s, &[0], 41, s.primary, 1.0, None, &|_, x, _| {
            vec![1.0; x.len()]
        })
        .unwrap();
        let r = Tracer::new(&scene_of(&s), &[&s], &coat, &wide())
            .unwrap()
            .run(&src)
            .unwrap();
        let (px, py) = lensbench_core::opd::pupil_grid(41);
        let t = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap();
        let pass = t.rays.iter().filter(|r| r.vig == 0).count() as f64 / px.len() as f64;
        (pass, r.detectors[0].power.iter().sum::<f64>())
    };
    for (object, field) in [("", 0.0), ("", 3.0), (r#""object_distance": 100,"#, 0.0)] {
        let (all, full) = run(object, field, 36.0);
        assert_eq!(all, 1.0);
        for d in [2.5, 5.0] {
            let (pass, power) = run(object, field, d);
            assert!(pass > 0.02 && pass < 0.95, "{object} {d}: {pass}");
            // レンズの透過率は瞳でほとんど変わらない
            assert!(
                (power / full - pass).abs() < 0.01,
                "{object} {d}: {pass} {power} {full}"
            );
        }
    }
}

/// 素通りの面が続いても、モンテカルロのルーレットが光線のパワーの期待値を保つ（面ごとに新しい数を引く）
#[test]
fn roulette_keeps_the_mean_power_through_passed_faces() {
    // 透過 0.01 の濃度の開口の後ろに、膜の無い開口を 8 枚
    let mut blocks = vec![
        r#"{"type": "stop", "semi": 6}, {"type": "air", "t": 2}, {"type": "surfaces", "surfaces":
          [{"semi": 6, "aperture": {"type": "circular", "max": 6}, "density": [[0, 2], [6, 2]], "t": 2}]}"#
            .to_string(),
    ];
    for _ in 0..8 {
        blocks.push(
            r#"{"type": "surfaces", "surfaces": [{"semi": 6, "aperture": {"type": "circular", "max": 6}, "t": 2}]}"#
                .to_string(),
        );
    }
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.55}}], "aperture": {{"type": "epd", "value": 8}},
          "fields": {{"points": [[0, 0]]}}, "blocks": [{}, {{"type": "air", "t": 5}}]}}"#,
        blocks.join(", ")
    );
    let p = Project::from_json(&txt).unwrap();
    let env = env();
    let xs = expansions(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let stops = sc.objects.iter().filter(|o| o.kind == ObjectKind::Stop);
    assert_eq!(stops.count(), 10);
    let opts = NscOpts {
        split: Split::MonteCarlo { seed: 5 },
        threshold: 0.9,
        ..wide()
    };
    let tr = Tracer::new(&sc, &[s], &coat, &opts).unwrap();
    let st = StartRay::polarized(
        [0.5, 0.3, -5.0],
        [0.0, 0.0, 1.0],
        [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
        &s.frames().obj.r,
        1.0,
    );
    let n = 100_000;
    let mut sum = 0.0;
    let mut sq = 0.0;
    let mut out = Vec::new();
    for id in 0..n {
        out.clear();
        tr.trace(&st, id, false, &mut out);
        let q: f64 = out.iter().map(|b| b.power).sum();
        sum += q;
        sq += q * q;
    }
    let mean = sum / n as f64;
    let sigma = (sq / n as f64 - mean * mean).max(0.0).sqrt() / (n as f64).sqrt();
    assert!(
        (mean - 0.01).abs() < 4.0 * sigma && sigma < 1e-3,
        "mean {mean} ± {sigma} (0.01 expected)"
    );
}

/// 同じ名前のガラスの面ごとの屈折率のずれ、名前の丸めで同じになる屈折率の媒質、無視した面のガラス: 非順次の光線が
/// 順次の追跡と同じ所・向き・パワーで届く
#[test]
fn faces_use_their_own_refractive_index() {
    use lensbench_core::material::Material;
    let base = load("A0");
    // A0 の 1 つ目と最後の玉は同じガラス
    let glass: Vec<usize> = (1..base.image())
        .filter(|&j| matches!(&base.surfaces[j].mat, Material::Glass(g) if g == &base.surfaces[1].mat.name()))
        .collect();
    assert!(glass.len() > 1, "{glass:?}");
    let last = *glass.last().unwrap();
    let dn = base
        .with_params(&[(base.param(&format!("{last}.dn")).unwrap(), 5e-3)])
        .unwrap();
    let mut index = base.clone();
    index
        .edit(|rx| {
            rx.surfaces[1].mat = Material::Index(1.621);
            rx.surfaces[last].mat = Material::Index(1.624);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        index.surfaces[1].mat.label(),
        index.surfaces[last].mat.label()
    );
    let mut ignored = base.clone();
    ignored
        .edit(|rx| {
            // 1 つ目の玉の後ろの空気に、無視したガラスの面
            let mut d = rx.surfaces[2].clone();
            d.mat = rx.surfaces[1].mat.clone();
            d.ignore = true;
            d.t = 0.0;
            rx.solves.clear();
            rx.pickups.clear();
            rx.units.clear();
            rx.surfaces.insert(3, d);
            Ok(())
        })
        .unwrap();
    for (name, s) in [("index", index), ("dn", dn), ("ignored", ignored)] {
        let coat = Coatings::for_system(&s).unwrap();
        let sc = scene_of(&s);
        assert!(sc.notes.is_empty(), "{name}: {:?}", sc.notes);
        let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
        let path = RayPath::sequential(&s, None).unwrap();
        let want = expected(&sc, &path, |j| sc.face_of(0, j));
        let n = compare(name, &tr, &s, &coat, &want, &rays_of(&s), 1e-9, 1e-9);
        assert!(n > 10, "{name}: {n}");
    }
}

/// 波長の並びが違う系の物も、場面の波長の屈折率で追う（系の波長の番号ではない）
#[test]
fn a_system_with_other_wavelengths_uses_the_index_at_the_wavelength_of_the_scene() {
    let blue = load("A0");
    let mut red = blue.clone();
    red.edit(|rx| {
        // 形は同じまま（間隔のソルブは主波長で変わる）
        rx.solves.clear();
        rx.pickups.clear();
        rx.wavelengths = vec![0.9, 0.6328];
        rx.weights = vec![1.0, 1.0];
        rx.primary = 0;
        Ok(())
    })
    .unwrap();
    let coat = Coatings::for_system(&blue).unwrap();
    // 赤い系だけの場面と、同じ玉の 2 つの系の場面（玉はまとまる）
    for systems in [vec![&red], vec![&red, &blue]] {
        let mut sc = Scene::at_wavelengths(&blue.wavelengths);
        for (i, s) in systems.iter().enumerate() {
            sc.add_system(&format!("system {i}"), s, None).unwrap();
        }
        sc.finish().unwrap();
        assert!(sc.notes.is_empty(), "{:?}", sc.notes);
        let opts = NscOpts {
            wave: Some(blue.primary),
            ..wide()
        };
        let tr = Tracer::new(&sc, &systems, &coat, &opts).unwrap();
        assert_eq!(tr.wavelength(), blue.wavelengths[blue.primary]);
        let path = RayPath::sequential(&blue, None).unwrap();
        let want = expected(&sc, &path, |j| sc.face_of(0, j));
        let n = compare(
            "waves",
            &tr,
            &blue,
            &coat,
            &want,
            &rays_of(&blue),
            1e-9,
            1e-9,
        );
        assert!(n > 10, "{n}");
    }
}

/// 半球の縁すれすれに入る光線も、解析の交点・スネルの法則どおりに屈折する（縁の外は矢高が無く、縁で傾きは無限大になる）
#[test]
fn rays_at_the_rim_of_a_hemisphere_refract() {
    let txt = r#"{"wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
          "aperture": {"type": "epd", "value": 4},
          "fields": {"type": "angle", "points": [[0, 0]]},
          "blocks": [{"type": "stop", "semi": 20}, {"type": "air", "t": 10},
          {"type": "lens", "id": "L", "source": {"surfaces": [
             {"radius": 10, "t": 12, "medium": "N-BK7", "semi": 10}, {"semi": 10}]}},
          {"type": "air", "t": 5}]}"#;
    let p = Project::from_json(txt).unwrap();
    let env = env();
    let xs = expansions(&p, &env).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let tr = Tracer::new(&sc, &[s], &coat, &wide()).unwrap();
    let n = s.index_before(3, 0);
    for d in [1e-2, 1e-6, 1e-10, 1e-13] {
        let y = 10.0 * (1.0 - d);
        // 面 L の頂点は z = 10。面の点は頂点から 10 − √(100 − y²)
        let st = StartRay::polarized(
            [0.0, y, 0.0],
            [0.0, 0.0, 1.0],
            [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
            &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            1.0,
        );
        let mut out = Vec::new();
        tr.trace(&st, 0, true, &mut out);
        // 1 面目で屈折して 2 面目に当たる枝
        let h = &out
            .iter()
            .find(|b| b.hits.len() >= 2 && b.hits[0].kind == EventKind::Transmit);
        let h = &h.unwrap_or_else(|| panic!("{d}: no refracted ray")).hits;
        let q = h[0].p;
        let z = 20.0 - (100.0 - y * y).sqrt();
        // 縁の近くは y の丸めが 1/√(2d) 倍になって z に出る
        assert!(
            (q[2] - z).abs() < 1e-14 / d.sqrt() + 1e-9,
            "{d}: {} {z}",
            q[2]
        );
        let k = [h[1].p[1] - q[1], h[1].p[2] - q[2]];
        let dev = (y / 10.0).asin() - (y / 10.0 / n).asin();
        assert!(((-k[0]).atan2(k[1]) - dev).abs() < 1e-6, "{d}: {k:?} {dev}");
    }
}

/// 面の誤差（Zernike・格子、傾いた細かい格子）は、順次の追跡と同じ光線になる
#[test]
fn figure_errors_match_the_sequential_trace() {
    let n = 41;
    let z: Vec<_> = (0..n * n)
        .map(|k| {
            let (x, y) = ((k % n) as f64, (k / n) as f64);
            serde_json::json!([5e-4 * (1.3 * x).sin() * (0.9 * y).cos(), 0.0, 0.0, 0.0])
        })
        .collect();
    let grid = serde_json::json!({"data": {"nx": n, "ny": n, "dx": 0.7, "dy": 0.7, "xdec": 0, "ydec": 0,
        "z": z, "nodata": vec![false; n * n], "linear": true}});
    let zern = r#"{"fringe": true, "norm": 12, "coef": [0, 0, 0, 0, 0.02, 0, 0.01, 0, 0, 0.01], "extrapolate": true, "dx": 0, "dy": 0}"#;
    let txt = format!(
        r#"{{"wavelengths": [{{"um": 0.5875618}}], "glass_catalogs": ["SCHOTT"],
          "aperture": {{"type": "epd", "value": 12}},
          "fields": {{"type": "angle", "points": [[0, 0], [2, 3]]}},
          "blocks": [{{"type": "stop", "semi": 8}}, {{"type": "air", "t": 6}},
          {{"type": "lens", "id": "L", "source": {{"surfaces": [
             {{"radius": 60, "figure_error": {{"zernike": {zern}, "angle": 25}}, "t": 6, "medium": "N-BK7", "semi": 12}},
             {{"radius": 0, "figure_error": {{"grid": {grid}}}, "semi": 12}}]}}}},
          {{"type": "air", "t": 40}}]}}"#
    );
    let s = expand(
        &Project::from_json(&txt).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    assert_eq!(
        s.surfaces.iter().filter(|d| d.figure().is_some()).count(),
        2
    );
    let sc = scene_of(&s);
    let coat = Coatings::for_system(&s).unwrap();
    let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
    let path = RayPath::sequential(&s, None).unwrap();
    let want = expected(&sc, &path, |j| sc.face_of(0, j));
    let n = compare(
        "figure_error",
        &tr,
        &s,
        &coat,
        &want,
        &rays_of(&s),
        1e-9,
        1e-9,
    );
    assert_eq!(n, 20);
}

/// x と y で曲率の違う面に XY 多項式を足したレンズとミラーで、非順次の光線が順次の追跡と一致する
#[test]
fn biconic_xy_faces_match_the_sequential_trace() {
    let txt = r#"{"wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
          "aperture": {"type": "epd", "value": 12},
          "fields": {"type": "angle", "points": [[0, 0], [2, 3]]},
          "blocks": [{"type": "stop", "semi": 8}, {"type": "air", "t": 6},
          {"type": "lens", "id": "L", "source": {"surfaces": [
             {"shape": "biconic_xy", "radius": 60, "conic": -0.5, "biconic": {"radius_x": 45, "conic_x": 0.3},
              "xy": {"norm": 10, "terms": [[2, 0, 0.02], [1, 1, 0.01], [0, 3, -0.03], [2, 2, 0.02]]},
              "t": 6, "medium": "N-BK7", "semi": 12},
             {"shape": "biconic_xy", "radius": -200, "xy": {"norm": 12, "terms": [[1, 2, 0.02]]}, "semi": 12}]}},
          {"type": "air", "t": 40}]}"#;
    let s = expand(
        &Project::from_json(txt).unwrap(),
        &env(),
        &ExpandOpts::default(),
    )
    .unwrap()
    .system;
    let sc = scene_of(&s);
    let coat = Coatings::for_system(&s).unwrap();
    let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
    let path = RayPath::sequential(&s, None).unwrap();
    let want = expected(&sc, &path, |j| sc.face_of(0, j));
    // レンズの 2 面と像面
    assert_eq!(want.len(), 3);
    let n = compare(
        "biconic_xy",
        &tr,
        &s,
        &coat,
        &want,
        &rays_of(&s),
        1e-9,
        1e-9,
    );
    assert_eq!(n, 20);
}

/// 検出器の画素の和は、組ごとに当たった画素だけを持って組の順に足す。スレッド数 1・4 で同じ値、画素の多い検出器でも
/// 組の数だけ配列を取らない（配列 1 つの大きさだけ予算に数える）、予算を超えれば取る前に誤り
#[test]
fn detector_pixels_stay_on_the_memory_budget() {
    use lensbench_core::mem;
    let s = load("A0");
    let coat = Coatings::for_system(&s).unwrap();
    let sc = scene_of(&s);
    let src = system_source(&s, &[0], 41, s.primary, 1.0, None, &|_, x, _| {
        vec![1.0; x.len()]
    })
    .unwrap();
    let run = |n: usize, threads: usize, budget: u64| {
        let o = NscOpts {
            detector: DetectorSpec {
                half: None,
                pixels: [n, n],
                ..Default::default()
            },
            ..Default::default()
        };
        let tr = Tracer::new(&sc, &[&s], &coat, &o).unwrap();
        lensbench_core::par::with_threads(Some(threads), || {
            mem::with_budget(Some(budget), || tr.run(&src))
        })
    };
    let one = run(1000, 1, 64 * mem::MIB).unwrap();
    assert_eq!(one, run(1000, 4, 64 * mem::MIB).unwrap());
    assert!(one.detectors[0].total() > 0.0);
    let e = run(4000, 2, 64 * mem::MIB).unwrap_err();
    assert_eq!(e.code(), lensbench_core::error::code::MEMORY, "{e}");
}

/// 円形の開口（偏心した物・小さい物・クリア半径より大きい物）の中を順次で通る光線は、場面でも面をすり抜けずに同じ所へ着く
#[test]
fn light_inside_an_aperture_meets_the_surface() {
    use lensbench_core::surface::Aperture;
    for (max, dx) in [
        (5.0, 0.0),
        (3.0, 4.0),
        (5.0, 3.0),
        (12.0, 0.0),
        (1000.0, 0.0),
    ] {
        let mut rx = load("A0").into_prescription();
        rx.surfaces[1].ap = Aperture::Circular {
            min: 0.0,
            max,
            dx,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        let s = rx.build_raw().unwrap();
        let coat = Coatings::for_system(&s).unwrap();
        let mut sc = Scene::new();
        sc.add_system("system", &s, None).unwrap();
        sc.finish().unwrap();
        let tr = Tracer::new(&sc, &[&s], &coat, &wide()).unwrap();
        let r = s.frames().obj.r;
        let mut n = 0;
        // 後ろの玉の径で切れない 5 mm まで
        for i in -10..=10 {
            let (p, k) = ([f64::from(i) * 0.5, 0.0, -100.0], [0.0, 0.0, 1.0]);
            let j = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
            let t = s
                .trace_pol_launch(
                    &Launch::Rays { p: &[p], k: &[k] },
                    s.primary,
                    PolIn::new(&[j], &coat).no_phase(),
                    RecSel::Off,
                )
                .unwrap();
            let ray = &t.trace.rays[0];
            if !ray.status.is_ok() || ray.vig != 0 {
                continue;
            }
            let mut out = Vec::new();
            tr.trace(&StartRay::polarized(p, k, j, &r, 1.0), 0, false, &mut out);
            let hit = out.iter().any(|b| {
                matches!(b.end, End::Detected { x, y, .. }
                    if b.power > 0.3 && (x - ray.xyz[0]).abs() < 1e-7 && (y - ray.xyz[1]).abs() < 1e-7)
            });
            assert!(
                hit,
                "radius {max}, decentre {dx}: the ray at x = {} is lost",
                p[0]
            );
            n += 1;
        }
        assert!(n >= 8, "radius {max}, decentre {dx}: {n} rays");
    }
}
