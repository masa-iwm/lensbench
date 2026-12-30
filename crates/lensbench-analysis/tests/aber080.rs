//! アフォーカル像空間の像面湾曲・色の焦点ずれ・グリッド歪曲と、瞳の収差の扇を OpticStudio 2026 R1.01 の出力
//! （tests/aber_os_080、OpticStudio 2026 R1.01 の収差の表を ZOS-API で読み出したもの）と比べる

use lensbench_analysis::Analyses;
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(p: &str) -> System {
    zmx::load_with(
        &root().join(p),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn refs(name: &str) -> Value {
    let p = root().join("tests/aber_os_080").join(name);
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn run(s: &System, name: &str, p: Value) -> Value {
    let cx = lensbench_analysis::Cx::new(s);
    Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&cx, &p)
        .unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// 差の最大を確かめる（出力の桁で丸めた値なので、許す差は桁の半分と計算の違いの分）
fn check(what: &str, pairs: impl Iterator<Item = (f64, f64)>, tol: f64) {
    let mut worst = (0.0_f64, 0.0, 0.0);
    for (a, b) in pairs {
        let d = (a - b).abs();
        assert!(d.is_finite(), "{what}: {a} vs {b}");
        if d > worst.0 {
            worst = (d, a, b);
        }
    }
    println!(
        "{what}: max diff {:.3e} ({} vs {})",
        worst.0, worst.1, worst.2
    );
    assert!(
        worst.0 <= tol,
        "{what}: {} vs {} (tol {tol})",
        worst.1,
        worst.2
    );
}

fn afocal() -> System {
    let s = load("tests/aber_os_080/afocal_tel.zmx");
    assert!(s.afocal);
    s
}

#[test]
fn afocal_field_curvature_matches_opticstudio() {
    let s = afocal();
    let os = refs("afocal_os.json");
    let fc = &os["field_curvature"];
    let out = run(&s, "field-curvature", json!({ "points": 101 }));
    assert_eq!(out["unit"], "diopters");
    for (k, w) in fc["waves"].as_array().unwrap().iter().enumerate() {
        let me = &out["waves"][k];
        let rows = w["rows"].as_array().unwrap();
        let col = |key: &str| rows.iter().map(|r| f(&r[key])).collect::<Vec<_>>();
        let get = |key: &str| {
            me[key]
                .as_array()
                .unwrap()
                .iter()
                .map(f)
                .collect::<Vec<_>>()
        };
        check(
            &format!("w{k} tan"),
            col("tan").into_iter().zip(get("tangential")),
            1e-6,
        );
        check(
            &format!("w{k} sag"),
            col("sag").into_iter().zip(get("sagittal")),
            1e-6,
        );
        check(
            &format!("w{k} dist"),
            col("distortion").into_iter().zip(get("distortion")),
            2e-8,
        );
    }
}

#[test]
fn afocal_focal_shift_matches_opticstudio() {
    let s = afocal();
    let os = &refs("afocal_os.json")["focal_shift"];
    let wl: Vec<f64> = os["wavelengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(f)
        .collect();
    let out = run(&s, "focal-shift", json!({ "points": wl.len() }));
    assert_eq!(out["unit"], "diopters");
    let me = out["shift"].as_array().unwrap();
    check(
        "wavelength",
        wl.iter()
            .copied()
            .zip(out["wavelengths"].as_array().unwrap().iter().map(f)),
        5e-7,
    );
    check(
        "shift",
        os["shift"]
            .as_array()
            .unwrap()
            .iter()
            .map(f)
            .zip(me.iter().map(f)),
        2e-8,
    );
    assert_eq!(f(&out["diffraction_depth"]), 0.0);
}

#[test]
fn afocal_grid_distortion_matches_opticstudio() {
    let s = afocal();
    let os = &refs("afocal_os.json")["grid"];
    let out = run(&s, "grid-distortion", json!({ "grid": 13, "wave": 2 }));
    assert_eq!(out["unit"], "tan");
    let pts = out["points"].as_array().unwrap();
    let mut pairs = Vec::new();
    let mut pct = Vec::new();
    for o in os["points"].as_array().unwrap() {
        let (hx, hy) = (f(&o["x_field"]), f(&o["y_field"]));
        let m = pts
            .iter()
            .min_by(|a, b| {
                let d = |p: &Value| (f(&p["hx"]) - hx).hypot(f(&p["hy"]) - hy);
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        assert!(
            (f(&m["hx"]) - hx).hypot(f(&m["hy"]) - hy) < 1e-5,
            "{hx} {hy}"
        );
        for i in 0..2 {
            pairs.push((f(&o["real"][i]), f(&m["real"][i])));
            pairs.push((f(&o["pred"][i]), f(&m["ideal"][i])));
        }
        pct.push((f(&o["distortion"]), f(&m["distortion"])));
    }
    check("grid points", pairs.into_iter(), 6e-7);
    check("grid distortion", pct.into_iter(), 1e-6);
}

#[test]
fn pupil_fan_matches_opticstudio() {
    let os = refs("paf_os.json");
    for (name, path) in [
        ("A0", "tests/refs/A0/system.zmx"),
        ("E0", "tests/refs/E0/system.zmx"),
        ("afocal_tel", "tests/aber_os_080/afocal_tel.zmx"),
    ] {
        let s = load(path);
        let out = run(&s, "pupil-fan", json!({ "rays": 20 }));
        assert_eq!(out["unit"], "%");
        let mut pairs = Vec::new();
        for fan in os["systems"][name].as_array().unwrap() {
            let field = fan["field"].as_u64().unwrap();
            let key = fan["kind"].as_str().unwrap();
            for w in 0..3 {
                let me = out["fans"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["field"] == field && r["wave"] == w + 1)
                    .unwrap();
                for (i, v) in fan["values"].as_array().unwrap().iter().enumerate() {
                    pairs.push((f(&v[w as usize]), f(&me[key][i])));
                }
            }
        }
        check(&format!("{name} pupil fan"), pairs.into_iter(), 6e-7);
    }
}

/// 像空間に平行に出る系（近軸レンズ 2 枚の望遠鏡、焦点が無限遠）は 0 視度（null にならない）
#[test]
fn collimated_afocal_is_zero_diopters() {
    let s = load("tests/aber_os_080/afocal_paraxial.zmx");
    assert!(s.afocal);
    let out = run(&s, "focal-shift", json!({ "points": 5 }));
    for v in out["shift"].as_array().unwrap() {
        assert_eq!(v.as_f64(), Some(0.0), "{out}");
    }
    let out = run(&s, "field-curvature", json!({ "points": 5 }));
    assert!(out["warnings"].as_array().unwrap().is_empty(), "{out}");
    for k in ["tangential", "sagittal"] {
        for v in out["waves"][0][k].as_array().unwrap() {
            let d = v.as_f64().unwrap();
            assert!(d.abs() < 1e-9, "{k}: {d}");
        }
    }
}

/// アフォーカル像空間の縦収差は視度。帯 0（近軸）は OpticStudio の像面湾曲の軸上の値（同じ近軸の焦点を像面から
/// 測った視度）と、帯 0 の波長の差は色の焦点ずれと合う。OpticStudio 26.1 の Longitudinal Aberration は別の値（同じ系で
/// 8.671 D、符号も逆。26.1 で実測）を出し、OpticStudio 自身の像面湾曲・焦点ずれと食い違うので照合しない
#[test]
fn afocal_longitudinal_is_in_diopters() {
    let s = afocal();
    let os = refs("afocal_os.json");
    let out = run(&s, "longitudinal", json!({ "points": 11 }));
    assert_eq!(out["unit"], "diopters");
    assert!(out["warnings"].as_array().unwrap().is_empty(), "{out}");
    let zone0: Vec<f64> = (0..3).map(|k| f(&out["waves"][k]["z"][0])).collect();
    let fc: Vec<f64> = os["field_curvature"]["waves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| f(&w["rows"][0]["tan"]))
        .collect();
    check(
        "zone 0 vs field curvature",
        fc.into_iter().zip(zone0.iter().copied()),
        1e-6,
    );
    let shift = os["focal_shift"]["shift"].as_array().unwrap();
    check(
        "zone 0 vs focal shift",
        std::iter::once((f(&shift[0]), zone0[0] - zone0[1])),
        2e-8,
    );
    // 帯が大きいほど焦点は像面から遠い（球面収差の向き）。値はどれも有限
    for k in 0..3 {
        let z: Vec<f64> = out["waves"][k]["z"]
            .as_array()
            .unwrap()
            .iter()
            .map(f)
            .collect();
        assert!(z.iter().all(|v| v.is_finite()), "{z:?}");
        assert!(z[10] > z[0], "{z:?}");
    }
    let s = load("tests/aber_os_080/afocal_paraxial.zmx");
    let out = run(&s, "longitudinal", json!({ "points": 5 }));
    for v in out["waves"][0]["z"].as_array().unwrap() {
        assert!(f(v).abs() < 1e-9, "{out}");
    }
}

/// 鏡が奇数枚でも、アフォーカル像空間の縦収差は全部の帯が同じ向き（光の進む向きに正。像面湾曲の軸上と同じ）
#[test]
fn afocal_longitudinal_behind_a_mirror() {
    let text = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 1\n\
YFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\nSURF 1\n  STOP\n  TYPE STANDARD\n  CURV -0.01\n  DISZ -40\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\nSURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = zmx::parse_text(text).unwrap();
    let s = zmx::build(&raw, &Default::default(), &[], None).unwrap();
    assert!(s.afocal);
    let z = |zone| lensbench_analysis::aber::longitudinal_diopters(&s, 0, zone).unwrap();
    // 焦点は像面の 10 mm 先
    assert!((z(0.0) - 100.0).abs() < 1e-6, "{}", z(0.0));
    assert!((z(0.01) - z(0.0)).abs() < 0.01, "{} vs {}", z(0.01), z(0.0));
    let fc = run(&s, "field-curvature", json!({ "points": 2 }));
    let axis = f(&fc["waves"][0]["tangential"][0]);
    assert!((axis - z(0.0)).abs() < 0.01, "{axis}");
    // 主波長の色の焦点ずれは 0（−0 にならない）
    let own = lensbench_analysis::aber::focal_shift(&s, 0.5876).unwrap();
    assert!(own == 0.0 && own.is_sign_positive(), "{own:?}");
}
