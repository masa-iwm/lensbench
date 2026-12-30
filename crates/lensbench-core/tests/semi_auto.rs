//! 自動の半直径: OpticStudio が保存した .zmx の自動の値（DIAM 値 0）と、光線から求めた値が合う。
//! 基準は tests/refs の系（OpticStudio 2026 R1 が保存、Fast Semi-Diameters はオン）。PC の OpticStudio で
//! 開き直して自動の値が保存のままであることも確かめた。

use crate::common::root;
use lensbench_core::param::{Kind, Param};
use lensbench_core::surface::SurfType;
use lensbench_core::system::{Aiming, ApertureKind, FieldSel, RecSel};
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
    // 回転対称な球面の系は同じ値。自由曲面の系（G・Z）と、像の近くで瞳の途中の光線が外を通る B2 は、瞳の縁しか見ない
    // OpticStudio より大きい面がある（ほとんど 2 % まで。Z2 は像面で、焦点の近くの収差の広がりなので 29 %）。小さくはならない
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
            let d = b.semi - a.semi;
            // OpticStudio より大きい面と、その割合（実測の切り上げ）。ほかは同じ値
            let more = a.semi
                * match (name.as_str(), j) {
                    ("G0" | "G1" | "G2", 8 | 9) => 0.001,
                    ("G3", 2 | 3) => 0.02,
                    ("Z0" | "Z4", 8 | 9) => 0.007,
                    ("Z2", 2 | 3) => 0.3,
                    ("B2", 8 | 9) => 0.01,
                    _ => 0.0,
                };
            let tol = tol * (1.0 + a.semi.abs());
            assert!(
                d >= -tol && d <= more + tol,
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

/// 径と曲率を自分で決めた小さい系。面は（曲率半径（0 は平面）、間隔、屈折率（1 は空気））で、面 1 が絞り
fn small(epd: f64, fields: &[f64], surfs: &[(f64, f64, f64)]) -> System {
    let join = |v: Vec<String>| v.join(" ");
    let mut t = format!(
        "MODE SEQ\nUNIT MM X W X CM MR CPMM LU\nENPD {epd} 0\nFTYP 0 0 {n} 1 0 0 0\nXFLN {x}\nYFLN {y}\nWAVM 1 0.5876 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n",
        n = fields.len(),
        x = join(fields.iter().map(|_| "0".into()).collect()),
        y = join(fields.iter().map(f64::to_string).collect()),
    );
    for (j, &(r, d, n)) in surfs.iter().chain(&[(0.0, 0.0, 1.0)]).enumerate() {
        let c = if r == 0.0 { 0.0 } else { 1.0 / r };
        t += &format!("SURF {}\n", j + 1);
        t += if j == 0 { "  STOP\n" } else { "" };
        t += &format!("  TYPE STANDARD\n  CURV {c:e}\n  DISZ {d}\n  DIAM 0 0 0 0 1 \"\"\n");
        if n != 1.0 {
            t += &format!("  GLAS ___BLANK 1 0 {n} 0 0 0 0 0 0 0\n");
        }
    }
    let glass = lensbench_core::glass::catalog_dirs(&[root().join("tests/glass")]);
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &glass,
        None,
    )
    .unwrap()
}

/// 子午面を 2 n + 1 本で追い、像面まで届いて、止まる光線から瞳座標で margin より離れた光線の、面ごとの高さの最大
fn fan(s: &System, n: i32, margin: f64) -> Vec<f64> {
    let py: Vec<f64> = (-n..=n).map(|k| f64::from(k) / f64::from(n)).collect();
    let px = vec![0.0; py.len()];
    let mut h = vec![0.0f64; s.surfaces.len()];
    for i in 0..s.fields.len() {
        let t = s
            .try_trace(FieldSel::Index(i), &px, &py, None, None, RecSel::All)
            .unwrap();
        // 止まる光線の並び（py の昇順）
        let stopped: Vec<f64> = (py.iter().zip(&t.rays))
            .filter(|(_, r)| !r.status.is_ok())
            .map(|(p, _)| *p)
            .collect();
        let keep: Vec<bool> = (py.iter().zip(&t.rays))
            .map(|(p, r)| {
                let k = stopped.partition_point(|b| b < p);
                let near = stopped[k.saturating_sub(1)..].iter().take(2);
                r.status.is_ok() && near.fold(9.0f64, |d, b| d.min((b - p).abs())) > margin
            })
            .collect();
        for r in &t.rec {
            for (q, _) in r.xyz.iter().zip(&keep).filter(|(_, k)| **k) {
                h[r.surf] = h[r.surf].max(q[0].hypot(q[1]));
            }
        }
    }
    h
}

#[test]
fn covers_the_rays_that_reach_the_image() {
    // 瞳の途中の光線が外を通る系（面 5。OpticStudio 26.1 の自動は縁の 2 本だけを見て 0.98876）
    let caustic = small(
        20.0,
        &[0.0, 3.0],
        &[
            (0.0, 2.0, 1.0),
            (15.0, 8.0, 1.6),
            (0.0, 12.0, 1.0),
            (0.0, 4.0, 1.0),
            (0.0, 4.0, 1.0),
        ],
    );
    assert!(
        caustic.surfaces[5].semi > 1.79,
        "{}",
        caustic.surfaces[5].semi
    );
    // 縁の光線が面 2 に当たらない系・面 3 で全反射する系・外の視野が面 2 に当たらない系。前は、縁の光線が
    // 止まった所より後の面が 0 になり、前の面は止まった光線の高さになった
    let miss = small(
        12.0,
        &[0.0, 5.0],
        &[
            (0.0, 2.0, 1.0),
            (5.0, 3.0, 1.5),
            (-30.0, 10.0, 1.0),
            (0.0, 5.0, 1.0),
        ],
    );
    let tir = small(
        12.0,
        &[0.0, 5.0],
        &[
            (0.0, 2.0, 1.0),
            (0.0, 6.0, 1.6),
            (-8.0, 10.0, 1.0),
            (0.0, 5.0, 1.0),
        ],
    );
    let field = small(
        4.0,
        &[0.0, 45.0],
        &[
            (0.0, 20.0, 1.0),
            (10.0, 3.0, 1.5),
            (-30.0, 10.0, 1.0),
            (0.0, 5.0, 1.0),
        ],
    );
    for (name, s) in [
        ("caustic", &caustic),
        ("miss", &miss),
        ("tir", &tir),
        ("field", &field),
    ] {
        // 止まる光線の隣（瞳座標 0.05 以内）は数えない。すぐ隣の光線は大きく曲がり、tir の像面では 14.9 mm まで届く。
        // 境は 0.011 の刻みで探すので、その分だけ幅を持たせて比べる
        let (lo, hi) = (fan(s, 2000, 0.062), fan(s, 20000, 0.038));
        for j in 1..s.surfaces.len() {
            let v = s.surfaces[j].semi;
            assert!(
                v >= lo[j] * 0.99 && v <= hi[j] * (1.0 + 1e-6),
                "{name} 面 {j}: {v}、光線 {} {}",
                lo[j],
                hi[j]
            );
        }
    }
    // 像面まで届く光線が 1 本も無ければ、届いた所までの高さ
    let none = small(
        4.0,
        &[45.0],
        &[(0.0, 20.0, 1.0), (10.0, 3.0, 1.5), (-30.0, 10.0, 1.0)],
    );
    assert!((none.surfaces[1].semi - 2.0).abs() < 1e-9);
}

/// 回転対称な Odd Asphere の面があっても、球面だけの系と同じ細かさで光線を見る（回帰。瞳の全面の 64 本では半径方向が
/// 4 本しか無く、瞳の途中の光線が一番外を通る面が小さくなった）
#[test]
fn odd_aspheres_are_sampled_as_finely_as_spheres() {
    let surfs = [
        (0.0, 2.0, 1.0),
        (15.0, 8.0, 1.6),
        (0.0, 12.0, 1.0),
        (0.0, 4.0, 1.0),
        (0.0, 4.0, 1.0),
    ];
    let sphere = small(20.0, &[0.0, 3.0], &surfs);
    let mut odd = sphere.clone();
    let ty = lensbench_core::edit::SurfValue::Text("ODDASPHE".into());
    odd.set_surface_fields(2, &[("type".into(), ty)]).unwrap();
    for (j, (a, b)) in sphere.surfaces.iter().zip(&odd.surfaces).enumerate() {
        assert!(
            (a.semi - b.semi).abs() < 1e-9,
            "面 {j}: {} {}",
            a.semi,
            b.semi
        );
    }
}

#[test]
fn covers_the_whole_pupil() {
    // 円筒・トロイダル面は x と y で曲がり方が違い、視野の向き（軸上は +y）の光線だけでは足りない。
    // ケラレ係数のある斜めの視野は、視野の向きの縁の光線が一番外を通る
    let gauss = |n: &str| {
        let opt = LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        let p = root().join(format!("tests/gauss_x/{n}.zmx"));
        (n.to_string(), zmx::load_with(&p, &opt).unwrap())
    };
    let mut oblique = small(
        10.0,
        &[0.0],
        &[(0.0, 5.0, 1.0), (40.0, 4.0, 1.5), (-40.0, 38.0, 1.0)],
    );
    oblique
        .edit(|p| {
            let f = &mut p.fields[0];
            (f.x, f.y, f.vcx, f.vcy) = (12.0, 16.0, 0.05, 0.05);
            Ok(())
        })
        .unwrap();
    let mut systems: Vec<_> = ["tor_mirror", "tor_singlet", "crossed_cyl", "cyl_rot90"]
        .map(gauss)
        .into();
    systems.push(("oblique".into(), oblique));
    // 絞りから離れた面では、縁の斜めの光線が子午面の光線より外を通る（像面で 7.7 %）
    let rim = small(
        18.0,
        &[30.0],
        &[(0.0, 2.0, 1.0), (-30.0, 12.0, 1.7), (-15.0, 20.0, 1.0)],
    );
    systems.push(("rim".into(), rim));
    for (name, s) in &systems {
        let mut h = vec![0.0f64; s.surfaces.len()];
        for i in 0..s.fields.len() {
            // 視野の向きから 5° おき、半径方向 20 本
            let f = &s.fields[i];
            let a0 = f.x.atan2(f.y);
            let (px, py): (Vec<f64>, Vec<f64>) = (0..72 * 20)
                .map(|k| {
                    let (a, r) = (
                        a0 + f64::from(k / 20 * 5).to_radians(),
                        f64::from(k % 20 + 1) / 20.0,
                    );
                    (r * a.sin(), r * a.cos())
                })
                .unzip();
            let t = s
                .try_trace(FieldSel::Index(i), &px, &py, None, None, RecSel::All)
                .unwrap();
            assert!(t.rays.iter().all(|r| r.status.is_ok()), "{name}");
            for r in &t.rec {
                for q in &r.xyz {
                    h[r.surf] = h[r.surf].max(q[0].hypot(q[1]));
                }
            }
        }
        for (j, &h) in h.iter().enumerate().skip(1) {
            let v = s.surfaces[j].semi;
            assert!(
                !s.surfaces[j].semi_auto || v >= h * (1.0 - 1e-3),
                "{name} 面 {j}: {v}、光線 {h}"
            );
        }
    }
}

/// 同じ値の視野がいくつもあり、解けない光線のある実光線エイミングの系を読んでも止まらない（回帰）。視野ごとの並列の
/// 仕事が、並列の終わりを待つ間に同じ視野の別の仕事を拾い、自分が作っている途中の細かい格子の表を自分で待った
#[test]
fn repeated_fields_do_not_wait_for_themselves() {
    let mut s = load("A0", false);
    s.edit(|p| {
        p.aiming = Aiming::Real;
        p.aperture = (ApertureKind::Epd, 14.0);
        let mut f = p.fields[0];
        (f.x, f.y) = (0.0, 40.0);
        // 回転対称とみなさず、多くの向きの光線を追わせる
        f.vcx = 1e-3;
        p.fields = vec![f; 8];
        Ok(())
    })
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        lensbench_core::par::with_threads(Some(4), || {
            for _ in 0..40 {
                // 表を作り直す（値の変更はしまい場所を捨てる）
                s.edit(|p| {
                    p.fields[0].y = 40.0;
                    Ok(())
                })
                .unwrap();
                s.ray_heights();
            }
        });
        tx.send(()).unwrap();
    });
    rx.recv_timeout(std::time::Duration::from_secs(120))
        .expect("ray_heights waits for itself");
}
