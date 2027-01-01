//! 系をまたぐ POP（pop_sys）: 近軸ガウスビーム（ABCD の q）との一致、パワーの保存、折り返し鏡

use lensbench_analysis::gauss::{gauss, Beam as GBeam};
use lensbench_analysis::pop_sys::{pop_system, EndPlane, PopSysOpts, StartBeam};
use lensbench_core::System;
use lensbench_formats::zmx;

fn sys(text: &str) -> System {
    let raw = zmx::parse_text(text).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.6328 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

fn gauss_at_image(s: &System, w0: f64) -> f64 {
    let g = gauss(
        s,
        &GBeam {
            wave: 0,
            waist: w0,
            surf1_to_waist: 0.0,
            m2: 1.0,
        },
    )
    .unwrap();
    g.rows.last().unwrap().size
}

fn run(s: &System, w0: f64, n: usize) -> lensbench_analysis::pop_sys::PopSys {
    pop_system(
        s,
        &StartBeam::Gauss {
            waist: (w0, w0),
            waist_z: (0.0, 0.0),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            start: 1,
            end: s.image(),
            n,
            ..Default::default()
        },
    )
    .unwrap()
}

/// 視野を指定せずに、鏡の後の面から始めたビーム: 180° 回して正の間隔で続けた系と、負の間隔で続けた系が同じ
#[test]
fn a_beam_started_after_a_turn_follows_the_light() {
    let flat = "  TYPE STANDARD\n  CURV 0.0\n";
    let head =
        format!("{HEAD}SURF 1\n  STOP\n{flat}  DISZ 10\nSURF 2\n{flat}  GLAS MIRROR 0 0 1.5 40\n");
    let lens = |n: usize, s: f64| {
        format!(
            "SURF {n}\n  TYPE STANDARD\n  CURV {}\n  GLAS ___BLANK 1 0 1.5 60\n  DISZ {}\n\
             SURF {}\n  TYPE STANDARD\n  CURV {}\n  DISZ {}\nSURF {}\n{flat}  DISZ 0\n",
            0.05 * s,
            5.0 * s,
            n + 1,
            -0.05 * s,
            15.0 * s,
            n + 2
        )
    };
    let folded = sys(&format!("{head}  DISZ -10\n{}", lens(3, -1.0)));
    let turn = "SURF 3\n  TYPE COORDBRK\n  CURV 0\n  PARM 3 180\n  DISZ 10\n";
    let turned = sys(&format!("{head}  DISZ 0\n{turn}{}", lens(4, 1.0)));
    let width = |s: &System, start: usize| {
        let w = StartBeam::Gauss {
            waist: (0.5, 0.5),
            waist_z: (0.0, 0.0),
            decenter: (0.0, 0.0),
        };
        let o = PopSysOpts {
            start,
            end: s.image(),
            n: 256,
            ..Default::default()
        };
        pop_system(s, &w, &o).unwrap().beam.rms_width()
    };
    let (a, b) = (width(&folded, 3), width(&turned, 4));
    assert!((a - b).abs() < 1e-9 * a, "{a} {b}");
}

#[test]
fn paraxial_lens_matches_the_q_law() {
    for d in [30.0, 50.0, 80.0] {
        let s = sys(&format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 20\n\
             SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ {d}\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ));
        let r = run(&s, 0.3, 256);
        let want = gauss_at_image(&s, 0.3);
        let got = r.beam.rms_width();
        eprintln!(
            "d {d}: pop {got} gauss {want} power {} warn {:?}",
            r.beam.power(),
            r.warnings
        );
        assert!((got / want - 1.0).abs() < 0.01, "d {d}: {got} vs {want}");
        assert!(
            (r.beam.power() - 1.0).abs() < 1e-3,
            "power {}",
            r.beam.power()
        );
    }
}

/// 偏心したガウスビームは、ウエストの位置によらず軸に平行に進む（波面の中心もビームと一緒にずれる）
#[test]
fn decentered_beam_goes_straight_wherever_the_waist_is() {
    let s = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let at = |waist_z: (f64, f64), decenter: (f64, f64)| {
        let sb = StartBeam::Gauss {
            waist: (0.1, 0.12),
            waist_z,
            decenter,
        };
        let o = PopSysOpts {
            start: 1,
            end: s.image(),
            n: 512,
            // 広がった先の裾まで入る窓
            half: Some((4.0, 4.0)),
            ..Default::default()
        };
        pop_system(&s, &sb, &o).unwrap().beam
    };
    let d = (1.0, -0.4);
    // 集光・発散・x と y で違うウエスト（非点収差）
    for wz in [(0.0, 0.0), (100.0, 100.0), (-100.0, -100.0), (150.0, 40.0)] {
        let (b, b0) = (at(wz, d), at(wz, (0.0, 0.0)));
        let c = b.centroid();
        assert!(
            (c.0 - d.0).abs() < 1e-3 && (c.1 - d.1).abs() < 1e-3,
            "{wz:?} {c:?} power {}",
            b.power()
        );
        let (w, w0) = (b.rms_width(), b0.rms_width());
        assert!((w / w0 - 1.0).abs() < 5e-3, "{wz:?} {w} {w0}");
    }
}

#[test]
fn slow_singlet_matches_the_paraxial_beam() {
    for d in [60.0, 96.0, 140.0] {
        let s = sys(&format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n\
             SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ {d}\n\
             SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ));
        let r = run(&s, 1.0, 256);
        let want = gauss_at_image(&s, 1.0);
        let got = r.beam.rms_width();
        eprintln!(
            "d {d}: pop {got} gauss {want} power {} warn {:?}",
            r.beam.power(),
            r.warnings
        );
        for st in &r.steps {
            eprintln!("  {st:?}");
        }
        assert!((got / want - 1.0).abs() < 0.02, "d {d}: {got} vs {want}");
        assert!(
            (r.beam.power() - 1.0).abs() < 2e-3,
            "power {}",
            r.beam.power()
        );
    }
}

/// 照度の実効の面積 (∫I)²/∫I²
fn eff_area(b: &lensbench_analysis::pop::Beam) -> f64 {
    let i = b.irradiance();
    let s1: f64 = i.iter().sum::<f64>() * b.dx * b.dy;
    let s2: f64 = i.iter().map(|v| v * v).sum::<f64>() * b.dx * b.dy;
    s1 * s1 / s2
}

/// 面 1 のウエスト w0 から距離 a の薄いレンズ（焦点距離 f）を経て距離 d 先のビームの半径
fn q_law(w0: f64, a: f64, f: f64, d: f64) -> f64 {
    use rustfft::num_complex::Complex64;
    let lam = 0.6328e-3;
    let q = Complex64::new(a, std::f64::consts::PI * w0 * w0 / lam);
    let q = 1.0 / (1.0 / q - 1.0 / f) + d;
    let iq = 1.0 / q;
    (-lam / (std::f64::consts::PI * iq.im)).sqrt()
}

/// 45° の折り返し鏡（座標ブレークで挟む）は、折り返さない系と同じ場
#[test]
fn fold_mirror_matches_the_unfolded_system() {
    let flat = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
         SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ 70\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let fold = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
         SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ 30\n\
         SURF 3\n  TYPE COORDBRK\n  PARM 3 45\n  DISZ 0\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n  GLAS MIRROR 0 0\n\
         SURF 5\n  TYPE COORDBRK\n  PARM 3 45\n  DISZ -40\n\
         SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let opts = |s: &System| PopSysOpts {
        start: 1,
        end: s.image(),
        n: 128,
        ..Default::default()
    };
    let sb = StartBeam::Gauss {
        waist: (0.4, 0.25),
        waist_z: (0.0, 0.0),
        decenter: (0.1, 0.05),
    };
    let a = pop_system(&flat, &sb, &opts(&flat)).unwrap();
    let b = pop_system(&fold, &sb, &opts(&fold)).unwrap();
    let (ca, cb) = (a.beam.centroid(), b.beam.centroid());
    eprintln!(
        "flat {:?} {} {}  fold {:?} {} {}",
        ca,
        a.beam.rms_width(),
        a.beam.peak(),
        cb,
        b.beam.rms_width(),
        b.beam.peak()
    );
    assert!((a.beam.rms_width() / b.beam.rms_width() - 1.0).abs() < 2e-3);
    // 実効の面積 (∫I)²/∫I²（ガウスなら π w_x w_y。格子の点と頂点のずれによらない）
    let (ea, eb) = (eff_area(&a.beam), eff_area(&b.beam));
    let (wx, wy) = (q_law(0.4, 10.0, 50.0, 70.0), q_law(0.25, 10.0, 50.0, 70.0));
    let want = std::f64::consts::PI * wx * wy;
    eprintln!("eff area flat {ea} fold {eb} want {want}");
    assert!((ea / want - 1.0).abs() < 5e-3 && (eb / ea - 1.0).abs() < 2e-3);
    assert!(
        (ca.0 - cb.0).abs() < 1e-4 && (ca.1 - cb.1).abs() < 1e-4,
        "{ca:?} {cb:?}"
    );
}

/// ずらしたビームの重心は近軸の光線のとおりに動く
#[test]
fn decentered_beam_follows_the_paraxial_ray() {
    let s = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
         SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ 30\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let r = pop_system(
        &s,
        &StartBeam::Gauss {
            waist: (0.3, 0.3),
            waist_z: (0.0, 0.0),
            decenter: (0.5, -0.2),
        },
        &PopSysOpts {
            start: 1,
            end: 3,
            n: 128,
            ..Default::default()
        },
    )
    .unwrap();
    let c = r.beam.centroid();
    let m = 1.0 - 30.0 / 50.0;
    assert!(
        (c.0 - 0.5 * m).abs() < 1e-3 && (c.1 + 0.2 * m).abs() < 1e-3,
        "{c:?}"
    );
}

/// OpticStudio の POP（tests/pop_refs/A0/pop.json: Top Hat 半径 5.5 を面 1 から像面 8 まで、2048 標本）と比べる
#[test]
fn a0_top_hat_matches_opticstudio() {
    use crate::common::root;
    let dir = root().join("tests/pop_refs/A0");
    let Ok(txt) = std::fs::read_to_string(dir.join("pop.json")) else {
        return;
    };
    let r: serde_json::Value = serde_json::from_str(&txt).unwrap();
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&dir.join("system.zmx"), &opt).unwrap();
    let n: usize = std::env::var("LB_POP_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);
    let half: f64 = std::env::var("LB_POP_HALF")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7.0);
    let t = std::time::Instant::now();
    let p = pop_system(
        &s,
        &StartBeam::TopHat {
            half: (5.5, 5.5),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            start: 1,
            end: 8,
            wave: 1,
            n,
            half: Some((half, half)),
            thin: std::env::var("LB_POP_THIN").is_ok(),
            ..Default::default()
        },
    )
    .unwrap();
    let e = &r["ends"][0];
    eprintln!("n {n} half {half}: {:.1}s", t.elapsed().as_secs_f64());
    for st in &p.steps {
        eprintln!("  {} d {:.3} {:?} P {:.5} lost {:.4} w {:.4} pk {:.4e} ph {:.3} dx {:.3e} ks {:.2} fe {:.3}", st.surface, st.distance, st.method, st.power, st.lost, st.rms_width, st.peak, st.phase_step, st.dx, st.kernel_step, st.fresnel_error);
    }
    let b = &p.beam;
    let num = |v: &serde_json::Value| v.as_f64().unwrap();
    let (os_p, lb_p) = (num(&e["power"]), b.power());
    // 照度を全パワーで割って、中心を通る x・y の断面を比べる（lensbench は双線形で OS の点へ）
    let at = |x: f64, y: f64| -> f64 {
        let fi = (x - b.x0) / b.dx + (b.nx as f64 - 1.0) / 2.0;
        let fj = (y - b.y0) / b.dy + (b.ny as f64 - 1.0) / 2.0;
        if fi < 0.0 || fj < 0.0 || fi >= (b.nx - 1) as f64 || fj >= (b.ny - 1) as f64 {
            return 0.0;
        }
        let (i0, j0) = (fi as usize, fj as usize);
        let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
        let g = |i: usize, j: usize| b.u[j * b.nx + i].norm_sqr();
        g(i0, j0) * (1.0 - tx) * (1.0 - ty)
            + g(i0 + 1, j0) * tx * (1.0 - ty)
            + g(i0, j0 + 1) * (1.0 - tx) * ty
            + g(i0 + 1, j0 + 1) * tx * ty
    };
    let (nx, ny) = (
        e["nx"].as_u64().unwrap() as usize,
        e["ny"].as_u64().unwrap() as usize,
    );
    let (mx, my, dx, dy) = (
        num(&e["min_x"]),
        num(&e["min_y"]),
        num(&e["dx"]),
        num(&e["dy"]),
    );
    let mut worst: f64 = 0.0;
    for (axis, line) in [(0, &e["x_line"]), (1, &e["y_line"])] {
        let os: Vec<f64> = line
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() / os_p)
            .collect();
        let m = os.iter().cloned().fold(0.0, f64::max);
        for (k, v) in os.iter().enumerate() {
            if *v < 1e-3 * m {
                continue;
            }
            let (x, y) = if axis == 0 {
                (mx + k as f64 * dx, my + (ny / 2) as f64 * dy)
            } else {
                (mx + (nx / 2) as f64 * dx, my + k as f64 * dy)
            };
            worst = worst.max((at(x, y) / lb_p - v).abs() / m);
        }
    }
    eprintln!(
        "lb: power {lb_p} peak/W {} | os: power {os_p} peak/W {} | worst section diff {worst}",
        b.peak() / lb_p,
        num(&e["peak"]) / os_p
    );
    // 透過は OS より 4% 少ない（絞りの縁）、断面の差は最大の 1 割以下
    assert!((lb_p / os_p - 1.0).abs() < 0.05, "power {lb_p} vs {os_p}");
    assert!(worst < 0.12, "section {worst}");
}

/// OS の照合の 1 件（tests/pop_beam_refs/<name>.json）を pop_system で計算して、終わりの面ごとに
/// (面, lb のパワー, OS のパワー, lb の peak/W, OS の peak/W, 断面の差の最大/peak, lb の重心, OS の重心) を返す
#[allow(clippy::type_complexity)]
fn os_case(
    name: &str,
    n: usize,
    end_plane: lensbench_analysis::pop_sys::EndPlane,
) -> Option<
    Vec<(
        usize,
        f64,
        f64,
        f64,
        f64,
        f64,
        (f64, f64),
        (f64, f64),
        (f64, f64),
        (f64, f64),
    )>,
> {
    use crate::common::root;
    use lensbench_core::FieldSel;
    let dir = root().join("tests/pop_beam_refs");
    let txt = std::fs::read_to_string(dir.join(format!("{name}.json"))).ok()?;
    let r: serde_json::Value = serde_json::from_str(&txt).unwrap();
    let c = &r["case"];
    let num = |v: &serde_json::Value| v.as_f64().unwrap();
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&dir.join(c["system"].as_str().unwrap()), &opt).unwrap();
    let pr: Vec<f64> = c["params"].as_array().unwrap().iter().map(num).collect();
    let sb = if num(&c["beam"]) == 0.0 {
        StartBeam::Gauss {
            waist: (pr[0], pr[1]),
            waist_z: (0.0, 0.0),
            decenter: (pr[2], pr[3]),
        }
    } else {
        StartBeam::TopHat {
            half: (pr[0], pr[1]),
            decenter: (pr[2], pr[3]),
        }
    };
    let half = 0.5 * num(&c["width"]);
    let mut out = vec![];
    for e in r["ends"].as_array().unwrap() {
        let end = e["end"].as_u64().unwrap() as usize;
        let p = pop_system(
            &s,
            &sb,
            &PopSysOpts {
                start: num(&c["start"]) as usize,
                end,
                wave: num(&c["wave"]) as usize - 1,
                field: Some(FieldSel::Index(num(&c["field"]) as usize - 1)),
                n,
                half: Some((half, half)),
                end_plane,
                thin: std::env::var("LB_POP_THIN").is_ok(),
                ..Default::default()
            },
        )
        .unwrap();
        let b = &p.beam;
        let (os_p, lb_p) = (num(&e["power"]), b.power());
        let at = |x: f64, y: f64| -> f64 {
            let fi = (x - b.x0) / b.dx + (b.nx as f64 - 1.0) / 2.0;
            let fj = (y - b.y0) / b.dy + (b.ny as f64 - 1.0) / 2.0;
            if fi < 0.0 || fj < 0.0 || fi >= (b.nx - 1) as f64 || fj >= (b.ny - 1) as f64 {
                return 0.0;
            }
            let (i0, j0) = (fi as usize, fj as usize);
            let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
            let g = |i: usize, j: usize| b.u[j * b.nx + i].norm_sqr();
            g(i0, j0) * (1.0 - tx) * (1.0 - ty)
                + g(i0 + 1, j0) * tx * (1.0 - ty)
                + g(i0, j0 + 1) * (1.0 - tx) * ty
                + g(i0 + 1, j0 + 1) * tx * ty
        };
        let (nx, ny) = (
            e["nx"].as_u64().unwrap() as usize,
            e["ny"].as_u64().unwrap() as usize,
        );
        let (mx, my, dx, dy) = (
            num(&e["min_x"]),
            num(&e["min_y"]),
            num(&e["dx"]),
            num(&e["dy"]),
        );
        let mut worst: f64 = 0.0;
        let mut rms = (0.0, 0.0);
        let mut oc = [(0.0, 0.0); 2];
        for (axis, line) in [(0, &e["x_line"]), (1, &e["y_line"])] {
            let os: Vec<f64> = line
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap() / os_p)
                .collect();
            let m = os.iter().cloned().fold(0.0, f64::max);
            for (k, v) in os.iter().enumerate() {
                let (x, y) = if axis == 0 {
                    (mx + k as f64 * dx, my + (ny / 2) as f64 * dy)
                } else {
                    (mx + (nx / 2) as f64 * dx, my + k as f64 * dy)
                };
                let q = if axis == 0 { x } else { y };
                oc[axis].0 += v * q;
                oc[axis].1 += v;
                if *v < 1e-3 * m {
                    continue;
                }
                let dd = (at(x, y) / lb_p - v) / m;
                worst = worst.max(dd.abs());
                rms.0 += dd * dd;
                rms.1 += 1.0;
                if std::env::var("LB_POP_PROFILE").is_ok()
                    && axis == 0
                    && k >= nx / 2
                    && (k - nx / 2) % 16 == 0
                {
                    eprint!("{x:.3}:{:.4}/{:.4} ", at(x, y) / lb_p, v);
                }
            }
        }
        if std::env::var("LB_POP_PROFILE").is_ok() {
            eprintln!();
        }
        eprintln!("  s{end} rms section diff {:.4}", (rms.0 / rms.1).sqrt());
        // lb の断面の重心（OS と同じ中心の行・列）
        let mut lc = [(0.0, 0.0); 2];
        for k in 0..nx {
            let x = mx + k as f64 * dx;
            let v = at(x, my + (ny / 2) as f64 * dy);
            lc[0].0 += v * x;
            lc[0].1 += v;
        }
        for k in 0..ny {
            let y = my + k as f64 * dy;
            let v = at(mx + (nx / 2) as f64 * dx, y);
            lc[1].0 += v * y;
            lc[1].1 += v;
        }
        let st = b.stats();
        out.push((
            end,
            lb_p,
            os_p,
            b.peak() / lb_p,
            num(&e["peak"]) / os_p,
            worst,
            (lc[0].0 / lc[0].1, lc[1].0 / lc[1].1),
            (oc[0].0 / oc[0].1, oc[1].0 / oc[1].1),
            (st.x.d4s / 2.0, st.y.d4s / 2.0),
            (
                mx + (nx as f64 - 1.0) / 2.0 * dx,
                my + (ny as f64 - 1.0) / 2.0 * dy,
            ),
        ));
    }
    Some(out)
}

/// OpticStudio の POP（tests/pop_beam_refs）との照合: 折り返し鏡・軸上・偏心・視野・途中の面。
/// 曲がった面では OS が面を薄い位相板として扱うので（矢高の分の光線のずれが入らない）、Top Hat の途中の面は緩く比べる
#[test]
fn pop_beam_matches_opticstudio() {
    use lensbench_analysis::pop_sys::EndPlane;
    let n: usize = std::env::var("LB_POP_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);
    let all = "fold_gauss,a0_gauss,a0_gauss_decenter,a0_tophat_mid,a0_gauss_field2".to_string();
    let names = std::env::var("LB_POP_CASES").unwrap_or(all);
    for name in names.split(',') {
        let Some(rows) = os_case(name, n, EndPlane::Normal) else {
            return;
        };
        for r in rows {
            let (end, lp, op, lpk, opk, worst, lc, oc) = (r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7);
            eprintln!(
                "{name} s{end}: power {lp:.5}/{op:.5} peak/W {lpk:.4e}/{opk:.4e} section {worst:.4} centroid ({:.4},{:.4})/({:.4},{:.4}) d4s/2 ({:.5},{:.5})",
                lc.0, lc.1, oc.0, oc.1, r.8 .0, r.8 .1
            );
            // 視野 14° の像面は OS の格子が狭く裾が切れている（縁/最大 ≈ 0.009）ので比べない
            if name == "a0_gauss_field2" && end == 8 {
                continue;
            }
            let (pt, st, ct) = match name {
                "a0_tophat_mid" => (0.03, 1.0, 1e-3),
                "a0_gauss_decenter" => (0.005, 0.03, 3e-4),
                "a0_gauss" => (0.005, 0.03, 1e-4),
                // OS の重心は y に 0.004 mm（標本の 1/4）ずれる（主光線の位置の求め方の差の見込み）
                "a0_gauss_field2" => (0.002, 0.01, 6e-3),
                _ => (0.002, 0.01, 1e-3),
            };
            assert!(
                (lp / op - 1.0).abs() < pt,
                "{name} s{end}: power {lp} vs {op}"
            );
            assert!(worst < st, "{name} s{end}: section {worst}");
            assert!(
                (lc.0 - oc.0).abs() < ct && (lc.1 - oc.1).abs() < ct,
                "{name} s{end}: centroid {lc:?} vs {oc:?}"
            );
            if name != "a0_tophat_mid" {
                assert!(
                    (lpk / opk - 1.0).abs() < 0.05,
                    "{name} s{end}: peak {lpk} vs {opk}"
                );
            }
        }
    }
}

/// 実光線どおりの面（デフォルト）では、一様な Top Hat の絞りでの透過が実光線の幾何（絞りの縁を通る光線の
/// 始めの高さの 2 乗の比）と合う
#[test]
fn top_hat_transmission_matches_real_rays() {
    use crate::common::root;
    let dir = root().join("tests/pop_refs/A0");
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let Ok(s) = zmx::load_with(&dir.join("system.zmx"), &opt) else {
        return;
    };
    let clap = 4.1474599813074455;
    let (mut lo, mut hi) = (0.0, 5.5);
    for _ in 0..60 {
        let h = 0.5 * (lo + hi);
        let r = s
            .trace_from(1, 5, &[[0.0, h, -1.0]], &[[0.0, 0.0, 1.0]], 1)
            .unwrap()[0];
        if r.xyz[1] < clap {
            lo = h
        } else {
            hi = h
        }
    }
    let geo = (lo / 5.5f64).powi(2);
    let p = pop_system(
        &s,
        &StartBeam::TopHat {
            half: (5.5, 5.5),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            start: 1,
            end: 5,
            wave: 1,
            n: 512,
            half: Some((7.0, 7.0)),
            ..Default::default()
        },
    )
    .unwrap();
    let t = p.beam.power();
    eprintln!("geometric {geo} pop {t}");
    assert!((t / geo - 1.0).abs() < 0.005, "{t} vs {geo}");
}

/// POP のファイバ結合を OpticStudio の Fiber Coupling（tests/pop_beam_refs2、Receiver Efficiency）と比べる
#[test]
fn pop_fiber_coupling_matches_opticstudio() {
    use crate::common::root;
    use lensbench_analysis::pop_stats::FiberMode;
    use lensbench_core::FieldSel;
    let dir = root().join("tests/pop_beam_refs2");
    let n: usize = std::env::var("LB_POP_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);
    for name in [
        "a0_fiber_matched",
        "a0_fiber_offset",
        "a0_fiber_small",
        "fold_fiber",
    ] {
        let Ok(txt) = std::fs::read_to_string(dir.join(format!("{name}.json"))) else {
            return;
        };
        let r: serde_json::Value = serde_json::from_str(&txt).unwrap();
        let c = &r["case"];
        let num = |v: &serde_json::Value| v.as_f64().unwrap();
        let opt = zmx::LoadOptions {
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        let s = zmx::load_with(&dir.join(c["system"].as_str().unwrap()), &opt).unwrap();
        let pr: Vec<f64> = c["params"].as_array().unwrap().iter().map(num).collect();
        let fb: Vec<f64> = c["fiber"].as_array().unwrap().iter().map(num).collect();
        let e = &r["ends"][0];
        let p = pop_system(
            &s,
            &StartBeam::Gauss {
                waist: (pr[0], pr[1]),
                waist_z: (0.0, 0.0),
                decenter: (pr[2], pr[3]),
            },
            &PopSysOpts {
                start: 1,
                end: e["end"].as_u64().unwrap() as usize,
                wave: num(&c["wave"]) as usize - 1,
                field: Some(FieldSel::Index(num(&c["field"]) as usize - 1)),
                n,
                half: Some((0.5 * num(&c["width"]), 0.5 * num(&c["width"]))),
                ..Default::default()
            },
        )
        .unwrap();
        let f = p.beam.fiber_overlap(&FiberMode {
            waist: (fb[0], fb[1]),
            center: (fb[2], fb[3]),
            tilt: (fb[4], fb[5]),
        });
        // "Fiber Efficiency: System 0.999777, Receiver 0.805839, Coupling 0.805659"
        let line = e["efficiency"][0].as_str().unwrap();
        let rec: f64 = line
            .split("Receiver ")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        eprintln!(
            "{name}: lb receiver {:.5} (phase step {:.2}) | OS {rec}",
            f.receiver, f.phase_step
        );
        assert!(
            (f.receiver - rec).abs() < 0.01,
            "{name}: {} vs {rec}",
            f.receiver
        );
    }
}

/// 全体の場（パイロット込み）の重なり |∫a* o|² / (∫|a|² ∫|o|²)。a を o の格子の点へ双一次で補間する
fn full_overlap(a: &lensbench_analysis::pop::Beam, o: &lensbench_analysis::pop::Beam) -> f64 {
    use lensbench_core::coating::C64;
    let interp = |x: f64, y: f64| -> C64 {
        let fi = (x - a.x0) / a.dx + (a.nx as f64 - 1.0) / 2.0;
        let fj = (y - a.y0) / a.dy + (a.ny as f64 - 1.0) / 2.0;
        if fi < 0.0 || fj < 0.0 || fi >= (a.nx - 1) as f64 || fj >= (a.ny - 1) as f64 {
            return C64::default();
        }
        let (i0, j0) = (fi.floor() as usize, fj.floor() as usize);
        let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
        let g = |i: usize, j: usize| a.u[j * a.nx + i];
        g(i0, j0) * ((1.0 - tx) * (1.0 - ty))
            + g(i0 + 1, j0) * (tx * (1.0 - ty))
            + g(i0, j0 + 1) * ((1.0 - tx) * ty)
            + g(i0 + 1, j0 + 1) * (tx * ty)
    };
    let (mut s, mut pa, mut po) = (C64::default(), 0.0, 0.0);
    for j in 0..o.ny {
        for i in 0..o.nx {
            let (x, y) = (o.x(i), o.y(j));
            let ph = a.pilot_phase(x, y) - o.pilot_phase(x, y);
            let va = interp(x, y) * C64::from_polar(1.0, -ph);
            let vo = o.u[j * o.nx + i];
            s += va.conj() * vo;
            pa += va.norm_sqr();
            po += vo.norm_sqr();
        }
    }
    s.norm_sqr() / (pa * po)
}

/// OpticStudio が保存したビームファイル（tests/pop_beam_refs2/*.ZBF）を読むと、pop-beam で同じ面まで伝えた場と重なる
/// （パイロット込みの全体の場の重なり、鏡の後の fold_zbf も）。書き出した ZBF を読み直すと同じ場
#[test]
fn zbf_matches_opticstudio_and_round_trips() {
    use crate::common::root;
    use lensbench_analysis::zbf::{parse_zbf, read_zbf, zbf_bytes};
    use lensbench_core::FieldSel;
    let dir = root().join("tests/pop_beam_refs2");
    for (name, mirror) in [("fold_zbf", -1.0), ("a0_zbf", 1.0)] {
        let Ok(os) = read_zbf(&dir.join(format!("{name}.ZBF")), mirror) else {
            return;
        };
        let txt = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
        let r: serde_json::Value = serde_json::from_str(&txt).unwrap();
        let c = &r["case"];
        let num = |v: &serde_json::Value| v.as_f64().unwrap();
        let opt = zmx::LoadOptions {
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        let s = zmx::load_with(&dir.join(c["system"].as_str().unwrap()), &opt).unwrap();
        let pr: Vec<f64> = c["params"].as_array().unwrap().iter().map(num).collect();
        let p = pop_system(
            &s,
            &StartBeam::Gauss {
                waist: (pr[0], pr[1]),
                waist_z: (0.0, 0.0),
                decenter: (pr[2], pr[3]),
            },
            &PopSysOpts {
                start: 1,
                end: r["ends"][0]["end"].as_u64().unwrap() as usize,
                wave: num(&c["wave"]) as usize - 1,
                field: Some(FieldSel::Index(0)),
                n: 256,
                half: Some((0.5 * num(&c["width"]), 0.5 * num(&c["width"]))),
                ..Default::default()
            },
        )
        .unwrap();
        let b = p.beam;
        let ov = full_overlap(&b, &os.beam);
        eprintln!("{name}: overlap with OpticStudio {ov:.5}");
        assert!(ov > 0.99, "{name}: {ov}");
        // 書いて読み直す（鏡の後の向きも。格子を主光線の中心に置き直すので、ずれた a0 は端が少し欠ける）
        let back = parse_zbf(&zbf_bytes(&b, mirror, 0.3, 0.9), mirror).unwrap();
        let rt = full_overlap(&b, &back.beam);
        let pw = back.beam.power() / b.power();
        eprintln!("{name}: round trip overlap {rt:.6} power {pw:.6}");
        assert!(rt > 0.9995 && (pw - 1.0).abs() < 2e-3, "{name}: {rt} {pw}");
        assert_eq!((back.receiver, back.system), (0.3, 0.9));
    }
}

/// 間隔・波長が有限でない ZBF は誤り
#[test]
fn a_zbf_with_an_infinite_spacing_is_an_error() {
    use lensbench_analysis::pop::{Beam, Pilot};
    use lensbench_analysis::zbf::{parse_zbf, zbf_bytes};
    use lensbench_core::coating::C64;
    let flat = |_: f64, _: f64| C64::new(1.0, 0.0);
    let (n, size, at) = ((8, 8), (0.1, 0.1), (0.0, 0.0));
    let b = Beam::from_fn(n, size, at, 5.5e-4, 1.0, Pilot::default(), flat);
    let good = zbf_bytes(&b, 1.0, 0.0, 0.0);
    parse_zbf(&good, 1.0).unwrap();
    // dx・dy・波長・屈折率
    for k in [0, 1, 8, 9] {
        let mut b = good.clone();
        b[36 + 8 * k..44 + 8 * k].copy_from_slice(&f64::INFINITY.to_le_bytes());
        assert!(parse_zbf(&b, 1.0).is_err(), "{k}");
    }
}

/// ZBF に書いたガウスビームを初期ビームにすると、同じガウスビームから始めたのと同じ場になる（鏡の後まで）
#[test]
fn zbf_start_beam_matches_the_gauss_start() {
    use crate::common::root;
    use lensbench_analysis::pop::{Beam, Pilot};
    use lensbench_analysis::zbf::{read_zbf, write_zbf};
    use lensbench_core::coating::C64;
    use lensbench_core::vfs;
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join("tests/pop_beam_refs/fold.zmx"), &opt).unwrap();
    let wl = s.wavelengths[s.primary] * 1e-3;
    let (wx, wy, cx, cy) = (0.4, 0.25, 0.1, 0.05);
    let n = 128;
    let h = 2.0 / (n as f64 / 2.0);
    let mut g = Beam::from_fn(
        (n, n),
        (2.0 * h, 2.0 * h),
        (0.0, 0.0),
        wl,
        1.0,
        Pilot::default(),
        |x, y| {
            C64::new(
                (-((x - cx) / wx).powi(2) - ((y - cy) / wy).powi(2)).exp(),
                0.0,
            )
        },
    );
    g.w = 0.5 * (wx + wy);
    // 読み書きは計算のファイルの口を通る（メモリの上の置き場でも読み書きでき、ディスクには書かない）
    let f = std::env::temp_dir().join(format!("lb-zbf-{}.zbf", std::process::id()));
    let fb = vfs::with(std::sync::Arc::new(vfs::MemFs::new()), || {
        write_zbf(&g, &f, 1.0, 0.0, 0.0).unwrap();
        read_zbf(&f, 1.0).unwrap().beam
    });
    assert!(!f.exists());
    let o = PopSysOpts {
        start: 1,
        end: 6,
        n,
        half: Some((h * n as f64, h * n as f64)),
        ..Default::default()
    };
    let a = pop_system(
        &s,
        &StartBeam::Gauss {
            waist: (wx, wy),
            waist_z: (0.0, 0.0),
            decenter: (cx, cy),
        },
        &o,
    )
    .unwrap();
    let b = pop_system(&s, &StartBeam::Beam(fb), &o).unwrap();
    // ZBF の格子は主光線を標本 n/2 に置くので半標本ずれ、補間の分だけ欠ける
    let ov = full_overlap(&a.beam, &b.beam);
    assert!(ov > 0.9995, "{ov}");
}

/// 理想レンズの焦点へ集める。標本が足りている間はウエストが q の式と合い、足りないほど速い集光では、パワーが何倍にも
/// なった場を返さずエラーにする
#[test]
fn too_fast_a_beam_is_refused_instead_of_gaining_power() {
    let s = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 20\n\
         SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ 50\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let go = |w0: f64, n: usize| {
        pop_system(
            &s,
            &StartBeam::Gauss {
                waist: (w0, w0),
                waist_z: (0.0, 0.0),
                decenter: (0.0, 0.0),
            },
            &PopSysOpts {
                start: 1,
                end: s.image(),
                n,
                ..Default::default()
            },
        )
    };
    for (w0, n) in [(5.0, 256), (7.0, 512)] {
        let r = go(w0, n).unwrap();
        let (got, want) = (r.beam.rms_width(), gauss_at_image(&s, w0));
        assert!((got / want - 1.0).abs() < 0.02, "w0 {w0}: {got} vs {want}");
        assert!((r.beam.power() - 1.0).abs() < 0.03, "{}", r.beam.power());
    }
    // 前は 8.7 倍になった場（角度の正弦の座標に移すと標本が足り、標本 2 倍の場と同じになる）
    let (a, b) = (go(8.0, 512).unwrap().beam, go(8.0, 1024).unwrap().beam);
    assert!((b.power() - 1.0).abs() < 1e-4, "{}", b.power());
    assert!((a.power() - 1.0).abs() < 3e-3, "{}", a.power());
    assert!((a.rms_width() / b.rms_width() - 1.0).abs() < 0.01);
    // それでも標本が足りない: 直す前のパワーは 8.9・156 倍と、10 mm の標本 512
    for (w0, n) in [(7.0, 256), (10.0, 256), (10.0, 512)] {
        let e = go(w0, n).unwrap_err().to_string();
        assert!(e.contains("cannot be followed to surface 3"), "{w0}: {e}");
    }
}

/// 機構部品（基準の面 `surface` の座標で、`offset`・`tilt`・穴・長さ・外形の半径）を付けた系
fn with_part(s: &System, surface: usize, part: &str) -> System {
    let mut v: serde_json::Value = serde_json::from_str(part).unwrap();
    v["name"] = "P".into();
    v["surface"] = surface.into();
    let mut s = s.clone();
    s.edit(|p| {
        p.mechanics = vec![serde_json::from_value(v).unwrap()];
        Ok(())
    })
    .unwrap();
    s
}

/// 平らな面だけの系: 面 1 → 40 mm → 面 2 → 60 mm → 像面
fn flats(ap: &str) -> System {
    sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 60\n{ap}\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ))
}

/// 数で決めた半径の外に光が届く面には注意を出す（掛けはしない）。自動の半径・光より大きい半径・同じ面に円の開口があるときは出さない
#[test]
fn power_outside_a_fixed_semi_diameter_is_noted() {
    let notes = |semi: f64, auto: bool, ap: &str| {
        let mut s = flats(ap);
        s.edit(|p| {
            p.surfaces[2].semi = semi;
            p.surfaces[2].semi_auto = auto;
            if ap.is_empty() {
                p.surfaces[2].ap = lensbench_core::surface::Aperture::Floating { semi };
            }
            Ok(())
        })
        .unwrap();
        let r = run(&s, 1.0, 256);
        let hits = r.warnings.iter().filter(|w| w.contains("semi-diameter"));
        (hits.count(), r.beam.power())
    };
    let (n, power) = notes(0.8, false, "");
    assert_eq!(n, 1);
    assert!((power - 1.0).abs() < 1e-3, "{power}");
    assert_eq!(notes(0.8, true, "").0, 0);
    assert_eq!(notes(4.0, false, "").0, 0);
    assert_eq!(notes(0.8, false, "  CLAP 0 0.8 0\n").0, 0);
}

/// 部品の薄い穴は、同じ所の面に書いた円の開口と同じに切る。大きい穴・切らない設定では何も変わらない（途中の平面へ
/// 伝え直さない）
#[test]
fn a_thin_bore_clips_like_a_circular_aperture() {
    let hole = |r: f64| {
        format!(
            r#"{{"offset": [0, 0, 40], "bores": [{{"z0": 0, "z1": 0, "radius": {r}}}], "outer_radius": 15}}"#
        )
    };
    let free = run(&flats(""), 1.0, 256);
    let want = run(&flats("  CLAP 0 0.8 0\n"), 1.0, 256);
    let got = run(&with_part(&flats(""), 1, &hole(0.8)), 1.0, 256);
    // ガウスの半径 1 の光が半径 0.8 の穴を通る割合
    let pass = 1.0 - (-2.0 * 0.8f64.powi(2)).exp();
    assert!((want.beam.power() - pass).abs() < 0.01);
    assert!((got.beam.power() / want.beam.power() - 1.0).abs() < 1e-3);
    assert!((got.beam.peak() / want.beam.peak() - 1.0).abs() < 0.01);
    // 面の間（面 1 から 25 mm）の穴は、そこに開口の面を置いた系と同じ
    let mid = r#"{"offset": [0, 0, 25], "bores": [{"z0": 0, "z1": 0, "radius": 0.8}], "outer_radius": 15}"#;
    let got = run(&with_part(&flats(""), 1, mid), 1.0, 256);
    let want = run(
        &sys(&format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 25\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 15\n  CLAP 0 0.8 0\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 60\n\
             SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        )),
        1.0,
        256,
    );
    assert!((got.beam.power() / want.beam.power() - 1.0).abs() < 1e-3);
    assert!((got.beam.peak() / want.beam.peak() - 1.0).abs() < 0.01);
    let lost: f64 = got.steps.iter().map(|s| 1.0 - s.lost).product();
    assert!((lost - pass).abs() < 0.01, "{lost} {pass}");
    let wide = run(&with_part(&flats(""), 1, &hole(8.0)), 1.0, 256);
    assert_eq!(wide.beam.u, free.beam.u);
    let mut off = with_part(&flats(""), 1, mid);
    off.edit(|p| {
        p.mech_clip = false;
        Ok(())
    })
    .unwrap();
    assert_eq!(run(&off, 1.0, 256).beam.u, free.beam.u);
}

/// 長い筒・ずらした筒・傾けた筒・閉じた壁・光を横切る棒。広い平行光なので、通る割合は光線の追跡に近い
#[test]
fn parts_clip_the_beam_like_the_rays() {
    let tube = r#""bores": [{"z0": 0, "z1": 20, "radius": 1.2}], "length": 20, "outer_radius": 15"#;
    for (part, cut) in [
        (format!(r#"{{"offset": [0, 0, 5], {tube}}}"#), true),
        (format!(r#"{{"offset": [0.5, 0, 5], {tube}}}"#), true),
        // 面 2 をまたぐ筒
        (format!(r#"{{"offset": [0.5, 0.3, 30], {tube}}}"#), true),
        (format!(r#"{{"offset": [0, 0, 5], "tilt": [3, 0, 0], {tube}}}"#), true),
        // 軸を光に直角にした棒
        (
            r#"{"offset": [-20, 0, 50], "tilt": [0, 90, 0], "bores": [], "length": 40, "outer_radius": 0.5}"#.into(),
            true,
        ),
        // 光の外にある部品
        (
            r#"{"offset": [20, 0, 50], "bores": [], "length": 10, "outer_radius": 5}"#.into(),
            false,
        ),
    ] {
        let s = with_part(&flats(""), 1, &part);
        // 半径 1.5 の一様な光
        let o = PopSysOpts {
            start: 1,
            end: 3,
            n: 512,
            ..Default::default()
        };
        let beam = StartBeam::TopHat {
            half: (1.5, 1.5),
            decenter: (0.0, 0.0),
        };
        let got = pop_system(&s, &beam, &o).unwrap().beam.power();
        let (px, py) = lensbench_core::opd::pupil_grid(201);
        let (px, py): (Vec<f64>, Vec<f64>) =
            px.iter().zip(&py).map(|(x, y)| (0.75 * x, 0.75 * y)).unzip();
        let t = s
            .try_trace(
                lensbench_core::system::FieldSel::Index(0),
                &px,
                &py,
                None,
                None,
                false,
            )
            .unwrap();
        let want = t.rays.iter().filter(|r| r.vig == 0).count() as f64 / px.len() as f64;
        assert_eq!(want < 0.99, cut, "{part}");
        assert!((got - want).abs() < 0.02, "{part}: {got} {want}");
    }
    // 光を全部止める板
    let s = with_part(
        &flats(""),
        1,
        r#"{"offset": [0, 0, 50], "bores": [], "length": 4, "outer_radius": 15}"#,
    );
    let e = pop_system(
        &s,
        &StartBeam::Gauss {
            waist: (1.0, 1.0),
            waist_z: (0.0, 0.0),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            end: 3,
            ..Default::default()
        },
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("mechanical part P before surface 3"), "{e}");
}

/// 位相の標本が少し足りないだけの光束は、警告を付けて値を出す。像面のパワーとピークは標本を増やした値と合う。標本が
/// 足りないと、像の手前の格子を収差の裾まで広げないので、パワーは少ない方の格子の範囲で比べる（外の分は注意に出る）
#[test]
fn a_slightly_undersampled_beam_gives_a_result_with_a_warning() {
    use crate::common::root;
    let opts = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join("tests/refs/Z2/system.zmx"), &opts).unwrap();
    let go = |n: usize| {
        let sb = StartBeam::Gauss {
            waist: (4.0, 4.0),
            waist_z: (0.0, 0.0),
            decenter: (0.0, 0.0),
        };
        let o = PopSysOpts {
            start: 1,
            end: s.image(),
            n,
            ..Default::default()
        };
        pop_system(&s, &sb, &o).unwrap()
    };
    let (few, many) = (go(128), go(512));
    let said = |r: &lensbench_analysis::pop_sys::PopSys| {
        r.warnings
            .iter()
            .any(|w| w.contains("check with a larger n"))
    };
    assert!(said(&few) && !said(&many), "{:?}", few.warnings);
    assert!(few.warnings.iter().any(|w| w.contains("outside the grid")));
    // 標本を増やした格子は、裾まで入る
    assert!(many.beam.power() > 0.98, "{}", many.beam.power());
    let (f, m) = (&few.beam, &many.beam);
    let (hx, hy) = (0.5 * f.nx as f64 * f.dx, 0.5 * f.ny as f64 * f.dy);
    let mut within = 0.0;
    for j in (0..m.ny).filter(|&j| (m.y(j) - f.y0).abs() < hy) {
        for i in (0..m.nx).filter(|&i| (m.x(i) - f.x0).abs() < hx) {
            within += m.u[j * m.nx + i].norm_sqr() * m.dx * m.dy;
        }
    }
    for (a, b) in [
        (few.beam.power(), within),
        (few.beam.peak(), many.beam.peak()),
    ] {
        assert!((a / b - 1.0).abs() < 0.02, "{a} vs {b}");
    }
}

/// 収差のある光束を焦点へ伝えるとき、残りの位相の傾きで広がる裾も出力の格子に入る（標本を増やしても外へ出る光が増えない）
#[test]
fn the_grid_at_the_focus_holds_the_aberrated_tail() {
    use crate::common::root;
    let opts = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opts).unwrap();
    let sb = StartBeam::TopHat {
        half: (5.5, 5.5),
        decenter: (0.0, 0.0),
    };
    for n in [512, 1024] {
        let o = PopSysOpts {
            start: 1,
            end: 8,
            n,
            ..Default::default()
        };
        let r = pop_system(&s, &sb, &o).unwrap();
        let [.., a, b] = &r.steps[..] else { panic!() };
        // 面 8 の前の伝搬で外へ出た割合（直す前は 512 で 5.3%、1024 で 16.8%）
        let out = 1.0 - b.power / a.power;
        assert!(out < 0.03, "n {n}: {out}");
        assert!(!r.warnings.iter().any(|w| w.contains("outside the grid")));
    }
}

/// 焦点の近くの面で、面ごとのパワーが増えず、照度が跳ねない（光線の向きが標本ごとにばらばらな暗い裾でも）。直す前は、
/// A0 のガウスの最大が 3.8e4（2048 標本では 8.3e3）、Z2 の Top Hat が 3.6e5（視野なしでは 497）
#[test]
fn surfaces_near_the_focus_do_not_make_the_irradiance_jump() {
    use crate::common::root;
    let opts = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let gauss = StartBeam::Gauss {
        waist: (2.5, 2.5),
        waist_z: (0.0, 0.0),
        decenter: (0.0, 0.0),
    };
    let top_hat = StartBeam::TopHat {
        half: (9.0, 9.0),
        decenter: (0.0, 0.0),
    };
    for (name, sb, n, want, tol) in [
        ("A0", gauss, 512, 8.3e3, 0.12),
        ("Z2", top_hat, 1024, 497.0, 0.03),
    ] {
        let path = root().join(format!("tests/refs/{name}/system.zmx"));
        let s = zmx::load_with(&path, &opts).unwrap();
        let o = PopSysOpts {
            start: 1,
            end: s.image(),
            field: Some(lensbench_core::FieldSel::Index(1)),
            wave: 1,
            n,
            ..Default::default()
        };
        let r = pop_system(&s, &sb, &o).unwrap();
        for w in r.steps.windows(2) {
            assert!(w[1].power < 1.005 * w[0].power, "{name}: {w:?}");
        }
        let got = r.beam.peak();
        assert!((got / want - 1.0).abs() < tol, "{name}: {got} vs {want}");
    }
}

/// 焦点の近くの傾いた平面の上の照度は、光に垂直な平面の cos 倍（焦点の上・0.1 mm・0.5 mm 手前。直す前は 0.5 mm 手前で
/// パワーが 2.1 倍、最大の照度が 1000 倍を超えた）
#[test]
fn a_tilted_plane_near_the_focus_sees_the_cosine() {
    for z in [50.0, 49.9, 49.5] {
        let s = |tilt: f64| {
            sys(&format!(
                "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
                 SURF 2\n  TYPE PARAXIAL\n  PARM 1 50\n  PARM 2 0\n  DISZ {z}\n\
                 SURF 3\n  TYPE COORDBRK\n  PARM 3 {tilt}\n  DISZ 0\n\
                 SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
            ))
        };
        let go = |tilt: f64, top_hat: bool| {
            let s = s(tilt);
            let sb = if top_hat {
                StartBeam::TopHat {
                    half: (4.0, 4.0),
                    decenter: (0.0, 0.0),
                }
            } else {
                StartBeam::Gauss {
                    waist: (4.0, 4.0),
                    waist_z: (0.0, 0.0),
                    decenter: (0.0, 0.0),
                }
            };
            let o = PopSysOpts {
                start: 1,
                end: s.image(),
                n: 512,
                end_plane: EndPlane::Tangent,
                ..Default::default()
            };
            pop_system(&s, &sb, &o).unwrap().beam
        };
        for top_hat in [true, false] {
            let (a, b) = (go(0.0, top_hat), go(60.0, top_hat));
            let (p, i) = (b.power() / a.power(), b.peak() / a.peak());
            assert!((p - 1.0).abs() < 5e-3, "{z} {top_hat}: power {p}");
            assert!((i / 0.5 - 1.0).abs() < 0.03, "{z} {top_hat}: peak {i}");
        }
    }
}

/// 速い集光（NA 0.14、焦点 6 mm）を焦点へ伝える: 標本が多くて Rayleigh-Sommerfeld の積分を使わないときも、パワーが減らず、
/// 積分（標本 128）と同じ場になる。中心から外れたビーム（斜めに集まる）も。直す前はパワーが 1〜3 % 減っていた
#[test]
fn a_fast_focus_keeps_its_power() {
    // 焦点距離・x と y のウエスト・窓の半幅・中心のずれ（x と y で違う窓と、NA を 2 倍にした物も）
    for (f, waist, half, decenter) in [
        (6.0, (0.5, 0.5), (1.6, 1.6), 0.0),
        (6.0, (0.5, 0.5), (1.6, 1.6), 0.6),
        (6.0, (0.5, 0.3), (1.6, 1.0), 0.1),
        (3.0, (0.5, 0.5), (1.6, 1.6), 0.0),
        (3.0, (0.5, 0.35), (1.6, 1.1), 0.0),
    ] {
        let s = sys(&format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 1\n\
         SURF 2\n  TYPE PARAXIAL\n  PARM 1 {f}\n  PARM 2 0\n  DISZ {f}\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ));
        let go = |n: usize| {
            let o = PopSysOpts {
                start: 2,
                end: s.image(),
                n,
                half: Some(half),
                ..Default::default()
            };
            let b = StartBeam::Gauss {
                waist,
                waist_z: (0.0, 0.0),
                decenter: (0.0, decenter),
            };
            pop_system(&s, &b, &o).unwrap()
        };
        let (a, b) = (go(256), go(128));
        let how = |p: &lensbench_analysis::pop_sys::PopSys| p.steps.last().unwrap().method;
        use lensbench_analysis::pop::PopMethod::{Direct, Fresnel};
        assert_eq!((how(&a), how(&b)), (Some(Fresnel), Some(Direct)));
        let p = a.beam.power();
        assert!((p - 1.0).abs() < 1e-4, "{f} {waist:?} {decenter}: {p}");
        let (w, want) = (a.beam.rms_width(), b.beam.rms_width());
        assert!(
            (w / want - 1.0).abs() < 2e-3,
            "{f} {waist:?} {decenter}: {w} {want}"
        );
        let ov = full_overlap(&a.beam, &b.beam);
        assert!(ov > 0.9999, "{f} {waist:?} {decenter}: {ov}");
    }
}
