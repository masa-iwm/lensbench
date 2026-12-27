//! `lensbench_engine::report::drawing` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::System;
use lensbench_engine::report::CatalogPart;
use serde_json::json;

use lensbench_engine::report::drawing::*;

#[test]
fn scales_are_round() {
    assert_eq!(fit_scale(10.0, 20.0, 100.0, 70.0), 2.5);
    assert_eq!(fit_scale(100.0, 200.0, 100.0, 70.0), 0.25);
    assert_eq!(scale_text(2.5), "2.5:1");
    assert_eq!(scale_text(0.25), "1:4");
    assert_eq!(radius_text(23.6, true), "R 23.6 CX");
    assert_eq!(radius_text(-19.1, false), "R 19.1 CX");
    assert_eq!(radius_text(-360.0, true), "R 360 CC");
    assert_eq!(radius_text(f64::INFINITY, true), "R ∞");
}

fn a0() -> System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

#[test]
fn asphere_gets_the_equation_and_the_sag_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&root.join("tests/projects/P0/template.zmx"), &opt)
        .unwrap();
    let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let d = v
        .iter()
        .find(|d| d.svg.contains("EVENASPH"))
        .expect("an asphere sheet");
    assert!(
        d.svg.contains("A4") && d.svg.contains("1.000000e-6"),
        "coefficients"
    );
    assert!(d.svg.contains("BFS R"), "best-fit sphere");
    // 貼り合わせ（面 3–4 の F2 と前の N-BK7 は空気をはさむ）でない単玉は a・b を付けない
    assert!(
        v.iter().all(|d| !d.name.ends_with('a')),
        "{:?}",
        v.iter().map(|d| &d.name).collect::<Vec<_>>()
    );
}

#[test]
fn one_sheet_per_element_with_tolerances() {
    let s = a0();
    let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(v.len(), 3);
    assert_eq!((v[0].first, v[0].last), (1, 2));
    assert!(v[0].svg.contains("R 23.6 CX") && v[0].svg.contains("N-SK16"));
    assert!(
        !v[0].svg.contains(" ± "),
        "no tolerance fields without a spec"
    );
    let o = DrawingOptions {
        tolerance: Some(json!({ "preset": "precision" })),
        ..Default::default()
    };
    let (v, _) = drawings(&s, &[], &o).unwrap();
    // 精密の組: 曲率半径 ±0.1%、中心厚 ±0.05 mm、くさび 1′
    assert!(v[0].svg.contains("R 23.6 CX ± 0.0236"), "radius");
    assert!(v[0].svg.contains("3.5 ± 0.05"), "thickness");
    assert!(v[0].svg.contains("4/ 1′"), "wedge on the back surface");
    // カタログ品は既定で描かない
    let parts = vec![CatalogPart {
        id: "L1".into(),
        vendor: "LB".into(),
        part: "X".into(),
        reversed: false,
        spans: vec![[1, 2]],
    }];
    let (v, _) = drawings(&s, &parts, &DrawingOptions::default()).unwrap();
    assert_eq!(v.len(), 2);
    let h = drawings_html("t", &v);
    assert_eq!(h.matches("<section").count(), 2);
}

/// 半直径が半球を超える面（形が途中で終わる）でも、図の座標は数になる
#[test]
fn an_outline_beyond_the_hemisphere_has_numbers() {
    let mut s = a0();
    let j = (1..s.image())
        .find(|&j| s.surfaces[j].mat.is_medium() && !s.surfaces[j].mat.is_air())
        .unwrap();
    s.edit(|p| {
        p.surfaces[j].semi_auto = false;
        p.surfaces[j].semi = 1.5 / p.surfaces[j].c.abs();
        Ok(())
    })
    .unwrap();
    let (v, _) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert!(!v.is_empty() && v.iter().all(|d| !d.svg.contains("NaN")));
}
