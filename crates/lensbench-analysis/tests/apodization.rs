//! 瞳の振幅: アポダイゼーション（.zmx の GFAC 係数 種類）と膜・偏光の振幅を、解析的に分かる場合と
//! OpticStudio 26.1 の実測値で確かめる。
//! - ガウスの瞳（係数 G が大きく縁で切れない）の PSF はガウス I(x)/I(0) = exp(−2π² a² x² / G)（a は瞳の座標から
//!   像の位相への係数）、MTF は自己相関 exp(−G d² / 2)（d は瞳のずれ = 2ν / 遮断周波数）
//! - Cosine Cubed の振幅は物点から入射瞳の点への向きの (cos θ / cos θ₀)^{3/2}、無限遠物体では一様
//! - 一様なら振幅を入れる前とビット単位で同じ、理想レンズだけの系の膜・偏光の振幅は 1

use lensbench_analysis::analysis::{self, MtfMethod};
use lensbench_analysis::huygens::{huygens_psf, huygens_psf_with, HuygensOpts};
use lensbench_analysis::psf::{self, PsfOpts};
use lensbench_analysis::pupil_amp::PolAmp;
use lensbench_core::coating::Coatings;
use lensbench_core::pupil::{ApodMap, Apodization};
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx;
use std::f64::consts::PI;

/// 理想レンズ（f 100、入射瞳径 10、λ 0.55 µm）。obj が有限なら物体距離 [mm]（像面は結像の位置）
fn ideal(extra: &str, obj: Option<f64>) -> System {
    let (d0, d2) = match obj {
        None => ("INFINITY".to_string(), 100.0),
        Some(u) => (u.to_string(), 1.0 / (1.0 / 100.0 - 1.0 / (u + 10.0))),
    };
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n{extra}\
XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ {d0}\n\
SURF 1\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ {d2}\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap()
}

#[test]
fn zmx_apodization_is_read_and_written() {
    assert_eq!(ideal("", None).apodization, Apodization::Uniform);
    // OpticStudio 26.1 が書く形 GFAC 係数 種類（Gaussian 1.5 → GFAC 1.5 1、Cosine Cubed → GFAC 0 2）
    let s = ideal("GFAC 2.5 1\n", None);
    assert_eq!(s.apodization, Apodization::Gaussian(2.5));
    assert_eq!(
        ideal("GFAC 1.5 1\n", None).apodization,
        Apodization::Gaussian(1.5)
    );
    assert_eq!(
        ideal("GFAC 0 2\n", None).apodization,
        Apodization::CosineCubed
    );
    assert_eq!(ideal("GFAC 0 0\n", None).apodization, Apodization::Uniform);
    // 種類を変えても係数は残る（一様のまま）
    assert_eq!(
        ideal("GFAC 2.25 0\n", None).apodization,
        Apodization::Uniform
    );
    // 書き出して読み直す
    for a in [
        Apodization::Uniform,
        Apodization::Gaussian(0.75),
        Apodization::CosineCubed,
    ] {
        let mut t = s.clone();
        t.edit_raw(|rx| {
            rx.apodization = a;
            Ok(())
        })
        .unwrap();
        let text = lensbench_formats::zmx_write::write(&t).unwrap();
        let r = zmx::build(
            &zmx::parse_text(&text).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap();
        assert_eq!(r.apodization, a, "{text}");
    }
    // 知らない種類・負の係数は誤り
    let bad = |e: &str| {
        let t = format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\n{e}WAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  DISZ INFINITY\nSURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ 100\nSURF 2\n  TYPE STANDARD\n"
        );
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .is_err()
    };
    assert!(bad("GFAC 0 7\n"));
    assert!(bad("GFAC -2 1\n"));
}

#[test]
fn gaussian_pupil_psf_is_gaussian() {
    // G = 16: 縁の振幅は e^−16 で切れの影響は 1e-6 より小さい（G = 6 では 2e-3 ずれる）。像の格子の点 m
    // （既定の間隔 Δ = 1/(4a)）で I/I(0) = exp(−2π² a² (mΔ)² / G) = exp(−π² m² / (8 G))
    let g = 16.0;
    let s = ideal(&format!("GFAC {g} 1\n"), None);
    let f0 = FieldSel::Index(0);
    let o = PsfOpts {
        pupil: Some(128),
        image: 64,
        ..Default::default()
    };
    let p = psf::psf(&s, f0, Waves::All, o).unwrap();
    let ho = HuygensOpts {
        pupil: Some(128),
        image: 64,
        pixel: None,
        exact: false,
        device: lensbench_analysis::huygens::HuygensDevice::Cpu,
    };
    let h = huygens_psf(&s, f0, Waves::All, ho).unwrap();
    let c = 32;
    let (i0, h0) = (p.i[c][c], h.i[c][c]);
    for m in 1..12 {
        let want = (-PI * PI * (m * m) as f64 / (8.0 * g)).exp();
        let (ex, ey) = (p.i[c][c + m] / i0, p.i[c + m][c] / i0);
        assert!(
            (ex - want).abs() < 1e-6 && (ey - want).abs() < 1e-6,
            "FFT m {m}: {ex} {ey} {want}"
        );
        // Huygens は理想レンズの F/10 の非近軸の分だけ違う
        let hx = h.i[c][c + m] / h0;
        assert!((hx - want).abs() < 3e-3, "Huygens m {m}: {hx} {want}");
    }
    // 中心の値は収差のない同じ瞳（振幅込み）で 1
    assert!((p.peak - 1.0).abs() < 1e-9 && (h.peak - 1.0).abs() < 1e-3);
    // 振幅つきの全光量: 格子に入った光量の割合は 1 に近い（ガウスの裾は格子の中）
    assert!(p.enclosed > 0.999, "{}", p.enclosed);
}

#[test]
fn gaussian_pupil_mtf_is_the_gaussian_autocorrelation() {
    // G = 10: MTF(ν) = exp(−G d² / 2)、d = 2ν / 遮断周波数（縁の切れは e^−9.8 以下）
    let g = 10.0;
    let s = ideal(&format!("GFAC {g} 1\n"), None);
    let f0 = FieldSel::Index(0);
    let cut = analysis::mtf_cutoff(&s, f0, 0).unwrap().sag;
    let fr: Vec<f64> = (1..6).map(|k| cut * k as f64 / 20.0).collect();
    for method in [MtfMethod::Auto, MtfMethod::Direct, MtfMethod::Fft] {
        let m = analysis::mtf_with(&s, f0, Waves::All, Some(64), &fr, method).unwrap();
        for (k, &nu) in fr.iter().enumerate() {
            let d = 2.0 * nu / cut;
            let want = (-g * d * d / 2.0).exp();
            assert!(
                (m.sag[k] - want).abs() < 1e-3 && (m.tan[k] - want).abs() < 1e-3,
                "{method:?} {nu:.1}: {} {} {want}",
                m.sag[k],
                m.tan[k]
            );
        }
    }
    // 一様の瞳より中域で低い
    let u = analysis::mtf(&ideal("", None), f0, Waves::All, Some(64), &fr).unwrap();
    let m = analysis::mtf(&s, f0, Waves::All, Some(64), &fr).unwrap();
    assert!(m.sag[2] < u.sag[2] - 0.1);
}

#[test]
fn gaussian_psf_transform_is_its_mtf() {
    // 振幅つきでも PSF のフーリエ変換が回折 MTF（G = 1: 縁で振幅 1/e、切れも効く）
    let s = ideal("GFAC 1 1\n", None);
    let f0 = FieldSel::Index(0);
    let p = psf::psf(
        &s,
        f0,
        Waves::All,
        PsfOpts {
            image: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let cut = analysis::mtf_cutoff(&s, f0, 0).unwrap().sag;
    let fr: Vec<f64> = (1..10).map(|k| cut * k as f64 / 10.0).collect();
    let m = analysis::mtf(&s, f0, Waves::All, None, &fr).unwrap();
    let tot: f64 = p.i.data().iter().sum::<f64>() / p.enclosed;
    for (k, &nu) in fr.iter().enumerate() {
        let (mut re, mut im) = (0.0, 0.0);
        for (ix, &x) in p.i.x().iter().enumerate() {
            let col: f64 = p.i.rows().map(|r| r[ix]).sum();
            re += col * (2.0 * PI * nu * x).cos();
            im += col * (2.0 * PI * nu * x).sin();
        }
        let t = re.hypot(im) / tot;
        assert!((t - m.sag[k]).abs() < 1e-3, "{nu:.1}: {t} {}", m.sag[k]);
    }
}

#[test]
fn cosine_cubed_follows_the_object_point_geometry() {
    // 有限物体（物体距離 200、入射瞳は面 1 から 10 = 絞り）: 軸上の物点から入射瞳の縁への cos θ = L / √(L² + r²)
    let s = ideal("GFAC 0 2\n", Some(200.0));
    let a = ApodMap::new(&s, FieldSel::Index(0)).unwrap();
    let p = s.paraxial();
    let (l, r) = (p.enpp + 200.0, 0.5 * p.epd);
    assert!((a.amp(0.0, 0.0) - 1.0).abs() < 1e-12);
    for &(px, py) in &[(1.0, 0.0), (0.0, -1.0), (0.6, 0.6)] {
        let q: f64 = px * px + py * py;
        let c = l / (l * l + q * r * r).sqrt();
        let want = c.powf(1.5);
        assert!(
            (a.amp(px, py) - want).abs() < 1e-9,
            "{px} {py}: {}",
            a.amp(px, py)
        );
    }
    // 軸外の物点では、物点の側の縁の方が明るい（物点に近い）
    let a1 = ApodMap::new(&s, FieldSel::Index(1)).unwrap();
    assert!((a1.amp(0.0, 0.0) - 1.0).abs() < 1e-9);
    let (up, down) = (a1.amp(0.0, 1.0), a1.amp(0.0, -1.0));
    assert!(up != down, "{up} {down}");
    // 無限遠物体では一様
    let si = ideal("GFAC 0 2\n", None);
    assert!(ApodMap::new(&si, FieldSel::Index(1)).unwrap().is_uniform());
    // PSF・MTF も一様の瞳と同じ
    let f = FieldSel::Index(0);
    let o = PsfOpts {
        pupil: Some(32),
        image: 32,
        ..Default::default()
    };
    let p0 = psf::psf(&ideal("", None), f, Waves::All, o).unwrap();
    let p1 = psf::psf(&si, f, Waves::All, o).unwrap();
    assert_eq!(p0.i.data(), p1.i.data());
}

#[test]
fn coating_amplitude_of_an_ideal_lens_is_one() {
    // 理想レンズと空気だけの系は膜・境界がないので、膜・偏光の振幅は 1（PSF は振幅なしとほぼ同じ）
    let s = ideal("", None);
    let f0 = FieldSel::Index(0);
    let co = Coatings::for_system(&s).unwrap();
    let pa = PolAmp::new(&s, f0, &[0], &co, 9, None).unwrap();
    use lensbench_core::pupil::PupilAmp;
    for &(x, y) in &[(0.0, 0.0), (0.7, 0.0), (0.3, -0.5)] {
        // 格子の補間の丸め（1e-9 程度）だけ
        assert!(
            (pa.amp(0, x, y) - 1.0).abs() < 1e-8,
            "{x} {y} {}",
            pa.amp(0, x, y)
        );
    }
    let o = PsfOpts {
        pupil: Some(32),
        image: 32,
        ..Default::default()
    };
    let p0 = psf::psf(&s, f0, Waves::All, o).unwrap();
    let p1 = psf::psf_with(&s, f0, Waves::All, o, Some(&pa)).unwrap();
    let d =
        p0.i.data()
            .iter()
            .zip(p1.i.data())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
    assert!(d < 1e-8, "{d}");
}

#[test]
fn polarization_amplitude_of_a_lossless_finite_conjugate_system_is_one() {
    // 有限物体では物体空間の光線が瞳の上で傾く。入射の偏光は光線に垂直な面へ射影してから追跡するので、損失のない系の
    // 透過率は射影した後の強度で割って 1（射影の cos² の分だけ小さく出さない）。斜めの直線偏光は kx·Ex + ky·Ey の項も効く
    // 面 1 を X 軸まわりに 20° 傾けた座標ブレークにした版（物体の座標系が大域座標から回る。入射の偏光は物体の座標系で測る）
    let t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 0\n\
XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 15\n\
SURF 1\n  TYPE COORDBRK\n  PARM 3 20\n  DISZ 10\n\
SURF 2\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ 40\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let tilted = zmx::build(&zmx::parse_text(t).unwrap(), &Default::default(), &[], None).unwrap();
    for s in [ideal("", Some(15.0)), tilted] {
        check_lossless(&s);
    }
}

fn check_lossless(s: &System) {
    use lensbench_core::coating::C64;
    use lensbench_core::pupil::PupilAmp;
    let co = Coatings::for_system(s).unwrap();
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let pols = [
        None,
        Some([C64::new(1.0, 0.0), C64::new(0.0, 0.0)]),
        Some([C64::new(0.0, 0.0), C64::new(1.0, 0.0)]),
        Some([C64::new(h, 0.0), C64::new(h, 0.0)]),
        Some([C64::new(h, 0.0), C64::new(0.0, h)]),
    ];
    for f in [FieldSel::Index(0), FieldSel::Index(1)] {
        for pol in pols {
            let pa = PolAmp::new(s, f, &[0], &co, 9, pol).unwrap();
            for &(x, y) in &[(0.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.6, 0.6)] {
                let a = pa.amp(0, x, y);
                assert!((a - 1.0).abs() < 1e-6, "{f:?} {pol:?} ({x}, {y}): {a}");
            }
        }
    }
}

#[test]
fn coating_amplitude_of_an_uncoated_singlet_drops_at_the_rim() {
    // 膜のないガラスの単レンズ: 境界の Fresnel の透過で振幅は 1 より小さく、縁（入射角が大きい）でさらに下がる。
    // 偏光なしの振幅は x・y の偏光の透過率の平均の平方根
    let t = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 20\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.02\n  DISZ 48\n\
SURF 3\n  TYPE STANDARD\n";
    let s = zmx::build(&zmx::parse_text(t).unwrap(), &Default::default(), &[], None).unwrap();
    let f0 = FieldSel::Index(0);
    let co = Coatings::for_system(&s).unwrap();
    let pa = PolAmp::new(&s, f0, &[0], &co, 9, None).unwrap();
    use lensbench_core::pupil::PupilAmp;
    let c = pa.amp(0, 0.0, 0.0);
    // 垂直入射の 2 面の透過 (1 − R)²、R = ((n − 1)/(n + 1))² = 0.04
    assert!((c - 0.96).abs() < 2e-3, "{c}");
    let e = pa.amp(0, 1.0, 0.0);
    assert!(e < c && e > 0.8, "{e} {c}");
    // MTF・PSF に入る（振幅が下がる縁の分だけ MTF が変わる）
    let fr = [20.0, 40.0];
    let m0 = analysis::mtf(&s, f0, Waves::All, Some(32), &fr).unwrap();
    let m1 = analysis::mtf_amp(
        &s,
        f0,
        Waves::All,
        Some(32),
        &fr,
        MtfMethod::Auto,
        None,
        Some(&pa),
        Default::default(),
    )
    .unwrap();
    assert!(m0
        .sag
        .iter()
        .zip(&m1.sag)
        .any(|(a, b)| (a - b).abs() > 1e-6));
}

/// 波長ごとに一定の振幅 c_w を返す膜・偏光の振幅
struct PerWave(Vec<f64>);

impl lensbench_core::pupil::PupilAmp for PerWave {
    fn amp(&self, w: usize, _px: f64, _py: f64) -> f64 {
        self.0[w]
    }
}

/// 多色の Huygens PSF も、膜・偏光の振幅の透過した光量の割合（ここでは c_w²）を波長の重みに掛ける: 振幅 c_w の多色は
/// 振幅 1 で重みを c_w² 倍した系と同じ
#[test]
fn huygens_polychromatic_weights_include_the_transmitted_power() {
    // 理想レンズ（f 100、入射瞳径 10）、3 波長
    let s = zmx::build(
        &zmx::parse_text(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 3 0 0 0\n\
XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.55 1\nWAVM 2 0.75 1\nWAVM 3 0.45 2\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\nSURF 1\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ 100\nSURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        )
        .unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap();
    assert_eq!(s.wavelengths.len(), 3);
    let c = vec![0.9, 0.5, 0.7];
    let mut t = s.clone();
    t.edit_raw(|p| {
        for (w, ci) in p.weights.iter_mut().zip(&c) {
            *w *= ci * ci;
        }
        Ok(())
    })
    .unwrap();
    let f = FieldSel::Index(1);
    let ho = HuygensOpts {
        pupil: Some(32),
        image: 32,
        pixel: None,
        exact: false,
        device: lensbench_analysis::huygens::HuygensDevice::Cpu,
    };
    let h = huygens_psf_with(&s, f, Waves::All, ho, Some(&PerWave(c.clone()))).unwrap();
    let h1 = huygens_psf_with(&t, f, Waves::All, ho, Some(&PerWave(vec![1.0; 3]))).unwrap();
    let h0 = huygens_psf_with(&s, f, Waves::All, ho, Some(&PerWave(vec![1.0; 3]))).unwrap();
    let (mut d1, mut d0): (f64, f64) = (0.0, 0.0);
    for ((a, b), z) in h.i.data().iter().zip(h1.i.data()).zip(h0.i.data()) {
        d1 = d1.max((a - b).abs());
        d0 = d0.max((a - z).abs());
    }
    assert!(d1 < 1e-12 * h1.peak, "{d1}");
    assert!(d0 > 1e-4 * h0.peak, "the weights must change the PSF: {d0}");
}

/// 射出瞳が求まらない系（偏心した球の面に軸上の光線が届かない）: Huygens PSF も OPD と同じ誤りを返し、平面の基準に
/// 黙って切り替えない
#[test]
fn huygens_without_an_exit_pupil_is_the_opd_error() {
    let s = zmx::build(
        &zmx::parse_text(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n\
SURF 2\n  TYPE COORDBRK\n  PARM 2 50\n  DISZ 0\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.1\n  DISZ 50\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        )
        .unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap();
    let f = FieldSel::Index(0);
    let e1 = analysis::opd(&s, f, &[0.0], &[0.0], None, true)
        .err()
        .map(|e| e.to_string());
    let ho = HuygensOpts {
        pupil: Some(16),
        image: 16,
        pixel: None,
        exact: false,
        device: lensbench_analysis::huygens::HuygensDevice::Cpu,
    };
    let e2 = huygens_psf(&s, f, Waves::All, ho)
        .err()
        .map(|e| e.to_string());
    assert!(s.exit_pupil().is_nan());
    assert!(e1.is_some() && e1 == e2, "{e1:?} {e2:?}");
}

/// アポダイゼーションは幾何の解析の光線の重みにも入る: スポット・幾何 MTF は強度 A²、波面の RMS は振幅 A
/// （OpticStudio のガウス求積の RSCE・GMTT は A²、RWCE は A）。
/// 焦点から 1 mm ずらした理想レンズ（F/50）の光線の着地点は瞳の座標に比例するので、ガウスの瞳（係数 G = 8、縁で
/// 強度 e^{−16}）のスポットは標準偏差 σ = c / (2√G) のガウス（c は瞳の縁の高さ）: RMS 半径 c / √(2G)、幾何 MTF は
/// exp(−2π² σ² ν²)。波面 W = W_d ρ² の重みは u = ρ² について e^{−G u}（[0, 1] で切った指数分布）なので、RMS は
/// W_d √(1/G² − 1/(4 sinh²(G/2)))（一様なら W_d / √12）。c と W_d は一様の値から求める。
/// 一様なら重みを入れる前とビット単位で同じ（Uniform と Gaussian(0) が同じ）
#[test]
fn apodization_weights_the_geometric_analyses() {
    let base = |extra: &str| {
        let t = format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 2\nFTYP 0 0 1 1 0 0 0\n{extra}\
YFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 100\n  DISZ 101\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        );
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
    };
    let (u, g) = (base(""), base("GFAC 8 1\n"));
    assert_eq!(g.apodization, Apodization::Gaussian(8.0));
    let f = FieldSel::Index(0);
    let o = lensbench_analysis::sweep::RmsOpts {
        rings: 20,
        ..Default::default()
    };
    let (ru, rg) = (
        lensbench_analysis::sweep::rms(&u, f, Waves::One(0), o).unwrap(),
        lensbench_analysis::sweep::rms(&g, f, Waves::One(0), o).unwrap(),
    );
    let c = ru.spot * 2f64.sqrt();
    let gg = 8.0f64;
    let want = c / (2.0 * gg).sqrt();
    println!(
        "RMS spot: uniform {} gauss {} want {want}",
        ru.spot, rg.spot
    );
    assert!((rg.spot / want - 1.0).abs() < 1e-3, "{} {want}", rg.spot);
    let wd = ru.wfe * 12f64.sqrt();
    let want_w = wd * (1.0 / (gg * gg) - 1.0 / (4.0 * (gg / 2.0).sinh().powi(2))).sqrt();
    println!(
        "RMS wavefront: uniform {} gauss {} want {want_w}",
        ru.wfe, rg.wfe
    );
    assert!((rg.wfe / want_w - 1.0).abs() < 2e-3, "{} {want_w}", rg.wfe);
    // スポットの解析も同じ重み
    let sp = analysis::spot(&g, f, Waves::One(0), 20).unwrap();
    assert!((sp.rms_centroid / rg.spot - 1.0).abs() < 1e-12);
    // 幾何 MTF
    let sigma = c / (2.0 * gg.sqrt());
    let freqs = [50.0, 100.0, 200.0];
    let m = psf::geometric_mtf(&g, f, Waves::One(0), 64, &freqs, false).unwrap();
    for (i, &nu) in freqs.iter().enumerate() {
        let want = (-2.0 * PI * PI * sigma * sigma * nu * nu).exp();
        println!("geometric MTF {nu}: {} {} want {want}", m.tan[i], m.sag[i]);
        assert!((m.tan[i] - want).abs() < 2e-3 && (m.sag[i] - want).abs() < 2e-3);
    }
    // 一様（Gaussian(0)）はビット単位で同じ
    let z = base("GFAC 0 1\n");
    let rz = lensbench_analysis::sweep::rms(&z, f, Waves::One(0), o).unwrap();
    assert_eq!(rz.spot.to_bits(), ru.spot.to_bits());
    assert_eq!(rz.wfe.to_bits(), ru.wfe.to_bits());
    let mu = psf::geometric_mtf(&u, f, Waves::One(0), 64, &freqs, false).unwrap();
    let mz = psf::geometric_mtf(&z, f, Waves::One(0), 64, &freqs, false).unwrap();
    assert_eq!(mu.tan, mz.tan);
}

/// 両凸レンズ 1 枚（モデルガラス、軸外 3° にコマ・非点）。extra は .zmx のシステムの行
fn biconvex(extra: &str) -> System {
    let t = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 2 1 0 0 0\nXFLN 0 1\nYFLN 0 3\n\
FWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\n{extra}SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.03333333333333333\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5168 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.0125\n  DISZ 40.6\nSURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    );
    zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    )
    .unwrap()
}

/// 重み w の最小二乗で v から 1・x・y を引いた残りの、重み w の RMS（正規方程式をその場で解く。照合用）
fn tilt_removed_rms(p: &[(f64, f64, f64, f64)]) -> f64 {
    let (mut g, mut b) = (vec![vec![0.0; 3]; 3], vec![0.0; 3]);
    for &(x, y, v, w) in p {
        let r = [1.0, x, y];
        for i in 0..3 {
            b[i] += w * r[i] * v;
            for j in 0..3 {
                g[i][j] += w * r[i] * r[j];
            }
        }
    }
    let c = lensbench_core::linalg::solve_or_zero(g, b);
    let sw: f64 = p.iter().map(|q| q.3).sum();
    let s: f64 = p
        .iter()
        .map(|&(x, y, v, w)| w * (v - c[0] - c[1] * x - c[2] * y).powi(2))
        .sum();
    (s / sw).sqrt()
}

/// 波面マップと Zernike の RMS・ストレール比は瞳の振幅 A で重みを付ける（OpticStudio の Wavefront Map・Zernike の
/// 「光線の積分」も A）。係数・P-V・当てはめの残りには入れない（OpticStudio も同じ）。
/// 焦点をずらした理想レンズの波面 W_d ρ² で、振幅の重みの RMS は W_d √(1/G² − 1/(4 sinh²(G/2)))、一様なら W_d / √12
#[test]
fn wavefront_and_zernike_rms_are_apodized() {
    let zern = |s: &System, f: usize| {
        analysis::zernike(
            s,
            FieldSel::Index(f),
            None,
            analysis::ZernKind::Standard,
            37,
            64,
            false,
        )
        .unwrap()
    };
    let wave = |s: &System, f: usize, n: usize| {
        analysis::wavefront(s, FieldSel::Index(f), None, n, false).unwrap()
    };
    let defocus = |extra: &str| {
        let mut s = ideal(extra, None);
        s.edit(|r| {
            r.surfaces[2].t += 1.0;
            Ok(())
        })
        .unwrap();
        s
    };
    let wd = wave(&defocus(""), 0, 256).pv;
    for gg in [1.5f64, 3.0] {
        let want = wd * (1.0 / (gg * gg) - 1.0 / (4.0 * (gg / 2.0).sinh().powi(2))).sqrt();
        let got = wave(&defocus(&format!("GFAC {gg} 1\n")), 0, 256).rms;
        println!("G {gg}: {got} want {want}");
        assert!((got / want - 1.0).abs() < 5e-3, "G {gg}: {got} {want}");
    }

    // 収差のある軸外: ガウス求積の RMS（rms の解析）と、主光線・重心の両方で合う
    let u = biconvex("");
    for gg in ["1.5", "3"] {
        let g = biconvex(&format!("GFAC {gg} 1\n"));
        for f in 0..2 {
            let (z, zu) = (zern(&g, f), zern(&u, f));
            let (w, wu) = (wave(&g, f, 64), wave(&u, f, 64));
            let rms = |r| {
                let o = lensbench_analysis::sweep::RmsOpts {
                    rings: 12,
                    reference: r,
                    ..Default::default()
                };
                lensbench_analysis::sweep::rms(&g, FieldSel::Index(f), Waves::One(0), o)
                    .unwrap()
                    .wfe
            };
            use lensbench_analysis::sweep::RmsRef;
            let (ch, ce) = (rms(RmsRef::Chief), rms(RmsRef::Centroid));
            println!(
                "G {gg} field {f}: chief {} {} {ch}, centroid {} {ce} (uniform {} {})",
                w.rms, z.rms_chief, z.rms_centroid, zu.rms_chief, zu.rms_centroid
            );
            assert!((w.rms / ch - 1.0).abs() < 1e-2);
            assert!((z.rms_chief / w.rms - 1.0).abs() < 1e-12);
            assert!((z.rms_centroid / ce - 1.0).abs() < 1e-2);
            assert!((zu.rms_chief / z.rms_chief - 1.0).abs() > 0.05);
            // 傾きの当てはめにも重みを入れた定義そのもの
            let ax = w.w.x();
            let map = w.w.to_rows();
            let mut p = Vec::new();
            for (iy, row) in map.iter().enumerate() {
                for (ix, &v) in row.iter().enumerate() {
                    if v.is_finite() {
                        let (x, y) = (ax[ix], ax[iy]);
                        let a = (-gg.parse::<f64>().unwrap() * (x * x + y * y)).exp();
                        p.push((x, y, v, a));
                    }
                }
            }
            assert!((z.rms_centroid / tilt_removed_rms(&p) - 1.0).abs() < 1e-9);
            assert_eq!(z.variance, z.rms_centroid * z.rms_centroid);
            assert_eq!(z.strehl, (-(2.0 * PI * z.rms_centroid).powi(2)).exp());
            // 重みを入れないもの
            assert_eq!(z.coef, zu.coef);
            assert_eq!((z.pv, z.pv_centroid), (zu.pv, zu.pv_centroid));
            assert_eq!((z.rms_fit, z.max_fit), (zu.rms_fit, zu.max_fit));
            assert_eq!(w.pv, wu.pv);
        }
    }
}

/// 部分開口の Zernike の RMS の重みは、部分開口の座標でなく瞳全体の座標の振幅
#[test]
fn subaperture_zernike_rms_uses_the_full_pupil_amplitude() {
    let g = biconvex("GFAC 3 1\n");
    let f = FieldSel::Index(1);
    let sub = [0.4, -0.2, 0.5];
    let z = analysis::zernike_with(
        &g,
        f,
        None,
        analysis::ZernKind::Standard,
        15,
        64,
        false,
        0.0,
        &analysis::ZernOpts {
            sub: Some(sub),
            ..Default::default()
        },
    )
    .unwrap();
    let ax = analysis::wavefront_grid(64);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for &b in &ax {
        for &a in &ax {
            if a * a + b * b <= 1.0 + 1e-9 {
                x.push(sub[0] + sub[2] * a);
                y.push(sub[1] + sub[2] * b);
            }
        }
    }
    let o = analysis::opd(&g, f, &x, &y, None, false).unwrap();
    let p: Vec<_> = (0..x.len())
        .map(|i| {
            (
                x[i],
                y[i],
                o.opd[i],
                (-3.0 * (x[i] * x[i] + y[i] * y[i])).exp(),
            )
        })
        .collect();
    let want = tilt_removed_rms(&p);
    assert!(
        (z.rms_centroid / want - 1.0).abs() < 1e-9,
        "{} {want}",
        z.rms_centroid
    );
}

/// アポダイゼーションの無い系の RMS は、重みの無い式とビット単位で同じ
#[test]
fn uniform_pupil_rms_is_the_plain_mean() {
    let s = biconvex("");
    for f in 0..2 {
        let w = analysis::wavefront(&s, FieldSel::Index(f), None, 64, false).unwrap();
        let v: Vec<f64> =
            w.w.to_rows()
                .concat()
                .into_iter()
                .filter(|x| x.is_finite())
                .collect();
        let n = v.len() as f64;
        let mean = v.iter().sum::<f64>() / n;
        let rms = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
        assert_eq!(w.rms.to_bits(), rms.to_bits());
        let z = analysis::zernike(
            &s,
            FieldSel::Index(f),
            None,
            analysis::ZernKind::Standard,
            37,
            64,
            false,
        )
        .unwrap();
        assert_eq!(z.rms_chief.to_bits(), rms.to_bits());
        let ax = w.w.x();
        let (mut q, mut m) = (vec![Vec::new(); 3], 0);
        for (iy, row) in w.w.to_rows().iter().enumerate() {
            for (ix, x) in row.iter().enumerate() {
                if x.is_finite() {
                    q[0].push(1.0);
                    q[1].push(ax[ix]);
                    q[2].push(ax[iy]);
                    m += 1;
                }
            }
        }
        let t = lensbench_core::linalg::lstsq_cols(q.concat(), m, &v);
        let ss: f64 = (0..m)
            .map(|i| {
                let r = v[i] - (t[0] + q[1][i] * t[1] + q[2][i] * t[2]);
                r * r
            })
            .sum();
        assert_eq!(z.rms_centroid.to_bits(), (ss / n).sqrt().to_bits());
    }
}

/// 相対照度・実効 F 値の射影立体角は、アポダイゼーションの光量 A² で重みを付ける
/// - 理想レンズ（f 100、F/10）の軸上: sin²θ = c²u / (1 + c²u)（u = ρ²、c = 0.05）なので ∫ e^{−2Gu} π d(sin²θ)
/// - 面の開口でけられる軸外: 視野の光線の格子の向きの差から直に足した値
/// - 係数が 0 に近づくと一様の値（縁の多角形の面積）に続く
#[test]
fn relative_illumination_is_apodized() {
    use lensbench_analysis::illum::{effective_fno, exit_cone, relative_illumination};
    let axis = FieldSel::Norm(0.0, 0.0);
    for gg in [1.5f64, 3.0, 20.0] {
        let s = ideal(&format!("GFAC {gg} 1\n"), None);
        let c2 = 0.05f64.powi(2);
        let n = 20000;
        let want: f64 = (0..n)
            .map(|i| {
                let u = (i as f64 + 0.5) / n as f64;
                PI * (-2.0 * gg * u).exp() * c2 / (1.0 + c2 * u).powi(2) / n as f64
            })
            .sum();
        let got = exit_cone(&s, axis, 0, 64).unwrap();
        println!("G {gg}: {got} want {want}");
        assert!((got / want - 1.0).abs() < 1e-5, "G {gg}: {got} {want}");
        let f = effective_fno(&s, axis, 0, 64).unwrap();
        assert!((f - 0.5 / (want / PI).sqrt()).abs() < 1e-4 * f);
    }

    // レンズ（絞り）の 50 mm 前の半径 6 の開口。5° の光束は 4.4 mm ずれて片側がけられる
    let clipped = |g: f64| {
        let mut s = ideal(&format!("GFAC {g} 1\n"), None);
        s.edit(|r| {
            r.fields[1].y = 5.0;
            r.surfaces[1].t = 50.0;
            r.surfaces[1].ap = lensbench_core::surface::Aperture::Circular {
                min: 0.0,
                max: 6.0,
                dx: 0.0,
                dy: 0.0,
                hdx: 0.0,
                hdy: 0.0,
            };
            Ok(())
        })
        .unwrap();
        s
    };
    let f = FieldSel::Index(1);
    // 格子の光線の向きの差から: Σ A² |∂(L, M)/∂(px, py)|
    let direct = |s: &System, f: FieldSel| -> f64 {
        let (n, d) = (201, 1e-3);
        let map = ApodMap::new(s, f).unwrap();
        let mut sum = 0.0;
        let (mut x, mut y) = (Vec::new(), Vec::new());
        for i in 0..n {
            for j in 0..n {
                let (a, b) = (
                    2.0 * (i as f64 + 0.5) / n as f64 - 1.0,
                    2.0 * (j as f64 + 0.5) / n as f64 - 1.0,
                );
                if a * a + b * b < 1.0 {
                    x.extend([a, a + d, a]);
                    y.extend([b, b, b + d]);
                }
            }
        }
        let t = s.try_trace(f, &x, &y, Some(0), None, false).unwrap();
        for k in (0..x.len()).step_by(3) {
            if t.ok(k) && t.ok(k + 1) && t.ok(k + 2) {
                let u = |i: usize| t.rays[k + i].lmn;
                let (a, b, c) = (u(0), u(1), u(2));
                let j = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                sum += map.amp(x[k], y[k]).powi(2) * j.abs() / (d * d);
            }
        }
        sum * (2.0 / n as f64).powi(2)
    };
    let mut last = 0.0;
    for g in [0.0, 1.5, 3.0] {
        let s = clipped(g);
        let ri = relative_illumination(&s, f, 0, 128).unwrap();
        let want = direct(&s, f) / direct(&s, axis);
        println!("clipped G {g}: {ri} direct {want}");
        assert!((ri / want - 1.0).abs() < 2e-3, "G {g}: {ri} {want}");
        assert!(ri > last + 0.02);
        last = ri;
    }
    let (u, near) = (clipped(0.0), clipped(1e-9));
    for f in [axis, f] {
        let (a, b) = (
            exit_cone(&u, f, 0, 128).unwrap(),
            exit_cone(&near, f, 0, 128).unwrap(),
        );
        println!("G to 0: {a} {b}");
        assert!((b / a - 1.0).abs() < 1e-6, "{a} {b}");
    }
}

/// 瞳の中ほどの光線に続けて進めない系でも、アポダイゼーションのある相対照度が全部の視野で出る
/// - 中心をずらした遮蔽（A0 の面 1）: 一様な瞳と同じく中の遮蔽は数えないので、遮蔽の無い系と同じ値
/// - 瞳の途中で像面の着地点が跳ぶ系（Z3、Zernike の面の段）
#[test]
fn apodized_illumination_crosses_obscurations_and_steps() {
    use lensbench_analysis::illum::exit_cone;
    let root = crate::common::root();
    let load = |name: &str, g: f64, obsc: bool| {
        let mut s = zmx::load_with(
            &root.join("tests/refs").join(name).join("system.zmx"),
            &zmx::LoadOptions {
                catalog_dirs: vec![root.join("tests/glass")],
                ..Default::default()
            },
        )
        .unwrap();
        s.edit(|r| {
            r.apodization = Apodization::Gaussian(g);
            if obsc {
                r.surfaces[1].ap = lensbench_core::surface::Aperture::Obsc {
                    min: 0.0,
                    max: 0.4,
                    dx: 0.0,
                    dy: 2.0,
                };
            }
            Ok(())
        })
        .unwrap();
        s
    };
    let cone = |s: &System, h: f64| {
        exit_cone(s, FieldSel::Norm(0.0, h), s.primary, 128).unwrap_or_else(|e| panic!("{h}: {e}"))
    };
    for h in [0.0, 0.4, 1.0] {
        for g in [0.0, 1.5, 3.0] {
            let (a, b) = (
                cone(&load("A0", g, true), h),
                cone(&load("A0", g, false), h),
            );
            assert!((a / b - 1.0).abs() < 1e-9, "A0 G {g} h {h}: {a} {b}");
        }
    }
    let z = [0.0, 1e-9, 3.0].map(|g| load("Z3", g, false));
    for i in 0..=20 {
        let h = i as f64 / 20.0;
        let [u, near, g] = [0, 1, 2].map(|k| cone(&z[k], h));
        println!("Z3 h {h}: {u} {near} {g}");
        assert!((near / u - 1.0).abs() < 1e-5, "Z3 h {h}: {near} {u}");
        assert!(g < u && g > 0.0);
    }
}

/// Use Polarization の強度の透過率を OpticStudio 2026 R1.01 の偏光の BatchRayTrace（系の偏光と同じ Jx/Jy の与え方）と比べる
/// （tests/pol_finite: 物体 15 mm の膜なし N-BK7 両凸、軸上と物体高 3 mm、x・y・45°・円偏光・偏光なし、瞳の 5 点）。
/// 同梱の N-BK7 には内部透過率が無いので、絶対値は内部の吸収の分（1e-3 以内）だけ高い。同じ光線の偏光どうしの比は吸収が
/// 消えるので 1e-6 で比べる（斜めの光線の y 系の偏光が OpticStudio の正規直交の基底でないとここで 1e-3 ずれる）
#[test]
fn polarization_transmission_matches_opticstudio() {
    use lensbench_core::coating::C64;
    use lensbench_core::pupil::PupilAmp;
    let root = crate::common::root();
    let dir = root.join("tests/pol_finite");
    let s = zmx::load_with(
        &dir.join("system.zmx"),
        &zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let os: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("os.json")).unwrap()).unwrap();
    let co = Coatings::for_system(&s).unwrap();
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let (one, zero) = (C64::new(1.0, 0.0), C64::new(0.0, 0.0));
    let pol = |name: &str| match name {
        "x" => Some([one, zero]),
        "y" => Some([zero, one]),
        "d45" => Some([C64::new(h, 0.0), C64::new(h, 0.0)]),
        "rcp" => Some([C64::new(h, 0.0), C64::new(0.0, h)]),
        "unpol" => None,
        p => panic!("{p}"),
    };
    let pts = os["points"].as_array().unwrap();
    let t = |p: &serde_json::Value| -> (f64, f64) {
        let f = FieldSel::Index(p["field"].as_u64().unwrap() as usize);
        let pa = PolAmp::new(&s, f, &[0], &co, 17, pol(p["pol"].as_str().unwrap())).unwrap();
        let (px, py) = (p["px"].as_f64().unwrap(), p["py"].as_f64().unwrap());
        (pa.amp(0, px, py).powi(2), p["T"].as_f64().unwrap())
    };
    for p in pts {
        let (a, b) = t(p);
        assert!((a - b).abs() < 1e-3, "{p}: {a} vs {b}");
        // 同じ視野・瞳の点の x 偏光との比
        let x = pts
            .iter()
            .find(|q| {
                q["pol"] == "x"
                    && q["field"] == p["field"]
                    && q["px"] == p["px"]
                    && q["py"] == p["py"]
            })
            .unwrap();
        let (ax, bx) = t(x);
        assert!(
            (a / ax - b / bx).abs() < 1e-6,
            "{p}: ratio {} vs {}",
            a / ax,
            b / bx
        );
    }
}

/// 幾何の encircled energy・line spread もアポダイゼーションの光量で数える: 焦点を 1 mm ずらした理想レンズの像は瞳の
/// 縮小（縁の半径 0.05 mm）なので、瞳の半径 ρ の中の割合はガウスの瞳で (1 − e^{−2Gρ²}) / (1 − e^{−2G})
#[test]
fn geometric_energy_is_apodized() {
    use lensbench_analysis::energy::{EnergyShape, Spots};
    let mut s = ideal("GFAC 1.5 1\n", None);
    let last = s.image() - 1;
    s.edit(|p| {
        p.surfaces[last].t += 1.0;
        Ok(())
    })
    .unwrap();
    let sp = Spots::geometric(&s, FieldSel::Index(0), Waves::One(0), 400).unwrap();
    for rho in [0.3f64, 0.5, 0.8] {
        let want = (1.0 - (-3.0 * rho * rho).exp()) / (1.0 - (-3.0f64).exp());
        let got = sp.fraction(sp.chief, EnergyShape::Circle, 0.05 * rho);
        assert!((got - want).abs() < 3e-3, "{rho}: {got} {want}");
    }
}

/// 線の焦点（円柱の面）が 45° に回った系: 像空間の角度が 1 方向だけに広がるので PSF は求まらない。NaN を返さずに誤りにする
#[test]
fn a_line_focus_at_45_degrees_has_no_psf() {
    let sys = |rot: f64| {
        let t = format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  TYPE COORDBRK\n  PARM 5 {rot}\n  DISZ 0\n\
SURF 3\n  STOP\n  TYPE TOROIDAL\n  CURV 0.02\n  PARM 1 0\n  DISZ 3\n  GLAS ___BLANK 1 0 1.5 60 0\n\
SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 100\n\
SURF 5\n  TYPE COORDBRK\n  PARM 5 {}\n  DISZ 0\n\
SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
            -rot
        );
        zmx::build(
            &zmx::parse_text(&t).unwrap(),
            &Default::default(),
            &[],
            None,
        )
        .unwrap()
    };
    let o = PsfOpts {
        pupil: Some(32),
        image: 32,
        ..Default::default()
    };
    for rot in [0.0, 45.0] {
        let mut s = sys(rot);
        // 像面は回す前の向き
        s.edit(|p| {
            p.surfaces[4].t = 98.0;
            Ok(())
        })
        .unwrap();
        let r = psf::psf(&s, FieldSel::Index(0), Waves::All, o);
        assert!(r.is_err(), "{rot}: peak {:?}", r.map(|p| p.peak));
    }
}
