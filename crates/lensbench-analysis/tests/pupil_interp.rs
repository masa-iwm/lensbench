//! FFT の PSF の瞳の OPD の補間: 粗い格子の補間で求めた PSF が、標本を全部追った PSF
//! （[`lensbench_core::par::with_exact_pupil`]）と合う。補間しない系（遮蔽・スパイダー）の判定

use lensbench_analysis::psf::{self, PsfOpts, PsfPlane};
use lensbench_core::surface::Aperture;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn load(name: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join("tests/refs").join(name).join("system.zmx"), &opt).unwrap()
}

/// 補間と全部追った PSF の差の最大（ピークに対する比）と、両者の瞳の格子
fn compare(s: &System, field: usize, o: PsfOpts) -> f64 {
    let f = FieldSel::Index(field);
    let a = psf::psf(s, f, Waves::All, o).unwrap();
    let b = lensbench_core::par::with_exact_pupil(true, || psf::psf(s, f, Waves::All, o)).unwrap();
    assert_eq!(a.pupil, b.pupil);
    let d =
        a.i.data()
            .iter()
            .zip(b.i.data())
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f64::max);
    assert!(
        (a.enclosed - b.enclosed).abs() < 1e-6,
        "{} {}",
        a.enclosed,
        b.enclosed
    );
    d / b.peak
}

#[test]
fn interpolated_psf_matches_full_trace() {
    // C0（トリプレット＋折り返し、視野 3 で P-V 80 波ほど）と A0 の最も外の視野。瞳の格子 512 は補間に切り替わる
    for (name, field) in [("C0", 2), ("A0", 2)] {
        let s = load(name);
        assert!(psf::pupil_interp_ok(&s), "{name}");
        for plane in [PsfPlane::Image, PsfPlane::ChiefPerp] {
            let o = PsfOpts {
                pupil: Some(512),
                image: 128,
                plane,
                ..Default::default()
            };
            let d = compare(&s, field, o);
            assert!(d < 1e-5, "{name} {plane:?}: {d:.2e}");
        }
    }
}

/// 絞りの一部に光が届かない視野（超広角の W2 の (10°, 78°)）でも、補間できない縁の光線は全部追ったときと同じ
#[test]
fn partly_dark_pupils_are_interpolated() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/aim_wide/W2");
    let opt = LoadOptions {
        cfg: 1,
        ..Default::default()
    };
    let s = zmx::load_with(&root.join("system.zmx"), &opt).unwrap();
    let o = PsfOpts {
        pupil: Some(512),
        image: 128,
        ..Default::default()
    };
    let d = compare(&s, 3, o);
    assert!(d < 1e-5, "{d:.2e}");
}

/// 補間の格子を細かくするのをやめる決まり（差の並びは実際の系の値）
#[test]
fn refinement_stops_when_it_cannot_reach_the_tolerance() {
    use lensbench_analysis::analysis::interp_hopeless;
    let tol = psf::PUPIL_INTERP_TOL;
    let stop = |e: &[f64], lit: bool, np: usize| {
        let t: Vec<(usize, f64)> = e.iter().enumerate().map(|(i, &e)| (64 << i, e)).collect();
        interp_hopeless(&t, lit, np / 2, 1024, tol)
    };
    // 光の届く縁で差が縮まない系（E1・Z0 の視野と瞳径を広げたもの、44 倍ズームの望遠側）
    assert!(!stop(&[4.9e-3], false, 512) && stop(&[4.9e-3, 9.1e-4], false, 512));
    assert!(stop(&[4.9e-3, 9.1e-4], false, 2048));
    assert!(stop(&[1.5], false, 512) && stop(&[1.5, 4.2], false, 2048));
    assert!(!stop(&[2.0e-4], false, 512) && stop(&[2.0e-4, 2.1e-5], false, 512));
    // 望遠側は、瞳の格子が 1024 なら 512 区間で収まる（8.5e-8）
    assert!(!stop(&[2.0e-4, 2.1e-5], false, 1024));
    // 収まる系はやめない（光ピックアップ: 512 区間で 1.1e-7、Z0: 128 区間で 8.1e-7）
    for n in 1..4 {
        assert!(!stop(&[9.2e-2, 6.1e-4, 8.0e-6][..n], true, 1024));
    }
    assert!(!stop(&[7.0e-5], true, 300));
    // 瞳の格子の半分より細かい格子は作らない
    assert!(stop(&[9.2e-2, 6.1e-4, 8.0e-6], true, 512));
    // 段差があっても、光が全部に届き、上限の格子まで使えるなら続ける（段差の区間だけを直接追う）
    assert!(!stop(&[4.2, 3.2, 2.4], true, 2048) && stop(&[4.2, 3.2, 2.4], false, 2048));
}

#[test]
fn small_pupil_grids_trace_every_sample() {
    // 瞳の格子 256 以下は補間しない（全部追った値とビットまで同じ）
    let s = load("C0");
    let o = PsfOpts {
        pupil: Some(psf::PUPIL_INTERP_MIN),
        image: 64,
        ..Default::default()
    };
    assert_eq!(compare(&s, 1, o), 0.0);
}

#[test]
fn obscured_systems_are_not_interpolated() {
    let mut s = load("C0");
    s.edit_raw(|rx| {
        rx.surfaces[1].ap = Aperture::Spider {
            width: 0.05,
            arms: 4,
            dx: 0.0,
            dy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    assert!(!psf::pupil_interp_ok(&s));
    let o = PsfOpts {
        pupil: Some(512),
        image: 64,
        ..Default::default()
    };
    assert_eq!(compare(&s, 0, o), 0.0);
}

/// 測ったデータの面の誤差は Grid Sag の面と同じく補間しない。Zernike だけの誤差は補間する
#[test]
fn measured_figure_errors_are_not_interpolated() {
    use lensbench_core::figure::{Data, ErrorGrid, FigureError};
    use lensbench_core::freeform::{GridSag, ZernSag};
    use std::sync::Arc;
    let with = |zern: Option<ZernSag>, grid: Option<GridSag>| {
        let mut s = load("C0");
        s.edit_raw(|rx| {
            rx.surfaces[1].figure_error = Some(Arc::new(FigureError::new(Data {
                zern: zern.map(Arc::new),
                added: None,
                grid: grid.map(|g| ErrorGrid {
                    data: Arc::new(g),
                    file: String::new(),
                }),
                size: None,
                scale: 1.0,
                angle: 0.0,
                on: true,
            })?));
            Ok(())
        })
        .unwrap();
        psf::pupil_interp_ok(&s)
    };
    let grid = GridSag {
        nx: 5,
        ny: 5,
        dx: 10.0,
        dy: 10.0,
        xdec: 0.0,
        ydec: 0.0,
        z: vec![[1e-4, 0.0, 0.0, 0.0]; 25],
        nodata: vec![false; 25],
        linear: false,
        cells: Default::default(),
    };
    assert!(with(
        Some(ZernSag::new(
            true,
            10.0,
            vec![0.0, 0.0, 0.0, 0.0, 1e-4],
            true
        )),
        None
    ));
    assert!(!with(None, Some(grid)));
}
