//! .zmx の書き出し → 読み戻しで、面の値と状態（半直径の固定・自動、開口、無視、ピックアップ・ソルブ）が保たれる。
//! 系は tests/refs の OpticStudio が保存した .zmx

use crate::common::root;
use lensbench_core::{glass, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;

fn opt() -> LoadOptions {
    LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    }
}

fn reread(s: &System) -> System {
    let txt = zmx_write::write(s).unwrap();
    let raw = zmx::parse_text(&txt).unwrap();
    zmx::build(
        &raw,
        &opt(),
        &glass::catalog_dirs(&[root().join("tests/glass")]),
        None,
    )
    .unwrap()
}

#[test]
fn refs_keep_values_and_states() {
    let mut n = 0;
    for e in std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .flatten()
    {
        let p = e.path().join("system.zmx");
        if !p.exists() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(s) = zmx::load_with(&p, &opt()) else {
            continue;
        };
        let Ok(txt) = zmx_write::write(&s) else {
            continue;
        };
        assert!(txt.contains("FTYP "), "{name}");
        let r = reread(&s);
        assert_eq!(s.surfaces.len(), r.surfaces.len(), "{name}");
        for (k, (a, b)) in s.surfaces.iter().zip(&r.surfaces).enumerate() {
            let at = format!("{name} 面 {k}");
            assert_eq!(a.typ(), b.typ(), "{at}");
            assert_eq!(a.semi_auto, b.semi_auto, "{at}: 半直径の自動・固定");
            if !a.semi_auto {
                assert_eq!(a.semi, b.semi, "{at}: 固定の半直径");
            } else {
                assert!((a.semi - b.semi).abs() <= 1e-9 * (1.0 + a.semi), "{at}");
            }
            assert_eq!(a.ap, b.ap, "{at}: 開口");
            assert_eq!(a.ignore, b.ignore, "{at}: 無視");
            assert_eq!(a.stop, b.stop, "{at}");
            assert_eq!(a.coat, b.coat, "{at}");
            assert_eq!(a.is_mirror(), b.is_mirror(), "{at}");
            assert_eq!(a.c, b.c, "{at}");
            assert_eq!(a.k, b.k, "{at}");
            assert!(
                (a.t - b.t).abs() <= 1e-12 * (1.0 + a.t.abs()) || a.t == b.t,
                "{at}"
            );
        }
        assert_eq!(s.pickups, r.pickups, "{name}: ピックアップ");
        assert_eq!(s.solves, r.solves, "{name}: ソルブ");
        assert_eq!(s.field_norm, r.field_norm, "{name}");
        assert_eq!(s.aiming, r.aiming, "{name}");
        assert_eq!(s.glrs, r.glrs, "{name}");
        assert_eq!(s.ropd, r.ropd, "{name}");
        n += 1;
    }
    assert!(n > 25, "比べた系が少ない（{n}）");
}

/// Biconic の x の向きの半径・円錐係数の構成の行は PRAM 1・2 で往復する（曲率の行も半径で書く）。
/// XY 多項式の項のピックアップは書けないので、注意に出る
#[test]
fn biconic_configuration_rows_round_trip() {
    use lensbench_core::biconic::XSection;
    use lensbench_core::param::{Kind, Param};
    use lensbench_core::surface::SurfType;
    let path = root().join("tests/refs/A0/system.zmx");
    let mut rx = zmx::load_with(&path, &opt()).unwrap().into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::BiconicXy);
    *d.x_section_mut().unwrap() = Some(XSection { c: 0.01, k: 0.3 });
    let s = rx.build_raw().unwrap();
    for (kind, v) in [
        (Kind::RadiusX, [80.0, 0.0]),
        (Kind::CurvX, [0.0125, 0.0]),
        (Kind::ConicX, [0.5, -1.0]),
    ] {
        let mut m = s.clone();
        m.set_config_count(2).unwrap();
        m.set_config_rows(vec![(Param::new(1, kind), v.to_vec())])
            .unwrap();
        let raw = zmx::parse_text(&zmx_write::write(&m).unwrap()).unwrap();
        for k in [1, 2] {
            let o = LoadOptions { cfg: k, ..opt() };
            let r = zmx::build(&raw, &o, &o.catalog_dirs, None).unwrap();
            let want = m.config(k).unwrap();
            assert_eq!(r.surfaces[1].x_section(), want.surfaces[1].x_section());
            let p = Param::new(1, kind);
            assert_eq!(want.get_param(p).unwrap(), v[k - 1], "{kind:?}");
        }
    }
}

/// 今の構成には無い後ろの項（0）を変える XY 多項式の行も往復する: `XDAT` 1 の項の数は、どれかの構成が使う項まで
#[test]
fn configuration_rows_of_later_polynomial_terms_round_trip() {
    use lensbench_core::biconic::XyPoly;
    use lensbench_core::param::{Kind, Param};
    use lensbench_core::surface::SurfType;
    let path = root().join("tests/refs/A0/system.zmx");
    let mut rx = zmx::load_with(&path, &opt()).unwrap().into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::BiconicXy);
    *d.xy_mut().unwrap() = Some(std::sync::Arc::new(
        XyPoly::new(5.0, vec![1e-3, 2e-3]).unwrap(),
    ));
    let mut m = rx.build_raw().unwrap();
    m.set_config_count(2).unwrap();
    let p = Param::new(1, Kind::Xy(4));
    m.set_config_rows(vec![(p, vec![0.0, 4e-3])]).unwrap();
    let text = zmx_write::write(&m).unwrap();
    assert!(text.contains("\n  XDAT 1 5 "), "{text}");
    let raw = zmx::parse_text(&text).unwrap();
    for (k, v) in [(1, 0.0), (2, 4e-3)] {
        let o = LoadOptions { cfg: k, ..opt() };
        let r = zmx::build(&raw, &o, &o.catalog_dirs, None).unwrap();
        assert_eq!(r.get_param(p).unwrap(), v);
        assert_eq!(r.surfaces[1].xy(), m.config(k).unwrap().surfaces[1].xy());
    }
}
