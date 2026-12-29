//! 解析どうしの整合の試験。OpticStudio の基準値に頼らず、物理の関係だけで確かめる。
//! - 回折 MTF = |PSF のフーリエ変換| / PSF の総和（軸上と、像面の上の PSF（既定）なら斜めの視野も）
//! - 中心遮蔽の系でも Huygens PSF と FFT PSF が合う（以前は Huygens が遮蔽の系で止まっていた）
//! - 中心遮蔽の系の PSF の MTF は輪帯瞳の式と合う
//! - 瞳の標本不足・像の格子の外の光量を PSF・Huygens PSF が知らせ、自動の格子では知らせない

use lensbench_analysis::analysis;
use lensbench_analysis::huygens::{huygens_psf, HuygensOpts};
use lensbench_analysis::psf::{self, Psf, PsfOpts};
use lensbench_core::surface::Aperture;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx::{self, LoadOptions};
use std::f64::consts::PI;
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

/// 理想レンズ（f 100、入射瞳径 10、λ 0.55 µm）の前の平行光の中に半径 obsc の遮蔽を置く（obsc_mtf.rs と同じ系）
fn ideal(obsc: f64) -> System {
    ideal_defocus(obsc, 0.0)
}

/// [`ideal`] の像面を dz [mm] ずらす（焦点ずれ W020 ≈ dz·NA² / 2λ、NA 0.05 で dz 1 mm ≈ 2.3 波）
fn ideal_defocus(obsc: f64, dz: f64) -> System {
    let t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ {z}\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let t = t.replace("{z}", &(100.0 + dz).to_string());
    let mut s = zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap();
    if obsc > 0.0 {
        s.edit_raw(|rx| {
            rx.surfaces[1].ap = Aperture::Obsc {
                min: 0.0,
                max: obsc,
                dx: 0.0,
                dy: 0.0,
            };
            Ok(())
        })
        .unwrap();
    }
    s
}

/// PSF の格子の上で直接フーリエ変換した OTF の絶対値を全光量で割る（x 向き = 球欠、y 向き = 子午）。
/// 全光量は格子の総和 / 格子に入った割合（格子の外の裾は 0 以外の周波数ではほぼ打ち消し合う）。
/// 格子の座標は PSF の面の上（既定は像面、軸上ではどちらの面も同じ）
fn psf_mtf(p: &Psf, f: f64) -> (f64, f64) {
    let (mut sx, mut sy, mut tot) = ((0.0, 0.0), (0.0, 0.0), 0.0);
    for (iy, row) in p.i.rows().enumerate() {
        for (ix, &v) in row.iter().enumerate() {
            let (ax, ay) = (2.0 * PI * f * p.i.x()[ix], 2.0 * PI * f * p.i.y()[iy]);
            sx.0 += v * ax.cos();
            sx.1 += v * ax.sin();
            sy.0 += v * ay.cos();
            sy.1 += v * ay.sin();
            tot += v;
        }
    }
    let tot = tot / p.enclosed;
    (f64::hypot(sx.0, sx.1) / tot, f64::hypot(sy.0, sy.1) / tot)
}

/// 収差のある実際の系の軸上で、PSF のフーリエ変換が回折 MTF と合う（単色・多色）。
/// 差は瞳の格子の離散化と格子の外の裾の分（実測で 3e-4 以下）
#[test]
fn psf_transform_is_mtf() {
    for (name, tol) in [("A0", 1e-3), ("B0", 1e-3), ("D1", 1e-3)] {
        let s = load(name);
        let f0 = FieldSel::Index(0);
        for w in [Some(s.primary), None] {
            let o = PsfOpts {
                image: 256,
                ..Default::default()
            };
            let p = psf::psf(&s, f0, Waves::all_or(w), o).unwrap();
            assert!(p.warnings.is_empty(), "{name}: {:?}", p.warnings);
            let cut = analysis::mtf_cutoff(&s, f0, s.primary).unwrap().sag;
            let fr: Vec<f64> = (1..10).map(|k| cut * k as f64 / 10.0).collect();
            let m = analysis::mtf(&s, f0, Waves::all_or(w), None, &fr).unwrap();
            for (k, &q) in fr.iter().enumerate() {
                let (ps, pt) = psf_mtf(&p, q);
                assert!(
                    (ps - m.sag[k]).abs() < tol,
                    "{name} {w:?} S {q:.1}: {ps} {}",
                    m.sag[k]
                );
                assert!(
                    (pt - m.tan[k]).abs() < tol,
                    "{name} {w:?} T {q:.1}: {pt} {}",
                    m.tan[k]
                );
            }
        }
    }
}

/// 斜めの視野: 既定（像面の上）の PSF のフーリエ変換は回折 MTF と合い、主光線に垂直な面の PSF は子午の周波数が
/// 1/cos ずれる（E1 の視野 3 は主光線の N = 0.8835）
#[test]
fn psf_transform_is_mtf_off_axis() {
    for (name, fi, tol) in [("A0", 2, 1e-3), ("B0", 2, 1e-3), ("D1", 2, 1e-3)] {
        let s = load(name);
        let f = FieldSel::Index(fi);
        let w = Some(s.primary);
        let o = PsfOpts {
            image: 256,
            ..Default::default()
        };
        let p = psf::psf(&s, f, Waves::all_or(w), o).unwrap();
        let q = psf::psf(
            &s,
            f,
            Waves::all_or(w),
            PsfOpts {
                plane: psf::PsfPlane::ChiefPerp,
                ..o
            },
        )
        .unwrap();
        let cut = analysis::mtf_cutoff(&s, f, s.primary).unwrap().tan;
        let fr: Vec<f64> = (1..10).map(|k| cut * k as f64 / 10.0).collect();
        let m = analysis::mtf(&s, f, Waves::all_or(w), None, &fr).unwrap();
        let (mut e, mut ep): (f64, f64) = (0.0, 0.0);
        for (k, &v) in fr.iter().enumerate() {
            let (ps, pt) = psf_mtf(&p, v);
            e = e.max((ps - m.sag[k]).abs()).max((pt - m.tan[k]).abs());
            ep = ep.max((psf_mtf(&q, v).1 - m.tan[k]).abs());
        }
        eprintln!(
            "{name} 視野 {}: 像面 {e:.2e} 垂直な面（子午）{ep:.2e}",
            fi + 1
        );
        assert!(e < tol, "{name} 視野 {}: {e:.2e}", fi + 1);
        // 子午の間隔の比が主光線の向きの余弦（垂直な面の方が細かい）
        let c = s
            .try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)
            .unwrap()
            .rays[0]
            .lmn[2];
        assert!(
            (q.pixel.1 / p.pixel.1 - c).abs() < 1e-3,
            "{name}: {} {c}",
            q.pixel.1 / p.pixel.1
        );
    }
}

/// 中心遮蔽の系で Huygens PSF と FFT PSF が同じ格子で合い、どちらのフーリエ変換も輪帯瞳の MTF の式と合う
#[test]
fn obscured_huygens_matches_fft_psf() {
    let e = 0.4;
    let s = ideal(5.0 * e);
    let f0 = FieldSel::Index(0);
    let f = psf::psf(&s, f0, Waves::All, PsfOpts::default()).unwrap();
    let h = huygens_psf(&s, f0, Waves::All, HuygensOpts::default()).unwrap();
    assert_eq!(f.i.x(), h.i.x());
    let d =
        f.i.data()
            .iter()
            .zip(h.i.data())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
    assert!(d < 2e-3, "{d:.2e}");
    // 収差がないのでストレール比は 1（遮蔽込みの収差のない同じ瞳で割る）
    assert!((f.peak - 1.0).abs() < 2e-3 && (h.peak - 1.0).abs() < 2e-3);
    let cut = 10.0 / (0.55e-3 * 100.0);
    for k in 1..10 {
        let q = cut * k as f64 / 10.0;
        let a = annular(e, q / cut);
        for (what, p) in [("fft", &f), ("huygens", &h)] {
            let (ps, pt) = psf_mtf(p, q);
            assert!(
                (ps - a).abs() < 7e-3 && (pt - a).abs() < 7e-3,
                "{what} {q:.1}: {ps} {pt} {a}"
            );
        }
    }
    // 遮蔽のない同じ系とは MTF の中域が違う（遮蔽が効いている）
    let p0 = psf::psf(&ideal(0.0), f0, Waves::All, PsfOpts::default()).unwrap();
    let mid = cut * 0.5;
    assert!((psf_mtf(&p0, mid).0 - psf_mtf(&f, mid).0).abs() > 0.05);
}

/// 焦点のずれた系を小さな瞳の格子で計算すると位相の標本不足を、小さな像の格子では格子の外の光量を知らせる。
/// 自動の瞳の格子なら知らせず、隣り合う標本の位相差は π/2 以下
#[test]
fn undersampling_is_reported() {
    let s = ideal_defocus(0.0, 1.0);
    let f0 = FieldSel::Index(0);
    let fixed = |pupil| PsfOpts {
        pupil: Some(pupil),
        image: 2 * pupil,
        pixel: None,
        ..Default::default()
    };
    let hfixed = |pupil| HuygensOpts {
        pupil: Some(pupil),
        image: 32,
        pixel: None,
        exact: false,
        device: lensbench_analysis::huygens::HuygensDevice::Cpu,
    };
    let coarse = psf::psf(&s, f0, Waves::All, fixed(16)).unwrap();
    let hc = huygens_psf(&s, f0, Waves::All, hfixed(16)).unwrap();
    for (what, p) in [("fft", &coarse), ("huygens", &hc)] {
        assert!(
            p.phase_step > psf::PHASE_STEP_WARN,
            "{what}: {}",
            p.phase_step
        );
        assert!(!p.warnings.is_empty(), "{what}");
    }
    let auto = psf::psf(&s, f0, Waves::All, PsfOpts::default()).unwrap();
    let ha = huygens_psf(&s, f0, Waves::All, HuygensOpts::default()).unwrap();
    for (what, p) in [("fft", &auto), ("huygens", &ha)] {
        assert!(
            p.phase_step <= psf::PHASE_STEP_WARN,
            "{what}: {}",
            p.phase_step
        );
        assert!(p.warnings.is_empty(), "{what}: {:?}", p.warnings);
    }
    // 像の格子が PSF を覆えないと（焦点ずれで広がった像に 16 × 16）光量の割合が下がり、知らせる
    let small = PsfOpts {
        image: 16,
        ..Default::default()
    };
    let p = psf::psf(&s, f0, Waves::All, small).unwrap();
    assert!(p.enclosed < psf::ENCLOSED_WARN, "{}", p.enclosed);
    assert!(!p.warnings.is_empty());
}

/// 半径 a・b の円の中心が d 離れたときの重なりの面積
fn lens_area(a: f64, b: f64, d: f64) -> f64 {
    if d >= a + b {
        return 0.0;
    }
    if d <= (a - b).abs() {
        return PI * a.min(b).powi(2);
    }
    let ca = ((d * d + a * a - b * b) / (2.0 * d * a))
        .clamp(-1.0, 1.0)
        .acos();
    let cb = ((d * d + b * b - a * a) / (2.0 * d * b))
        .clamp(-1.0, 1.0)
        .acos();
    a * a * (ca - ca.sin() * ca.cos()) + b * b * (cb - cb.sin() * cb.cos())
}

/// 無収差の輪帯瞳（外径 1、内径 e）の MTF
fn annular(e: f64, v: f64) -> f64 {
    let d = 2.0 * v;
    let ov = lens_area(1.0, 1.0, d) - 2.0 * lens_area(1.0, e, d) + lens_area(e, e, d);
    ov / (PI * (1.0 - e * e))
}

/// 超広角の系（tests/aim_wide/W2）の相対照度は、視野 0.4〜0.7 で滑らかに下がる（けられ・係数の無い系。前は縁の光線の
/// エイミングが 1 本では解けず全反射と出て、視野 0.5〜0.6 の値が 0.46〜0.71 の間で上下していた）
#[test]
fn wide_angle_relative_illumination_is_smooth() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root.join("tests/aim_wide/W2/system.zmx"), &opt).unwrap();
    let s = lensbench_analysis::illum::replace_vignetting(&s).unwrap();
    let w = s.primary;
    let a0 = lensbench_analysis::illum::exit_cone(&s, FieldSel::Norm(0.0, 0.0), w, 32).unwrap();
    let r: Vec<f64> = [0.40, 0.48, 0.52, 0.56, 0.60, 0.64, 0.70]
        .iter()
        .map(|&h| {
            lensbench_analysis::illum::exit_cone(&s, FieldSel::Norm(0.0, h), w, 32).unwrap() / a0
        })
        .collect();
    for k in 1..r.len() {
        assert!(r[k] < r[k - 1], "{r:?}");
    }
    // 視野 0.6 は 0.81（前は 0.46）
    assert!((r[4] - 0.812).abs() < 0.01, "{r:?}");
}

/// 幾何の包囲エネルギー: 収差の無い系は光線が 1 点に集まる。大きさの範囲は 1e-17 ほどにつぶれず 3 λF（F 10、λ 0.55 µm で
/// 0.0165 mm）になり、回折を勧める注意が出る（airy なら注意は出さず、割合は 1 に近づく）。image は幾何では誤り
#[test]
fn geometric_encircled_of_a_perfect_lens() {
    use lensbench_analysis::registry::{Analyses, Cx};
    let s = ideal(0.0);
    let cx = Cx::new(&s);
    let a = Analyses::builtin().get("encircled").unwrap();
    let run = |p: serde_json::Value| a.run_json(&cx, &p).unwrap();
    let r = run(serde_json::json!({ "field": 1, "method": "geometric", "points": 11 }));
    let size = r["curves"][0]["size"].as_array().unwrap();
    let last = size.last().unwrap().as_f64().unwrap();
    assert!((last - 3.0 * 0.55e-3 * 10.0).abs() < 1e-4, "{last}");
    let w = r["warnings"].to_string();
    assert!(w.contains("meet at a point"), "{w}");
    let r =
        run(serde_json::json!({ "field": 1, "method": "geometric", "airy": true, "points": 11 }));
    assert!(!r["warnings"].to_string().contains("meet at a point"));
    let f = r["curves"][0]["fraction"].as_array().unwrap();
    assert!(f.last().unwrap().as_f64().unwrap() > 0.9, "{f:?}");
    let e = a
        .run_json(
            &cx,
            &serde_json::json!({ "method": "geometric", "image": 64 }),
        )
        .unwrap_err();
    assert!(e.to_string().contains("image"), "{e}");
}

/// 瞳が開口で切れた系（理想レンズの後ろ 50 mm の円形の開口が斜めの光束の上側を切る、像面は焦点から 2 mm ずらす）の
/// 回折 MTF は、補間（瞳の縁の近くは線に沿う 1 次元の表）と全部の点の直接追跡で同じ
#[test]
fn clipped_pupil_mtf_interp_matches_direct() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
               XFLN 0 0\nYFLN 0 3\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n\
               SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
               SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 50\n\
               SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 52\n\
               SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let mut s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    s.edit_raw(|rx| {
        rx.surfaces[2].ap = Aperture::Circular {
            min: 0.0,
            max: 4.0,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let f = FieldSel::Index(1);
    let freqs = [0.0, 10.0, 30.0, 60.0, 100.0];
    let w = Waves::One(0);
    let a = analysis::mtf_with(&s, f, w, Some(128), &freqs, analysis::MtfMethod::Interp).unwrap();
    let b = analysis::mtf_with(&s, f, w, Some(128), &freqs, analysis::MtfMethod::Direct).unwrap();
    let d = (0..freqs.len())
        .map(|k| (a.tan[k] - b.tan[k]).abs().max((a.sag[k] - b.sag[k]).abs()))
        .fold(0.0f64, f64::max);
    // 補間の誤差（1e-6 波以下、なめらかな OPD ではずっと小さい）の分だけ
    assert!(d < 1e-9, "{d:e}");
}

/// 球欠と子午に当たる瞳の向きが直交しない系（tests/refs/Z2）の回折 MTF は、1 つの補間の格子を両方の向きに置き直しても、
/// 全部の点の直接追跡と同じ。FFT の道も片方の向きずつ求めて、直接の求積と瞳の標本の細かさの差で合う
#[test]
fn skewed_mtf_from_one_grid_matches_direct() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root.join("tests/refs/Z2/system.zmx"), &opt).unwrap();
    let freqs = [0.0, 10.0, 20.0, 40.0];
    for f in (0..s.fields.len()).map(FieldSel::Index) {
        let mtf = |m| analysis::mtf_with(&s, f, Waves::One(0), Some(128), &freqs, m).unwrap();
        let direct = mtf(analysis::MtfMethod::Direct);
        for (m, tol) in [
            // 128 区間の格子の補間の誤差（向きごとに追った格子でも 9e-9）
            (analysis::MtfMethod::Interp, 2e-8),
            (analysis::MtfMethod::Fft, 5e-3),
        ] {
            let a = mtf(m);
            for k in 0..freqs.len() {
                let d = [a.tan[k] - direct.tan[k], a.sag[k] - direct.sag[k]];
                assert!(d.iter().all(|d| d.abs() < tol), "{f:?} {m:?} {k} {d:?}");
            }
        }
    }
}

/// 絞った tests/refs/Z3 の視野 3 は、瞳の縁の狭い所だけに OPD の段差がある（Zernike 面の正規化半径の縁）。間引いた中点の
/// 確かめがその間に落ちても、段差をまたぐ区間は直接追跡に回り、1 つの格子を置き直した MTF は全部の点の直接追跡と同じ
#[test]
fn a_narrow_opd_step_at_the_rim_is_not_interpolated() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut s = zmx::load_with(&root.join("tests/refs/Z3/system.zmx"), &opt).unwrap();
    lensbench_core::iris::stop_down(&mut s, 16.0).unwrap();
    let freqs = [0.0, 8.0, 16.0, 32.0, 48.0];
    for n in [64, 98, 128, 256] {
        let mtf = |m| {
            analysis::mtf_with(&s, FieldSel::Index(2), Waves::One(0), Some(n), &freqs, m).unwrap()
        };
        let direct = mtf(analysis::MtfMethod::Direct);
        let a = mtf(analysis::MtfMethod::Interp);
        for k in 0..freqs.len() {
            let d = [a.tan[k] - direct.tan[k], a.sag[k] - direct.sag[k]];
            assert!(d.iter().all(|d| d.abs() < 1e-9), "{n} {k} {d:?}");
        }
    }
}

/// 超広角の系（tests/aim_wide/W2）の視野 4 は瞳が切れていて、区間の中にも通らない点がある。補間・直接追跡とも周波数 0 の
/// MTF が 1（前は光量を区間の長さの和にしていて、補間で 0.994 だった）
#[test]
fn wide_angle_clipped_mtf_is_one_at_zero() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root.join("tests/aim_wide/W2/system.zmx"), &opt).unwrap();
    // 視野 4（番号は 0 から）
    let f = FieldSel::Index(3);
    let w = Waves::One(s.primary);
    for m in [analysis::MtfMethod::Interp, analysis::MtfMethod::Direct] {
        let r = analysis::mtf_with(&s, f, w, Some(256), &[0.0, 10.0], m).unwrap();
        assert!(
            (r.tan[0] - 1.0).abs() < 1e-12 && (r.sag[0] - 1.0).abs() < 1e-12,
            "{r:?}"
        );
    }
}

/// 系 s の波長と重みを替える（主波長は w[0] の番号）
fn with_waves(s: &System, primary: usize, w: &[(f64, f64)]) -> System {
    let mut s = s.clone();
    s.edit_raw(|rx| {
        rx.wavelengths = w.iter().map(|x| x.0).collect();
        rx.weights = w.iter().map(|x| x.1).collect();
        rx.primary = primary;
        Ok(())
    })
    .unwrap();
    s
}

/// 多色の波面の RMS・Strehl: 同じ光を波長 2 本に分けても値が同じで、重みを 0 に近づけると重み 0 の値に近づく
/// （共通の傾きの当てはめに波長の重みを使わないと、どちらも崩れる）
#[test]
fn polychromatic_wavefront_uses_the_wavelength_weights() {
    use lensbench_analysis::sweep::RmsRef;
    use lensbench_analysis::sweep::{rms, RmsOpts};
    let (a, b, c) = (0.486133, 0.587562, 0.656273);
    for name in ["A0", "D4"] {
        let base = load(name);
        for reference in [RmsRef::Centroid, RmsRef::Chief] {
            for polarization in [false, true] {
                for f in 0..base.fields.len() {
                    let of = |w: &[(f64, f64)]| {
                        let o = RmsOpts {
                            rings: 6,
                            reference,
                            polarization,
                            ..Default::default()
                        };
                        let r = rms(&with_waves(&base, 1, w), FieldSel::Index(f), Waves::All, o);
                        let r = r.unwrap();
                        (r.wfe, r.strehl)
                    };
                    let near = |x: (f64, f64), y: (f64, f64), tol: f64| {
                        assert!(
                            (x.0 / y.0 - 1.0).abs() < tol && (x.1 - y.1).abs() < tol,
                            "{name} {reference:?} 偏光 {polarization} 視野 {f}: {x:?} {y:?}"
                        );
                    };
                    let whole = of(&[(a, 1.0), (b, 1.0), (c, 1.0)]);
                    let split = of(&[(a, 1.0), (b, 1.0), (c, 0.5), (c, 0.5)]);
                    near(split, whole, 1e-9);
                    let faint = of(&[(a, 1.0), (b, 1.0), (c, 1e-9)]);
                    let none = of(&[(a, 1.0), (b, 1.0), (c, 0.0)]);
                    near(faint, none, 1e-6);
                }
            }
        }
    }
}

/// 波長の重みが違う系の多色の波面の RMS（重心の基準、最大の視野）を OpticStudio 26.1 の RMS vs Field と照合する
/// （Gaussian Quadrature、Ray Density 6、Wavelength All）
#[test]
fn polychromatic_wavefront_weights_match_opticstudio() {
    use lensbench_analysis::sweep::{rms, RmsOpts};
    let (a, b, c) = (0.4861327, 0.5875618, 0.6562725);
    // 系、視野の番号（0 始まり）、波長の重み、OpticStudio の値 [波]
    for (name, field, w, want) in [
        ("A0", 2, [1.0, 1.0, 1.0], 0.7810127393087437),
        ("A0", 2, [1.0, 1.0, 0.1], 0.7988950850777208),
        ("A0", 2, [1.0, 2.0, 0.5], 0.78301129723732),
        ("D4", 2, [1.0, 1.0, 1.0], 2.4582197165554844),
        ("D4", 2, [1.0, 1.0, 0.1], 2.7052082637528865),
        ("D4", 2, [1.0, 2.0, 0.5], 2.466328191446664),
    ] {
        let s = with_waves(&load(name), 1, &[(a, w[0]), (b, w[1]), (c, w[2])]);
        let o = RmsOpts {
            rings: 6,
            ..Default::default()
        };
        let got = rms(&s, FieldSel::Index(field), Waves::All, o).unwrap().wfe;
        assert!(
            (got / want - 1.0).abs() < 2e-5,
            "{name} {w:?}: {got} {want}"
        );
    }
}

/// 絞りの一部に光が届かず、瞳に失敗する光線の多い視野（tests/refs/Z1 を近軸エイミングにした視野 3）でも、回折 MTF が
/// 終わり、補間と直接追跡が合う（届かない光線 1 本ごとに反復の上限まで解き直すと、この試験は約 30 秒かかる）
#[test]
fn mtf_with_a_dark_part_of_the_stop() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let mut s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/Z1/system.zmx"), &opt).unwrap();
    s.edit_raw(|p| {
        p.aiming = lensbench_core::system::Aiming::Paraxial;
        Ok(())
    })
    .unwrap();
    let freqs = [10.0, 30.0, 60.0];
    let mtf = |m| {
        analysis::mtf_with(
            &s,
            FieldSel::Index(2),
            Waves::One(s.primary),
            Some(64),
            &freqs,
            m,
        )
        .unwrap()
    };
    let (a, b) = (
        mtf(analysis::MtfMethod::Interp),
        mtf(analysis::MtfMethod::Direct),
    );
    for k in 0..freqs.len() {
        let d = (a.tan[k] - b.tan[k]).abs().max((a.sag[k] - b.sag[k]).abs());
        assert!(d < 1e-6, "{} cycles/mm: {d:e}", freqs[k]);
    }
}
