//! `lensbench_design::tol_zmx` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::surface::SurfType;
use lensbench_core::System;
use lensbench_formats::zmx::tol::TolData;
use serde_json::{json, Value};

use lensbench_design::tol_zmx::*;
use lensbench_formats::zmx::tol::tolerance_data_text;

/// 3 枚の面（1-2 が玉）の系と TOL の行
fn sys_and(tol: &[&str], unit: &str) -> (System, TolData) {
    let mut lines = vec![
        "VERS 260327 42".to_string(),
        "MODE SEQ".into(),
        format!("UNIT {unit} X W X CM MR CPMM"),
        "ENPD 10".into(),
        "FTYP 0 0 1 1 0 0 0".into(),
        "XFLN 0".into(),
        "YFLN 0".into(),
        "FWGN 1".into(),
        "WAVM 1 0.55 1".into(),
        "PWAV 1".into(),
        "SURF 0".into(),
        "  TYPE STANDARD".into(),
        "  CURV 0.0".into(),
        "  DISZ INFINITY".into(),
        "SURF 1".into(),
        "  STOP".into(),
        "  TYPE EVENASPH".into(),
        "  CURV 0.02".into(),
        "  PARM 2 1e-5".into(),
        "  DISZ 5".into(),
        "  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0 0".into(),
        "SURF 2".into(),
        "  TYPE STANDARD".into(),
        "  CURV -0.01".into(),
        "  DISZ 45".into(),
        "SURF 3".into(),
        "  TYPE STANDARD".into(),
        "  CURV 0.0".into(),
        "  DISZ 0".into(),
    ];
    lines.extend(tol.iter().map(|s| s.to_string()));
    let txt = lines.join("\n");
    let s = lensbench_formats::zmx::load_text_with(
        &txt,
        std::path::Path::new("t.zmx"),
        &Default::default(),
    )
    .unwrap();
    (s, tolerance_data_text(&txt).unwrap())
}

#[test]
fn maps_rows() {
    let (s, d) = sys_and(
        &[
            "TOL TOFF 0 0 0 0 0 0 0 0 0",
            "TOL COMP 2 0 -1 1 0 0 0 0 0",
            "TOL TRAD 1 0 -0.1 0.1 0 0 0 0 0",
            "TOL TRAD 2 0 -1 1 1 0 0 0 0",
            "TOL TRAD 3 0 -1 1 0 0 0 0 0",
            "TOL STAT 1 0 0 0 0 0 0 0 0",
            "TOL TTHI 1 2 -0.05 0.05 0 0 0 0 0",
            "TOL TPAR 1 2 -1e-6 1e-6 0 0 0 0 0",
            "TOL MPVT 1 0 0 0 0 0 0 0 0",
            "TOL TETX 1 2 -0.1 0.1 0 0 0 0 0",
            "TOL TCMU 1 1 -1 1 0 0 0 0 0",
            "TOL SEED 7 0 0 0 0 0 0 0 0",
        ],
        "MM",
    );
    let mut cfg = vec![s];
    let z = tols_from_zmx(&d, &mut cfg);
    assert_eq!(
        z.compensators,
        vec![json!({"param": "2.t", "lo": -1.0, "hi": 1.0})]
    );
    assert_eq!(z.seed, Some(7));
    assert_eq!(z.tols.len(), 5, "{:?}", z.tols);
    assert_eq!(
        z.tols[0],
        json!({"label": "TRAD 1 0", "param": "1.r", "lo": -0.1, "hi": 0.1})
    );
    assert_eq!(
        z.tols[1],
        json!({"label": "TRAD 2 0", "param": "2.r", "lo": -0.01, "hi": 0.01, "relative": true})
    );
    assert_eq!(
        z.tols[2],
        json!({"label": "TTHI 1 2", "params": ["1.t", "2.t"], "lo": -0.05, "hi": 0.05,
               "scale": [1.0, -1.0], "dist": "uniform"})
    );
    assert_eq!(z.tols[3]["param"], json!("1.a4"));
    // 後ろの頂点まわりの玉を作る
    assert_eq!(z.tols[4]["param"], json!("s1_2_back.tx"));
    let u = &cfg[0].units[cfg[0].find_unit("s1_2_back").unwrap()];
    assert_eq!(u.pivot, [0.0, 0.0, 5.0]);
    // 平面の TRAD・膜の TCMU は注意
    assert_eq!(z.notes.len(), 2, "{:?}", z.notes);
    assert!(z.notes[0].contains("row 5 (TRAD)"), "{}", z.notes[0]);
    assert!(z.notes[1].contains("TCMU"), "{}", z.notes[1]);
}

#[test]
fn converts_lens_units() {
    let (s, d) = sys_and(
        &[
            "TOL TTHI 1 1 -0.01 0.01 0 0 0 0 0",
            "TOL TCUR 1 0 -0.001 0.001 0 0 0 0 0",
            "TOL TPAR 1 2 -1 1 0 0 0 0 0",
            "TOL TETX 1 2 -0.1 0.1 0 0 0 0 0",
        ],
        "IN",
    );
    let mut cfg = vec![s];
    let z = tols_from_zmx(&d, &mut cfg);
    assert!(z.notes.is_empty(), "{:?}", z.notes);
    assert!((z.tols[0]["hi"].as_f64().unwrap() - 0.254).abs() < 1e-12);
    assert!((z.tols[1]["hi"].as_f64().unwrap() - 0.001 / 25.4).abs() < 1e-15);
    assert!((z.tols[2]["hi"].as_f64().unwrap() - 25.4f64.powi(-3)).abs() < 1e-15);
    assert_eq!(z.tols[3]["hi"], json!(0.1));
}

#[test]
fn merge_keeps_user_values() {
    let z = ZmxTol {
        tols: vec![json!({"param": "1.t", "pm": 0.1})],
        compensators: vec![json!("2.t")],
        seed: Some(3),
        notes: vec![],
    };
    let mut v = json!({"seed": 5, "compensators": "4.t"});
    z.merge_into(&mut v);
    assert_eq!(v["seed"], json!(5));
    assert_eq!(v["compensators"], json!(["4.t", "2.t"]));
    assert_eq!(v["tols"].as_array().unwrap().len(), 1);
}

/// 縞の公差: TWAV が無ければ主波長（0.55 µm）、あればその波長。TIR は直径で割った角度
#[test]
fn fringes_use_the_test_wavelength() {
    let rows = [
        "TOL TFRN 1 0 -1 1 0 0 0 0 0",
        "TOL TIRY 1 0 -0.01 0.01 0 0 0 0 0",
        "TOL TWAV 0 0 0.6328 0 0 0 0 0 0",
        "TOL TFRN 1 0 -1 1 0 0 0 0 0",
        "TOL TEXI 2 9 -1 1 4 0 0 0 0",
        "TOL TEZI 2 15 -1e-5 1e-5 4 0 0 0 0",
        "TOL TIRR 2 0 -2 2 0 0 0 0 0",
    ];
    let (mut s, d) = sys_and(&rows, "MM");
    s.edit(|rx| {
        for j in [1, 2] {
            rx.surfaces[j].semi = 5.0;
            rx.surfaces[j].semi_auto = false;
        }
        Ok(())
    })
    .unwrap();
    let mut cfg = vec![s];
    let z = tols_from_zmx(&d, &mut cfg);
    assert!(z.notes.is_empty(), "{:?}", z.notes);
    let hi = |k: usize| z.tols[k]["hi"].as_f64().unwrap();
    assert!((hi(0) - 0.55e-3 / 25.0).abs() < 1e-15);
    assert!((hi(1) - (0.01f64 / 10.0).atan().to_degrees()).abs() < 1e-12);
    assert_eq!(z.tols[1]["param"], json!("1.tx"));
    assert!((hi(2) - 0.6328e-3 / 25.0).abs() < 1e-15);
    // 不規則性は面の誤差（µm）。同じ面に種類の違う 2 つを付けられ、面の種類は変わらない
    for (k, hi_um, zernike) in [
        (
            3,
            0.6328 / 2.0,
            json!({"order": "fringe", "from": 4, "to": 9}),
        ),
        (4, 1e-2, json!({"order": "standard", "from": 4, "to": 15})),
        (5, 0.6328, Value::Null),
    ] {
        assert_eq!(z.tols[k]["param"], json!("2.irr"));
        assert!((hi(k) - hi_um).abs() < 1e-12, "{k}: {}", hi(k));
        assert_eq!(z.tols[k]["zernike"], zernike);
    }
    assert_eq!(z.tols.len(), 6);
    assert_eq!(cfg[0].surfaces[2].typ(), SurfType::Standard);
}

/// 転がり: 面 Int3 の曲率中心のまわりの玉（X は y 軸まわりを逆の符号）、TRL* は TIR を角度に。TMCO は表の行が要る
#[test]
fn rolls_pivot_at_the_center_of_curvature() {
    let rows = [
        "TOL TARX 1 2 -0.01 0.03 1 0 0 0 0",
        "TOL TARY 1 2 -0.05 0.05 2 0 0 0 0",
        "TOL TRLR 1 2 0 0.01 2 0 0 0 0",
        "TOL TRLX 1 2 -0.01 0.01 0 0 0 0 0",
        "TOL TMCO 1 1 -0.05 0.05 0 0 0 0 0",
        "TOL TSDI 2 0 -0.5 0.5 0 0 0 0 0",
        "TOL MPVT 4 0 0 0 0 0 0 0 0",
        "TOL TETX 1 2 -0.1 0.1 0 0 0 0 0",
    ];
    let (mut s, d) = sys_and(&rows, "MM");
    s.edit(|rx| {
        rx.surfaces[1].semi = 5.0;
        rx.surfaces[1].semi_auto = false;
        Ok(())
    })
    .unwrap();
    let mut cfg = vec![s];
    let z = tols_from_zmx(&d, &mut cfg);
    assert_eq!(z.notes.len(), 2, "{:?}", z.notes);
    assert!(z.notes[0].contains("TRLX") && z.notes[0].contains("roll surface 0"));
    assert!(z.notes[1].contains("multi-configuration row 1"));
    assert_eq!(
        z.tols[0],
        json!({"label": "TARX 1 2", "param": "s1_2_cc1.ty", "lo": -0.03, "hi": 0.01})
    );
    assert_eq!(z.tols[1]["param"], json!("s1_2_cc2.tx"));
    let pivot = |n: &str| cfg[0].units[cfg[0].find_unit(n).unwrap()].pivot[2];
    assert!((pivot("s1_2_cc1") - 50.0).abs() < 1e-12);
    assert!((pivot("s1_2_cc2") - (5.0 - 100.0)).abs() < 1e-12);
    // TRLR: 面 1（R 50、h 5）の中心のずれ d で縁のサグの差が TIR、曲率中心の距離 50 + 95 で asin
    let sag = |y: f64| 50.0 - (2500.0 - y * y).sqrt();
    let hi = z.tols[2]["hi"].as_f64().unwrap().to_radians().sin() * 145.0;
    assert!(
        ((sag(5.0 + hi) - sag(5.0 - hi)) - 0.01).abs() < 1e-12,
        "{hi}"
    );
    assert_eq!(z.tols[2]["scale"], json!([0.0, 1.0]));
    assert_eq!(z.tols[3]["dist"], json!("dir_angle"));
    assert_eq!(z.tols[4]["param"], json!("2.semi"));
    // MPVT 4 は前と後ろの頂点の中点
    assert_eq!(z.tols[5]["param"], json!("s1_2_mid.tx"));
    assert!((pivot("s1_2_mid") - 2.5).abs() < 1e-12);
}

/// 矢高を次の面に足すだけの面（Composite）の不規則性は足した先の面の公差にし、ほかの公差は断る
#[test]
fn a_composite_surface_passes_its_irregularity_on() {
    let txt = |extra: &str| {
        let head = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\n\
            FWGN 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";
        let add =
            "SURF 1\n  TYPE STANDARD\n  HIDE 0 0 0 0 0 0 0 0 0 0 1 0 0\n  CURV 0.0\n  DISZ 0\n";
        let rest = "SURF 2\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0 0\n  DIAM 5 1 0 0 1 \"\"\n\
            SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 45\nSURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
        format!("{head}{add}{rest}{extra}")
    };
    let of = |row: &str| {
        let t = txt(row);
        let p = std::path::Path::new("t.zmx");
        let s = lensbench_formats::zmx::load_text_with(&t, p, &Default::default()).unwrap();
        tols_from_zmx(&tolerance_data_text(&t).unwrap(), &mut [s])
    };
    let on_add = of("TOL TIRR 1 0 -1 1 0 0 0 0 0\n");
    let on_base = of("TOL TIRR 2 0 -1 1 0 0 0 0 0\n");
    assert_eq!(on_add.tols.len(), 1, "{:?}", on_add.notes);
    assert_eq!(on_add.tols[0]["param"], json!("2.irr"));
    assert_eq!(on_add.tols[0]["hi"], on_base.tols[0]["hi"]);
    let no = of("TOL TEDX 1 1 -0.1 0.1 0 0 0 0 0\n");
    assert!(no.tols.is_empty());
    assert!(
        no.notes.iter().any(|n| n.contains("Composite")),
        "{:?}",
        no.notes
    );
}
