//! 物体の距離だけを変えた系（`System::with_object_at`）: 元の距離なら光線が元と同じ、ほかの距離でも主光線は元と同じで、
//! 絞りの面での光束の大きさが変わらない

use crate::common::root;
use lensbench_core::system::{Aiming, FieldSel, RecSel};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};

const NAMES: [&str; 8] = ["A0", "A2", "A7", "A8", "A9", "B0", "B1", "B3"];

fn load(name: &str) -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

/// 視野 i の面 last の光線の点（届かない光線は None）。初めの光線が主光線
fn points(s: &System, i: usize, last: usize) -> Vec<Option<[f64; 3]>> {
    let (px, py) = ([0.0, 0.0, 0.0, 0.7, -1.0], [0.0, 1.0, -1.0, 0.7, 0.0]);
    let rec = RecSel::from(false);
    let t = s.try_trace(FieldSel::Index(i), &px, &py, None, Some(last), rec);
    (t.unwrap().rays.iter())
        .map(|r| r.status.is_ok().then_some(r.xyz))
        .collect()
}

fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn the_same_distance_gives_the_same_rays() {
    for name in NAMES {
        let s = load(name);
        for i in 0..s.fields.len() {
            let t = s.with_object_at(i, s.surfaces[0].t).unwrap();
            assert_eq!(t.fields.len(), 1);
            for (a, b) in (points(&s, i, s.image()).iter()).zip(points(&t, 0, s.image())) {
                match (a, b) {
                    (Some(a), Some(b)) => {
                        assert!(gap(*a, b) < 1e-8, "{name} 視野 {i}: {a:?} と {b:?}")
                    }
                    (None, None) => {}
                    _ => panic!("{name} 視野 {i}: 片方だけ届かない"),
                }
            }
        }
    }
}

#[test]
fn the_chief_ray_and_the_stop_stay() {
    for name in NAMES {
        let s = load(name);
        let near = 0.7 * s.surfaces[0].t.min(2000.0);
        for d in [near, 3.0 * near, f64::INFINITY] {
            for i in 0..s.fields.len() {
                let t = s.with_object_at(i, d).unwrap();
                assert_eq!(t.surfaces[0].t, d);
                let (a, b) = (points(&s, i, s.image())[0], points(&t, 0, s.image())[0]);
                let (a, b) = (a.unwrap(), b.unwrap());
                assert!(gap(a, b) < 1e-7, "{name} 視野 {i} 距離 {d}: {a:?} と {b:?}");
                if s.aiming != Aiming::Real {
                    continue;
                }
                let (a, b) = (points(&s, i, s.stop()), points(&t, 0, s.stop()));
                for (a, b) in a.iter().zip(&b) {
                    if let (Some(a), Some(b)) = (a, b) {
                        assert!(gap(*a, *b) < 1e-6, "{name} 視野 {i}: {a:?} と {b:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn an_impossible_distance_is_an_error() {
    let s = load("A0");
    for d in [0.0, -5.0, f64::NAN] {
        assert!(s.with_object_at(0, d).is_err(), "{d}");
    }
    assert!(s.with_object_at(99, 100.0).is_err());
}
