//! 物理的に同じ系は同じ結果になる、という不変条件の試験（ビット一致で実装を固定する試験とは別に）。
//! - 厚さ 0 の無視（IGNR）の面をどこに挟んでも近軸量・波面収差は変わらない
//! - 回転対称でない系で視野を軸上 1 点だけにしても、その視野の射出瞳・波面収差は変わらない
//! - 標準面に非球面の係数を残した系は誤り（交点と法線で解釈が食い違わない）
//! - 間隔の分割・恒等の座標ブレークで結果は変わらない、追跡できた ⇔ 有限、スレッド数で変わらない、入力で落ちない

use lensbench_analysis::analysis;
use lensbench_core::report::system_data;
use lensbench_core::surface::Surface;
use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn load(name: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

/// 比べる値: 近軸量と各視野の波面収差の P-V・RMS
fn values(s: &System) -> Vec<(String, f64)> {
    let d = system_data(s);
    let mut v = vec![
        ("effl".into(), d.effl),
        ("epdi".into(), d.epdi),
        ("enpp".into(), d.enpp),
        ("expd".into(), d.expd),
        ("expp".into(), d.expp),
        ("wfno".into(), d.wfno),
        ("pwfn".into(), d.pwfn),
        ("isfn".into(), d.isfn),
        ("pimh".into(), d.pimh),
        ("pmag".into(), d.pmag),
        ("totr".into(), d.totr),
        ("isna".into(), d.isna),
    ];
    for f in 0..s.fields.len() {
        let w = analysis::wavefront(s, FieldSel::Index(f), None, 32, false).unwrap();
        v.push((format!("pv{f}"), w.pv));
        v.push((format!("rms{f}"), w.rms));
    }
    v
}

fn close(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn ignored_surface_anywhere() {
    for name in ["A0", "C0"] {
        let s0 = load(name);
        let v0 = values(&s0);
        for (k, x) in &v0 {
            assert!(x.is_finite(), "{name} {k} = {x}");
        }
        for at in 1..=s0.image() {
            let mut s = s0.clone();
            // 前の面の後の媒質のまま、厚さ 0 の平面を無視にして挟む
            let p = &s0.surfaces[at - 1];
            let d = Surface {
                mat: if p.is_mirror() {
                    Default::default()
                } else {
                    p.mat.clone()
                },
                ignore: true,
                ..Default::default()
            };
            if p.is_mirror() {
                continue;
            }
            s.insert_surface(at, d).unwrap();
            let v = values(&s);
            for ((k, a), (_, b)) in v0.iter().zip(&v) {
                assert!(close(*a, *b), "{name} 面 {at} に無視の面: {k} {a} → {b}");
            }
        }
    }
}

/// 回転対称でない系（C0）で視野を軸上 1 点だけにしても、射出瞳と軸上の視野の波面収差は同じ（以前は射出瞳が
/// 0/0 で NaN になり、OPD の基準が黙って平面に落ちた）
#[test]
fn on_axis_only_field() {
    let s0 = load("C0");
    assert!(!s0.symmetric());
    let k = (0..s0.fields.len())
        .find(|&i| s0.fields[i].x == 0.0 && s0.fields[i].y == 0.0)
        .expect("C0 に軸上の視野");
    let mut s = s0.clone();
    s.edit_raw(|p| {
        p.fields = vec![s0.fields[k]];
        Ok(())
    })
    .unwrap();
    let (e0, e1) = (s0.exit_pupil(), s.exit_pupil());
    assert!(e1.is_finite(), "{e1}");
    // C0 の最大視野は 20（正規化の値）、軸上だけの系は 10 の相当で外挿する。外挿の差は 1e-5 mm ほど
    assert!((e0 - e1).abs() < 1e-6 * e0.abs().max(1.0), "{e0} vs {e1}");
    let w0 = analysis::wavefront(&s0, FieldSel::Index(k), None, 32, false).unwrap();
    let w1 = analysis::wavefront(&s, FieldSel::Index(0), None, 32, false).unwrap();
    assert!(
        (w0.pv - w1.pv).abs() < 1e-6 * w0.pv,
        "{} vs {}",
        w0.pv,
        w1.pv
    );
    assert!(
        (w0.rms - w1.rms).abs() < 1e-6 * w0.rms,
        "{} vs {}",
        w0.rms,
        w1.rms
    );
}

/// 回転対称でない系（C0）の射出瞳と軸上の視野の波面収差は、ほかの視野をどこに置いても同じ。射出瞳は最大視野の 1e-4 倍の
/// 主光線から求めるので、最近点の式が桁落ちすると、最大視野が小さいほど軸上の値までずれる
#[test]
fn small_max_field_keeps_the_on_axis_wavefront() {
    let s0 = load("C0");
    assert!(!s0.symmetric());
    let at = |a: f64| {
        let mut s = s0.clone();
        s.edit_raw(|p| {
            let mut f = [p.fields[0]; 2];
            (f[0].x, f[0].y) = (0.0, 0.0);
            (f[1].x, f[1].y) = (0.0, a);
            p.fields = f.to_vec();
            Ok(())
        })
        .unwrap();
        let w = analysis::wavefront(&s, FieldSel::Index(0), None, 32, false).unwrap();
        (s.exit_pupil(), w.rms)
    };
    let (e0, w0) = at(5.0);
    for a in [1.0, 0.3, 0.1, 0.03, 0.01, 0.003] {
        let (e, w) = at(a);
        let (de, dw) = ((e / e0 - 1.0).abs(), (w / w0 - 1.0).abs());
        eprintln!("{a}: {e} ({de:.1e}) {w} ({dw:.1e})");
        assert!(de < 1e-6, "max field {a}: exit pupil {e} vs {e0}");
        assert!(dw < 1e-6, "max field {a}: rms {w} vs {w0}");
    }
}

/// 非球面の項を使わない型（標準面）は係数を持てない
#[test]
fn standard_with_asph_is_error() {
    let mut s = load("A0");
    let j = (1..s.image())
        .find(|&j| {
            s.surfaces[j].typ() == lensbench_core::surface::SurfType::Standard
                && s.surfaces[j].c != 0.0
        })
        .unwrap();
    assert!(!s.surfaces[j].clone().set_asph(vec![0.0, 2e-5]));
    assert!(s.surfaces[j].clone().set_asph(vec![0.0, 0.0]));
    assert!(s.surfaces[j].asph().is_empty());
    assert!(s
        .set_surface_fields(
            j,
            &[(
                "asph".into(),
                lensbench_core::edit::SurfValue::Nums(vec![0.0, 2e-5])
            )]
        )
        .is_err());
}

/// 面 at の前に、前の面の後の媒質のまま面 d（無視しない）を挟んだ系。前の面が鏡なら None
fn with_surface(s0: &System, at: usize, mut d: Surface) -> Option<System> {
    let p = &s0.surfaces[at - 1];
    if p.is_mirror() {
        return None;
    }
    // 座標ブレークは材料を持たない（前の媒質が続く）
    if !d.is_coord_break() {
        d.mat = p.mat.clone();
    }
    let mut s = s0.clone();
    s.insert_surface(at, d).unwrap();
    Some(s)
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= rel * a.abs().max(b.abs()).max(1.0)
}

/// 空気・ガラスの間隔を厚さ 0 でない平面で 2 つに分けても（面の分割）、近軸量・波面収差は丸め誤差まで同じ
#[test]
fn split_gap_anywhere() {
    for name in ["A0", "C0"] {
        let s0 = load(name);
        let v0 = values(&s0);
        for at in 2..s0.image() {
            let t = s0.surfaces[at - 1].t;
            if !(t.is_finite() && t.abs() > 1e-3) || s0.solves.iter().any(|q| q.surf == at - 1) {
                continue;
            }
            let Some(mut s) = with_surface(&s0, at, Surface::default()) else {
                continue;
            };
            s.edit_raw(|p| {
                p.surfaces[at - 1].t = 0.4 * t;
                p.surfaces[at].t = t - 0.4 * t;
                Ok(())
            })
            .unwrap();
            let v = values(&s);
            for ((k, a), (_, b)) in v0.iter().zip(&v) {
                assert!(
                    near(*a, *b, 1e-9),
                    "{name} 面 {at} の前の間隔を分けた: {k} {a} → {b}"
                );
            }
        }
    }
}

/// 値がすべて 0 の座標ブレーク（恒等）をどこに挟んでも同じ
#[test]
fn identity_coordinate_break_anywhere() {
    use lensbench_core::surface::SurfType;
    for name in ["A0", "C0"] {
        let s0 = load(name);
        let v0 = values(&s0);
        for at in 1..=s0.image() {
            let cb = Surface {
                form: lensbench_core::surface::Form::of(SurfType::CoordBrk),
                ..Default::default()
            };
            let Some(s) = with_surface(&s0, at, cb) else {
                continue;
            };
            let v = values(&s);
            for ((k, a), (_, b)) in v0.iter().zip(&v) {
                assert!(
                    near(*a, *b, 1e-9),
                    "{name} 面 {at} に恒等の座標ブレーク: {k} {a} → {b}"
                );
            }
        }
    }
}

/// 追跡できた光線（traced）⇔ 位置・方向・光路長が全部有限。瞳の外の届かない光線を含む格子で
#[test]
fn traced_iff_finite() {
    for name in ["A0", "A2", "C0"] {
        let s = load(name);
        let n = 21;
        let (mut px, mut py) = (Vec::new(), Vec::new());
        for i in 0..n {
            for j in 0..n {
                px.push(3.0 * (2.0 * i as f64 / (n - 1) as f64 - 1.0));
                py.push(3.0 * (2.0 * j as f64 / (n - 1) as f64 - 1.0));
            }
        }
        for f in 0..s.fields.len() {
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, None, None, false)
                .unwrap();
            for (i, r) in t.rays.iter().enumerate() {
                let fin = r.xyz.iter().chain(&r.lmn).all(|v| v.is_finite()) && r.opl.is_finite();
                assert_eq!(t.traced(i), fin, "{name} 視野 {f} 光線 {i}: {r:?}");
            }
        }
    }
}

/// `--threads 1`（with_threads(Some(1))）の中の既定（None）は逐次のまま、結果はスレッド数によらず同じビット
#[test]
fn threads_default_inherits_sequential() {
    use lensbench_core::par::{current_threads, with_threads};
    assert_eq!(
        with_threads(Some(1), || with_threads(None, current_threads)),
        1
    );
    let s = load("A2");
    let run = || {
        analysis::wavefront(&s, FieldSel::Index(1), None, 64, false)
            .unwrap()
            .rms
    };
    let a = with_threads(Some(1), run);
    let b = with_threads(Some(4), run);
    assert_eq!(a.to_bits(), b.to_bits());
}

/// 入力で落ちない: 範囲外の視野・波長の番号は誤り、上限を超えた Zernike の項・壊れた Grid Sag の点の数も落ちない
#[test]
fn bad_inputs_are_errors() {
    use lensbench_core::freeform::{GridSag, ZernSag};
    let s = load("A0");
    assert!(s
        .try_trace(FieldSel::Index(99), &[0.0], &[0.0], None, None, false)
        .is_err());
    assert!(s
        .try_trace(FieldSel::Index(0), &[0.0], &[0.0], Some(99), None, false)
        .is_err());
    let z = ZernSag::new(false, 10.0, vec![1e-6; 600], true);
    assert!(z.eval(1.0, 2.0).0.is_finite());
    // 点の数の誤り・1 点だけの格子・0 や負の間隔・有限でない値
    for head in [
        "-3 4 0.1 0.1 0",
        "1e9 1e9 0.1 0.1 0",
        "2.5 2 0.1 0.1 0",
        "1 4 0.1 0.1 0",
        "2 2 0 0.1 0",
        "2 2 0.1 -0.1 0",
        "2 2 0.1 nan 0",
        "2 2 0.1 0.1 0 nan 0",
    ] {
        let dat = format!("{head}\n{}", "0 0 0 0 0\n".repeat(4));
        assert!(GridSag::from_dat(&dat).is_err(), "{head}");
    }
    let grid = |head: &str, p: &str| format!("{head}\n{}{p}\n", "0 0 0 0 0\n".repeat(3));
    assert!(GridSag::from_dat(&grid("2 2 0.1 0.1 0", "1e-3 0 0 0 0")).is_ok());
    assert!(GridSag::from_dat(&grid("2 2 0.1 0.1 0", "nan 0 0 0 0")).is_err());
    // 値のない点の値は見ない
    assert!(GridSag::from_dat(&grid("2 2 0.1 0.1 0", "nan 0 0 0 1")).is_ok());
    // JSON（システムファイルの `grid.data`）も同じに確かめる
    let g = GridSag::from_dat(&grid("2 2 0.1 0.1 0", "1e-3 0 0 0 0")).unwrap();
    let v = serde_json::to_value(&g).unwrap();
    assert_eq!(serde_json::from_value::<GridSag>(v.clone()).unwrap(), g);
    for (key, bad) in [
        ("nx", serde_json::json!(3)),
        ("ny", serde_json::json!(4_000_000_000_000_000_000u64)),
        ("nx", serde_json::json!(0)),
        ("dx", serde_json::json!(0.0)),
        ("dy", serde_json::json!(-0.1)),
        ("z", serde_json::json!([[0, 0, 0, 0]])),
        ("nodata", serde_json::json!([false])),
    ] {
        let mut v = v.clone();
        v[key] = bad.clone();
        assert!(serde_json::from_value::<GridSag>(v).is_err(), "{key} {bad}");
    }
}

/// 多色の MTF で重みが全部 0 なら、NaN でなく誤り（psf・幾何 MTF と同じ）
#[test]
fn mtf_with_all_zero_weights_is_an_error() {
    let mut s = load("A0");
    assert!(s.wavelengths.len() > 1);
    s.edit_raw(|p| {
        p.weights.iter_mut().for_each(|w| *w = 0.0);
        Ok(())
    })
    .unwrap();
    let r = analysis::mtf(
        &s,
        FieldSel::Index(0),
        lensbench_core::Waves::All,
        None,
        &[10.0],
    );
    let e = r.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(e.contains("no weighted wavelength"), "{e}");
    // mtf-focus・mtf-field・Python の掃引が先に見る口（全点 NaN の掃引にしない）
    assert!(lensbench_core::Waves::All.weighted(&s).is_err());
    assert!(lensbench_core::Waves::One(0).weighted(&s).is_ok());
}

/// スポットの光線の本数: 追跡した本数は求積の点 × 波長、届いた本数はスポットの点の数、除いた本数は理由ごとの和
#[test]
fn spot_ray_counts_add_up() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/refs");
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("system.zmx").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let (rings, arms) = (4, 4 * 4 + 2);
    for name in names {
        let s = load(&name);
        let f = FieldSel::Index(s.fields.len() - 1);
        let Ok(sp) = analysis::spot(&s, f, lensbench_core::Waves::All, rings) else {
            continue;
        };
        let c = sp.rays;
        assert_eq!(c.total, rings * arms * s.wavelengths.len(), "{name}");
        assert_eq!(c.ok, sp.x.len(), "{name}");
        assert_eq!(
            c.lost(),
            c.vignetted + c.missed + c.tir + c.evanescent + c.aim_failed,
            "{name}"
        );
    }
    // 開口を絞った面でけられる光線は vignetted に数える
    let mut s = load("A0");
    let semi = s.surfaces[2].semi.max(1.0);
    s.edit_raw(|p| {
        p.surfaces[2].ap = lensbench_core::surface::Aperture::Circular {
            min: 0.0,
            max: 0.3 * semi,
            dx: 0.0,
            dy: 0.0,
            hdx: 0.0,
            hdy: 0.0,
        };
        Ok(())
    })
    .unwrap();
    let sp = analysis::spot(&s, FieldSel::Index(0), lensbench_core::Waves::All, rings).unwrap();
    let c = sp.rays;
    assert!(c.vignetted > 0 && c.ok == sp.x.len(), "{c:?}");
    assert_eq!(c.ok + c.vignetted, c.total, "{c:?}");
}
