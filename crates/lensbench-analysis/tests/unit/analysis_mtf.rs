//! `lensbench_analysis::analysis::mtf` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::analysis::mtf::interp::opd_slope_max;
use lensbench_analysis::analysis::*;
use lensbench_core::system::FieldSel;
use lensbench_core::Waves;

#[test]
fn mtf_of_a_perfect_lens_is_the_diffraction_limit() {
    // 無限遠の物体、絞り径 10 mm、焦点距離 100 mm の理想レンズ（F/10）、像は焦点
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
               XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
               SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
               SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 100\n\
               SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let nc = 1.0 / (0.55e-3 * 10.0);
    let freqs: Vec<f64> = (0..10).map(|i| nc * i as f64 / 10.0).collect();
    let m = mtf(&s, FieldSel::Index(0), Waves::All, Some(128), &freqs).unwrap();
    // 遮断周波数は 2 sinθ / λ（sinθ = 5/√(100² + 5²)、F/# からの 1/(λF) より 0.12 % 低い）
    let sin = 5.0 / (100.0f64 * 100.0 + 25.0).sqrt();
    let c = 2.0 * sin / 0.55e-3;
    assert!(
        (m.cutoff.sag - c).abs() / c < 1e-9 && (m.cutoff.tan - c).abs() / c < 1e-9,
        "{:?}",
        m.cutoff
    );
    for (k, &f) in freqs.iter().enumerate() {
        let v: f64 = f / c;
        let ideal = 2.0 / std::f64::consts::PI * (v.acos() - v * (1.0 - v * v).sqrt());
        assert!((m.tan[k] - ideal).abs() < 1e-4, "{v} {} {ideal}", m.tan[k]);
        assert!((m.sag[k] - ideal).abs() < 1e-4, "{v} {} {ideal}", m.sag[k]);
    }
}

#[test]
fn mtf_points_per_shift_match_the_full_count() {
    // 理想レンズ（F/10）の像面を 20 mm ずらす（焦点ずれ約 45 波、自動の n ≈ 290）。周波数ごとに点数を減らした
    // 自動の値と、同じ n で減らさない値は同じ。片方の向きだけ求めても値は同じ
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
               XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n\
               SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
               SURF 1\n  STOP\n  TYPE PARAXIAL\n  CURV 0.0\n  PARM 1 100\n  PARM 2 1\n  DISZ 100\n\
               SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let raw = lensbench_formats::zmx::parse_text(txt).unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let s = lensbench_analysis::sweep::defocus(&s, 20.0).unwrap();
    let freqs = [2.0, 10.0, 60.0];
    for f in 0..2 {
        let fs = FieldSel::Index(f);
        let n = mtf_points(opd_slope_max(&s, fs, 0).unwrap());
        assert!(n >= T.shift_min_n, "{n}");
        let a = mtf(&s, fs, Waves::All, None, &freqs).unwrap();
        let b = mtf(&s, fs, Waves::All, Some(n), &freqs).unwrap();
        let t = mtf_only(&s, fs, Waves::All, None, &freqs, MtfMethod::Auto, Some(1)).unwrap();
        let g = mtf_only(&s, fs, Waves::All, None, &freqs, MtfMethod::Auto, Some(0)).unwrap();
        for k in 0..freqs.len() {
            assert!(
                (a.tan[k] - b.tan[k]).abs() < 1e-8,
                "{f} {k} {} {}",
                a.tan[k],
                b.tan[k]
            );
            assert!(
                (a.sag[k] - b.sag[k]).abs() < 1e-8,
                "{f} {k} {} {}",
                a.sag[k],
                b.sag[k]
            );
            assert_eq!(t.tan[k], a.tan[k]);
            assert_eq!(g.sag[k], a.sag[k]);
        }
    }
}
