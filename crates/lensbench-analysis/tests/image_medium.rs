//! 像空間が空気でない系: 像面の後ろの媒質の書き方（空気・同じ媒質・別の媒質）によらず同じ値になり、作動 F 値・回折の目盛り・
//! PSF・MTF が媒質の中の正しい値になる。

use lensbench_analysis::analysis;
use lensbench_analysis::{energy, huygens, psf, Analyses, Cx};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx;
use serde_json::json;

const F0: FieldSel = FieldSel::Index(0);

fn glas(n: f64) -> String {
    if n == 1.0 {
        String::new()
    } else {
        format!("  GLAS ___BLANK 1 0 {n} 0 0 0 0 0 0\n")
    }
}

/// 平凸レンズ（R 30、n 1.5168、後面は平面）の後ろの媒質 n、像面の後ろの媒質 after。後面が平面なので n′·sin θ′ は n によらない
fn plano(n: f64, after: f64, epd: f64, t: f64, field: f64) -> System {
    let raw = zmx::parse_text(&format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD {epd}\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN {field}\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ 5\n{}\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {}\n{}\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{}",
        1.0 / 30.0,
        glas(1.5168),
        t * n,
        glas(n),
        glas(after),
    ))
    .unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn close(a: f64, b: f64, rel: f64, what: &str) {
    assert!((a - b).abs() <= rel * b.abs(), "{what}: {a} {b}");
}

/// 作動 F 値・カットオフ・PSF の画素・Huygens PSF・ストレール比・包囲エネルギーを、像面の後ろの 3 つの書き方と空気の系で比べる
#[test]
fn diffraction_scale_and_fnumber_in_a_medium() {
    let n = 1.5;
    let lam = 0.5875618e-3;
    // 後面が平面なので、軸上の縁の光線の n′·sin θ′ は空気の系と同じ
    let air = plano(1.0, 1.0, 2.0, 54.76, 0.0);
    let na = air
        .try_trace(F0, &[0.0], &[1.0], Some(0), None, false)
        .unwrap()
        .rays[0]
        .lmn[1]
        .abs();
    let fno = 1.0 / (2.0 * na);
    let o = psf::PsfOpts::default();
    let ho = huygens::HuygensOpts::default();
    let pa = psf::psf(&air, F0, Waves::One(0), o).unwrap();
    // 書き方どうしの比較の元
    let base = plano(n, n, 2.0, 54.76, 0.0);
    let wave = |s: &System| analysis::wavefront(s, F0, None, 64, true).unwrap().rms;
    let rms = wave(&base);
    for after in [1.0, n, 1.33] {
        let s = plano(n, after, 2.0, 54.76, 0.0);
        let m = s
            .try_trace(F0, &[0.0], &[1.0], Some(0), None, false)
            .unwrap()
            .rays[0]
            .lmn[1]
            .abs();
        close(m, na / n, 1e-12, "direction in the medium");
        close(
            lensbench_core::report::system_data(&s).wfno,
            fno,
            1e-9,
            "wfno",
        );
        // カットオフは参照球の上の点の向きで決まるので、焦点ずれ・球面収差の分（4e-4）だけ光線の向きと違う
        let c = analysis::mtf_cutoff(&s, F0, 0).unwrap();
        close(c.tan, 2.0 * na / lam, 1e-3, "cutoff tan");
        close(c.sag, 2.0 * na / lam, 1e-3, "cutoff sag");
        close(energy::lambda_f(&s, F0, 0).unwrap(), lam * fno, 1e-3, "λF");
        close(wave(&s), rms, 1e-9, "wavefront rms");
        // OpticStudio 2026 R1.01（同じ 3 つの書き方。どれも同じ値）: WFNO と 128 × 128 の波面の P-V [波]
        close(
            lensbench_core::report::system_data(&s).wfno,
            29.0141346625,
            1e-9,
            "WFNO of OpticStudio",
        );
        let pv = analysis::wavefront(&s, F0, None, 128, true).unwrap().pv;
        close(pv, 0.0035183752, 5e-3, "wavefront P-V of OpticStudio");
        let p = psf::psf(&s, F0, Waves::One(0), o).unwrap();
        close(p.pixel.0, pa.pixel.0, 1e-3, "PSF pixel");
        // 直接積分の Huygens PSF（位相は n·k0·r）と、FFT PSF の目盛りと光量が合う
        let h = huygens::huygens_psf(&s, F0, Waves::One(0), ho).unwrap();
        close(h.pixel.0, p.pixel.0, 1e-9, "Huygens pixel");
        assert!(h.enclosed > 0.95, "{}", h.enclosed);
        close(h.peak, p.peak, 2e-3, "peak");
        let st = energy::strehl(&s, F0, Waves::One(0), None).unwrap();
        close(
            st,
            energy::strehl(&base, F0, Waves::One(0), None).unwrap(),
            1e-9,
            "strehl",
        );
        // 回折 MTF（瞳の自己相関）と Huygens MTF（PSF の変換）
        let f = [0.2 * c.tan, 0.5 * c.tan];
        let a = analysis::mtf(&s, F0, Waves::One(0), None, &f).unwrap();
        let b = huygens::huygens_mtf(&s, F0, Waves::One(0), ho, &f).unwrap();
        for k in 0..2 {
            assert!(
                (a.tan[k] - b.tan[k]).abs() < 0.02,
                "{} {}",
                a.tan[k],
                b.tan[k]
            );
        }
    }
}

/// n′·sin θ′ > 1 の液浸の光は、像面の後ろを空気と書いても像面で全反射しない（像は媒質の中にできる）
#[test]
fn numerical_aperture_above_one_reaches_the_image() {
    // 媒質の中へ集光する単一の面（R 10、n 1.8、楕円面 k = −1/n² で軸上は無収差）
    let n: f64 = 1.8;
    let sys = |after: f64| {
        let raw = zmx::parse_text(&format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 22\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.1\n  CONI {}\n  DISZ {}\n{}\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n{}",
            -1.0 / (n * n),
            10.0 * n / (n - 1.0),
            glas(n),
            glas(after),
        ))
        .unwrap();
        zmx::build(&raw, &Default::default(), &[], None).unwrap()
    };
    let na = |s: &System| {
        let t = s
            .try_trace(F0, &[0.0], &[1.0], Some(0), None, false)
            .unwrap();
        assert!(t.traced(0), "{}", t.rays[0].status.code());
        n * t.rays[0].lmn[1].abs()
    };
    let (a, b) = (na(&sys(1.0)), na(&sys(n)));
    assert_eq!(a, b);
    assert!((1.05..1.2).contains(&a), "{a}");
    let c = analysis::mtf_cutoff(&sys(1.0), F0, 0).unwrap();
    close(c.tan, 2.0 * a / 0.5e-3, 1e-3, "cutoff");
}

/// 面を指定した評価（ガラスの中の面）も同じ目盛り: 平凸レンズの前の面の後ろ（ガラスの中）の像
#[test]
fn evaluating_at_a_surface_inside_glass() {
    let s = plano(1.0, 1.0, 2.0, 54.76, 0.0);
    let at = json!({ "surface": 1, "offset": "focus" });
    let (g, _) = s.image_at(&serde_json::from_value(at).unwrap()).unwrap();
    let m = g
        .try_trace(F0, &[0.0], &[1.0], Some(0), None, false)
        .unwrap()
        .rays[0]
        .lmn[1]
        .abs();
    let c = analysis::mtf_cutoff(&g, F0, 0).unwrap();
    close(c.tan, 2.0 * 1.5168 * m / 0.5875618e-3, 1e-3, "cutoff");
}

/// 視野のある系の子午・球欠と、焦点深度
#[test]
fn off_axis_cutoff_and_depth_of_focus() {
    let n = 1.5;
    let run = |s: &System, p| {
        Analyses::builtin()
            .get("focal-shift")
            .unwrap()
            .run_json(&Cx::new(s), &p)
            .unwrap()
    };
    let air = plano(1.0, 1.0, 2.0, 54.76, 5.0);
    let ca = analysis::mtf_cutoff(&air, F0, 0).unwrap();
    for after in [1.0, n] {
        let s = plano(n, after, 2.0, 54.76, 5.0);
        // 後面で n·sin θ が保たれるので、像面の上の周波数の目盛りも空気の系とほぼ同じ（像面湾曲の焦点ずれの分だけ違う）
        let c = analysis::mtf_cutoff(&s, F0, 0).unwrap();
        close(c.tan, ca.tan, 1e-2, "tan");
        close(c.sag, ca.sag, 1e-2, "sag");
        let b = analysis::mtf_cutoff(&plano(n, n, 2.0, 54.76, 5.0), F0, 0).unwrap();
        close(c.tan, b.tan, 1e-12, "tan between the forms");
        close(c.sag, b.sag, 1e-12, "sag between the forms");
        // 焦点深度 λ0 / (n′ sin²θ′) は、n′ sin θ′ が同じなら媒質の屈折率倍
        let d = |s: &System| {
            run(s, json!({"points": 3}))["diffraction_depth"]
                .as_f64()
                .unwrap()
        };
        close(d(&s), n * d(&air), 1e-9, "depth");
    }
}

/// 値の求まる波長が 1 つも無い focal-shift の幅は NaN（JSON は null）で、−∞ にならない
#[test]
fn focal_shift_range_without_values_is_not_infinite() {
    // 近軸の焦点が求まらない系: 平行平板（パワー 0）
    let raw = zmx::parse_text(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5875618 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let s = zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let out = Analyses::builtin()
        .get("focal-shift")
        .unwrap()
        .run_typed(&Cx::new(&s), &json!({"points": 3}))
        .unwrap();
    let out = out.get::<lensbench_analysis::defs::ShiftOut>().unwrap();
    assert!(out.shift.iter().all(|v| v.is_nan()), "{:?}", out.shift);
    assert!(out.range.is_nan(), "{}", out.range);
}

/// 像空間で光がほぼ平行な系でも、作動 F 値（システムデータと、処方の視野・波長ごと）が桁落ちしない。
/// 向きの差の長さ d = 2 sin(θ/2) から出した sin θ = d·√(1 − d²/4) と比べる
#[test]
fn the_working_fnumber_keeps_its_digits_near_collimation() {
    let sin = |a: [f64; 3], b: [f64; 3]| {
        let d2: f64 = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum();
        (d2 * (1.0 - d2 / 4.0)).sqrt()
    };
    for r in [2e3, 3e4, 7e5, 2e6] {
        let raw = zmx::parse_text(&format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 5\nFWGN 1 1\nWAVM 1 0.5875618 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV {}\n  DISZ 5\n{}\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
            1.0 / r,
            glas(1.5168),
        ))
        .unwrap();
        let s = zmx::build(&raw, &Default::default(), &[], None).unwrap();
        let out = Analyses::builtin()
            .get("prescription")
            .unwrap()
            .run_json(&Cx::new(&s), &json!({}))
            .unwrap();
        for f in 0..2 {
            let t = s
                .try_trace(
                    FieldSel::Index(f),
                    &[0.0, 0.0, 0.0, 1.0, -1.0],
                    &[0.0, 1.0, -1.0, 0.0, 0.0],
                    Some(0),
                    None,
                    false,
                )
                .unwrap();
            let k = |i: usize| sin(t.rays[i].lmn, t.rays[0].lmn);
            let want = [1.0 / (k(1) + k(2)), 1.0 / (k(3) + k(4))];
            let got = &out["fno"][f];
            for (key, want) in ["tan", "sag"].into_iter().zip(want) {
                close(
                    got[key].as_f64().unwrap(),
                    want,
                    1e-8,
                    &format!("R {r} field {f} {key}"),
                );
            }
            if f == 0 {
                let m = (1..5).map(|i| k(i) * k(i)).sum::<f64>() / 4.0;
                let wfno = lensbench_core::report::system_data(&s).wfno;
                close(wfno, 0.5 / m.sqrt(), 1e-8, "wfno");
            }
        }
    }
}
