//! まとめ追跡（SIMD、`batch`）が 1 本ずつの追跡とビット単位で一致する（追跡のカーネルは幅についてジェネリックな
//! 1 本で、ここでは幅 L の組で光線の値が混ざらないこと・端の組・光線ごとのスカラーの面を確かめる）。
//!
//! 同じ系・光線を、まとめ追跡を切って追った結果と比べる（交点・方向・光路長・止まった面・けられた面・
//! 面ごとの記録、実光線エイミングを含む）。光線は瞳の外（けられ・追跡の失敗）まで含み、本数は L の倍数にしない。
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる

use std::path::PathBuf;

use lensbench_core::coating::{Coatings, Measured, C64};
use lensbench_core::freeform::{GridSag, ZernSag};
use lensbench_core::par::with_batch;
use lensbench_core::surface::{Aperture, SurfType};
use lensbench_core::system::{PolIn, Trace};
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use std::sync::Arc;

/// 公開の木の根（tests/refs・tests/glass のある所）。このクレートの外のパッケージから組んだときは、その上の public/ も探す
fn root() -> PathBuf {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if r.join("tests/refs").is_dir() {
        r
    } else {
        r.join("public")
    }
}

fn load(name: &str) -> System {
    // wasm（WASI）では系・ガラスの読み込みが vfs の置き場を見るので、ディスクから写す
    #[cfg(target_arch = "wasm32")]
    for p in [
        root().join(format!("tests/refs/{name}/system.zmx")),
        root().join("tests/glass"),
    ] {
        mirror(&p);
    }
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

#[cfg(target_arch = "wasm32")]
fn mirror(p: &std::path::Path) {
    if p.is_dir() {
        for e in std::fs::read_dir(p).unwrap().flatten() {
            mirror(&e.path());
        }
    } else {
        lensbench_core::vfs::insert(p, std::fs::read(p).unwrap()).unwrap();
    }
}

fn grid(n: usize, r: f64) -> (Vec<f64>, Vec<f64>) {
    let mut px = Vec::new();
    let mut py = Vec::new();
    for i in 0..n {
        for j in 0..n {
            px.push(-r + 2.0 * r * i as f64 / (n - 1) as f64);
            py.push(-r + 2.0 * r * j as f64 / (n - 1) as f64);
        }
    }
    (px, py)
}

fn bits3(v: &[f64; 3]) -> [u64; 3] {
    v.map(f64::to_bits)
}

fn same(a: &Trace, b: &Trace, what: &str) {
    assert_eq!(a.rays.len(), b.rays.len());
    for (i, (x, y)) in a.rays.iter().zip(&b.rays).enumerate() {
        let w = format!("{what} 光線 {i}");
        assert_eq!((x.status, x.vig), (y.status, y.vig), "{w}");
        assert_eq!(bits3(&x.xyz), bits3(&y.xyz), "{w}");
        assert_eq!(bits3(&x.lmn), bits3(&y.lmn), "{w}");
        assert_eq!(bits3(&x.p), bits3(&y.p), "{w}");
        assert_eq!(bits3(&x.k), bits3(&y.k), "{w}");
        assert_eq!(x.opl.to_bits(), y.opl.to_bits(), "{w}");
        assert_eq!(x.lens_opd.to_bits(), y.lens_opd.to_bits(), "{w}");
        assert_eq!(bits3(&a.p0[i]), bits3(&b.p0[i]), "{w}");
        assert_eq!(bits3(&a.k0[i]), bits3(&b.k0[i]), "{w}");
        assert_eq!(a.opl_os[i].to_bits(), b.opl_os[i].to_bits(), "{w}");
    }
    assert_eq!(a.rec.len(), b.rec.len());
    for (ra, rb) in a.rec.iter().zip(&b.rec) {
        for i in 0..a.rays.len() {
            let (x, y) = (ra.entry(i), rb.entry(i));
            let w = format!("{what} 面 {} 光線 {i}", ra.surf);
            assert_eq!(bits3(&x.xyz), bits3(&y.xyz), "{w}");
            assert_eq!(bits3(&x.lmn), bits3(&y.lmn), "{w}");
            assert_eq!(bits3(&x.p), bits3(&y.p), "{w}");
            assert_eq!(x.opl.to_bits(), y.opl.to_bits(), "{w}");
        }
    }
}

/// 全視野・全波長、record あり・なしで、まとめ追跡あり・なしが一致する
fn check(name: &str, s: &System, px: &[f64], py: &[f64]) -> usize {
    let mut stopped = 0;
    let mut compared = 0;
    for fi in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            for record in [false, true] {
                let f = FieldSel::Index(fi);
                let a = with_batch(false, || s.try_trace(f, px, py, Some(w), None, record));
                let b = s.try_trace(f, px, py, Some(w), None, record);
                let (Ok(a), Ok(b)) = (a, b) else {
                    continue;
                };
                same(
                    &a,
                    &b,
                    &format!("{name} 視野 {fi} 波長 {w} record {record}"),
                );
                compared += 1;
                stopped += a
                    .rays
                    .iter()
                    .filter(|r| r.status.surf().is_some() || r.vig != 0)
                    .count();
            }
        }
    }
    assert!(compared > 0, "{name}: 比べた追跡がない");
    stopped
}

#[test]
fn refs_match_scalar() {
    // 25² = 625 本（L の倍数でない）、瞳の 3 倍まで（面を外れる・全反射する光線を含む）。
    // 実光線エイミングの系は 1 系 3〜4 秒かかる（37² では試験全体で 70 秒）。
    // wasm（CI の Node の WASI、1 スレッド）は 13² = 169 本に減らす
    let (px, py) = grid(if cfg!(target_arch = "wasm32") { 13 } else { 25 }, 3.0);
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut stopped = 0;
    for n in &names {
        stopped += check(n, &load(n), &px, &py);
    }
    assert!(stopped > 0, "けられ・失敗の光線を含まない");
}

/// 開口の形（円環・遮蔽・矩形・楕円）とトロイダル面。開口の境界の近くを細かく通す
#[test]
fn apertures_and_toroidal_match_scalar() {
    let (px, py) = grid(73, 1.2);
    let mut s = load("A0");
    let semi = s.surfaces[2].semi.max(1.0);
    s.edit_raw(|p| {
        p.surfaces[2].ap = Aperture::Circular {
            min: 0.2 * semi,
            max: 0.9 * semi,
            dx: 0.05 * semi,
            dy: -0.03 * semi,
            hdx: 0.0,
            hdy: 0.0,
        };
        p.surfaces[3].ap = Aperture::Obsc {
            min: 0.0,
            max: 0.15 * semi,
            dx: 0.0,
            dy: 0.02 * semi,
        };
        p.surfaces[4].ap = Aperture::Rect {
            hx: 0.8 * semi,
            hy: 0.7 * semi,
            dx: 0.01,
            dy: 0.0,
        };
        p.surfaces[5].ap = Aperture::Ellipse {
            hx: 0.85 * semi,
            hy: 0.75 * semi,
            dx: 0.0,
            dy: 0.02,
        };
        Ok(())
    })
    .unwrap();
    let v = check("A0+開口", &s, &px, &py);
    assert!(v > 100, "けられた光線が少ない（{v}）");

    // スパイダー（腕 3 本、偏心）
    let mut s = load("A0");
    let semi = s.surfaces[3].semi;
    s.edit_raw(|p| {
        p.surfaces[3].ap = Aperture::Spider {
            width: 0.2 * semi,
            arms: 3,
            dx: 0.05 * semi,
            dy: -0.02 * semi,
        };
        Ok(())
    })
    .unwrap();
    let v = check("A0+スパイダー", &s, &px, &py);
    assert!(v > 50, "けられた光線が少ない（{v}）");

    let s = load("A0");
    let mut rx = s.into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::Toroidal);
    *d.cx_mut().unwrap() = d.c * 0.7;
    d.set_asph(vec![1e-5, -2e-7]);
    let s = rx.build_raw().unwrap();
    check("A0+トロイダル", &s, &px, &py);

    // Zernike・Grid Sag
    let s = load("A0");
    let mut rx = s.into_prescription();
    let d = &mut rx.surfaces[6];
    d.set_type(SurfType::ZernikeStd);
    *d.zern_mut().unwrap() = Some(Arc::new(ZernSag::new(
        false,
        5.0,
        (1..=37).map(|i| 1e-3 * (i as f64).sin()).collect(),
        true,
    )));
    let s = rx.build_raw().unwrap();
    check("A0+Zernike", &s, &px, &py);
    // 外挿しない（正規化半径の外で Zernike の項を 0 にする光線が混ざる）
    let mut rx = s.into_prescription();
    *rx.surfaces[6].zern_mut().unwrap() = Some(Arc::new(ZernSag::new(
        false,
        2.0,
        (1..=37).map(|i| 1e-3 * (i as f64).cos()).collect(),
        false,
    )));
    let s = rx.build_raw().unwrap();
    check("A0+Zernike（外挿なし）", &s, &px, &py);
    // Fringe の並び・中心のずれ（dx, dy）・基準が平面（c = 0。初期値が 0 から始まる）
    let mut rx = s.into_prescription();
    let d = &mut rx.surfaces[6];
    d.set_type(SurfType::ZernikeFringe);
    d.c = 0.0;
    let mut z = ZernSag::new(
        true,
        4.0,
        (1..=37).map(|i| 2e-3 * (0.7 * i as f64).sin()).collect(),
        true,
    );
    (z.dx, z.dy) = (0.3, -0.2);
    *d.zern_mut().unwrap() = Some(Arc::new(z));
    let s = rx.build_raw().unwrap();
    check("A0+Zernike（Fringe・ずれ・平面）", &s, &px, &py);
    // 係数が大きく、ニュートン法が求まらない光線が混ざる（その面で止まる光線が増える）
    let base = check("A0", &load("A0"), &px, &py);
    let mut rx = s.into_prescription();
    let d = &mut rx.surfaces[6];
    d.set_type(SurfType::ZernikeStd);
    *d.zern_mut().unwrap() = Some(Arc::new(ZernSag::new(
        false,
        3.0,
        (1..=37).map(|i| 0.4 * (i as f64).sin()).collect(),
        true,
    )));
    let s = rx.build_raw().unwrap();
    let v = check("A0+Zernike（求まらない光線）", &s, &px, &py);
    assert!(v > base, "求まらない光線が増えていない（{v} ≤ {base}）");
    let s = load("A0");
    let mut rx = s.into_prescription();
    let d = &mut rx.surfaces[3];
    d.set_type(SurfType::GridSag);
    let (nx, ny) = (13, 11);
    *d.grid_mut().unwrap() = Some(Arc::new(GridSag {
        nx,
        ny,
        dx: 0.9,
        dy: 1.0,
        xdec: 0.1,
        ydec: -0.2,
        z: (0..nx * ny)
            .map(|k| {
                let a = k as f64 * 0.37;
                [1e-3 * a.sin(), 1e-4 * a.cos(), -2e-4 * a.sin(), 1e-5]
            })
            .collect(),
        // 値のない点を混ぜ、そこに掛かる升目で止まる光線を作る（格子の端で止まる数本だけだと、視野の最後の桁でも
        // 数が変わる）
        nodata: (0..nx * ny).map(|k| k % 17 == 5).collect(),
        linear: false,
        cells: Default::default(),
    }));
    let s = rx.build_raw().unwrap();
    let v = check("A0+Grid Sag", &s, &px, &py);
    assert!(v > 100, "値のない升目で止まる光線が少ない（{v}）");

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::TiltSurf);
    d.set_asph(vec![0.04, -0.025]);
    let s = rx.build_raw().unwrap();
    check("A0+Tilted", &s, &px, &py);

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::OddAsph);
    d.set_asph(vec![1e-3, 0.0, 2e-5, 0.0, -3e-8]);
    let s = rx.build_raw().unwrap();
    check("A0+OddAsphere", &s, &px, &py);

    // バイコーニック + XY 多項式: 項だけ・x の断面だけ・両方（x の奇数次を含む）・面の外へ出る光線が混ざるもの
    use lensbench_core::biconic::{XSection, XyPoly};
    let c = load("A0").surfaces[1].c;
    let odd: Vec<f64> = (1..=65).map(|i| 1e-3 * (i as f64).sin()).collect();
    let even = [(2, 0, 2e-3), (0, 1, 1e-3), (2, 3, -1e-3), (0, 6, 5e-4)];
    let odd = Some(Arc::new(XyPoly::new(6.0, odd).unwrap()));
    let even = Some(Arc::new(XyPoly::from_terms(6.0, &even).unwrap()));
    let x = |c, k| Some(XSection { c, k });
    for (name, c, x, xy) in [
        ("項", c, None, odd.clone()),
        ("x の偶数次の項", c, None, even.clone()),
        ("平面 + 項", 0.0, None, odd.clone()),
        ("断面", c, x(-0.6 * c, 0.4), None),
        ("y は平ら", 0.0, x(c, 0.0), None),
        ("断面と項", c, x(1.4 * c, -2.0), odd),
        ("面の外", c, x(0.3, 1.0), even),
    ] {
        let mut rx = load("A0").into_prescription();
        let d = &mut rx.surfaces[1];
        d.set_type(SurfType::BiconicXy);
        d.c = c;
        *d.x_section_mut().unwrap() = x;
        *d.xy_mut().unwrap() = xy;
        let v = check(
            &format!("A0+バイコーニック（{name}）"),
            &rx.build_raw().unwrap(),
            &px,
            &py,
        );
        assert!(
            name != "面の外" || v > base,
            "止まる光線が増えていない（{v} ≤ {base}）"
        );
    }

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::Irregular);
    d.set_asph(vec![0.05, -0.03, 0.01, -0.015, 2e-4, -1e-4, 1.5e-4, 25.0]);
    let s = rx.build_raw().unwrap();
    check("A0+Irregular", &s, &px, &py);

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::Fresnel);
    d.k = -0.5;
    d.set_asph(vec![1e-4, -2e-6, 3e-9]);
    let s = rx.build_raw().unwrap();
    check("A0+Fresnel", &s, &px, &py);

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::Fresnel);
    d.c = 0.22;
    d.k = 0.5;
    d.set_asph(vec![1e-4, -2e-6]);
    let s = rx.build_raw().unwrap();
    let vf = check("A0+Fresnel（法線が求まらない光線）", &s, &px, &py);
    assert!(vf > base, "法線で止まる光線が増えていない（{vf} ≤ {base}）");

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::Fresnel);
    d.k = -0.3;
    d.set_asph(vec![0.0, 1e-6, 0.0, -3e-9]);
    let s = rx.build_raw().unwrap();
    check("A0+Fresnel（係数 0 混在）", &s, &px, &py);

    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::CylFresnel);
    d.set_asph(vec![0.0, 5e-7, 0.0, -1e-9]);
    *d.cylf_mut().unwrap() = Some(Arc::new(lensbench_core::surface::CylFresnel {
        c: 0.015,
        k: -0.4,
        coef: vec![0.0, 1e-6, 0.0, -3e-9],
    }));
    let s = rx.build_raw().unwrap();
    check("A0+CylFresnel", &s, &px, &py);
}

/// 面の誤差（どの種類の面でも、Zernike・格子・両方。値の無い格子の点と、格子の外へ出る光線を含む）
#[test]
fn figure_errors_match_scalar() {
    use lensbench_core::biconic::XyPoly;
    use lensbench_core::diffract::Binary1;
    use lensbench_core::figure::{Data, ErrorGrid, FigureError};
    let (px, py) = grid(if cfg!(target_arch = "wasm32") { 13 } else { 37 }, 1.3);
    let terms = |norm, extrapolate| {
        let a = (1..=20).map(|i| 1e-3 * (i as f64).sin()).collect();
        Some(Arc::new(ZernSag::new(true, norm, a, extrapolate)))
    };
    let map = |hole: bool, linear| {
        let n = 17;
        let at = |k: usize| [(k % n) as f64 - 8.0, (k / n) as f64 - 8.0];
        let mut g = GridSag {
            nx: n,
            ny: n,
            dx: 0.5,
            dy: 0.5,
            xdec: 0.1,
            ydec: -0.2,
            z: (0..n * n)
                .map(|k| {
                    [
                        1e-3 * (at(k)[0] * 0.7 + at(k)[1] * 0.4).sin(),
                        0.0,
                        0.0,
                        0.0,
                    ]
                })
                .collect(),
            nodata: (0..n * n).map(|k| hole && k == 100).collect(),
            linear,
            cells: Default::default(),
        };
        g.fill_derivs();
        Some(ErrorGrid {
            data: Arc::new(g),
            file: String::new(),
        })
    };
    let types = [
        SurfType::Standard,
        SurfType::EvenAsph,
        SurfType::OddAsph,
        SurfType::Toroidal,
        SurfType::ZernikeStd,
        SurfType::GridSag,
        SurfType::TiltSurf,
        SurfType::Irregular,
        SurfType::BiconicXy,
        SurfType::Binary2,
        SurfType::Binary1,
        SurfType::Grating,
    ];
    let mut stopped = 0;
    for typ in types {
        for (what, zern, grid) in [
            ("足す項だけ", None, None),
            ("Zernike", terms(6.0, true), None),
            ("外を使わない Zernike", terms(3.0, false), None),
            ("格子", None, map(false, false)),
            ("穴のある格子", None, map(true, true)),
            ("両方", terms(5.0, true), map(true, false)),
        ] {
            let mut rx = load("A0").into_prescription();
            let d = &mut rx.surfaces[1];
            d.set_type(typ);
            d.set_asph(match typ {
                SurfType::EvenAsph | SurfType::Toroidal | SurfType::Binary1 | SurfType::Binary2 => {
                    vec![1e-5, -2e-6, 1e-8]
                }
                SurfType::OddAsph => vec![1e-3, 0.0, 2e-5],
                SurfType::TiltSurf => vec![0.04, -0.025],
                SurfType::Irregular => vec![0.05, -0.03, 0.01, -0.015, 2e-4, -1e-4, 1.5e-4, 25.0],
                _ => vec![],
            });
            if let Some(z) = d.zern_mut() {
                *z = terms(7.0, true);
            }
            if let Some(b) = d.bin1_mut() {
                let poly = XyPoly::from_terms(8.0, &[(0, 1, 60.0), (2, 1, -25.0)]).unwrap();
                *b = Some(Arc::new(Binary1 { order: 1.0, poly }));
            }
            if let Some(g) = d.grating_mut() {
                (g.lines_per_mm, g.order) = (40.0, -1.0);
            }
            let e = FigureError::new(Data {
                added: (zern.is_none() || grid.is_some())
                    .then(|| terms(5.5, true))
                    .flatten(),
                zern,
                grid,
                size: None,
                scale: 0.8,
                angle: 33.0,
                on: true,
            });
            d.figure_error = Some(Arc::new(e.unwrap()));
            let s = match rx.build_raw() {
                Ok(s) => s,
                Err(e) => panic!("{typ:?} {what}: {e}"),
            };
            stopped += check(&format!("A0+{typ:?}+{what}"), &s, &px, &py);
        }
    }
    assert!(stopped > 0);
}

/// バイコーニックの縁ちょうど（根号が 0 で、面が光線に平行）と縁のすぐ内・外に当たる軸に平行な光線
#[test]
fn rays_at_the_rim_of_a_biconic_match_scalar() {
    use lensbench_core::biconic::{XSection, XyPoly};
    let near = [0.0, 1e-15, 1e-12, 1e-9, 1e-6, 1e-3];
    let px: Vec<f64> = (near.iter())
        .flat_map(|d| {
            [
                0.5 * (1.0 - d),
                0.5 * (1.0 + d),
                -0.5 * (1.0 - d),
                -0.5 * (1.0 + d),
            ]
        })
        .collect();
    let base = load("A0");
    // 入射瞳の直径は 10 mm
    let r = 2.5;
    for xy in [
        None,
        Some(XyPoly::from_terms(6.0, &[(1, 2, 1e-3)]).unwrap()),
    ] {
        for y in [0.0, 0.2] {
            let mut rx = base.clone().into_prescription();
            let d = &mut rx.surfaces[1];
            d.set_type(SurfType::BiconicXy);
            d.c = 0.0;
            *d.x_section_mut().unwrap() = Some(XSection { c: 1.0 / r, k: 0.0 });
            *d.xy_mut().unwrap() = xy.clone().map(Arc::new);
            let py = vec![y; px.len()];
            let stopped = check("バイコーニックの縁", &rx.build_raw().unwrap(), &px, &py);
            assert!(stopped > 0);
        }
    }
}

/// 少ない本数（1 本ずつの方へ回る）と、まとめ追跡の端の組
#[test]
fn small_counts_match_scalar() {
    let s = load("C1");
    for n in [1, 3, 4, 5, 15, 16, 17, 33] {
        let px: Vec<f64> = (0..n).map(|i| -0.9 + 1.8 * i as f64 / n as f64).collect();
        let py: Vec<f64> = (0..n).map(|i| 0.5 - 0.04 * i as f64).collect();
        check(&format!("C1 {n} 本"), &s, &px, &py);
    }
}

/// 絞り面の実座標（Launch::Stop）、開始位置と方向（Launch::Rays）、符号つきの瞳座標の追跡
#[test]
fn launches_match_scalar() {
    use lensbench_core::system::{Launch, ObjSpec};
    let (px, py) = grid(23, 1.3);
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let both = |s: &System, l: &Launch, record: bool, what: &str| {
        let a = with_batch(false, || s.trace_launch(l, s.primary, None, record));
        let b = s.trace_launch(l, s.primary, None, record);
        same(&a, &b, what);
    };
    for n in &names {
        let s = load(n);
        let spec: ObjSpec = {
            let (hx, hy) = s.hxhy(s.fields.len() - 1);
            s.object_spec(hx, hy).unwrap()
        };
        let semi = s.surfaces[s.stop()].semi.max(1.0);
        let x: Vec<f64> = px.iter().map(|v| v * semi).collect();
        let y: Vec<f64> = py.iter().map(|v| v * semi).collect();
        for record in [false, true] {
            both(
                &s,
                &Launch::Stop { spec, x: &x, y: &y },
                record,
                &format!("{n} Stop record {record}"),
            );
            let l = Launch::Pupil {
                spec,
                signed: true,
                px: &px,
                py: &py,
                vig: None,
                hxy: None,
            };
            both(&s, &l, record, &format!("{n} Pupil signed record {record}"));
            // 瞳座標の光線の開始点・方向を少しずらして直接渡す（長さ 0 の方向も含む）
            let t = s.trace_launch(&l, s.primary, None, false);
            let p: Vec<_> = t.p0.iter().map(|p| [p[0] + 0.01, p[1], p[2]]).collect();
            let mut k: Vec<_> =
                t.k0.iter()
                    .map(|k| [k[0] * 2.0, k[1] * 2.0 + 0.01, k[2] * 2.0])
                    .collect();
            k[3] = [0.0; 3];
            both(
                &s,
                &Launch::Rays { p: &p, k: &k },
                record,
                &format!("{n} Rays record {record}"),
            );
        }
    }
}

/// 偏光の追跡: まとめ追跡（幾何をまとめ、電場は光線ごと）が 1 本ずつと同じビット（電場・エラーも）
fn check_pol(name: &str, s: &System, c: &Coatings, px: &[f64], py: &[f64]) -> usize {
    let x = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
    let y = [C64::new(0.3, 0.1), C64::new(0.0, -0.9)];
    let mut compared = 0;
    for fi in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            let f = FieldSel::Index(fi);
            let a = with_batch(false, || {
                s.try_trace_pol(f, px, py, Some(w), PolIn::new(&[x, y], c))
            });
            let b = s.try_trace_pol(f, px, py, Some(w), PolIn::new(&[x, y], c));
            let what = format!("{name} 偏光 視野 {fi} 波長 {w}");
            let (a, b) = match (a, b) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(a), Err(b)) => {
                    assert_eq!(a.to_string(), b.to_string(), "{what}");
                    continue;
                }
                (a, b) => panic!("{what}: {:?} {:?}", a.err(), b.err()),
            };
            same(&a.trace, &b.trace, &what);
            assert_eq!(a.e.len(), b.e.len());
            for (i, (ea, eb)) in a.e.iter().zip(&b.e).enumerate() {
                let bits = |e: &[[C64; 3]]| -> Vec<u64> {
                    e.iter()
                        .flat_map(|v| v.iter().flat_map(|c| [c.re.to_bits(), c.im.to_bits()]))
                        .collect()
                };
                assert_eq!(bits(ea), bits(eb), "{what} 光線 {i}");
            }
            compared += 1;
        }
    }
    compared
}

#[test]
fn pol_matches_scalar() {
    let (px, py) = grid(23, 2.0);
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/refs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut compared = 0;
    for n in &names {
        let s = load(n);
        if let Ok(c) = Coatings::for_system(&s) {
            compared += check_pol(n, &s, &c, &px, &py);
        }
    }
    assert!(compared > 50, "比べた追跡が少ない（{compared}）");

    // 理想膜・吸収・Jones 面（像面）・鏡
    let mut s = load("A0");
    let w = s.primary;
    for j in 1..s.surfaces.len() {
        if s.n(j)[w] != s.index_before(j, w) {
            s.edit_raw(|p| {
                p.surfaces[j].coat = "I.95".into();
                Ok(())
            })
            .unwrap();
        }
    }
    // 最初のガラスに内部透過率（厚さ 10 mm で 0.9）
    let mat = (1..s.surfaces.len())
        .filter_map(|j| s.surfaces[j].mat.glass().map(str::to_string))
        .find(|m| s.glasses.contains_key(m))
        .unwrap();
    let wls = s.wavelengths.clone();
    s.edit_raw(|p| {
        let g = Arc::make_mut(&mut p.glasses).get_mut(&mat).unwrap();
        g.it = wls
            .iter()
            .flat_map(|&wl| [[wl - 0.01, 0.9, 10.0], [wl + 0.01, 0.9, 10.0]])
            .collect();
        Ok(())
    })
    .unwrap();
    let img = s.image();
    s.edit_raw(|p| {
        p.surfaces[img].set_type(SurfType::Jones);
        *p.surfaces[img].jones_mut().unwrap() = [1.0, 0.0, 0.2, 0.1, 0.0, -0.3, 0.0, 1.0];
        Ok(())
    })
    .unwrap();
    let c = Coatings::for_system(&s).unwrap();
    assert!(check_pol("A0+膜・吸収・Jones", &s, &c, &px, &py) > 0);

    // 実測表の範囲（0〜8°）の外: けられた光線は止めず、通る光線は止める（エラーの文も同じ）
    let mut s = load("A0");
    s.edit_raw(|p| {
        p.surfaces[2].coat = "ZEC1".into();
        p.surfaces[2].ap = Aperture::Circular {
            min: 0.0,
            max: 2.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let mut c = Coatings::for_system(&s).unwrap();
    let key = format!("ZEC1|AIR|{}", s.surfaces[2].mat);
    let ang: Vec<f64> = (0..=8).map(|a| a as f64).collect();
    let v = [C64::new(0.9, 0.1), C64::new(0.8, 0.0)];
    c.add_measured(
        &key,
        Measured {
            wavelengths: s.wavelengths.clone(),
            angles_deg: ang.clone(),
            data: vec![vec![v; ang.len()]; s.wavelengths.len()],
        },
    )
    .unwrap();
    let (qx, qy) = grid(9, 0.3);
    check_pol("A0+表（通る）", &s, &c, &qx, &qy);
    check_pol("A0+表（範囲外）", &s, &c, &px, &py);
}

/// 系を 1 億倍にしても、非球面・自由曲面に当たる光線は同じ（交点までの距離が数十 m を超えると、交点の丸めが
/// ニュートン法の判定の固定の下限より大きくなる）
#[test]
fn newton_converges_on_huge_systems() {
    let (px, py) = grid(21, 1.0);
    let k = 1e8;
    // 係数 a の項の次数（長さの n 乗分の 1。n = [傾き, 切片] の i の 1 次式）に合わせて縮める
    let shapes: [(SurfType, Vec<f64>, [i32; 2]); 3] = [
        (SurfType::EvenAsph, vec![0.0, 1e-6], [2, 1]),
        (SurfType::OddAsph, vec![0.0, 0.0, 2e-5], [1, 0]),
        (SurfType::Toroidal, vec![0.0, 1e-6], [2, 1]),
    ];
    for (ty, a, pow) in shapes {
        let make = |k: f64| {
            let mut rx = load("A0").into_prescription();
            rx.aperture.1 *= k;
            for d in &mut rx.surfaces {
                d.c /= k;
                d.t *= k;
                d.semi *= k;
            }
            let d = &mut rx.surfaces[6];
            d.set_type(ty);
            d.set_asph(
                a.iter()
                    .enumerate()
                    .map(|(i, v)| v / k.powi(pow[0] * i as i32 + pow[1]))
                    .collect(),
            );
            rx.build_raw().unwrap()
        };
        let (s1, s2) = (make(1.0), make(k));
        for batch in [false, true] {
            let run = |s: &System| {
                with_batch(batch, || {
                    s.try_trace(
                        FieldSel::Index(s.fields.len() - 1),
                        &px,
                        &py,
                        None,
                        None,
                        false,
                    )
                    .unwrap()
                })
            };
            let ok = |t: &Trace| t.rays.iter().filter(|r| r.status.is_ok()).count();
            let (a, b) = (run(&s1), run(&s2));
            assert!(ok(&a) > 100, "{ty:?} {}", ok(&a));
            assert_eq!(ok(&a), ok(&b), "{ty:?} batch {batch}");
        }
    }
}
