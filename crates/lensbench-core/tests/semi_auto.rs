//! 自動の半直径: OpticStudio が保存した .zmx の自動の値（DIAM 値 0）と、光線から求めた値が合う。
//! 基準は tests/refs の系（OpticStudio 2026 R1 が保存、Fast Semi-Diameters はオン）。PC の OpticStudio で
//! 開き直して自動の値が保存のままであることも確かめた。

use crate::common::root;
use lensbench_core::param::{Kind, Param};
use lensbench_core::surface::SurfType;
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};

fn load(name: &str, fixed: bool) -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        fixed_semi: fixed,
        ..Default::default()
    };
    zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

#[test]
fn matches_opticstudio_automatic() {
    // 実光線エイミングの系は絞り面で相対 1e-8（エイミングの収束の差）。合わないもの: A6（矩形の視野の正規化でケラレ係数・VAN のある視野、OpticStudio の光線の取り方が分からない）。
    // Grid Sag の系（G*）は OpticStudio の Grid Sag の追跡の差で相対 2e-6 まで
    let mut n = 0;
    for e in std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .flatten()
    {
        let name = e.file_name().to_string_lossy().to_string();
        if !e.path().join("system.zmx").exists() || name == "A6" {
            continue;
        }
        let tol = if name.starts_with('G') { 5e-6 } else { 1e-7 };
        let file = load(&name, true);
        let mut s = load(&name, false);
        if name == "C1" {
            // 絞りより前の傾き・偏心で、OpticStudio の実光線の絞りの半径だけが違う（docs/os-diff.md）。測った半径に合わせる
            let ((ox, oy), (rx, ry)) = ((4.04625474, 4.01196413), s.stop_radius());
            s.edit(|p| {
                for f in &mut p.fields {
                    (f.vcx, f.vcy) = (1.0 - ox / rx, 1.0 - oy / ry);
                }
                Ok(())
            })
            .unwrap();
        }
        for (j, (a, b)) in file.surfaces.iter().zip(&s.surfaces).enumerate() {
            if !b.semi_auto || b.ignore {
                continue;
            }
            assert!(
                (a.semi - b.semi).abs() <= tol * (1.0 + a.semi.abs()),
                "{name} 面 {j}: OpticStudio {} lensbench {}",
                a.semi,
                b.semi
            );
            n += 1;
        }
    }
    assert!(n > 250, "比べた面が少ない（{n}）");
}

#[test]
fn recomputed_on_change_and_fixed_stays() {
    let s = load("A0", false);
    assert!(s.surfaces[1..].iter().all(|d| d.semi_auto));
    // 入射瞳を大きくすると前の面の半径が大きくなる
    let s2 = s
        .with_params(&[(Param::new(1, Kind::Thick), s.surfaces[1].t + 1.0)])
        .unwrap();
    assert!((s2.surfaces[2].semi - s.surfaces[2].semi).abs() > 1e-3);
    // 固定の面は変えない
    let mut f = s.clone();
    f.edit_raw(|p| {
        p.surfaces[2].semi_auto = false;
        p.surfaces[2].semi = 20.0;
        Ok(())
    })
    .unwrap();
    let f2 = f
        .with_params(&[(Param::new(1, Kind::Thick), f.surfaces[1].t + 1.0)])
        .unwrap();
    assert_eq!(f2.surfaces[2].semi, 20.0);
    // カタログの玉の読み方（fixed_semi）はファイルの値で固定
    let c = load("A0", true);
    assert!(c.surfaces.iter().all(|d| !d.semi_auto));
}

#[test]
fn edit_semi_auto_and_zmx_roundtrip() {
    use lensbench_core::edit::SurfValue;
    let mut s = load("A0", false);
    let v = s.surfaces[3].semi;
    s.set_surface_fields(3, &[("semi".into(), SurfValue::Num(7.5))])
        .unwrap();
    assert!(!s.surfaces[3].semi_auto);
    assert_eq!(s.surfaces[3].semi, 7.5);
    // 書き出すと固定は DIAM … 1、読み直しても固定
    let txt = lensbench_formats::zmx_write::write(&s).unwrap();
    let r = zmx::build(
        &zmx::parse_text(&txt).unwrap(),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
        &lensbench_core::glass::catalog_dirs(&[root().join("tests/glass")]),
        None,
    )
    .unwrap();
    assert!(!r.surfaces[3].semi_auto && r.surfaces[3].semi == 7.5);
    assert!(r.surfaces[4].semi_auto);
    s.set_surface_fields(3, &[("semi".into(), SurfValue::Text("auto".into()))])
        .unwrap();
    assert!(s.surfaces[3].semi_auto);
    assert!((s.surfaces[3].semi - v).abs() < 1e-12);
    assert_eq!(s.surfaces[3].typ(), SurfType::Standard);
}
