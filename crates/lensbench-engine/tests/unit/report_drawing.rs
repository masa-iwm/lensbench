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
        .find(|d| d.sheets[0].contains("EVENASPH"))
        .expect("an asphere sheet");
    assert!(
        d.sheets[0].contains("A4") && d.sheets[0].contains(">1e-6<"),
        "coefficients"
    );
    assert!(d.sheets[0].contains("BFS R"), "best-fit sphere");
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
    assert!(v[0].sheets[0].contains("R 23.6 CX") && v[0].sheets[0].contains("N-SK16"));
    assert!(
        !v[0].sheets[0].contains(" ± "),
        "no tolerance fields without a spec"
    );
    let o = DrawingOptions {
        tolerance: Some(json!({ "preset": "precision" })),
        ..Default::default()
    };
    let (v, _) = drawings(&s, &[], &o).unwrap();
    // 精密の組: 曲率半径 ±0.1%、中心厚 ±0.05 mm、くさび 1′
    assert!(v[0].sheets[0].contains("R 23.6 CX ± 0.0236"), "radius");
    assert!(v[0].sheets[0].contains("3.5 ± 0.05"), "thickness");
    assert!(
        v[0].sheets[0].contains("4/ 1′"),
        "wedge on the back surface"
    );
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
    assert!(!v.is_empty() && v.iter().all(|d| !d.sheets[0].contains("NaN")));
}

// ---- 図面に書いた数字だけから面を組み直す

/// 図面の数字: R の欄（左右）と、面ごとの式の値（名前 → 値）
struct Read {
    r: [f64; 2],
    terms: [std::collections::HashMap<String, f64>; 2],
}

/// 半径の字（R 23.6 CX など。front は左の面）
fn read_radius(t: &str, front: bool) -> f64 {
    let w: Vec<&str> = t.split([' ', ',']).collect();
    if w[1] == "∞" {
        return f64::INFINITY;
    }
    let r: f64 = w[1].parse().unwrap();
    if (w[2] == "CX") == front {
        r
    } else {
        -r
    }
}

fn read_sheets(d: &Drawing) -> Read {
    let texts: Vec<String> = d
        .sheets
        .iter()
        .flat_map(|s| s.split("</text>"))
        .filter_map(|s| s.rsplit_once('>').map(|x| x.1.to_string()))
        .collect();
    let head = texts.iter().position(|t| t == "Right surface").unwrap();
    let r = [
        read_radius(&texts[head + 1], true),
        read_radius(&texts[head + 3], false),
    ];
    let mut terms: [std::collections::HashMap<String, f64>; 2] = Default::default();
    let mut at = None;
    for w in texts.windows(2) {
        if w[0].starts_with("Aspheric surface ") || w[0].starts_with("Surface shape ") {
            at = Some(w[0].contains("face 2 ") as usize | w[0].contains("shape 2 ") as usize);
        } else if w[0] == "Element" {
            at = None;
        }
        let v = if w[1] == "∞" {
            Ok(f64::INFINITY)
        } else {
            w[1].parse()
        };
        // 名前は英字かギリシャ文字で始まる（矢高の表の数字の並びを読まない）
        if let (Some(i), Ok(v), true) = (at, v, w[0].starts_with(char::is_alphabetic)) {
            terms[i].insert(w[0].clone(), v);
        }
    }
    Read { r, terms }
}

/// 規格化しない Zernike の動径の多項式
fn radial(n: i32, m: i32, r: f64) -> f64 {
    let f = |k: i32| (1..=k).map(f64::from).product::<f64>();
    (0..=(n - m) / 2)
        .map(|k| {
            (-1f64).powi(k) * f(n - k) / (f(k) * f((n + m) / 2 - k) * f((n - m) / 2 - k))
                * r.powi(n - 2 * k)
        })
        .sum()
}

/// 図面の i 番目の面の (x, y) の矢高を、図面に書いた式と値だけから求める（kind は面の種類）
fn sag_from_sheet(q: &Read, i: usize, kind: &str, x: f64, y: f64) -> f64 {
    let t = &q.terms[i];
    if t.is_empty() {
        let c = 1.0 / q.r[i];
        let h2 = x * x + y * y;
        return c * h2 / (1.0 + (1.0 - c * c * h2).sqrt());
    }
    let g = |k: &str| t.get(k).copied().unwrap_or(0.0);
    let c = |k: &str| t.get(k).map_or(0.0, |r| 1.0 / r);
    let conic = |c: f64, k: f64, h2: f64| c * h2 / (1.0 + (1.0 - (1.0 + k) * c * c * h2).sqrt());
    let poly = |name: &str, u: f64, step: usize| -> f64 {
        (1..=30)
            .map(|n| g(&format!("{name}{}", n * step)) * u.powi((n * step) as i32))
            .sum()
    };
    let h = x.hypot(y);
    let base = conic(c("R"), g("k"), h * h) + poly("A", h, 2);
    match kind {
        "even" => base,
        "odd" => base + poly("B", h, 1),
        "toroid" => {
            let zy = conic(c("R_y"), g("k"), y * y) + poly("A", y, 2);
            let r = g("R_x") - zy;
            zy + x * x / (r * (1.0 + (1.0 - x * x / (r * r)).sqrt()))
        }
        "cylinder" => conic(c("R_y"), g("k"), y * y) + poly("A", y, 2),
        "biconic" => {
            let (cx, cy) = (c("R_x"), c("R_y"));
            let root =
                1.0 - (1.0 + g("k_x")) * cx * cx * x * x - (1.0 + g("k_y")) * cy * cy * y * y;
            let mut z = (cx * x * x + cy * y * y) / (1.0 + root.sqrt());
            for (name, a) in t {
                let Some((p, q)) = name.strip_prefix('C').and_then(|n| n.split_once(',')) else {
                    continue;
                };
                let n = g("N");
                z += a * (x / n).powi(p.parse().unwrap()) * (y / n).powi(q.parse().unwrap());
            }
            z
        }
        "zernike" | "fringe" => {
            let (u, v) = ((x - g("x0")) / g("N"), (y - g("y0")) / g("N"));
            let (rho, phi) = (u.hypot(v), v.atan2(u));
            let mut z = base;
            for (name, a) in t {
                // 矢高の表の見出し z(0, h) も後ろに数が続く
                let Some((_, nm)) = name
                    .strip_prefix('C')
                    .and_then(|n| n.strip_suffix(')')?.split_once('('))
                else {
                    continue;
                };
                let (n, m) = nm.split_once(", ").unwrap();
                let (n, m): (i32, i32) = (n.parse().unwrap(), m.parse().unwrap());
                let mf = m.abs() as f64;
                let ang = if m < 0 {
                    (mf * phi).sin()
                } else {
                    (mf * phi).cos()
                };
                let norm = match (kind, m) {
                    ("fringe", _) => 1.0,
                    (_, 0) => f64::from(n + 1).sqrt(),
                    _ => f64::from(2 * n + 2).sqrt(),
                };
                z += a * norm * radial(n, m.abs(), rho) * ang;
            }
            z
        }
        "tilted" => g("T_x") * x + g("T_y") * y,
        "irregular" => {
            // P = d + Rot_x(α) Rot_y(β) Q、Q_z = f(Q_x, Q_y) を z の二分法で
            let (sa, ca) = g("α [°]").to_radians().sin_cos();
            let (sb, cb) = g("β [°]").to_radians().sin_cos();
            let (st, ct) = g("θ [°]").to_radians().sin_cos();
            let f = |z: f64| {
                let (px, py) = (x - g("x0"), y - g("y0"));
                let (y1, z1) = (ca * py + sa * z, -sa * py + ca * z);
                let (qx, qz) = (cb * px - sb * z1, sb * px + cb * z1);
                let rho = qx.hypot(y1) / g("N");
                let v = (y1 * ct - qx * st) / g("N");
                let s = conic(c("R"), g("k"), qx * qx + y1 * y1)
                    + g("Zs") * rho.powi(4)
                    + g("Za") * v * v
                    + g("Zc") * rho * rho * v;
                qz - s
            };
            let (mut lo, mut hi) = (-5.0, 5.0);
            for _ in 0..100 {
                let m = 0.5 * (lo + hi);
                if f(m) > 0.0 {
                    hi = m;
                } else {
                    lo = m;
                }
            }
            0.5 * (lo + hi)
        }
        _ => unreachable!("{kind}"),
    }
}

/// A0 の 1 枚目の玉の前か後ろの面を差し替えた系
fn with_surface(j: usize, f: impl Fn(&mut lensbench_core::surface::Surface)) -> System {
    let mut s = a0();
    s.edit(|p| {
        f(&mut p.surfaces[j]);
        Ok(())
    })
    .unwrap();
    s
}

/// 図面に書いた数字だけから面を組み直すと、元の矢高になる（面の種類ごと、前の面と後ろの面）
#[test]
fn the_sheet_alone_gives_the_surface_back() {
    use lensbench_core::biconic::{XSection, XyPoly};
    use lensbench_core::freeform::ZernSag;
    use lensbench_core::surface::Form;
    use std::sync::Arc;
    let zern = |fringe: bool, coef: Vec<f64>| {
        let mut z = ZernSag::new(fringe, 9.5, coef, true);
        (z.dx, z.dy) = (0.3, -0.2);
        Some(Arc::new(z))
    };
    let many = |n: usize| (0..n).map(|i| 1e-3 / (i + 1) as f64).collect::<Vec<_>>();
    let a = || vec![1e-3, -2e-6, 3.123456789e-9, 0.0, -4e-14];
    let xy = XyPoly::from_terms(8.0, &[(1, 0, 0.01), (2, 1, -0.02), (0, 4, 0.003)]).unwrap();
    let cases: Vec<(&str, f64, f64, Form)> = vec![
        ("even", 0.04, -1.0, Form::Standard),
        ("even", -0.03, 0.8, Form::Standard),
        ("even", 0.02, 0.0, Form::EvenAsph { asph: a() }),
        ("even", 0.0, 0.0, Form::EvenAsph { asph: a() }),
        (
            "odd",
            0.02,
            -0.5,
            Form::OddAsph {
                asph: vec![1e-3, 2e-4, -1e-5],
            },
        ),
        (
            "toroid",
            0.025,
            -0.6,
            Form::Toroidal {
                cx: 0.0125,
                asph: a(),
            },
        ),
        (
            "toroid",
            0.025,
            0.0,
            Form::Toroidal {
                cx: 0.0,
                asph: vec![],
            },
        ),
        (
            "cylinder",
            0.025,
            -0.6,
            Form::CylFresnel {
                asph: a(),
                cylf: Some(Arc::new(lensbench_core::surface::CylFresnel {
                    c: 0.01,
                    k: 0.0,
                    coef: vec![1e-5],
                })),
            },
        ),
        (
            "biconic",
            0.03,
            -0.4,
            Form::BiconicXy {
                x: Some(XSection { c: -0.01, k: 0.7 }),
                xy: Some(Arc::new(xy.clone())),
            },
        ),
        (
            "biconic",
            0.03,
            -0.4,
            Form::BiconicXy {
                x: None,
                xy: Some(Arc::new(xy)),
            },
        ),
        (
            "zernike",
            0.02,
            -0.5,
            Form::ZernikeStd {
                asph: a(),
                zern: zern(false, many(120)),
            },
        ),
        (
            "fringe",
            0.02,
            0.0,
            Form::ZernikeFringe {
                asph: vec![],
                zern: zern(true, many(37)),
            },
        ),
        ("tilted", 0.0, 0.0, Form::TiltSurf { tan: [0.01, -0.02] }),
        (
            "irregular",
            0.03,
            -0.5,
            Form::Irregular {
                p: [0.2, -0.3, 1.5, -2.0, 0.01, -0.02, 0.03, 25.0],
            },
        ),
    ];
    for (kind, c, k, form) in &cases {
        for (i, j) in [1usize, 2].into_iter().enumerate() {
            // back: 光が −z へ進む玉（ミラーの後、厚さが負）。図面は y 軸のまわりに 180° 回した向き
            for back in [false, true] {
                let mut s = with_surface(j, |d| {
                    (d.c, d.k, d.form) = (*c, *k, form.clone());
                });
                if back {
                    s.edit_raw(|p| {
                        p.surfaces[1].t = -p.surfaces[1].t;
                        Ok(())
                    })
                    .unwrap();
                }
                let sg = if back { -1.0 } else { 1.0 };
                let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
                assert!(notes.is_empty(), "{kind} {j}: {notes:?}");
                let q = read_sheets(&v[0]);
                assert!(!q.terms[i].is_empty(), "{kind} {j}: no shape data");
                // R の欄は土台の半径
                let r = q.r[i];
                assert!(
                    (1.0 / r - sg * c).abs() <= 1e-6 * c.abs(),
                    "{kind} {j}: R {r}, c {c}"
                );
                for n in 1..3 {
                    let kind = if n == j { kind } else { "sphere" };
                    for (x, y) in [(0.0, 7.0), (7.0, 0.0), (-4.0, 5.5), (3.0, -6.0)] {
                        let want =
                            sg * lensbench_core::freeform::sag_xy(&s.surfaces[n], sg * x, y).0;
                        let got = sag_from_sheet(&q, n - 1, kind, x, y);
                        assert!(
                        (got - want).abs() < 1e-6,
                        "{kind} surface {n} ({x}, {y}), back {back}: {got} from the sheet, {want} in the system"
                    );
                    }
                }
            }
        }
    }
}

/// 形を書ききれない面は注意が出て、図面にもそう書く。入らない係数は続きの紙に出る
#[test]
fn shapes_beyond_the_sheet_are_told() {
    use lensbench_core::freeform::ZernSag;
    use lensbench_core::surface::Form;
    use std::sync::Arc;
    let g = lensbench_core::freeform::GridSag {
        nx: 3,
        ny: 3,
        dx: 20.0,
        dy: 20.0,
        xdec: 0.0,
        ydec: 0.0,
        z: vec![[1e-3, 0.0, 0.0, 0.0]; 9],
        nodata: vec![false; 9],
        linear: true,
        cells: Default::default(),
    };
    let s = with_surface(1, |d| {
        d.form = Form::GridSag {
            asph: vec![],
            grid: Some(Arc::new(g.clone())),
            grid_file: String::new(),
            zern: None,
        };
    });
    let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("surface 1 (GRID_SAG)"), "{notes:?}");
    assert!(v[0].sheets[0].contains("give the whole shape"));

    let z = ZernSag::new(false, 10.0, vec![1e-6; 231], true);
    let s = with_surface(2, |d| {
        d.form = Form::ZernikeStd {
            asph: vec![],
            zern: Some(Arc::new(z.clone())),
        };
    });
    let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((v.len(), v[0].sheets.len()), (3, 4));
    assert!(v[0].sheets[0].contains("(1/4)") && v[0].sheets[3].contains("C231 (20, "));
    assert_eq!(drawings_html("t", &v).matches("<section").count(), 6);
    let dir = std::env::temp_dir().join(format!("lb-drawing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let w = write_drawings(&dir.join("d.svg"), "t", &v[..1]).unwrap();
    assert_eq!(w.len(), 4);
    assert!(w[1].to_string_lossy().ends_with("-sheet2.svg"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 楕円面のクリア半径が形の縁を超えても、図面は R と k を書いて注意を出す
#[test]
fn a_conic_shorter_than_the_clear_radius_still_gets_a_sheet() {
    let s = with_surface(1, |d| {
        (d.k, d.semi_auto, d.semi) = (3.0, false, 0.8 / d.c.abs());
    });
    let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    assert!(
        notes.iter().any(|n| n.contains("no sag table")),
        "{notes:?}"
    );
    assert_eq!(read_sheets(&v[0]).terms[0]["k"], 3.0);
}

/// 同じ玉なら、ミラーの後（厚さが負）でもそのまま置いたときと同じ図面になる（凸・凹、中心厚、断面図、式の値）
#[test]
fn a_lens_after_a_mirror_has_the_same_sheet() {
    use lensbench_core::biconic::{XSection, XyPoly};
    use lensbench_core::surface::Form;
    use std::sync::Arc;
    let xy = |a: f64, b: f64| {
        let p = XyPoly::from_terms(8.0, &[(1, 0, a), (0, 3, b)]).unwrap();
        Some(Arc::new(p))
    };
    // 前向きの形と、同じ玉を z・x の逆を向いた座標で書いた形（後ろの面は球面）
    let cases = [
        (Form::Standard, Form::Standard),
        (
            Form::OddAsph {
                asph: vec![0.0, 1e-4, 2e-5],
            },
            Form::OddAsph {
                asph: vec![0.0, -1e-4, -2e-5],
            },
        ),
        (
            Form::Toroidal {
                cx: 0.01,
                asph: vec![],
            },
            Form::Toroidal {
                cx: -0.01,
                asph: vec![],
            },
        ),
        (
            Form::BiconicXy {
                x: Some(XSection { c: 0.01, k: 0.5 }),
                xy: xy(0.01, 0.02),
            },
            Form::BiconicXy {
                x: Some(XSection { c: -0.01, k: 0.5 }),
                xy: xy(0.01, -0.02),
            },
        ),
        (
            Form::TiltSurf { tan: [0.01, 0.02] },
            Form::TiltSurf { tan: [0.01, -0.02] },
        ),
    ];
    for (fwd, back) in cases {
        let put = |sg: f64, f: &Form| {
            let mut s = a0();
            s.edit_raw(|p| {
                (p.surfaces[1].c, p.surfaces[1].k) = (sg * 0.02, -1.0);
                p.surfaces[1].form = f.clone();
                p.surfaces[1].t = sg * 5.0;
                p.surfaces[2].c = sg * -0.01;
                Ok(())
            })
            .unwrap();
            let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
            assert!(notes.is_empty(), "{notes:?}");
            v[0].sheets.clone()
        };
        let a = put(1.0, &fwd);
        assert!(a[0].contains("R 100 CX") && a[0].contains(">5</text>"));
        assert_eq!(a, put(-1.0, &back), "{fwd:?}");
    }
}

/// 面の間に傾きのあるガラスと、ミラー面の後のガラスは、誤った図面を書かずに断る
#[test]
fn a_wedge_is_refused() {
    use lensbench_core::surface::{After, Tilt};
    let tilt = Tilt {
        d: [0.0, 0.0, 5.0, 0.0, 0.0],
        order: 0,
    };
    for f in [
        |p: &mut lensbench_core::Prescription, t: Tilt| p.surfaces[1].after = After::Tilt(t),
        |p: &mut lensbench_core::Prescription, t: Tilt| p.surfaces[2].before = Some(t),
    ] {
        let mut s = a0();
        s.edit_raw(|p| {
            f(p, tilt);
            Ok(())
        })
        .unwrap();
        let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
        assert_eq!((v.len(), notes.len()), (2, 1), "{notes:?}");
        assert!(notes[0].contains("not drawn (surfaces 1–2)"), "{notes:?}");
    }
}

fn figure_error() -> std::sync::Arc<lensbench_core::figure::FigureError> {
    use lensbench_core::figure::{Data, FigureError};
    let z =
        lensbench_core::freeform::ZernSag::new(true, 10.0, vec![0.0, 0.0, 0.0, 0.01, 0.02], true);
    let e = FigureError::new(Data {
        zern: Some(z.into()),
        added: None,
        grid: None,
        size: None,
        scale: 1.0,
        angle: 0.0,
        on: true,
    });
    e.unwrap().into()
}

/// 面の誤差は図面に入らない: 誤差の無い系と同じ紙に、注記が 1 つ付く
#[test]
fn figure_errors_stay_off_the_sheets() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = lensbench_formats::zmx::load_with(&root.join("tests/projects/P0/template.zmx"), &opt)
        .unwrap();
    let mut rx = s.clone().into_prescription();
    let last = rx.surfaces.len() - 1;
    for d in rx.surfaces[1..last]
        .iter_mut()
        .filter(|d| d.takes_figure_error())
    {
        d.figure_error = Some(figure_error());
    }
    let e = rx.build_raw().unwrap();
    let (a, na) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
    let (b, nb) = drawings(&e, &[], &DrawingOptions::default()).unwrap();
    assert!(!a.is_empty() && na.is_empty());
    assert_eq!(nb.len(), 1, "{nb:?}");
    assert!(nb[0].contains("without the figure error"));
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a.sheets, b.sheets, "{}", a.name);
    }
    assert_eq!(a.len(), b.len());
    // 処方の縁の厚さも設計の形で
    let edges = |s: &System| -> Vec<String> {
        let all = lensbench_analysis::Analyses::builtin();
        let out = all
            .get("prescription")
            .unwrap()
            .run_typed(&lensbench_analysis::Cx::new(s), &json!({}))
            .unwrap();
        let p = out
            .get::<lensbench_analysis::defs::PrescriptionOut>()
            .unwrap();
        p.surfaces.iter().map(|x| format!("{:?}", x.edge)).collect()
    };
    assert_eq!(edges(&s), edges(&e));
}

/// 回折の面の位相を図面に書く。同じ位相の Binary 1 と Binary 2 は同じ値になり、溝の無い面は書かない
#[test]
fn phases_of_diffractive_surfaces_are_written() {
    use lensbench_core::biconic::XyPoly;
    use lensbench_core::diffract::{Binary1, Grating};
    use lensbench_core::surface::{Binary2, SurfType};
    let sheet = |set: &dyn Fn(&mut lensbench_core::surface::Surface)| {
        let mut s = a0();
        s.edit(|p| {
            set(&mut p.surfaces[1]);
            Ok(())
        })
        .unwrap();
        let (v, notes) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        // 面の誤差があっても、位相の式と値はそのまま（自動の半直径は実光線で決まるので、誤差の無いときの値に固定）
        s.edit(|p| {
            p.surfaces.iter_mut().for_each(|d| d.semi_auto = false);
            p.surfaces[1].figure_error = Some(figure_error());
            Ok(())
        })
        .unwrap();
        let (e, _) = drawings(&s, &[], &DrawingOptions::default()).unwrap();
        assert_eq!(v[0].sheets, e[0].sheets);
        v[0].sheets.concat()
    };
    let has = |t: &str, want: &[&str]| {
        for w in want {
            assert!(t.contains(&format!(">{w}<")), "{w}");
        }
    };
    let grating = |lines: f64| {
        sheet(&|d| {
            d.set_type(SurfType::Grating);
            *d.grating_mut().unwrap() = Grating {
                lines_per_mm: lines,
                order: -1.0,
            };
        })
    };
    let t = grating(20.5);
    has(&t, &["Φ = 2π M T y [rad]", "T [1/mm]", "20.5", "M", "-1"]);
    assert!(t.contains("DGRATING") && t.contains("see the shape"));
    assert!(!grating(0.0).contains("DGRATING"));
    let t = sheet(&|d| {
        d.set_type(SurfType::Binary1);
        let poly = XyPoly::from_terms(9.0, &[(0, 1, 31.0), (2, 0, -40.0)]).unwrap();
        *d.bin1_mut().unwrap() = Some(Binary1 { order: 2.0, poly }.into());
    });
    has(&t, &["N", "9", "P0,1", "31", "P2,0", "-40"]);
    assert!(t.contains("BINARY_1") && t.contains("ASPH"));
    let t = sheet(&|d| {
        d.set_type(SurfType::Binary2);
        let coef = vec![-40.0];
        *d.bin2_mut().unwrap() = Some(
            Binary2 {
                order: 2.0,
                norm: 9.0,
                coef,
            }
            .into(),
        );
    });
    has(&t, &["N", "9", "P1", "-40"]);
}
