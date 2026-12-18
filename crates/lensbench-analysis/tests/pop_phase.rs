//! POP の場の位相の地図と Zernike（pop_phase）: 閉じた式の収差、Gauss ビーム、光線の波面との一致

use lensbench_analysis::analysis::{zern_nm, zernike_row, zernike_with, ZernKind, ZernOpts};
use lensbench_analysis::pop::{Beam, Pilot};
use lensbench_analysis::pop_phase::{beam_zernike, phase_map};
use lensbench_analysis::pop_sys::{pop_system, PopSysOpts, StartBeam};
use lensbench_core::coating::C64;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx;
use std::f64::consts::PI;

fn sys(text: &str) -> System {
    let raw = zmx::parse_text(text).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
    XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.6328 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

/// Standard の項で決めた波面 W [波]（位相 2πW）を持つ Gauss の場（半径 a で正規化、1/e² 半径 w）
fn aberrated(coef: &[(usize, f64)], a: f64, w: f64, n: usize) -> Beam {
    let nm = zern_nm(ZernKind::Standard, 37);
    let d = 2.4 * a / n as f64;
    Beam::from_fn(
        (n, n),
        (d, d),
        (0.0, 0.0),
        0.6328e-3,
        1.0,
        Pilot::default(),
        |x, y| {
            let z = zernike_row(x / a, y / a, ZernKind::Standard, &nm);
            let wv: f64 = coef.iter().map(|&(j, c)| c * z[j - 1]).sum();
            let amp = (-(x * x + y * y) / (w * w)).exp();
            C64::from_polar(amp, 2.0 * PI * wv)
        },
    )
}

/// 決めた収差（数波のデフォーカスで位相は何周も回る）を、つないだ位相の当てはめが取り戻す
#[test]
fn known_aberrations_come_back() {
    let want = [(4, 1.5), (5, -0.3), (8, 0.4), (11, 0.6), (22, -0.05)];
    let b = aberrated(&want, 2.0, 1.0, 256);
    let m = phase_map(&b);
    assert_eq!(m.unreliable(), 0);
    let z = beam_zernike(&b, &m, Some((0.0, 0.0, 2.0)), 37, None).unwrap();
    for j in 1..=37 {
        let w = want.iter().find(|t| t.0 == j).map_or(0.0, |t| t.1);
        // Z1 は位相の定数（つなぎの始まり）の分だけずれてよい
        if j > 1 {
            assert!(
                (z.coef[j - 1] - w).abs() < 1e-6,
                "Z{j}: {} vs {w}",
                z.coef[j - 1]
            );
        }
    }
    assert!(z.rms_residual < 1e-6, "residual {}", z.rms_residual);
    // 重み付きの RMS を地図から直に
    let (mut sw, mut s1, mut s2) = (0.0, 0.0, 0.0);
    for (k, p) in m.phase.iter().enumerate() {
        let Some(p) = p else { continue };
        let (x, y) = (b.x(k % b.nx), b.y(k / b.nx));
        if x * x + y * y <= 4.0 {
            let (w, v) = (b.u[k].norm_sqr(), p / (2.0 * PI));
            sw += w;
            s1 += w * v;
            s2 += w * v * v;
        }
    }
    let rms = (s2 / sw - (s1 / sw).powi(2)).sqrt();
    assert!((z.rms - rms).abs() < 1e-9, "rms {} vs {rms}", z.rms);
}

/// 位相が π 跳ぶ線（縞の 0 の点）の標本は信頼できないとして外し、残りの当てはめは崩れない
#[test]
fn a_phase_jump_is_left_out() {
    let base = aberrated(&[(7, 0.2)], 2.0, 1.5, 128);
    let mut b = base.clone();
    for j in 0..b.ny {
        for i in 0..b.nx {
            if b.x(i) > 0.5 {
                b.u[j * b.nx + i] = -b.u[j * b.nx + i];
            }
        }
    }
    let m = phase_map(&b);
    assert!(m.unreliable() > 0);
    let z = beam_zernike(&b, &m, Some((-1.0, 0.0, 1.0)), 15, None).unwrap();
    assert!(
        z.excluded == 0,
        "circle left of the jump excludes {}",
        z.excluded
    );
    let z = beam_zernike(&b, &m, None, 15, None).unwrap();
    assert!(z.excluded > 0 && z.excluded_power > 0.0);
}

/// Gauss ビームの曲率はパイロットが持つので、くびれから離れても残りの波面は 0（デフォーカスの閉じた式）
#[test]
fn a_gaussian_beam_has_no_residual_wavefront() {
    let s = sys(&format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 300\n\
         SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    ));
    let r = pop_system(
        &s,
        &StartBeam::Gauss {
            waist: (0.3, 0.3),
            waist_z: (-50.0, -50.0),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            start: 1,
            end: s.image(),
            n: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let m = phase_map(&r.beam);
    let w = r.beam.rms_width();
    let z = beam_zernike(&r.beam, &m, Some((0.0, 0.0, w)), 37, None).unwrap();
    for (j, c) in z.coef.iter().enumerate().skip(1) {
        assert!(c.abs() < 2e-3, "Z{}: {c}", j + 1);
    }
}

/// 収差のある単レンズ（絞りは後ろの平らな面＝射出瞳）で、光線の波面の Zernike と、前の面から伝えた
/// pop-beam の Zernike が、縁から離れた円（瞳の 0.7）で合う。POP の基準の球面波は光線と同じく近軸の像点に
/// 集まるもの（絞りから bfl）にして、Z4 から比べる（Z1〜Z3 はピストンとチルトの基準が違う）
#[test]
fn matches_the_ray_wavefront_inside_the_pupil() {
    let (rc, t, nidx) = (25.0, 4.0, 1.5);
    let f = rc / (nidx - 1.0);
    let bfl = f - t / nidx;
    let s = sys(&format!(
        "{HEAD}SURF 1\n  TYPE STANDARD\n  CURV {}\n  DISZ {t}\n  GLAS ___BLANK 1 0 {nidx} 0 0 0 0 0 0\n\
         SURF 2\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {bfl}\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        1.0 / rc
    ));
    let sr = 0.7;
    let ray = zernike_with(
        &s,
        FieldSel::Index(0),
        Some(0),
        ZernKind::Standard,
        37,
        128,
        false,
        0.0,
        &ZernOpts {
            sub: Some([0.0, 0.0, sr]),
            ..Default::default()
        },
    )
    .unwrap();
    let r = pop_system(
        &s,
        &StartBeam::TopHat {
            half: (6.0, 6.0),
            decenter: (0.0, 0.0),
        },
        &PopSysOpts {
            start: 1,
            end: 2,
            n: 512,
            stop_clip: true,
            ..Default::default()
        },
    )
    .unwrap();
    // 絞りの上の周縁光線の高さ（近軸）
    let h = 5.0 * (1.0 - t * (nidx - 1.0) / (rc * nidx));
    let a = sr * h;
    let m = phase_map(&r.beam);
    let pz = beam_zernike(&r.beam, &m, Some((0.0, 0.0, a)), 37, Some(bfl)).unwrap();
    eprintln!("warnings {:?}", r.warnings);
    for j in [4, 11, 22, 37] {
        eprintln!("Z{j}: pop {} rays {}", pz.coef[j - 1], ray.coef[j - 1]);
    }
    for j in 4..=37 {
        let (pw, rw) = (pz.coef[j - 1], ray.coef[j - 1]);
        let tol = 0.02 * ray.coef[10].abs() + 2e-3;
        assert!((pw - rw).abs() < tol, "Z{j}: pop {pw} rays {rw}");
    }
    assert!(ray.coef[10].abs() > 0.03, "spherical {}", ray.coef[10]);
}

/// 収差の無い強いレンズ（近軸面、f 30 と f 20・半径 5 の NA 0.25）の直後: 焦点に集まる球面波を基準にすれば、
/// パイロットの放物面との差（−r⁴/(8R³) + r⁶/(16R⁵) − …、f 20 の縁で約 1.5 波）は戻り、Z4 から先は 0。
/// r⁶ の項（Z22）は球の矢高で戻すと 3e-4 波ほど残る（平面の上の球面波でないため）ので、Z22・Z37 は 1e-6 で見る。
/// f 10 はパイロットの曲率（R 10.6）が焦点から離れて n 1024 でも位相の標本化が足りない（POP の側の限り）
#[test]
fn a_perfect_lens_has_no_aberration_terms() {
    for (f, a) in [(30.0, 3.5), (30.0, 4.9), (20.0, 4.5)] {
        let s = sys(&format!(
            "{HEAD}SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 {f}\n  PARM 2 0\n  DISZ {f}\n\
             SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        ));
        let r = pop_system(
            &s,
            &StartBeam::TopHat {
                half: (6.0, 6.0),
                decenter: (0.0, 0.0),
            },
            &PopSysOpts {
                start: 1,
                end: 1,
                n: 512,
                stop_clip: true,
                ..Default::default()
            },
        )
        .unwrap();
        let m = phase_map(&r.beam);
        let z = beam_zernike(&r.beam, &m, Some((0.0, 0.0, a)), 37, Some(f)).unwrap();
        assert!(
            z.excluded_power < 0.01,
            "f {f} a {a}: excluded {}",
            z.excluded_power
        );
        for (j, c) in z.coef.iter().enumerate().skip(3) {
            assert!(c.abs() < 1e-3, "f {f} a {a}: Z{}: {c}", j + 1);
        }
        for j in [22, 37] {
            let c = z.coef[j - 1];
            assert!(c.abs() < 1e-6, "f {f} a {a}: Z{j}: {c}");
        }
    }
}
