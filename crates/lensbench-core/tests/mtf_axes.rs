//! MTF の子午・球欠の向き: 既定（視野の向き）では、回転対称な系の子午・球欠の MTF は視野の方位に
//! よらない（y の視野と、同じ大きさの x・斜めの視野で同じ値）。瞳の向き（OpticStudio と同じ）は x の視野で
//! 子午と球欠が入れ替わる

use crate::common::root;
use lensbench_analysis::analysis::{self, MtfAxes, MtfMethod};
use lensbench_analysis::huygens::{self, HuygensOpts};
use lensbench_analysis::psf;
use lensbench_core::surface::Aperture;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx::{self, LoadOptions};

/// A0（回転対称、角度の視野）の視野を、y の角度 h [°] と同じ向きの大きさ（tan の大きさ）で方位 0°（y）・90°（x）・
/// 45°・135°・30°・−120° の 6 つにした系（45° の倍数でない方位では (θx, θy) と (tan θx, tan θy) の向きが違う）
fn rotated_fields(h: f64) -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&root().join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let d = (h.to_radians().tan() / 2f64.sqrt()).atan().to_degrees();
    // 方位 a [°]（y から x の向きに）の視野の角度 (θx, θy)
    let az = |a: f64| {
        let t = h.to_radians().tan();
        let (sn, cs) = a.to_radians().sin_cos();
        ((t * sn).atan().to_degrees(), (t * cs).atan().to_degrees())
    };
    s.edit_raw(|rx| {
        let f0 = rx.fields[0];
        rx.fields = [(0.0, h), (h, 0.0), (d, d), (-d, d), az(30.0), az(-120.0)]
            .iter()
            .map(|&(x, y)| {
                let mut f = f0;
                (f.x, f.y) = (x, y);
                f
            })
            .collect();
        Ok(())
    })
    .unwrap();
    s
}

const FREQS: [f64; 4] = [10.0, 30.0, 60.0, 90.0];

fn mtf(s: &System, i: usize, method: MtfMethod, axes: MtfAxes) -> analysis::Mtf {
    let f = FieldSel::Index(i);
    analysis::mtf_amp(s, f, Waves::All, None, &FREQS, method, None, None, axes).unwrap()
}

fn close(a: &[f64], b: &[f64], tol: f64, what: &str) {
    for (k, (x, y)) in a.iter().zip(b).enumerate() {
        assert!((x - y).abs() < tol, "{what} {}: {x} {y}", FREQS[k]);
    }
}

#[test]
fn field_axes_do_not_depend_on_the_field_azimuth() {
    let s = rotated_fields(14.0);
    for (method, tol) in [
        (MtfMethod::Interp, 1e-5),
        (MtfMethod::Direct, 1e-5),
        (MtfMethod::Fft, 2e-4),
    ] {
        let y = mtf(&s, 0, method, MtfAxes::Field);
        for i in 1..s.fields.len() {
            let m = mtf(&s, i, method, MtfAxes::Field);
            close(
                &m.tan,
                &y.tan,
                tol,
                &format!("{method:?} field {} T", i + 1),
            );
            close(
                &m.sag,
                &y.sag,
                tol,
                &format!("{method:?} field {} S", i + 1),
            );
            let c = (m.cutoff.tan / y.cutoff.tan, m.cutoff.sag / y.cutoff.sag);
            assert!(
                (c.0 - 1.0).abs() < 1e-9 && (c.1 - 1.0).abs() < 1e-9,
                "{c:?}"
            );
        }
        // y の視野は瞳の向きと同じビット
        let p = mtf(&s, 0, method, MtfAxes::Pupil);
        assert_eq!((&p.tan, &p.sag), (&y.tan, &y.sag));
        // 瞳の向きでは x の視野の子午は y の視野の球欠（子午と球欠が入れ替わる）
        let px = mtf(&s, 1, method, MtfAxes::Pupil);
        close(&px.tan, &y.sag, tol, &format!("{method:?} pupil x T"));
        close(&px.sag, &y.tan, tol, &format!("{method:?} pupil x S"));
    }
}

#[test]
fn geometric_mtf_follows_the_field_direction() {
    let s = rotated_fields(14.0);
    let g = |i: usize, axes: MtfAxes| {
        let f = FieldSel::Index(i);
        psf::geometric_mtf_axes(&s, f, Waves::All, 64, &FREQS, false, axes).unwrap()
    };
    let y = g(0, MtfAxes::Field);
    for i in 1..s.fields.len() {
        let m = g(i, MtfAxes::Field);
        close(
            &m.tan,
            &y.tan,
            1e-9,
            &format!("geometric field {} T", i + 1),
        );
        close(
            &m.sag,
            &y.sag,
            1e-9,
            &format!("geometric field {} S", i + 1),
        );
    }
    let px = g(1, MtfAxes::Pupil);
    close(&px.tan, &y.sag, 1e-9, "geometric pupil x T");
}

/// 瞳が遮蔽で切れている（けられの求積の経路）ときも同じ
#[test]
fn clipped_pupils_follow_the_field_direction() {
    let mut s = rotated_fields(14.0);
    s.edit_raw(|rx| {
        let st = rx.surfaces.iter().position(|d| d.stop).unwrap();
        rx.surfaces[st].ap = Aperture::Obsc {
            min: 0.0,
            max: 1.5,
            dx: 0.0,
            dy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let y = mtf(&s, 0, MtfMethod::Interp, MtfAxes::Field);
    let free = mtf(&rotated_fields(14.0), 0, MtfMethod::Interp, MtfAxes::Field);
    assert!(
        (y.tan[1] - free.tan[1]).abs() > 1e-3,
        "the obscuration must clip the pupil"
    );
    for i in 1..s.fields.len() {
        let m = mtf(&s, i, MtfMethod::Interp, MtfAxes::Field);
        close(&m.tan, &y.tan, 1e-4, &format!("clipped field {} T", i + 1));
        close(&m.sag, &y.sag, 1e-4, &format!("clipped field {} S", i + 1));
    }
}

/// 像面を z まわりに roll [°]・x まわりに tilt [°] 回した系。lens は絞りから像面の前までの面
fn turned_image(epd: f64, lens: &str, field: &str, roll: f64, tilt: f64) -> System {
    let nf = field.lines().next().unwrap().split_whitespace().count() - 1;
    let txt = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD {epd}\nFTYP 0 0 {nf} 1 0 0 0\n\
         {field}FWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n{lens}\
         SURF 3\n  TYPE COORDBRK\n  CURV 0.0\n  PARM 3 {tilt}\n  PARM 5 {roll}\n  DISZ 0\n\
         SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    let raw = zmx::parse_text(&txt).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

const IDEAL: &str = "SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 50\n  DISZ 25\n\
     SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 25\n";
/// R ±50 mm・厚さ 4 mm・n 1.5 の両凸の玉（OpticStudio で測った系）
const SINGLET: &str = "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n\
     \x20 GLAS ___BLANK 1 0 1.5 60 0 0 0 0 0 0\n\
     SURF 2\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 48\n";

/// 円形の瞳の無収差の MTF（x = 周波数 / 遮断周波数）
fn chat(x: f64) -> f64 {
    2.0 / std::f64::consts::PI * (x.acos() - x * (1.0 - x * x).sqrt())
}

/// 像面を z まわりに回しても、無収差の系の遮断周波数と MTF は変わらない（90° でも開口 0 とみなさない）
#[test]
fn a_rolled_image_keeps_the_diffraction_limit() {
    for roll in [0.0, 30.0, 60.0, 90.0, 135.0, 180.0] {
        let s = turned_image(10.0, IDEAL, "XFLN 0 2\nYFLN 0 3\n", roll, 0.0);
        for axes in [MtfAxes::Field, MtfAxes::Pupil] {
            for (i, tol) in [(0, 1e-3), (1, 6e-3)] {
                let m = mtf(&s, i, MtfMethod::Interp, axes);
                let c0 = 2.0 * (5.0f64 / 50.0).atan().sin() / 0.55e-3;
                for (c, v) in [(m.cutoff.tan, &m.tan), (m.cutoff.sag, &m.sag)] {
                    assert!((c / c0 - 1.0).abs() < tol, "{roll} {axes:?} {i}: {c} {c0}");
                    for (f, v) in FREQS.iter().zip(v) {
                        assert!(
                            (v - chat(f / c)).abs() < 1e-3,
                            "{roll} {axes:?} {i} {f}: {v}"
                        );
                    }
                }
            }
        }
    }
}

/// 既定の向き（視野の向き）の 3 つの MTF は、像面を z まわりに回しても変わらない（周波数の向きが像と一緒に回る）
#[test]
fn field_axes_follow_a_rolled_image() {
    let fields = "XFLN 0 0 2\nYFLN 0 3 3\n";
    let all = |s: &System, i: usize| {
        let f = FieldSel::Index(i);
        let o = HuygensOpts {
            pupil: Some(128),
            ..Default::default()
        };
        [
            mtf(s, i, MtfMethod::Interp, MtfAxes::Field),
            mtf(s, i, MtfMethod::Fft, MtfAxes::Field),
            psf::geometric_mtf_axes(s, f, Waves::All, 64, &FREQS, false, MtfAxes::Field).unwrap(),
            huygens::huygens_mtf_axes(s, f, Waves::All, o, &FREQS, None, MtfAxes::Field).unwrap(),
        ]
    };
    let s0 = turned_image(4.0, SINGLET, fields, 0.0, 0.0);
    for i in 0..3 {
        let a = all(&s0, i);
        for roll in [30.0, 90.0] {
            let b = all(&turned_image(4.0, SINGLET, fields, roll, 0.0), i);
            // Huygens は像の格子が像面と一緒に回るので、格子の外の裾の分だけ違う
            for (k, tol) in [(0, 1e-6), (1, 1e-6), (2, 1e-6), (3, 0.01)] {
                let what = format!("roll {roll} field {} method {k}", i + 1);
                close(&b[k].tan, &a[k].tan, tol, &format!("{what} T"));
                close(&b[k].sag, &a[k].sag, tol, &format!("{what} S"));
            }
        }
    }
}

/// 瞳の向きは OpticStudio と同じ: 回折 MTF の子午は瞳の py で、像面を z まわりに回しても変わらない。幾何の子午は
/// 像面の局所の y で、像面と一緒に回る（値は OpticStudio 2026 R1.01 の FFTMTF・GMTF の表、5・10・20・40 cycles/mm）
#[test]
fn pupil_axes_match_opticstudio_on_a_rolled_image() {
    let fr = [5.0, 10.0, 20.0, 40.0];
    let fft = [
        (
            [0.722002, 0.235919, 0.108218, 0.096016],
            [0.642085, 0.026642, 0.022881, 0.028857],
        ),
        (
            [0.743033, 0.251753, 0.094567, 0.038544],
            [0.707965, 0.166072, 0.067739, 0.065422],
        ),
    ];
    let geo0 = (
        [0.739133, 0.239656, 0.094168, 0.097234],
        [0.660263, 0.033554, 0.019077, 0.037977],
    );
    let geo30 = (
        [0.719070, 0.190695, 0.071882, 0.071164],
        [0.679637, 0.094890, 0.022345, 0.044023],
    );
    let near = |a: &[f64], b: &[f64], tol: f64, what: &str| {
        for (k, (x, y)) in a.iter().zip(b).enumerate() {
            assert!((x - y).abs() < tol, "{what} {}: {x} {y}", fr[k]);
        }
    };
    for (roll, geo) in [(0.0, &geo0), (30.0, &geo30), (90.0, &(geo0.1, geo0.0))] {
        let s = turned_image(10.0, SINGLET, "XFLN 0 2\nYFLN 3 3\n", roll, 0.0);
        for (i, (t, sg)) in fft.iter().enumerate() {
            let f = FieldSel::Index(i);
            let (m, ax) = (MtfMethod::Interp, MtfAxes::Pupil);
            let m = analysis::mtf_amp(&s, f, Waves::All, None, &fr, m, None, None, ax).unwrap();
            near(&m.tan, t, 0.012, &format!("roll {roll} fft {i} T"));
            near(&m.sag, sg, 0.012, &format!("roll {roll} fft {i} S"));
        }
        let f = FieldSel::Index(0);
        let m = psf::geometric_mtf_axes(&s, f, Waves::All, 128, &fr, false, MtfAxes::Pupil);
        let m = m.unwrap();
        near(&m.tan, &geo.0, 0.02, &format!("roll {roll} geometric T"));
        near(&m.sag, &geo.1, 0.02, &format!("roll {roll} geometric S"));
    }
}

/// 像面を x まわりに傾けると、像面の上の瞳の写像は x と y で縮尺が違う。斜めの視野の向き w の周波数 f に当たる瞳のずれは
/// λ f J⁻¹ w で、無収差なら遮断周波数は 2 / (λ |J⁻¹ w|)
#[test]
fn field_axes_on_a_tilted_image_use_the_inverse_of_the_pupil_map() {
    let tilt = 50f64;
    let s = turned_image(10.0, IDEAL, "XFLN 0.001\nYFLN 0.001\n", 0.0, tilt);
    let m = mtf(&s, 0, MtfMethod::Interp, MtfAxes::Field);
    let na = (5.0f64 / 50.0).atan().sin();
    let (a, b) = (na, na * tilt.to_radians().cos());
    let c0 = 2.0 / (0.55e-3 * (0.5 / (a * a) + 0.5 / (b * b)).sqrt());
    for (c, v) in [(m.cutoff.tan, &m.tan), (m.cutoff.sag, &m.sag)] {
        assert!((c / c0 - 1.0).abs() < 5e-3, "{c} {c0}");
        for (f, v) in FREQS.iter().zip(v) {
            assert!((v - chat(f / c)).abs() < 2e-3, "{f}: {v} {}", chat(f / c));
        }
    }
}

/// 像面を z まわりに 90° 回すと、回折 PSF（像面の上・主光線に垂直な面・Huygens）は像と一緒に回り、収差なしの中心で
/// 割った強度と格子に入った光量は変わらない
#[test]
fn a_rolled_image_turns_the_diffraction_psf() {
    use psf::{PsfOpts, PsfPlane};
    let f = FieldSel::Index(1);
    let all = |roll: f64| {
        let s = turned_image(5.0, SINGLET, "XFLN 0 2\nYFLN 0 3\n", roll, 0.0);
        let fft = |plane| {
            let o = PsfOpts {
                pupil: Some(128),
                image: 64,
                pixel: Some(2e-3),
                plane,
            };
            psf::psf(&s, f, Waves::All, o).unwrap()
        };
        let o = HuygensOpts {
            pupil: Some(128),
            image: 64,
            pixel: Some(2e-3),
            ..Default::default()
        };
        [
            fft(PsfPlane::Image),
            fft(PsfPlane::ChiefPerp),
            huygens::huygens_psf(&s, f, Waves::All, o).unwrap(),
        ]
    };
    let (zero, quarter) = (all(0.0), all(90.0));
    for (k, (p, q)) in zero.iter().zip(&quarter).enumerate() {
        // 格子は中心の両側で 1 点違うので、縁の 1 行の分だけ差が残る
        let r = q.enclosed / p.enclosed;
        assert!((r - 1.0).abs() < 5e-3, "{k}: {r}");
        // 像面の x・y は (y, −x) になる
        for iy in 1..64 {
            for ix in 1..64 {
                let (a, b) = (p.i[iy][ix], q.i[64 - ix][iy]);
                assert!((a - b).abs() < 2e-3, "{k} ({ix}, {iy}): {a} {b}");
            }
        }
    }
}

/// ケラレ係数は視野の向きを変えない: 回転対称な系の視野 (3, 3)° と、同じ系を z まわりに 45° 回した視野（y の上、VAN で
/// 瞳の楕円も回す）で、既定の向きの 3 つの MTF が同じ
#[test]
fn field_axes_ignore_the_vignetting_angle() {
    let h = (3f64.to_radians().tan() * 2f64.sqrt()).atan().to_degrees();
    let diag = "XFLN 3\nYFLN 3\n";
    let up = format!("XFLN 0\nYFLN {h}\n");
    let all = |field: &str, [vcx, vcy, van]: [f64; 3]| {
        let f = format!("{field}VDXN 0\nVDYN 0\nVCXN {vcx}\nVCYN {vcy}\nVANN {van}\n");
        let s = turned_image(5.0, SINGLET, &f, 0.0, 0.0);
        let (f, fr) = (FieldSel::Index(0), [5.0, 10.0, 20.0]);
        let ax = MtfAxes::Field;
        let o = HuygensOpts {
            pupil: Some(128),
            ..Default::default()
        };
        [
            analysis::mtf_amp(
                &s,
                f,
                Waves::All,
                None,
                &fr,
                MtfMethod::Interp,
                None,
                None,
                ax,
            )
            .unwrap(),
            psf::geometric_mtf_axes(&s, f, Waves::All, 128, &fr, false, ax).unwrap(),
            huygens::huygens_mtf_axes(&s, f, Waves::All, o, &fr, None, ax).unwrap(),
        ]
    };
    for (vcx, vcy) in [(0.0, 0.0), (0.4, 0.0), (0.1, 0.3)] {
        let (a, b) = (all(diag, [vcx, vcy, 0.0]), all(&up, [vcx, vcy, 45.0]));
        for (k, tol) in [(0, 2e-3), (1, 5e-3), (2, 5e-3)] {
            let what = format!("VCX {vcx} VCY {vcy} method {k}");
            for (x, y) in [(&a[k].tan, &b[k].tan), (&a[k].sag, &b[k].sag)] {
                for (x, y) in x.iter().zip(y) {
                    assert!((x - y).abs() < tol, "{what}: {x} {y}");
                }
            }
        }
    }
}
