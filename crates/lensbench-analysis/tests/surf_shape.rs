//! 面の形の図・断面・Sag Table（surface-map・surface-section・sag-table）: 球面と放物面の解析解

use lensbench_analysis::defs::{FootprintOut, SagTableOut, SurfaceMapOut, SurfaceSectionOut};
use lensbench_analysis::{Analyses, Cx};
use lensbench_core::System;
use lensbench_formats::zmx;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

const R: f64 = 50.0;
const SEMI: f64 = 5.0;

/// 面 1 が半径 R・円錐係数 k の面（クリア半径 SEMI に固定、後ろはガラス）、面 2 が平面
fn system(k: f64) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 6\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  CONI {k}\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n  DIAM {SEMI} 1 0 0 1 \"\"\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n  DIAM {SEMI} 1 0 0 1 \"\"\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        1.0 / R
    );
    let raw = zmx::parse_text(&t).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn run<T: DeserializeOwned>(s: &System, cmd: &str, p: Value) -> T {
    let v = Analyses::builtin()
        .get(cmd)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    serde_json::from_value(v).unwrap()
}

fn err(s: &System, cmd: &str, p: Value) -> String {
    Analyses::builtin()
        .get(cmd)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .err()
        .unwrap_or_else(|| panic!("{cmd} {p}: no error"))
        .to_string()
}

/// 球の矢高・半径の向きの勾配
fn sph(r: f64) -> (f64, f64) {
    let q = (R * R - r * r).sqrt();
    (R - q, r / q)
}

/// 図の値を (x, y, v) で（クリア半径の中だけ）
fn points(m: &SurfaceMapOut) -> Vec<(f64, f64, f64)> {
    let mut out = Vec::new();
    for (iy, row) in m.values.iter().enumerate() {
        for (ix, &v) in row.iter().enumerate() {
            if v.is_finite() {
                out.push((m.x[ix], m.y[iy], v));
            }
        }
    }
    out
}

#[test]
fn sphere_map_matches_the_formulas() {
    let s = system(0.0);
    let m: SurfaceMapOut = run(&s, "surface-map", json!({ "surface": 1, "sampling": 21 }));
    assert_eq!((m.x.len(), m.y.len(), m.width), (21, 21, 2.0 * SEMI));
    assert!(
        m.values[0][0].is_nan(),
        "the corner is outside the clear aperture"
    );
    let pts = points(&m);
    assert!(pts.len() > 250, "{}", pts.len());
    for &(x, y, v) in &pts {
        assert!(
            (v - sph(x.hypot(y)).0).abs() < 1e-12,
            "sag at ({x}, {y}): {v}"
        );
    }
    // 球の法曲率はどの向きでも 1/R、modulus は x・y の曲率のベクトルの長さ
    for (dir, want) in [
        ("tangential", 1.0 / R),
        ("sagittal", 1.0 / R),
        ("x", 1.0 / R),
        ("modulus", 2f64.sqrt() / R),
    ] {
        let m: SurfaceMapOut = run(
            &s,
            "surface-map",
            json!({ "surface": 1, "data": "curvature", "dir": dir, "sampling": 11 }),
        );
        assert_eq!(m.unit, "1/mm");
        for (x, y, v) in points(&m) {
            assert!(
                (v - want).abs() < 1e-7,
                "{dir} curvature at ({x}, {y}): {v}"
            );
        }
    }
    // 勾配: tangential は半径の向きの dz/dr、sagittal は 0、modulus は勾配の長さ
    for dir in ["tangential", "sagittal", "modulus"] {
        let m: SurfaceMapOut = run(
            &s,
            "surface-map",
            json!({ "surface": 1, "data": "slope", "dir": dir, "sampling": 11 }),
        );
        for (x, y, v) in points(&m) {
            let want = if dir == "sagittal" {
                0.0
            } else {
                sph(x.hypot(y)).1
            };
            assert!((v - want).abs() < 1e-8, "{dir} slope at ({x}, {y}): {v}");
        }
    }
}

#[test]
fn removing_the_sphere_leaves_nothing() {
    let s = system(0.0);
    for p in [
        json!({ "surface": 1, "remove": "base-roc", "sampling": 11 }),
        json!({ "surface": 1, "remove": "bfs", "bfs": "min-volume", "sampling": 11 }),
        json!({ "surface": 1, "remove": "bfs", "bfs": "min-rms", "sampling": 11 }),
        json!({ "surface": 1, "remove": "bfs", "bfs": "min-rms-offset", "sampling": 11 }),
    ] {
        let m: SurfaceMapOut = run(&s, "surface-map", p.clone());
        let r = m.sphere.as_ref().map(|x| x.radius);
        assert!(r.is_some_and(|r| (r - R).abs() < 1e-6), "{p}: radius {r:?}");
        assert!(
            m.pv < 1e-10 && m.rms < 1e-10,
            "{p}: P-V {} RMS {}",
            m.pv,
            m.rms
        );
    }
}

#[test]
fn section_follows_the_angle() {
    let s = system(-1.0);
    let o: SurfaceSectionOut = run(
        &s,
        "surface-section",
        json!({ "surface": 1, "angle": 30.0, "sampling": 11 }),
    );
    assert_eq!(o.s.len(), 11);
    assert!((o.s[0] + SEMI).abs() < 1e-12 && (o.s[10] - SEMI).abs() < 1e-12);
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    for i in 0..11 {
        assert!((o.x[i] - o.s[i] * c).abs() < 1e-12 && (o.y[i] - o.s[i] * sn).abs() < 1e-12);
        // 放物面 z = r² / (2R)
        assert!(
            (o.values[i] - o.s[i] * o.s[i] / (2.0 * R)).abs() < 1e-12,
            "{i}: {}",
            o.values[i]
        );
    }
}

#[test]
fn sag_table_of_a_sphere_and_a_paraboloid() {
    // 球: 最適球は面そのもの、削るものは無い
    let t: SagTableOut = run(&system(0.0), "sag-table", json!({ "surface": 1 }));
    assert_eq!(t.y.len(), 31);
    assert!((t.y[30] - SEMI).abs() < 1e-12);
    assert!((t.bfs_radius - R).abs() < 1e-6, "{}", t.bfs_radius);
    assert!(t.max_depth < 1e-9 && t.volume < 1e-9 && t.max_slope_dev < 1e-9);
    assert!(t.air_to_glass, "glass after the surface");
    // 放物面: 矢高と勾配は式どおり、差 = 矢高 − 球、球の勾配は球の式
    let t: SagTableOut = run(
        &system(-1.0),
        "sag-table",
        json!({ "surface": 1, "step": 1.0 }),
    );
    assert_eq!(t.y, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    let c = 1.0 / t.bfs_radius;
    for i in 0..t.y.len() {
        let y = t.y[i];
        assert!((t.sag[i] - y * y / (2.0 * R)).abs() < 1e-12);
        assert!((t.slope[i] - y / R).abs() < 1e-9);
        assert!((t.deviation[i] - (t.sag[i] - t.bfs_sag[i])).abs() < 1e-15);
        assert!((t.bfs_slope[i] - c * y / (1.0 - c * c * y * y).sqrt()).abs() < 1e-9);
        assert!((t.slope_delta[i] - (t.slope[i] - t.bfs_slope[i]).abs()).abs() < 1e-12);
        assert!(t.remove[i] >= -1e-15);
    }
    // 放物面は球より外側で平ら → 最適球の半径は頂点の半径より大きい
    assert!(t.bfs_radius > R, "{}", t.bfs_radius);
    assert!(t.max_depth > 0.0 && t.volume > 0.0);
}

#[test]
fn settings_that_dont_fit_are_errors() {
    let s = system(0.0);
    assert!(err(&s, "surface-map", json!({ "surface": 1, "sampling": 20 })).contains("odd"));
    assert!(err(&s, "surface-map", json!({ "surface": 1, "sampling": 1027 })).contains("1025"));
    assert!(err(
        &s,
        "surface-map",
        json!({ "surface": 1, "data": "phase", "remove": "base-roc" })
    )
    .contains("remove"));
    assert!(err(
        &s,
        "surface-map",
        json!({ "surface": 1, "remove_power": true })
    )
    .contains("phase"));
    assert!(
        err(&s, "surface-map", json!({ "surface": 1, "reverse": true })).contains("min-volume")
    );
    assert!(err(&s, "sag-table", json!({ "surface": 1, "step": -1.0 })).contains("0 or positive"));
    // 位相の無い面の位相は 0 で、注意を出す
    let m: SurfaceMapOut = run(
        &s,
        "surface-map",
        json!({ "surface": 1, "data": "phase", "sampling": 5 }),
    );
    assert!(
        m.warnings.iter().any(|w| w.contains("no phase")),
        "{:?}",
        m.warnings
    );
    assert_eq!(m.unit, "periods");
}

/// フットプリントの `rim` は、半径 2 の円の外の光線（入射瞳の半径 3）を本当に切るときだけ真。切らない設定の固定したクリア半径と、
/// 内側だけを切る遮蔽は偽
#[test]
fn the_footprint_rim_is_what_clips_outside() {
    use lensbench_core::surface::Aperture;
    let obsc = Aperture::Obsc {
        min: 0.0,
        max: 1.0,
        dx: 0.0,
        dy: 0.0,
    };
    let floating = Aperture::Floating { semi: 2.0 };
    for (ap, clip, rim, cuts) in [
        (Aperture::None, true, false, false),
        (floating, true, true, true),
        (floating, false, false, false),
        (obsc, true, false, true),
    ] {
        let mut s = system(0.0);
        s.edit(|p| {
            (p.surfaces[1].semi, p.surfaces[1].ap, p.floating_clip) = (2.0, ap, clip);
            Ok(())
        })
        .unwrap();
        let o: FootprintOut = run(&s, "footprint", json!({ "surface": 1 }));
        let what = format!("{:?} {clip}", s.surfaces[1].ap);
        assert!(o.fill > 1.4, "{what}: {}", o.fill);
        assert_eq!((o.rim, o.rows[0].clipped > 0.0), (rim, cuts), "{what}");
    }
}
