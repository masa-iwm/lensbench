//! GRIN の面（Gradium＝GRINSUR8、Gradient 9＝GRINSUR9、Gradient 5＝GRINSUR5）を OpticStudio と比べる。
//!
//! 基準は tests/grin（独自係数の合成データ LBTEST.GRD・SGRIN.DAT・GRADIENT_9.DAT と
//! 独自処方の系、OpticStudio 26.1 の OPTH・REAX… と OPDC で測定）。
//! - G8A: Gradium（R 8、厚さ 3、Δz 1.5、LBTG1）+ R −20、視野 y 0・2°
//! - G8B: G8A に偏心 dx 0.1・dy −0.05、傾き tx 0.01・ty 0.02、視野 (0,0)・(0,2)・(2,0)°
//! - G8C: G8B の偏心・傾きを dx 0.2・dy 0.1・tx 0.05・ty 0.04 に（tx·dx + ty·dy ≠ 0 で dx・dy の符号が効く）
//! - G9A: Gradient 9（平面、厚さ 4、LBTSLW、tanα 0.05、tanβ −0.1）+ R −15
//! - G5A: Gradient 5（R 8、厚さ 3、LBTGSF、n0 1.62、n_r2 −0.06、n_r4 0.004、n_z1 0.01、n_z2 −0.003、n_z3 2e-4）
//!   + R −30、視野 y 0・3°（OpticStudio 26.1 SP1）
//!
//! OpticStudio は媒質内を固定刻み Δt で積分する。測定は Δt 0.001（収束した値）。
//! lensbench は刻みを自動で決めて収束値を出す（Δt は使わない）。
//! G9A の rays_dtnom.json・sysdata_dtnom.txt は Δt 0.5 のときの値で、収束値と 4e-6 ずれる（参考）。

use crate::common::root;
use lensbench_analysis::analysis;
use lensbench_core::system::PolIn;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;
use serde_json::Value;

fn load(name: &str) -> (System, Value) {
    let dir = root().join("tests/grin").join(name);
    let s = zmx::load_with(
        &dir.join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/grin"), root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("rays.json")).unwrap()).unwrap();
    (s, v)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// 光線ごと・面ごとの差の最大（位置 mm、方向、光路長 mm（面 1 からの差））
fn ray_diff(name: &str) -> (f64, f64, f64, usize) {
    let (s, v) = load(name);
    let (mut dp, mut dd, mut dl, mut n) = (0.0f64, 0.0f64, 0.0f64, 0);
    for r in v["rays"].as_array().unwrap() {
        let w = r["wave"].as_u64().unwrap() as usize;
        let (hx, hy) = (f(&r["Hx"]), f(&r["Hy"]));
        let t = s
            .try_trace(
                FieldSel::Norm(hx, hy),
                &[f(&r["Px"])],
                &[f(&r["Py"])],
                Some(w),
                None,
                true,
            )
            .unwrap();
        let surfs = r["surfaces"].as_array().unwrap();
        let ok = surfs.last().unwrap()["err"].as_f64().unwrap() == 0.0;
        assert_eq!(ok, t.rays[0].status.is_ok(), "{name}: {r}");
        if !ok {
            continue;
        }
        let o1 = t.rec[0].opl[0];
        let z1 = f(&surfs[0]["opth"]);
        for (rs, z) in t.rec.iter().zip(surfs) {
            assert_eq!(rs.surf as u64, z["surf"].as_u64().unwrap());
            let e = rs.entry(0);
            for (a, key) in ["x", "y", "z"].iter().enumerate() {
                dp = dp.max((e.xyz[a] - f(&z[key])).abs());
            }
            for (a, key) in ["l", "m", "n"].iter().enumerate() {
                dd = dd.max((rs.parity * e.lmn[a] - f(&z[key])).abs());
            }
            dl = dl.max(((e.opl - o1) - (f(&z["opth"]) - z1)).abs());
        }
        n += 1;
    }
    println!("{name}: {n} 本、位置 {dp:.1e}、方向 {dd:.1e}、光路長 {dl:.1e}");
    (dp, dd, dl, n)
}

#[test]
fn gradium_rays() {
    for name in ["G8A", "G8B", "G8C"] {
        let (dp, dd, dl, n) = ray_diff(name);
        assert!(n >= 50);
        assert!(
            dp < 1e-7 && dd < 1e-7 && dl < 1e-6,
            "{name}: {dp:e} {dd:e} {dl:e}"
        );
    }
}

#[test]
fn grad5_rays() {
    let (dp, dd, dl, n) = ray_diff("G5A");
    assert!(n >= 50);
    // 位置の差は OpticStudio の積分の誤差（y の面内の光線が像面で x −2.1e-7 mm ずれる。対称なので 0 が正しい）
    assert!(dp < 3e-7 && dd < 1e-7 && dl < 1e-6, "{dp:e} {dd:e} {dl:e}");
}

#[test]
fn grad9_rays() {
    let (dp, dd, dl, n) = ray_diff("G9A");
    assert!(n >= 80);
    assert!(dp < 1e-7 && dd < 1e-7 && dl < 1e-6, "{dp:e} {dd:e} {dl:e}");
}

/// 近軸の EFL。lensbench は小さい実光線の極限と一致する（刻みを詰めて確かめた）。OpticStudio の近軸は
/// GRIN の中を近似しており G8A で 7e-7、G9A で 2.3e-6、G5A で 5.5e-6 ずれる（G5A の小さい実光線の EFL は
/// 2.58828736、lensbench の近軸は 2.58828737）。G8B（分布の軸を傾けた系）は近軸の定義が
/// どちらも近似（lensbench は軸上の屈折率の変化だけ入れる）で 5e-5 ずれる。G8C（傾きを大きくした系）は 1.1e-3 ずれる
/// （小さい実光線の y の EFL 8.460561 に対し lensbench −2.8e-4、OS +7.8e-4。x の EFL は 8.460746 で、近軸の EFL は
/// 一つに決まらない）
#[test]
fn paraxial_efl() {
    for (name, efl, tol) in [
        ("G8A", 8.463892301271393, 1e-6),
        ("G8B", 8.46383632380902, 1e-4),
        ("G8C", 8.461342460927407, 1.5e-3),
        ("G9A", 1.9597927422854062, 3e-6),
        ("G5A", 2.588292856948171, 6e-6),
    ] {
        let (s, _) = load(name);
        let e = s.paraxial().efl;
        println!("{name}: EFL {e} (OS {efl})");
        assert!((e - efl).abs() < tol, "{name}: {e}");
    }
}

/// パラメータ 3（Ref n）は頂点の基準波長の屈折率で、OpticStudio の値と一致する
#[test]
fn gradium_ref_n() {
    for (name, rn) in [
        ("G8A", 1.721734375),
        ("G8B", 1.721741039989491),
        ("G8C", 1.7220380626866847),
    ] {
        let (s, _) = load(name);
        let g = s.surfaces[1].grin().unwrap();
        let r = g.ref_index().unwrap();
        println!("{name}: Ref n {r} (OS {rn})");
        assert!((r - rn).abs() < 1e-12, "{name}: {r}");
    }
}

/// OPDC（主光線基準、波長単位）。G9A は射出瞳（小さい視野の実主光線から求める）が OpticStudio と 7e-5 mm
/// ずれ（lensbench の値は刻みを詰めても変わらない。OS は視野の差 1e-6 rad 程度の光線の追跡の誤差を含むとみる）、
/// その分 4.5e-4 波ずれる
#[test]
fn opd_matches_opdc() {
    for (name, tol) in [
        ("G8A", 1e-5),
        ("G8B", 1e-5),
        ("G8C", 1e-5),
        ("G9A", 1e-3),
        ("G5A", 1e-4),
    ] {
        let (s, _) = load(name);
        let dir = root().join("tests/grin").join(name);
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("opd.json")).unwrap()).unwrap();
        let px: Vec<f64> = v["pupil_px"].as_array().unwrap().iter().map(f).collect();
        let py: Vec<f64> = v["pupil_py"].as_array().unwrap().iter().map(f).collect();
        let fi = v["field"].as_u64().unwrap() as usize;
        let o = analysis::opd(&s, FieldSel::Index(fi), &px, &py, None, true).unwrap();
        let mut worst = 0.0f64;
        for (k, r) in v["opd_waves_OPDC"].as_array().unwrap().iter().enumerate() {
            worst = worst.max((o.opd[k] - f(r)).abs());
        }
        println!("{name}: OPDC の差 {worst:.1e} 波");
        assert!(worst < tol, "{name}: {worst:e}");
    }
}

/// 書き出した .zmx を読み直すと同じ追跡になる（GRD ファイル名も引き継ぐ）
#[test]
fn write_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("lb_grin_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    for name in ["G8A", "G8B", "G8C", "G9A", "G5A"] {
        let (s, _) = load(name);
        let p = tmp.join(format!("{name}.zmx"));
        std::fs::write(&p, zmx_write::write(&s).unwrap()).unwrap();
        let s2 = zmx::load_with(
            &p,
            &LoadOptions {
                cfg: 1,
                catalog_dirs: vec![root().join("tests/grin"), root().join("tests/glass")],
                ..Default::default()
            },
        )
        .unwrap();
        let px = [0.0, 0.3, -0.7, 1.0];
        let py = [0.0, 0.9, 0.2, -0.4];
        for fi in 0..s.fields.len() {
            let a = s
                .try_trace(FieldSel::Index(fi), &px, &py, None, None, false)
                .unwrap();
            let b = s2
                .try_trace(FieldSel::Index(fi), &px, &py, None, None, false)
                .unwrap();
            for (x, y) in a.rays.iter().zip(&b.rays) {
                assert_eq!(x.status, y.status, "{name}");
                assert_eq!(x.xyz, y.xyz, "{name}");
                assert_eq!(x.lmn, y.lmn, "{name}");
                assert_eq!(x.opl.to_bits(), y.opl.to_bits(), "{name}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// (dx, dy, tx, ty, tz) の座標ブレーク（厚さ t）
fn cb(d: [f64; 5], order: u8, t: f64) -> lensbench_core::surface::Surface {
    lensbench_core::surface::Surface {
        form: lensbench_core::surface::Form::CoordBrk { cb: d, order },
        mat: "-".into(),
        t,
        ..Default::default()
    }
}

/// 像面での光線（位置・方向・光路長・止まり）
fn image_rays(s: &System) -> Vec<f64> {
    let px = [0.0, 0.3, -0.7, 1.0, 0.0, -0.5];
    let py = [0.0, 0.9, 0.2, -0.4, -1.0, 0.5];
    let mut out = Vec::new();
    for fi in 0..s.fields.len() {
        for w in 0..s.wavelengths.len() {
            let t = s
                .try_trace(FieldSel::Index(fi), &px, &py, Some(w), None, false)
                .unwrap();
            for r in &t.rays {
                assert!(r.status.is_ok());
                out.extend(r.xyz.iter().chain(&r.lmn));
                out.push(r.opl);
            }
        }
    }
    out
}

fn max_diff(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

/// GRIN の媒質の中の座標ブレーク: 媒質は GRIN の面の座標のまま続く。厚さを座標ブレークで分けても、
/// 傾けて戻す座標ブレークの組を挟んでも、元の系と同じ追跡・近軸量になる
#[test]
fn coordinate_breaks_inside_the_medium() {
    for name in ["G8A", "G8B", "G9A"] {
        let (s, _) = load(name);
        let t = s.surfaces[1].t;
        let base = image_rays(&s);
        let efl = s.paraxial().efl;
        // 厚さを分ける
        let mut a = s.clone();
        a.edit_raw(|p| {
            p.surfaces[1].t = 0.4 * t;
            p.surfaces.insert(2, cb([0.0; 5], 0, 0.6 * t));
            Ok(())
        })
        .unwrap();
        let d = max_diff(&base, &image_rays(&a));
        println!(
            "{name}: 厚さを分ける {d:.1e}、EFL {}",
            a.paraxial().efl - efl
        );
        assert!(d < 1e-9, "{name}: {d:e}");
        assert!((a.paraxial().efl - efl).abs() < 1e-9);
        // 傾けて戻す
        let g = [0.05, -0.1, 3.0, -2.0, 1.0];
        let mut b = s.clone();
        b.edit_raw(|p| {
            p.surfaces[1].t = 0.4 * t;
            p.surfaces.insert(2, cb(g, 0, 0.0));
            p.surfaces
                .insert(3, cb([-g[0], -g[1], -g[2], -g[3], -g[4]], 1, 0.6 * t));
            Ok(())
        })
        .unwrap();
        let d = max_diff(&base, &image_rays(&b));
        println!("{name}: 傾けて戻す {d:.1e}");
        assert!(d < 1e-9, "{name}: {d:e}");
        // 偏光の追跡も同じ電場（最後の面の局所座標）
        let pol = |x: &System| {
            let c = lensbench_core::coating::Coatings::default();
            let one = lensbench_core::coating::C64::new(1.0, 0.0);
            let zero = lensbench_core::coating::C64::new(0.0, 0.0);
            let p = x
                .try_trace_pol(
                    FieldSel::Index(x.fields.len() - 1),
                    &[0.3],
                    &[0.2],
                    None,
                    PolIn::new(&[[one, zero], [zero, one]], &c),
                )
                .unwrap();
            p.e[0].to_vec()
        };
        let (e0, e1) = (pol(&s), pol(&b));
        let mut de = 0.0f64;
        for (u, v) in e0.iter().zip(&e1) {
            for k in 0..3 {
                de = de.max((u[k] - v[k]).norm());
            }
        }
        println!("{name}: 偏光の電場 {de:.1e}");
        assert!(de < 1e-6, "{name}: {de:e}");
    }
}

/// GRIN の面だけを動かす玉・群（範囲の後ろの座標ブレークが媒質の中に入る）も、座標ブレークにした系と一致する
#[test]
fn unit_motion_inside_the_medium() {
    for name in ["G8A", "G9A"] {
        let (mut s, _) = load(name);
        s.define_unit("F", &[[1, 1]], [0.0; 3]).unwrap();
        let ch = [
            (s.param("F.tx").unwrap(), 0.5),
            (s.param("F.dy").unwrap(), 0.02),
            (s.param("lens1.ty").unwrap(), -0.3),
        ];
        let a = s.with_params(&ch).unwrap();
        let f = a.flatten_units().unwrap();
        assert!(f.surfaces.len() > a.surfaces.len());
        let d = max_diff(&image_rays(&a), &image_rays(&f));
        println!("{name}: 玉・群の動きと座標ブレーク {d:.1e}");
        assert!(d < 1e-9, "{name}: {d:e}");
    }
}

/// GRIN の媒質の次の面にできない面タイプは読込で断る
#[test]
fn unsupported_surface_after_the_medium_is_rejected() {
    let (s, _) = load("G8A");
    let mut a = s.clone();
    let e = a.edit_raw(|p| {
        p.surfaces.insert(2, cb([0.0, 0.0, 1.0, 0.0, 0.0], 0, 0.0));
        p.surfaces[3].set_type(lensbench_core::surface::SurfType::Paraxial);
        *p.surfaces[3].paraxial_mut().unwrap().0 = 50.0;
        Ok(())
    });
    let e = e.unwrap_err().message().unwrap_or_default().to_string();
    assert!(e.contains("GRIN"), "{e}");
}

/// 像面が GRIN の媒質の中にある系（G9A から面 2 を抜いた系）のスルーフォーカス: 像面の手前で光線が曲がるので、
/// ずらす前の光線を直線で進める近道（core focus.rs）は使わず、厚さを変えて追い直したのと同じ値
#[test]
fn rms_vs_focus_with_the_image_inside_grin() {
    use lensbench_analysis::sweep;
    use lensbench_core::Waves;
    let (mut s, _) = load("G9A");
    s.delete_surface(2).unwrap();
    // GRIN の面と像面の間に何もしない座標ブレークを挟んだ系も（媒質は GRIN のまま）。像面を手前へずらすと
    // 座標ブレークの後ろの厚さが負になり、像面は媒質の中で光線の後ろにある（前は射出瞳の補助の光線が
    // 像面に届かず求まらなかった）
    let mut cb = s.clone();
    let im = cb.image();
    let d = lensbench_core::surface::Surface {
        form: lensbench_core::surface::Form::of(lensbench_core::surface::SurfType::CoordBrk),
        ..Default::default()
    };
    cb.insert_surface(im, d).unwrap();
    check_focus(&s);
    check_focus(&cb);
    // 座標ブレークの有無で結果は変わらない（媒質の中の積分を座標ブレークで区切る分の差だけ）
    let f = FieldSel::Index(s.fields.len() - 1);
    for dz in [-0.5, 0.0, 0.5] {
        let (a, b) = (
            sweep::defocus(&s, dz).unwrap(),
            sweep::defocus(&cb, dz).unwrap(),
        );
        let (ea, eb) = (a.exit_pupil(), b.exit_pupil());
        assert!((ea - eb).abs() < 1e-9 * ea.abs(), "dz {dz}: EXPP {ea} {eb}");
        let ra = sweep::rms(&a, f, Waves::All, Default::default()).unwrap();
        let rb = sweep::rms(&b, f, Waves::All, Default::default()).unwrap();
        for (x, y) in [(ra.spot, rb.spot), (ra.wfe, rb.wfe)] {
            assert!((x - y).abs() < 1e-8 * x.abs(), "dz {dz}: {x} {y}");
        }
    }
}

fn check_focus(s: &System) {
    use lensbench_analysis::sweep;
    use lensbench_core::Waves;
    let f = FieldSel::Index(s.fields.len() - 1);
    for dz in [-0.5, 0.5] {
        let r = sweep::rms_vs_focus(s, f, &[dz], Waves::All, Default::default());
        let d = sweep::defocus(s, dz).unwrap();
        let a = sweep::rms(&d, f, Waves::All, Default::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!((r.rms[0].spot, r.rms[0].wfe), (a.spot, a.wfe), "dz {dz}");
    }
}

/// Gradient 5（GRINSUR5）の玉: 平らな入口（GRIN、厚さ t）、R −30 の出口、像面までの空気 bfl。p は PARM 1〜8
fn grad5_system(mat: &str, p: [f64; 8], t: f64, bfl: f64) -> System {
    grin_system(
        &format!(
            "SURF 1\n  STOP\n  TYPE GRINSUR5\n  CURV 0.0\n{}  DISZ {t}\n  GLAS {mat} 0 0 1.5 40 0 0 0 0 0 0\n  DIAM 1 1 0 0 1 \"\"\n",
            p.iter()
                .enumerate()
                .map(|(i, v)| format!("  PARM {} {v:e}\n", i + 1))
                .collect::<String>()
        ),
        bfl,
    )
}

/// 面 1（与えた行）、R −30 の出口、像面までの空気 bfl の系（EPD 1、視野 0・3°、波長 0.5・0.55・0.65 µm）
fn grin_system(surf1: &str, bfl: f64) -> System {
    let txt = format!(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 1\nFTYP 0 0 2 3 0 0 0\n\
         XFLN 0 0\nYFLN 0 3\nFWGN 1 1\nWAVM 1 0.5 1\nWAVM 2 0.55 1\nWAVM 3 0.65 1\nPWAV 2\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n{surf1}\
         SURF 2\n  TYPE STANDARD\n  CURV {}\n  DISZ {bfl}\n\
         SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        -1.0 / 30.0
    );
    let raw = zmx::parse_text(&txt).unwrap();
    zmx::build(
        &raw,
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[root().join("tests/grin")],
        None,
    )
    .unwrap()
}

/// 分散のない Gradient 5 の n0 + n_r2 r² は、Gradient 9 の n0 (1 − (A/2) r²)（A = −2 n_r2 / n0、分散なし）と同じ
/// 媒質: 実光線・近軸の EFL が一致する
#[test]
fn grad5_matches_grad9_for_a_parabolic_profile() {
    let (n0, a) = (1.6, 0.09f64);
    let g5 = grad5_system(
        "LBTG5Z",
        [0.01, n0, -0.5 * n0 * a, 0.0, 0.0, 0.0, 0.0, 0.0],
        4.0,
        10.0,
    );
    // GRADIENT_9.DAT の B = n0・C = 0・K0 = √A・K1 = K2 = 0 の組を足した探し場所
    let tmp = std::env::temp_dir().join(format!("lb_grad5_{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("GRADIENT_9.DAT"),
        format!("LBTG9P\n{n0}\n0\n{}\n0\n0\n", a.sqrt()),
    )
    .unwrap();
    let txt = |s1: &str| {
        format!(
            "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 1\nFTYP 0 0 2 3 0 0 0\n\
             XFLN 0 0\nYFLN 0 3\nFWGN 1 1\nWAVM 1 0.5 1\nWAVM 2 0.55 1\nWAVM 3 0.65 1\nPWAV 2\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n{s1}\
             SURF 2\n  TYPE STANDARD\n  CURV {}\n  DISZ 10\n\
             SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
            -1.0 / 30.0
        )
    };
    let g9 = zmx::build(
        &zmx::parse_text(&txt(
            "SURF 1\n  STOP\n  TYPE GRINSUR9\n  CURV 0.0\n  PARM 1 0.01\n  PARM 2 0\n  PARM 3 0\n  DISZ 4\n  GLAS LBTG9P 0 0 1.5 40 0 0 0 0 0 0\n  DIAM 1 1 0 0 1 \"\"\n",
        ))
        .unwrap(),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        std::slice::from_ref(&tmp),
        None,
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(&tmp);
    let d = max_diff(&image_rays(&g5), &image_rays(&g9));
    println!("Gradient 5 と Gradient 9 の像面の光線の差 {d:.1e}");
    assert!(d < 1e-9, "{d:e}");
    let (e5, e9) = (g5.paraxial().efl, g9.paraxial().efl);
    assert!((e5 - e9).abs() < 1e-12 * e9.abs(), "{e5} {e9}");
}

/// 軸方向の項（n_z1〜n_z4）と r⁴ の項のある Gradient 5: 近軸の EFL が小さい実光線の像面での傾きと合い、
/// 玉を反転しても焦点距離が変わらない（分布の z の原点を出口へ移す）。.zmx に書いて読み直すと同じ追跡になる
#[test]
fn grad5_axial_terms_paraxial_reverse_and_roundtrip() {
    let s = grad5_system(
        "LBTGSF",
        [0.01, 1.62, -0.06, 0.004, 0.01, -3e-3, 2e-4, -1e-5],
        3.0,
        12.0,
    );
    // 近軸の像の高さ（主波長、y の光線 0.001 mm）と小さい実光線
    let px = s.paraxial();
    let eps = 1e-4;
    let t = s
        .try_trace(FieldSel::Index(0), &[0.0], &[eps], Some(1), None, false)
        .unwrap();
    let r = &t.rays[0];
    assert!(r.status.is_ok());
    // 像面での y の傾き（−y / EFL の向き）: 小さい実光線の n·m / y の比と近軸の比
    let real = r.lmn[1] / (eps * 0.5);
    let parax = -1.0 / px.efl;
    println!("Gradient 5 の EFL {}、小さい実光線 {}", px.efl, -1.0 / real);
    assert!((real - parax).abs() < 1e-6 * parax.abs(), "{real} {parax}");
    // 反転した玉: 近軸の EFL が同じ
    let e = lensbench_core::elements::split(&s).unwrap();
    let li = e
        .iter()
        .position(|x| x.kind == lensbench_core::elements::Kind::Lens)
        .unwrap();
    let rv = lensbench_core::elements::reverse(&e[li]).unwrap();
    let mut v = e.clone();
    v[li] = rv.clone();
    v[li].surfaces[0].stop = true;
    let a = lensbench_core::elements::assemble(&s, &v).unwrap();
    let (ea, es) = (a.paraxial().efl, s.paraxial().efl);
    println!("反転 {ea}、元 {es}");
    assert!((ea - es).abs() < 1e-9 * es.abs(), "{ea} {es}");
    // 玉だけの焦点距離も GRIN の屈折力を含み、系の EFL と合う（後ろは空気）
    for x in [&e[li], &rv] {
        assert!((x.efl(1) - es).abs() < 1e-9 * es.abs(), "{} {es}", x.efl(1));
    }
    // .zmx に書いて読み直す（反転した系も）
    for sys in [&s, &a] {
        let tmp = std::env::temp_dir().join(format!("lb_grad5w_{}.zmx", std::process::id()));
        std::fs::write(&tmp, zmx_write::write(sys).unwrap()).unwrap();
        let s2 = zmx::load_with(
            &tmp,
            &LoadOptions {
                cfg: 1,
                catalog_dirs: vec![root().join("tests/grin")],
                ..Default::default()
            },
        )
        .unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(max_diff(&image_rays(sys), &image_rays(&s2)), 0.0);
    }
}

/// PARM 9 から後が 0 でない Gradient 5 は読まない（意味を確かめていない項）
#[test]
fn grad5_unknown_parameters_are_rejected() {
    let txt = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 1\nWAVM 1 0.55 1\nPWAV 1\n\
               SURF 0\n  TYPE STANDARD\n  DISZ INFINITY\n\
               SURF 1\n  STOP\n  TYPE GRINSUR5\n  PARM 2 1.6\n  PARM 9 0.1\n  DISZ 2\n  GLAS LBTG5Z 0 0 1.5 40 0 0 0 0 0 0\n\
               SURF 2\n  TYPE STANDARD\n  DISZ 0\n";
    let e = zmx::build(
        &zmx::parse_text(txt).unwrap(),
        &LoadOptions {
            cfg: 1,
            ..Default::default()
        },
        &[root().join("tests/grin")],
        None,
    )
    .unwrap_err();
    assert!(e.to_string().contains("Gradient 5 parameter 9"), "{e}");
}
