//! `lensbench_analysis::interference` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::raygrid::{self as rg, InputPol};
use lensbench_core::coating::Coatings;
use lensbench_core::pupil::PupilGrid;
use lensbench_core::system::{FieldSel, System};

use lensbench_analysis::interference::*;

/// 入射瞳径 10・f 50 の理想レンズ、像面は焦点から dz。視野は角度 ys [deg]
fn lens(dz: f64, ys: &[f64]) -> System {
    let yf: Vec<String> = ys.iter().map(|v| v.to_string()).collect();
    let zf: Vec<&str> = ys.iter().map(|_| "0").collect();
    let one: Vec<&str> = ys.iter().map(|_| "1").collect();
    let txt = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 {} 1 0 0 0\n\
         XFLN {}\nYFLN {}\nFWGN {}\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 50\n  PARM 2 1\n  DISZ {}\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        ys.len(),
        zf.join(" "),
        yf.join(" "),
        one.join(" "),
        50.0 + dz
    );
    let raw = lensbench_formats::zmx::parse_text(&txt).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

#[test]
fn same_beam_gives_only_the_tilt_fringes() {
    let s = lens(0.0, &[0.0, 1.0]);
    let o = PupilOpts {
        n: 32,
        scale: 1.0,
        xtilt: 3.0,
        ytilt: -1.0,
    };
    let r = interferogram(&s, Some(&s), FieldSel::Index(1), None, &o).unwrap();
    let mut seen = 0;
    let p = r.delta.x();
    for (iy, row) in r.delta.rows().enumerate() {
        for (ix, &d) in row.iter().enumerate() {
            if d.is_finite() {
                seen += 1;
                assert!(
                    (d - 0.5 * (3.0 * p[ix] - p[iy])).abs() < 1e-12,
                    "{iy} {ix} {d}"
                );
            }
        }
    }
    assert!(seen > 700, "{seen}");
}

#[test]
fn defocus_difference_is_the_difference_of_wavefronts() {
    let a = lens(0.0, &[0.0]);
    let b = lens(0.05, &[0.0]);
    let o = PupilOpts {
        n: 32,
        scale: 2.0,
        ..Default::default()
    };
    let r = interferogram(&a, Some(&b), FieldSel::Index(0), None, &o).unwrap();
    let g = PupilGrid::Interferogram(32);
    let wa = opd_grid(&a, FieldSel::Index(0), None, g).unwrap();
    let wb = opd_grid(&b, FieldSel::Index(0), None, g).unwrap();
    for iy in 0..32 {
        for ix in 0..32 {
            let d = r.delta[iy][ix];
            if d.is_finite() {
                assert!((d - 2.0 * (wa[iy][ix] - wb[iy][ix])).abs() < 1e-12);
                let i = 0.5 * (1.0 + (2.0 * std::f64::consts::PI * d).cos());
                assert!((r.intensity[iy][ix] - i).abs() < 1e-12);
            }
        }
    }
    // 焦点ずれの波面 n (1 − cos θ) dz（縁で sin θ = 5/√(50² + 5²)）の 2 倍が P-V
    let sin2: f64 = 25.0 / (2500.0 + 25.0);
    let want = 2.0 * 0.05 * (1.0 - (1.0 - sin2).sqrt()) / 0.55e-3;
    assert!((r.pv - want).abs() < 2e-3 * want, "{} {want}", r.pv);
    // 参照球との干渉は光束 1 の波面だけ（理想レンズの焦点なら平ら）
    let r0 = interferogram(&a, None, FieldSel::Index(0), None, &o).unwrap();
    assert!(r0.pv < 1e-9, "{}", r0.pv);
}

/// RMS は 2 つの光束のアポダイゼーションの振幅の積で重みを付ける（参照球との干渉では `wavefront` の RMS と同じ重み）。
/// P-V と縞の強度には入れない
#[test]
fn interferogram_rms_is_apodized() {
    use lensbench_core::pupil::Apodization;
    let with = |dz: f64, g: f64| {
        let mut s = lens(dz, &[0.0]);
        s.edit(|r| {
            r.apodization = Apodization::Gaussian(g);
            Ok(())
        })
        .unwrap();
        s
    };
    let o = PupilOpts {
        n: 128,
        ..Default::default()
    };
    let f = FieldSel::Index(0);
    let run = |a: &System, b: Option<&System>| interferogram(a, b, f, None, &o).unwrap();
    // 焦点ずれの波面 W ρ² の、重み exp(−g ρ²) の RMS
    let want = |w: f64, g: f64| w * (1.0 / (g * g) - 1.0 / (4.0 * (g / 2.0).sinh().powi(2))).sqrt();
    let u = run(&lens(0.1, &[0.0]), None);
    let g = run(&with(0.1, 3.0), None);
    assert!((g.rms / want(u.pv, 3.0) - 1.0).abs() < 1e-2, "{}", g.rms);
    let w = lensbench_analysis::analysis::wavefront(&with(0.1, 3.0), f, None, 128, false).unwrap();
    assert!((g.rms / w.rms - 1.0).abs() < 1e-2, "{} {}", g.rms, w.rms);
    // 2 光束: 係数 1 と 2 の積は係数 3 と同じ重み
    let two = run(&with(0.1, 1.0), Some(&with(0.0, 2.0)));
    assert!((two.rms / g.rms - 1.0).abs() < 1e-9, "{}", two.rms);
    assert_eq!(g.pv, u.pv);
    let (a, b) = (
        g.intensity.to_rows().concat(),
        u.intensity.to_rows().concat(),
    );
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    // 一様なら重みの無い式
    let v: Vec<f64> = u
        .delta
        .to_rows()
        .concat()
        .into_iter()
        .filter(|x| x.is_finite())
        .collect();
    let n = v.len() as f64;
    let mean = v.iter().sum::<f64>() / n;
    let plain = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
    assert!((u.rms / plain - 1.0).abs() < 1e-14);
}

#[test]
fn same_path_on_the_detector_is_fully_coherent_and_delay_turns_the_phase() {
    // 焦点から 2 mm 外した面（瞳の像は半径 0.2 mm の円）
    let s = lens(2.0, &[0.0]);
    let o = DetectorOpts {
        pupil: 33,
        npx: 9,
        center: Some((0.0, 0.0)),
        width: Some(0.2),
        ..Default::default()
    };
    let r = detector(&s, &s, FieldSel::Index(0), None, &o, None).unwrap();
    let mut seen = 0;
    for q in 0..r.n() * r.n() {
        if r.ok_sample.data()[q] && r.ok_reference.data()[q] {
            seen += 1;
            assert!(r.opd.data()[q].abs() < 1e-12);
            assert!((r.visibility.data()[q] - 1.0).abs() < 1e-12);
            assert!(
                (r.intensity.data()[q] - 4.0 * r.i_sample.data()[q]).abs()
                    < 1e-9 * r.intensity.data()[q]
            );
        }
    }
    assert!(seen > 20, "{seen}");
    // delay = λ/2 なら暗い
    let o2 = DetectorOpts {
        delay: 0.55e-3 / 2.0,
        ..o
    };
    let r2 = detector(&s, &s, FieldSel::Index(0), None, &o2, None).unwrap();
    for q in 0..r2.n() * r2.n() {
        if r2.ok_sample.data()[q] && r2.ok_reference.data()[q] {
            assert!(
                r2.intensity.data()[q].abs() < 1e-9 * r2.i_sample.data()[q],
                "{}",
                r2.intensity.data()[q]
            );
            assert!((r2.opd.data()[q] + 0.5).abs() < 1e-9);
        }
    }
    // 一様な瞳: 強度の積分は 1
    let o3 = DetectorOpts {
        pupil: 129,
        npx: 129,
        center: Some((0.0, 0.0)),
        width: Some(0.5),
        ..Default::default()
    };
    let r3 = detector(&s, &s, FieldSel::Index(0), None, &o3, None).unwrap();
    let tot: f64 = r3.i_sample.data().iter().sum::<f64>() * r3.dx * r3.dx;
    assert!((tot - 1.0).abs() < 0.03, "{tot}");
}

#[test]
fn sum_of_two_beams_is_the_two_beam_fringe_and_n_equal_beams_give_n_squared() {
    let s = lens(2.0, &[0.0]);
    let t = lens(2.3, &[0.0]);
    let o = DetectorOpts {
        pupil: 33,
        npx: 11,
        center: Some((0.0, 0.0)),
        width: Some(0.25),
        reference_power: 0.5,
        delay: 1.0e-4,
        ..Default::default()
    };
    let f = FieldSel::Index(0);
    let r = detector(&s, &t, f, None, &o, None).unwrap();
    let b = |sys, power, delay| BeamIn {
        sys,
        power,
        delay,
        input: InputPol::X,
    };
    let m = detector_sum(&[b(&s, 1.0, 0.0), b(&t, 0.5, 1.0e-4)], f, None, &o, None).unwrap();
    for q in 0..r.n() * r.n() {
        let (a, c) = (r.intensity.data()[q], m.intensity.data()[q]);
        assert!((a - c).abs() <= 1e-9 * a.max(1.0), "{q}: {a} {c}");
    }
    assert_eq!(m.each.len(), 2);
    let m3 = detector_sum(&[b(&s, 1.0, 0.0); 3], f, None, &o, None).unwrap();
    let mut seen = 0;
    for q in 0..m3.intensity.data().len() {
        if m3.count.data()[q] == 3 {
            seen += 1;
            let one = m3.each[0].data()[q];
            assert!((m3.intensity.data()[q] - 9.0 * one).abs() < 1e-9 * one.max(1e-30));
        }
    }
    assert!(seen > 20, "{seen}");
}

#[test]
fn circular_input_turns_the_same_way_as_the_ray_grid() {
    // 像面を「λ/4（diag(1, i)）→ 45° の直線偏光子」の Jones 面にすると、円偏光の片方だけが通る。
    // 干渉縞の試料の強度が光線の格子（raygrid::trace_path）と同じ向きの円偏光で通る（以前は逆向きだったのを直した）
    let mut s = lens(2.0, &[0.0]);
    let img = s.image();
    s.edit_raw(|p| {
        p.surfaces[img].set_type(lensbench_core::surface::SurfType::Jones);
        *p.surfaces[img].jones_mut().unwrap() = [0.5, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 0.5];
        Ok(())
    })
    .unwrap();
    let c = Coatings::for_system(&s).unwrap();
    let o = DetectorOpts {
        pupil: 33,
        npx: 9,
        center: Some((0.0, 0.0)),
        width: Some(0.2),
        ..Default::default()
    };
    let through = |p: InputPol| -> (f64, f64) {
        let pol = Polarized {
            sample: p,
            reference: p,
            coat: &c,
        };
        let r = detector(&s, &s, FieldSel::Index(0), None, &o, Some(pol)).unwrap();
        let fringe: f64 = r.i_sample.data().iter().sum();
        let g = rg::trace_path(&s, FieldSel::Index(0), 9, p, &c).unwrap();
        let grid: f64 = (0..g.ok.len())
            .filter(|&q| g.ok[q])
            .map(|q| g.ex[q].norm_sqr() + g.ey[q].norm_sqr())
            .sum::<f64>()
            / g.ok.iter().filter(|&&k| k).count() as f64;
        (fringe, grid)
    };
    let (fp, gp) = through(InputPol::CircularPlus);
    let (fm, gm) = through(InputPol::CircularMinus);
    // 片方は通り、もう片方は消える。どちらが通るかが光線の格子と同じ
    assert!(
        gp > 0.99 && gm < 1e-12 || gm > 0.99 && gp < 1e-12,
        "{gp} {gm}"
    );
    assert!(fp > 0.0 || fm > 0.0);
    if gp > gm {
        assert!(fm < 1e-12 * fp, "{fp} {fm}");
    } else {
        assert!(fp < 1e-12 * fm, "{fp} {fm}");
    }
}

/// 物体距離 100・f 50 の理想レンズ（1:1、入射瞳径 10）、像面は像点から dz。視野は物体高 ys [mm]
fn relay(dz: f64, ys: f64) -> System {
    let txt = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 1 0 1 1 0 0 0\n\
         XFLN 0\nYFLN {ys}\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
         SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 50\n  PARM 2 1\n  DISZ {}\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        100.0 + dz
    );
    let raw = lensbench_formats::zmx::parse_text(&txt).unwrap();
    lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

#[test]
fn two_point_images_give_the_path_difference_of_two_spherical_waves() {
    // 像点の 2 mm 後ろの面で、像点 y = 0 と y = 0.05 の 2 つの光束（物体高 0・−0.05）を重ねる。理想レンズなので
    // どちらも像点からの球面波: L(y) = 定数 + √(2² + (y − y_i)²)
    let yb = 0.05;
    let s1 = relay(2.0, -yb);
    let s0 = relay(2.0, 0.0);
    let o = DetectorOpts {
        pupil: 65,
        npx: 41,
        center: Some((0.0, 0.5 * yb)),
        width: Some(0.1),
        ..Default::default()
    };
    let b = detector(&s1, &s0, FieldSel::Index(0), None, &o, None).unwrap();
    let n = b.n();
    let i = n / 2;
    let (j0, j1) = (n / 2 - 15, n / 2 + 15);
    let (q0, q1) = (j0 * n + i, j1 * n + i);
    assert!(b.opd.data()[q0].is_finite() && b.opd.data()[q1].is_finite());
    let y = |j: usize| b.opd.y()[j];
    let sph = |y: f64, yf: f64| (4.0 + (y - yf) * (y - yf)).sqrt();
    let want = (sph(y(j1), yb) - sph(y(j0), yb)) - (sph(y(j1), 0.0) - sph(y(j0), 0.0));
    let got = (b.opd.data()[q1] - b.opd.data()[q0]) * 0.55e-3;
    // 画素への補間（三角形の 1 次）の誤差の分だけ許す
    assert!((got - want).abs() < 1e-3 * want.abs(), "{got} {want}");
    assert!(
        want.abs() / 0.55e-3 > 1.0,
        "縞が 1 本以上 {}",
        want / 0.55e-3
    );
    // 重ねた強度は 2 つの強度と光路差の cos
    for q in [q0, q1] {
        let (a, c) = (b.i_sample.data()[q], b.i_reference.data()[q]);
        let ph = 2.0 * std::f64::consts::PI * b.opd.data()[q];
        let want = a + c + 2.0 * (a * c).sqrt() * ph.cos();
        assert!(
            (b.intensity.data()[q] - want).abs() < 1e-9 * (a + c),
            "{} {want}",
            b.intensity.data()[q]
        );
        assert!((b.visibility.data()[q] - 2.0 * (a * c).sqrt() / (a + c)).abs() < 1e-12);
    }
}
