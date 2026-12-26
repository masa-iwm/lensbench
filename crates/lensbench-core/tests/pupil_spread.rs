//! 瞳座標の光線の広がり（`System::pupil_spread`）: 瞳で積分した立体角・面積を、縁の光線だけから求めた値と比べる

use std::path::PathBuf;

use lensbench_core::math::{cross, dot, V3};
use lensbench_core::system::{Aiming, ObjSpec};
use lensbench_formats::zmx::{self, LoadOptions};

/// 単位ベクトル a・b・c の球面三角形の立体角（符号つき）
fn triangle(a: V3, b: V3, c: V3) -> f64 {
    let d = 1.0 + dot(a, b) + dot(b, c) + dot(c, a);
    2.0 * dot(a, cross(b, c)).atan2(d)
}

#[test]
fn the_spread_adds_up_to_the_area_inside_the_edge() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut changed = 0;
    let mut seen = [false; 2];
    for name in ["A0", "A2", "B4", "C0"] {
        for aiming in [Aiming::Off, Aiming::Real] {
            let opt = LoadOptions {
                cfg: 1,
                catalog_dirs: vec![root.join("tests/glass")],
                ..Default::default()
            };
            let file = root.join(format!("tests/refs/{name}/system.zmx"));
            let mut s = zmx::load_with(&file, &opt).unwrap();
            s.edit_raw(|p| {
                p.aiming = aiming;
                Ok(())
            })
            .unwrap();
            for (hx, hy) in [(0.0, 0.0), (0.0, 0.7)] {
                let spec = s.object_spec(hx, hy).unwrap();
                let finite = matches!(spec, ObjSpec::Point(_));
                seen[usize::from(finite)] = true;
                // 瞳の中の積分（半径・方位の中点）
                let (nr, na) = (40, 72);
                let polar = |r: f64, k: usize| {
                    let t = std::f64::consts::TAU * k as f64 / na as f64;
                    (r * t.cos(), r * t.sin())
                };
                let radius = |i: usize| (i as f64 + 0.5) / nr as f64;
                let (px, py): (Vec<f64>, Vec<f64>) =
                    (0..nr * na).map(|i| polar(radius(i / na), i % na)).unzip();
                let d = s.pupil_spread(spec, &px, &py, s.primary);
                let cell = std::f64::consts::TAU / (nr * na) as f64;
                let sum: f64 = (0..nr * na)
                    .map(|i| d.area[i] * radius(i / na) * cell)
                    .sum();
                // 縁の光線の囲む分
                let edge = |k: usize| {
                    let (x, y) = polar(1.0, k % na);
                    s.aim_pupil(spec, [x, y], s.primary).unwrap()
                };
                let c = s.aim_pupil(spec, [0.0; 2], s.primary).unwrap();
                let want: f64 = (0..na)
                    .map(|k| {
                        let (a, b) = (edge(k), edge(k + 1));
                        if finite {
                            let dir = |v| s.pupil_ray(spec, v).1;
                            triangle(dir(c), dir(a), dir(b))
                        } else {
                            0.5 * ((a[0] - c[0]) * (b[1] - c[1]) - (a[1] - c[1]) * (b[0] - c[0]))
                        }
                    })
                    .sum::<f64>()
                    .abs();
                // 72 角形の面積は円より 0.13 % 小さい
                let want =
                    want * (std::f64::consts::TAU / 72.0) / (std::f64::consts::TAU / 72.0).sin();
                assert!(
                    (sum / want - 1.0).abs() < 1e-3,
                    "{name} {finite} {aiming:?} {hy}: {sum} {want}"
                );
                // エイミングすると間隔は瞳の中で変わる
                let [lo, hi] = [
                    d.area.iter().copied().fold(f64::MAX, f64::min),
                    d.area.iter().copied().fold(0.0, f64::max),
                ];
                changed += u32::from(aiming == Aiming::Real && !finite && hi / lo > 1.02);
                if aiming == Aiming::Off && !finite {
                    assert!(hi / lo - 1.0 < 1e-12);
                }
            }
        }
    }
    assert!(changed > 0);
    assert_eq!(seen, [true; 2]);
}
