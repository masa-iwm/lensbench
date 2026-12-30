//! 途中の面での評価（[`System::image_at`]）: 途中の像面に着く光線は、元の系でその面を通った光線の直線の上にある

use lensbench_core::math::{dot, mtv, mv, norm, scale, sub, V3};
use lensbench_core::system::{Aiming, ApertureKind, FieldType, ImageAt, ImageOffset};
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_project::{expand, Env, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str) -> System {
    let dirs = vec![root().join("tests/glass")];
    if !name.ends_with(".json") {
        let opt = LoadOptions {
            catalog_dirs: dirs,
            ..Default::default()
        };
        return zmx::load_with(
            &root().join("tests/refs").join(name).join("system.zmx"),
            &opt,
        )
        .unwrap();
    }
    let base = root().join("examples/projects");
    let p = Project::from_json(&std::fs::read_to_string(base.join(name)).unwrap()).unwrap();
    let env = Env {
        step_files: None,
        base,
        glass_dirs: dirs,
        catalog: None,
    };
    expand(&p, &env, &Default::default()).unwrap().system
}

fn at(surface: usize, offset: ImageOffset) -> ImageAt {
    ImageAt {
        surface: surface.into(),
        offset,
        afocal: None,
    }
}

/// 視野 i の瞳の点 p の光線が面 j で出ていく点と向き（面 k の座標系。大域の原点の面は消えることがある）
fn ray(s: &System, i: usize, p: [f64; 2], j: usize, k: usize) -> Option<(V3, V3)> {
    let t = s
        .try_trace(FieldSel::Index(i), &[p[0]], &[p[1]], None, Some(j), false)
        .unwrap();
    let f = s.frames().surf[j].as_ref()?;
    let (q, d) = (mv(&f.r, t.rays[0].xyz), mv(&f.r, t.rays[0].lmn));
    let g = s.frames().surf[k].as_ref()?;
    let q: V3 = std::array::from_fn(|m| q[m] + f.o[m]);
    t.traced(0).then(|| (mtv(&g.r, sub(q, g.o)), mtv(&g.r, d)))
}

/// 直線 a と点 b の距離と、向きの差
fn off(a: (V3, V3), b: (V3, V3)) -> f64 {
    let d = sub(b.0, a.0);
    norm(sub(d, scale(a.1, dot(d, a.1)))).max(norm(sub(a.1, b.1)))
}

/// どの面・どの視野でも同じ光線か。比べた数を返す
fn same_light(s: &System, pts: &[[f64; 2]], tol: f64) -> usize {
    let mut n = 0;
    for k in 1..s.image() {
        if s.surfaces[k].is_coord_break() {
            continue;
        }
        for dz in [0.0, 2.5, -1.0] {
            let (t, _) = s
                .image_at(&at(k, ImageOffset::Mm(dz)))
                .unwrap_or_else(|e| panic!("surface {k}: {e}"));
            // 絞りより前の面を指すと、頭に仮の絞りが入る
            let kt = k + usize::from(k < s.stop());
            for i in 0..s.fields.len() {
                for &p in pts {
                    let (Some(a), b) = (ray(s, i, p, k, k), ray(&t, i, p, t.image(), kt)) else {
                        continue;
                    };
                    let b = b.unwrap_or_else(|| panic!("surface {k} field {i} {p:?}: lost"));
                    let e = off(a, b);
                    assert!(e < tol, "surface {k} + {dz} field {i} pupil {p:?}: {e:e}");
                    n += 1;
                }
            }
        }
    }
    n
}

const INNER: [[f64; 2]; 4] = [[0.0, 0.0], [0.5, -0.3], [1.0, 0.0], [0.0, -1.0]];

/// 開口と視野の書き方によらず、同じ光線（後ろの面を消しても入射瞳径と主光線は変わらない）
#[test]
fn the_light_is_the_same_as_in_the_whole_system() {
    let a0 = load("A0");
    let epd = a0.paraxial().epd;
    let f = a0.paraxial().isfn;
    let mut by_f = a0.clone();
    by_f.edit(|p| {
        p.aperture = (ApertureKind::FNum, f);
        Ok(())
    })
    .unwrap();
    assert!((by_f.paraxial().epd - epd).abs() < 1e-9);
    for kind in [FieldType::ParH, FieldType::RealH] {
        let mut h = by_f.clone();
        h.edit(|p| {
            p.field_type = kind;
            for (q, y) in p.fields.iter_mut().zip([0.0, 13.0, 19.0, 9.0]) {
                (q.x, q.y) = (0.0, y);
            }
            Ok(())
        })
        .unwrap();
        assert!(same_light(&h, &INNER, 1e-9) > 200);
    }
    assert!(same_light(&a0, &INNER, 1e-9) > 200);
    assert!(same_light(&by_f, &INNER, 1e-9) > 200);
}

/// 鏡で折る系・往復する系・傾いた要素
#[test]
fn folded_and_double_pass_systems() {
    for name in [
        "P1_tilted.json",
        "P3_fold.json",
        "P4_double_pass.json",
        "P2_off_air.json",
        "P25_delay_line.json",
        "P17_zoom_three_groups.json",
    ] {
        let s = load(name);
        let n = same_light(&s, &INNER, 1e-8);
        assert!(n > 20, "{name}: {n}");
    }
}

/// 光線エイミングの系では、絞りより前の面でも、絞りまである系で解いた光
#[test]
fn aimed_light_before_the_stop() {
    let mut s = load("A0");
    s.edit(|p| {
        p.aiming = Aiming::Real;
        Ok(())
    })
    .unwrap();
    assert!(same_light(&s, &INNER, 1e-9) > 200);
}

/// 像面は光の進む向きに offset だけ離れ、折った先では鏡でなく次の間隔の向きに垂直に立つ
#[test]
fn the_plane_stands_across_the_next_gap() {
    let s = load("P3_fold.json");
    let m = (1..s.image()).find(|&j| s.surfaces[j].is_mirror()).unwrap();
    let (t, _) = s.image_at(&at(m, ImageOffset::Mm(3.0))).unwrap();
    let im = t.image();
    let n = ray(&t, 0, [0.0, 0.0], im, im).unwrap().1;
    assert!((n[2].abs() - 1.0).abs() < 1e-12, "{n:?}");
    let a = ray(&s, 0, [0.0, 0.0], m, m).unwrap();
    let mt = m + usize::from(m < s.stop());
    let d = sub(ray(&t, 0, [0.0, 0.0], im, mt).unwrap().0, a.0);
    assert!((dot(d, a.1) - 3.0).abs() < 1e-12, "{}", dot(d, a.1));
}

/// 近軸の焦点と、平行な所の断り・注意
#[test]
fn focus_and_collimated_light() {
    let s = load("A0");
    let last = s.image() - 1;
    let (t, notes) = s.image_at(&at(last, ImageOffset::Focus)).unwrap();
    let h = ray(&t, 0, [0.0, 1e-4], t.image(), t.image()).unwrap().0;
    assert!(h[1].abs() < 1e-9, "{h:?}");
    assert!(notes.is_empty(), "{notes:?}");
    // 面 1 だけでは曲がる光。物体が無限遠の系の、平らな面の後ろは平行
    let mut flat = s.clone();
    flat.insert_surface(1, Default::default()).unwrap();
    let e = flat.image_at(&at(1, ImageOffset::Focus)).unwrap_err();
    assert!(e.to_string().contains("collimated"), "{e}");
    let (_, notes) = flat.image_at(&at(1, ImageOffset::Mm(5.0))).unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.contains(lensbench_core::system::NEARLY_COLLIMATED)),
        "{notes:?}"
    );
}
