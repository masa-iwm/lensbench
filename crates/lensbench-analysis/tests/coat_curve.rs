//! 膜の角度・波長特性（coating-curve）: 解析解（フレネル・全反射・理想膜）と、OpticStudio の Reflection vs Angle

use lensbench_analysis::defs::CoatCurveOut;
use lensbench_analysis::{Analyses, Cx};
use lensbench_core::System;
use lensbench_formats::zmx;
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 空気中の平行平板（n = 1.5）の前後に膜 coat、後ろに鏡（膜 mcoat）。膜ファイルは tests/ghost/LBGHOST.DAT
fn plate(coat: &str, mcoat: &str) -> System {
    plate2(coat, coat, mcoat)
}

/// 面 1・面 2 の膜を別にした平板
fn plate2(coat1: &str, coat: &str, mcoat: &str) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nCOFN QF \"LBGHOST.DAT\"\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  COAT {coat1}\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  COAT {coat}\n  DISZ 20\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  COAT {mcoat}\n  DISZ -10\n  GLAS MIRROR 0 0\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = zmx::parse_text(&t).unwrap();
    let base = root().join("tests/ghost");
    zmx::build(&raw, &Default::default(), &[], Some(&base)).unwrap()
}

fn run(s: &System, p: Value) -> CoatCurveOut {
    let a = Analyses::builtin();
    let v = a
        .get("coating-curve")
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap();
    serde_json::from_value(v).unwrap()
}

#[test]
fn bare_glass_is_fresnel() {
    let s = plate("", "");
    // 膜のない系は最初の境界（面 1）
    let o = run(&s, json!({}));
    assert_eq!(o.surface, 1);
    assert_eq!(o.key, "-|AIR|1.50,0.0");
    assert_eq!(o.x.len(), 91);
    assert!((o.r_s[0] - 0.04).abs() < 1e-15 && (o.t_p[0] - 0.96).abs() < 1e-15);
    let brewster = 1.5f64.atan();
    for i in 0..o.x.len() {
        assert!(
            o.a_s[i].abs() < 1e-14 && o.a_p[i].abs() < 1e-14,
            "{}",
            o.x[i]
        );
        let th = o.x[i].to_radians();
        let (c0, c1) = (th.cos(), (1.0 - (th.sin() / 1.5).powi(2)).sqrt());
        let rs = ((c0 - 1.5 * c1) / (c0 + 1.5 * c1)).powi(2);
        let rp = ((c1 - 1.5 * c0) / (c1 + 1.5 * c0)).powi(2);
        assert!((o.r_s[i] - rs).abs() < 1e-14 && (o.r_p[i] - rp).abs() < 1e-14);
        assert!((o.r_avg[i] - 0.5 * (rs + rp)).abs() < 1e-14);
        assert!((o.d_r[i] - (rs - rp).abs() / (rs + rp)).abs() < 1e-12 || rs + rp == 0.0);
        if (th - brewster).abs() > 0.02 {
            continue;
        }
        assert!(o.r_p[i] < 1e-3);
    }
    // 後ろから（ガラスから空気へ）: 41.81° より先は全反射
    let o = run(&s, json!({ "surface": "1", "reverse": true }));
    assert_eq!(o.key, "-|1.50,0.0|AIR");
    let crit = (1.0f64 / 1.5).asin().to_degrees();
    for i in 0..o.x.len() {
        if o.x[i] > crit + 0.01 {
            assert!((o.r_s[i] - 1.0).abs() < 1e-12 && (o.r_p[i] - 1.0).abs() < 1e-12);
            assert!(o.t_s[i].abs() < 1e-12 && o.t_p[i].abs() < 1e-12);
        }
        assert!(o.a_s[i].abs() < 1e-12 && o.a_p[i].abs() < 1e-12);
    }
}

#[test]
fn ideal_coating_and_mirror() {
    let s = plate("I.80", "");
    let o = run(
        &s,
        json!({ "vs": "wavelength", "min_wavelength": 0.4, "max_wavelength": 0.8, "points": 5 }),
    );
    assert_eq!(o.surface, 1);
    for (a, b) in o.x.iter().zip([0.4, 0.5, 0.6, 0.7, 0.8]) {
        assert!((a - b).abs() < 1e-15);
    }
    for i in 0..5 {
        assert!((o.t_s[i] - 0.8).abs() < 1e-15 && (o.r_p[i] - 0.2).abs() < 1e-15);
        assert!(o.a_avg[i].abs() < 1e-15);
    }
    // 膜なしの鏡（OpticStudio の金属 N = 0.7 − 7i）: T は鏡に入る分 1 − R、吸収は 0（OpticStudio と同じ）
    let o = run(&s, json!({ "surface": "3", "points": 3 }));
    assert!(o.mirror);
    let n = lensbench_core::coating::C64::new(0.7, -7.0);
    let r = (1.0 - n) / (1.0 + n);
    assert!((o.r_s[0] - r.norm_sqr()).abs() < 1e-12, "{} {r}", o.r_s[0]);
    assert!((o.t_s[0] - (1.0 - r.norm_sqr())).abs() < 1e-12);
    assert!(o.a_s.iter().chain(&o.a_p).all(|a| a.abs() < 1e-15));
    // 反射の位相は膜の外側の面が基準の r、リタデーションは垂直入射で 180°
    assert!((o.phase_r_s[0] - r.arg().to_degrees()).abs() < 1e-9);
    assert!((o.ret_r[0].abs() - 180.0).abs() < 1e-9);
    // 鏡は後ろから入れない
    let a = Analyses::builtin();
    let e = a
        .get("coating-curve")
        .unwrap()
        .run_json(&Cx::new(&s), &json!({ "surface": "3", "reverse": true }))
        .unwrap_err();
    assert!(e.to_string().contains("reverse"), "{e}");
}

/// OpticStudio 2026 R1.01 の Reflection vs Angle（tests/ghost/reflect_s1.tsv・reflect_s2.tsv: 膜 AR2 の平板の
/// 面 1 と面 2（ガラスから））と、反射率・反射の位相が合う。損失のない膜なので吸収は 0
#[test]
fn reflectance_matches_opticstudio() {
    let s = plate("AR2", "");
    for (file, surf) in [("reflect_s1.tsv", 1), ("reflect_s2.tsv", 2)] {
        let txt = std::fs::read_to_string(root().join("tests/ghost").join(file)).unwrap();
        let rows: Vec<Vec<f64>> = txt
            .lines()
            .skip(1)
            .map(|l| l.split('\t').map(|x| x.parse().unwrap()).collect())
            .collect();
        let (lo, hi) = (rows[0][0], rows[rows.len() - 1][0]);
        let o = run(
            &s,
            json!({ "surface": surf.to_string(), "min_angle": lo, "max_angle": hi, "points": rows.len() }),
        );
        let (mut w, mut wp) = (0.0f64, 0.0f64);
        for (i, r) in rows.iter().enumerate() {
            assert!((o.x[i] - r[0]).abs() < 1e-9);
            w = w.max((o.r_s[i] - r[1]).abs()).max((o.r_p[i] - r[2]).abs());
            // 位相は膜の外側の面が基準（OpticStudio の膜の解析と同じ。表は 0.0001°）
            for (x, y) in [(o.phase_r_s[i], r[3]), (o.phase_r_p[i], r[4])] {
                let d = x - y;
                wp = wp.max((d - 360.0 * (d / 360.0).round()).abs());
            }
            assert!(
                o.a_s[i].abs() < 1e-12 && o.a_p[i].abs() < 1e-12,
                "{file} {}: R {} {} T {} {}",
                o.x[i],
                o.r_s[i],
                o.r_p[i],
                o.t_s[i],
                o.t_p[i]
            );
        }
        // 表は 6 桁
        assert!(w < 1e-6 && wp < 1e-4, "{file}: R {w:.1e} 位相 {wp:.1e}");
    }
}

/// 面を省くと、ゴーストの経路の屈折面での反射（解析が断る面）は選ばず、次の膜のある境界を選ぶ。
/// 理想の AR（R = 0）の反射の二色性は 0（0/0 にしない）
#[test]
fn default_surface_skips_ghost_reflections() {
    use lensbench_analysis::ghost::ghost_system;
    let s = plate2("", "I.s=1,p=1", "");
    let g = ghost_system(&s, 2, 1).unwrap();
    let r = g.at.0;
    assert!(g.sys.surfaces[r].reflect.is_some() && !g.sys.surfaces[r].coat.is_empty());
    let o = run(&g.sys, json!({ "points": 3 }));
    assert_ne!(o.surface, r);
    let d = &g.sys.surfaces[o.surface];
    assert!(
        d.reflect.is_none() && !d.is_mirror() && d.coat == "I.s=1,p=1",
        "{}",
        o.surface
    );
    assert!(o.r_s.iter().all(|&r| r == 0.0), "{:?}", o.r_s);
    assert!(o.d_r.iter().all(|&x| x == 0.0), "{:?}", o.d_r);
}
