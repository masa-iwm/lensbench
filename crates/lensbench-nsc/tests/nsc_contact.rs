//! 厚み 0 で続く面（重ねた ND・同じ所の 2 つの開口・接したレンズ）を、非順次でも 1 枚ずつ追う

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::math::{norm, sub, V3};
use lensbench_core::system::{FieldSel, Launch, PolIn, RecSel};
use lensbench_core::System;
use lensbench_nsc::seq::is_system_path;
use lensbench_nsc::{back_off, DetectorSpec, End, NscOpts, Split, StartRay, Tracer};
use lensbench_project::raypath::EventKind;
use lensbench_project::scene::{expansions, Scene};
use lensbench_project::{Env, Project};
use std::path::PathBuf;

fn env() -> Env<'static> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    Env {
        step_files: None,
        base: root.join("tests/refs"),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    }
}

fn project(blocks: &str) -> Project {
    Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 6}},
          "fields": {{"type": "angle", "points": [[0, 0], [0, 12]]}},
          "blocks": [{{"type": "stop", "semi": 3}}, {{"type": "air", "t": 5}}, {blocks}, {{"type": "air", "t": 20}}]}}"#
    ))
    .unwrap()
}

/// 瞳の点ごとの (順次の像の点とパワー, 系の主の経路と同じ面を通って検出器に届いた枝の点とパワー)
type Pair = (Option<(V3, f64)>, Option<(V3, f64)>);

fn both(p: &Project) -> Vec<Pair> {
    let env = env();
    let xs = expansions(p, &env).unwrap();
    let s: &System = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let sc = Scene::from_project(p, &env).unwrap();
    let opts = NscOpts {
        detector: DetectorSpec {
            half: Some([1e3, 1e3]),
            pixels: [8, 8],
            ..Default::default()
        },
        ..Default::default()
    };
    let tr = Tracer::new(&sc, &[s], &coat, &opts).unwrap();
    let r = s.frames().obj.r;
    let j = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let w = s.primary;
    let mut v = Vec::new();
    for f in 0..s.fields.len() {
        let (hx, hy) = s.field_sel_norm(FieldSel::Index(f), w).unwrap();
        let spec = s.object_spec(hx, hy).unwrap();
        for q in [[0.0, 0.0], [0.9, 0.0], [0.0, 0.9], [-0.5, -0.4]] {
            let q = s.aim_pupil(spec, q, w).unwrap();
            let (o, k) = s.pupil_ray(spec, q);
            let o = back_off(s, spec, o, k);
            let t = s
                .trace_pol_launch(
                    &Launch::Rays { p: &[o], k: &[k] },
                    w,
                    PolIn::new(&[j], &coat).no_phase(),
                    RecSel::Off,
                )
                .unwrap();
            let ro = &t.trace.rays[0];
            let seq = (ro.status.is_ok() && ro.vig == 0)
                .then(|| (ro.p, t.e[0][0].iter().map(|z| z.norm_sqr()).sum()));
            let mut out = Vec::new();
            tr.trace(&StartRay::polarized(o, k, j, &r, 1.0), 0, false, &mut out);
            let nsc = out
                .iter()
                .find(|b| {
                    let events: Vec<_> = b.hits.iter().map(|h| (h.face, h.kind)).collect();
                    matches!(b.end, End::Detected { .. })
                        && is_system_path(&sc, 0, s, &events).unwrap()
                })
                .map(|b| (b.hits.last().unwrap().p, b.power));
            v.push((seq, nsc));
        }
    }
    v
}

/// 順次と同じ光線が同じ点・同じパワーで届き、順次で切れる光線は届かない。(届いた数, 切れた数)
fn check(label: &str, blocks: &str) -> (usize, usize) {
    check_project(label, &project(blocks))
}

fn check_project(label: &str, p: &Project) -> (usize, usize) {
    let (mut pass, mut cut) = (0, 0);
    for (i, (a, b)) in both(p).into_iter().enumerate() {
        match (a, b) {
            (Some((p, w)), Some((q, u))) => {
                assert!(norm(sub(p, q)) < 1e-9, "{label} ray {i}: {p:?} {q:?}");
                // 入力の射影の分（斜入射）は両方に同じだけ掛かる
                assert!((w / u - 1.0).abs() < 0.05, "{label} ray {i}: {w} {u}");
                pass += 1;
            }
            (None, None) => cut += 1,
            _ => panic!("{label} ray {i}: sequential {a:?}, non-sequential {b:?}"),
        }
    }
    (pass, cut)
}

/// 同じ所に重ねた 2 枚の ND は、2 枚分の透過になる
#[test]
fn stacked_filters_all_act() {
    let nd = |c: &str| {
        format!(r#"{{"type": "surfaces", "surfaces": [{{"coating": "{c}", "semi": 8}}]}}"#)
    };
    check("two ND", &format!("{}, {}", nd("I.5"), nd("I.2")));
    check("same ND", &format!("{}, {}", nd("I.5"), nd("I.5")));
}

/// 同じ膜の ND を 2 枚重ねて鏡で往復する系: 戻りは逆の順に通る。像面が ND から離れていても、ND と同じ所（最後の空気を
/// 書かない往復の像面は、絞りの所）に戻っても、4 枚分の透過になる
#[test]
fn stacked_filters_act_on_the_way_back() {
    for (label, air) in [("image on the filters", 0.0), ("image apart", 7.0)] {
        let nd = r#"{"type": "surfaces", "surfaces": [{"coating": "I.8", "semi": 12}]}"#;
        let p = Project::from_json(&format!(
            r#"{{"wavelengths": [{{"um": 0.5875618}}], "aperture": {{"type": "epd", "value": 7}},
              "fields": {{"type": "angle", "points": [[0, 0], [0, 1]]}},
              "blocks": [{{"type": "stop", "semi": 13}}, {{"type": "air", "t": {air}}}, {nd}, {nd}, {{"type": "air", "t": 30}},
                {{"type": "lens", "source": {{"surfaces": [{{"radius": 70, "semi": 12, "medium": "N-BK7", "t": 4}}, {{"radius": -80, "semi": 12}}]}}}},
                {{"type": "air", "t": 10}}, {{"type": "mirror", "surface": {{"semi": 15}}, "back": true}}]}}"#
        ))
        .unwrap();
        assert_eq!(check_project(label, &p), (8, 0), "{label}");
    }
}

/// 同じ所の 2 つの開口（丸い開口と中央の遮蔽）は、両方が光を切る
#[test]
fn stacked_apertures_all_cut() {
    let (pass, cut) = check(
        "aperture and obscuration",
        r#"{"type": "surfaces", "surfaces": [
            {"semi": 8, "aperture": {"type": "circular", "min": 0, "max": 2.5}},
            {"semi": 8, "aperture": {"type": "obscuration", "min": 0, "max": 1}}]}"#,
    );
    assert!(pass > 0 && cut > 1, "{pass} {cut}");
}

const CONTACT: &str = r#"{"type": "lens", "source": {"surfaces": [{"radius": 40, "medium": "N-BK7", "t": 4, "semi": 8}, {"semi": 8}]}},
           {"type": "lens", "source": {"surfaces": [{"medium": "F2", "t": 3, "semi": 8}, {"radius": -60, "semi": 8}]}}"#;

/// 間隔 0 で接した平らな面のレンズ（硝材が違う）は、空気の隙間 0 の 2 面のまま追う
#[test]
fn lenses_in_contact_keep_both_faces() {
    let (pass, _) = check("plano lenses in contact", CONTACT);
    assert_eq!(pass, 8);
}

/// 接したレンズを戻る光も、通る順（後のレンズ・隙間・前のレンズ）に追う: 斜めの s 偏光の透過が行きと帰りで同じ
#[test]
fn lenses_in_contact_work_backwards() {
    let p = project(CONTACT);
    let env = env();
    let xs = expansions(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let tr = Tracer::new(&sc, &[s], &coat, &NscOpts::default()).unwrap();
    let frame = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let j = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    // まっすぐ抜けた枝: (出来事の面の並び, 当たった点, パワー)
    let through = |o: V3, k: V3| {
        let mut out = Vec::new();
        tr.trace(
            &StartRay::polarized(o, k, j, &frame, 1.0),
            0,
            true,
            &mut out,
        );
        let b = out
            .into_iter()
            .find(|b| {
                b.hits
                    .iter()
                    .filter(|h| h.kind == EventKind::Transmit)
                    .count()
                    >= 4
                    && b.hits.iter().all(|h| h.kind != EventKind::Reflect)
            })
            .expect("a ray through the pair");
        let h: Vec<_> = b
            .hits
            .iter()
            .filter(|h| h.kind == EventKind::Transmit)
            .map(|h| (h.face, h.p, h.power))
            .collect();
        (h, b.k)
    };
    let a = 0.5f64;
    let (h, k) = through([0.0, -3.0, 0.0], [0.0, a.sin(), a.cos()]);
    let end = h.last().unwrap().1;
    let (back, _) = through([0, 1, 2].map(|c| end[c] + k[c]), [0, 1, 2].map(|c| -k[c]));
    let mut faces: Vec<usize> = h.iter().map(|x| x.0).collect();
    faces.reverse();
    assert_eq!(back.iter().map(|x| x.0).collect::<Vec<_>>(), faces);
    let (f, b) = (h.last().unwrap().2, back.last().unwrap().2);
    assert!((f - b).abs() < 1e-12, "{f} {b}");
}

/// 重ねた 2 枚の半透の面の間を行き来する光も、モンテカルロと決まった分岐で同じだけ届く（T² / (1 − R²) = 1/3）
#[test]
fn light_between_stacked_plates_bounces_in_monte_carlo() {
    let p = project(
        r#"{"type": "surfaces", "surfaces": [{"coating": "I.5", "semi": 8}]},
           {"type": "surfaces", "surfaces": [{"coating": "I.5", "semi": 8}]}"#,
    );
    let env = env();
    let xs = expansions(&p, &env).unwrap();
    let s = &xs[0].1.system;
    let coat = Coatings::for_system(s).unwrap();
    let sc = Scene::from_project(&p, &env).unwrap();
    let frame = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let j = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let st = StartRay::polarized([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], j, &frame, 1.0);
    let run = |split: Split, n: u64| -> f64 {
        let o = NscOpts {
            split,
            ..Default::default()
        };
        let tr = Tracer::new(&sc, &[s], &coat, &o).unwrap();
        let mut out = Vec::new();
        for i in 0..n {
            tr.trace(&st, i, false, &mut out);
        }
        out.iter().map(|b| b.power).sum::<f64>() / n as f64
    };
    let det = run(Split::Deterministic, 1);
    let mc = run(Split::MonteCarlo { seed: 1 }, 40000);
    assert!((det - 1.0 / 3.0).abs() < 1e-4, "{det}");
    assert!((mc - 1.0 / 3.0).abs() < 0.01, "{mc}");
}
