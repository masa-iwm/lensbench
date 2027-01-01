//! 熱の構成（lensbench_core::thermal）: OpticStudio 26.1 の Make Thermal の表の値と、各構成の屈折率・焦点距離が合う

use lensbench_core::param::{Kind, Param};
use lensbench_core::thermal::{make_thermal, ThermalSpec};
use lensbench_core::System;
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str) -> System {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap()
}

fn kind(op: &str, parm: u8) -> Option<Kind> {
    Some(match op {
        "TEMP" => Kind::Temp,
        "PRES" => Kind::Pres,
        "CRVT" => Kind::Curv,
        "THIC" => Kind::Thick,
        "PRAM" => Kind::Asph(parm - 1),
        "SDIA" => Kind::Semi,
        "MCSD" => Kind::MechSemi,
        "CHZN" => Kind::ChipZone,
        _ => return None,
    })
}

/// バイコーニック + XY 多項式の面は、どの構成でも長さが全部 (1 + α ΔT) 倍の形 z_T(h) = g z(h / g) になる
#[test]
fn biconic_xy_faces_expand_as_a_whole() {
    use lensbench_core::biconic::{XSection, XyPoly};
    use lensbench_core::surface::SurfType;
    let mut rx = load("A0").into_prescription();
    let d = &mut rx.surfaces[1];
    d.set_type(SurfType::BiconicXy);
    d.k = -0.5;
    *d.x_section_mut().unwrap() = Some(XSection { c: 0.01, k: 0.3 });
    let terms = [(0, 1, 1e-2), (2, 0, 3e-3), (1, 2, -4e-3), (4, 4, 2e-3)];
    *d.xy_mut().unwrap() = Some(XyPoly::from_terms(6.0, &terms).unwrap().into());
    let s = rx.build_raw().unwrap();
    let spec = ThermalSpec {
        temps: vec![-40.0, 80.0],
        ..Default::default()
    };
    let t = make_thermal(&s, 1, &spec).unwrap();
    let curv = |k: usize| t.system.config(k).unwrap().surfaces[1].c;
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-15 * (1.0 + b.abs());
    for k in [2, 3] {
        let sys = t.system.config(k).unwrap();
        let g = s.surfaces[1].c / curv(k);
        assert!((g - 1.0).abs() > 1e-5);
        for (x, y) in [(3.0, 0.0), (0.0, -4.0), (2.5, 3.5)] {
            let a = sys.surfaces[1].shape().sag(x, y);
            let b = s.surfaces[1].shape().sag(x / g, y / g);
            assert!(
                near(a.0, g * b.0) && near(a.1, b.1) && near(a.2, b.2),
                "{a:?} {b:?}"
            );
        }
    }
}

#[test]
fn matches_opticstudio_make_thermal() {
    for name in ["A0", "E0"] {
        let txt =
            std::fs::read_to_string(root().join(format!("tests/refs/{name}/thermal_os.json")))
                .unwrap();
        let doc: serde_json::Value = serde_json::from_str(&txt).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let mut s = load(name);
            // 測ったときと同じく、面 1 から像面の前までの空気の面に TCE を与える
            if let Some(a) = case["air_tce"].as_f64() {
                for j in 1..s.image() {
                    if s.surfaces[j].mat.is_air() {
                        s.set_param(Param::new(j, Kind::Tce), a).unwrap();
                    }
                }
            }
            let nums = |k: &str| -> Vec<f64> {
                case[k]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect()
            };
            let spec = ThermalSpec {
                temps: nums("temps"),
                pressures: nums("pressures"),
                housing_tce: None,
            };
            let out = make_thermal(&s, 1, &spec).unwrap();
            let t = &out.system;
            let cf = t.configs().unwrap();
            let what = format!("{name} air_tce {}", case["air_tce"]);
            assert_eq!(cf.n, 4, "{what}");
            // OpticStudio の行はどれも lensbench の表にあり、値が合う
            for r in case["rows"].as_array().unwrap() {
                let op = r["op"].as_str().unwrap();
                let parm = r["parm"].as_u64().unwrap() as u8;
                let k = kind(op, parm).unwrap();
                let p = if k.is_global() {
                    Param::system(k)
                } else {
                    Param::new(r["surface"].as_u64().unwrap() as usize, k)
                };
                let expect: Vec<f64> = r["values"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                let row = cf.rows.iter().find(|x| x.param == p);
                // 平らな面の曲率 0・値 0 の行は無くてもよい
                let Some(row) = row else {
                    assert!(
                        expect.iter().all(|v| *v == 0.0),
                        "{what}: no row {op} {}",
                        r["surface"]
                    );
                    continue;
                };
                for (k, (&a, &e)) in row.values.iter().zip(&expect).enumerate() {
                    assert!(
                        (a - e).abs() <= 1e-12 * e.abs().max(1.0),
                        "{what}: {op} surface {} parm {parm} config {}: {a} vs OpticStudio {e}",
                        r["surface"],
                        k + 1
                    );
                }
            }
            // 各構成の屈折率（面の後、全波長）と焦点距離（測った EFFL は波長 1）
            for (k, c) in case["configs"].as_array().unwrap().iter().enumerate() {
                let sk = t.config(k + 1).unwrap();
                let (_, u) = sk.ptrace(1.0, 0.0, 0, None);
                let efl = -1.0 / u[sk.image() - 1];
                for (j, ns) in c["index"].as_object().unwrap() {
                    let j: usize = j.parse().unwrap();
                    for (w, n) in ns.as_array().unwrap().iter().enumerate() {
                        let n = n.as_f64().unwrap();
                        let ours = sk.n(j)[w];
                        assert!(
                            (ours - n).abs() <= 1e-9,
                            "{what} config {} surface {j} wave {}: n {ours} vs {n}",
                            k + 1,
                            w + 1
                        );
                    }
                }
                let e = c["effl"].as_f64().unwrap();
                assert!(
                    (efl - e).abs() <= 1e-9 * e.abs(),
                    "{what} config {}: EFFL {efl} vs {e}",
                    k + 1
                );
            }
        }
    }
}

/// 面タイプのパラメータ（OpticStudio 2026 R1.01 の Make Thermal の規則）: Odd Asphere の r^k の係数は s^(1−k)、Irregular の偏心と
/// Zs・Za・Zc は s 倍で傾き・角度はそのまま、Tilted の tan はそのまま（s = 1 + α ΔT。形だけを見るので面は鏡にして TCE を与える）
#[test]
fn surface_type_parameters_follow_opticstudio() {
    let head = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\n\
XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\nGCAT SCHOTT\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";
    let sys = |surf1: &str| {
        let txt = format!(
            "{head}SURF 1\n  STOP\n{surf1}  DISZ -40\n  GLAS MIRROR 0 0 1.5 4.0E+1 0 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
        );
        let raw = zmx::parse_text(&txt).unwrap();
        let opt = LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        };
        let mut s = zmx::build(&raw, &opt, &[], None).unwrap();
        // 鏡はレンズデータの TCE（N-BK7 の 7.1e-6 と同じ）
        s.set_param(Param::new(1, Kind::Tce), 7.1).unwrap();
        s
    };
    let spec = ThermalSpec {
        temps: vec![-30.0, 70.0],
        ..Default::default()
    };
    let check = |s: &System, want: &[(u8, Option<f64>)]| {
        let out = make_thermal(s, 1, &spec).unwrap();
        let cf = out.system.configs().unwrap();
        let a = s.temperature;
        let tce = 7.1e-6;
        for &(i, e) in want {
            let p = Param::new(1, Kind::Asph(i));
            let row = cf.rows.iter().find(|r| r.param == p);
            match e {
                None => assert!(row.is_none(), "parm {}", i + 1),
                Some(e) => {
                    let row = row.unwrap_or_else(|| panic!("no row of parm {}", i + 1));
                    let v = row.values[0];
                    for (k, t) in [-30.0, 70.0].iter().enumerate() {
                        let g: f64 = 1.0 + tce * (t - a);
                        let want = v * g.powf(e);
                        assert!(
                            (row.values[k + 1] - want).abs() <= 1e-12 * want.abs(),
                            "parm {} at {t}: {} vs {want}",
                            i + 1,
                            row.values[k + 1]
                        );
                    }
                }
            }
        }
        out.warnings
    };
    let odd = sys("  TYPE ODDASPHE\n  CURV 0.02\n  CONI -0.5\n  PARM 1 1e-3\n  PARM 2 1e-4\n  PARM 3 1e-5\n  PARM 4 1e-6\n  PARM 8 1e-10\n");
    let w = check(
        &odd,
        &[
            (0, Some(0.0)),
            (1, Some(-1.0)),
            (2, Some(-2.0)),
            (7, Some(-7.0)),
        ],
    );
    assert!(w.iter().all(|x| !x.contains("not scaled")), "{w:?}");
    let irr = sys("  TYPE IRREGULA\n  CURV 0.02\n  PARM 1 0.1\n  PARM 2 -0.2\n  PARM 3 1\n  PARM 4 2\n  PARM 5 0.01\n  PARM 6 0.02\n  PARM 7 0.03\n  PARM 8 30\n");
    check(
        &irr,
        &[
            (0, Some(1.0)),
            (1, Some(1.0)),
            (2, None),
            (3, None),
            (4, Some(1.0)),
            (5, Some(1.0)),
            (6, Some(1.0)),
            (7, None),
        ],
    );
    let tilt = sys("  TYPE TILTSURF\n  PARM 1 0.01\n  PARM 2 0.02\n");
    check(&tilt, &[(0, None), (1, None)]);
}

/// 鏡筒の線膨張係数を与えると、係数の無い空気の間隔が、面に同じ係数（TCE）を書いたときと同じに伸びる。間隔の面に係数が
/// あればそれを使う。与えなければ伸びず、注意を出す
#[test]
fn the_housing_expands_the_air_spaces() {
    let s = load("A0");
    let run = |s: &System, housing: Option<f64>| {
        let spec = ThermalSpec {
            temps: vec![60.0],
            housing_tce: housing,
            ..Default::default()
        };
        make_thermal(s, 1, &spec).unwrap()
    };
    let gaps: Vec<usize> = (1..s.image())
        .filter(|&j| s.surfaces[j].mat.is_air() && s.surfaces[j].t != 0.0)
        .collect();
    assert!(gaps.len() >= 2, "{gaps:?}");
    let mut own = s.clone();
    for &j in &gaps {
        own.set_param(Param::new(j, Kind::Tce), 23.6).unwrap();
    }
    let t =
        |r: &lensbench_core::thermal::Thermal, j: usize| r.system.config(2).unwrap().surfaces[j].t;
    let (none, al, want) = (run(&s, None), run(&s, Some(23.6)), run(&own, None));
    let notes = |r: &lensbench_core::thermal::Thermal| {
        (r.warnings.iter()).any(|w| w.contains("the housing doesn't expand"))
    };
    assert_eq!(
        (notes(&none), notes(&al), notes(&want)),
        (true, false, false)
    );
    assert!(!notes(&run(&s, Some(0.0))));
    for &j in &gaps {
        assert_eq!(t(&al, j), t(&want, j), "面 {j}");
        // 伸びは、およそ間隔 × α ΔT（縁の高さの伸びの分だけ違う）
        let d = t(&al, j) - t(&none, j);
        let a = s.surfaces[j].t * 23.6e-6 * (60.0 - s.temperature);
        assert!(d > 0.5 * a && d < 2.0 * a, "面 {j}: {d} {a}");
    }
    // 面の係数が先
    assert_eq!(t(&run(&own, Some(5.0)), gaps[0]), t(&want, gaps[0]));
}

/// 鏡筒の係数の桁ちがい（1/°C の値）と、室温から遠い温度には注意を出す。低膨張の材料・樹脂・ふつうの温度には出さない
#[test]
fn odd_housing_coefficients_and_temperatures_are_noted() {
    let s = load("A0");
    let run = |tce: f64, t: f64| {
        let spec = ThermalSpec {
            temps: vec![t],
            housing_tce: Some(tce),
            ..Default::default()
        };
        make_thermal(&s, 1, &spec).unwrap().warnings
    };
    let said = |tce: f64| {
        let all = run(tce, 60.0);
        all.into_iter().find(|w| w.contains("is taken in 1e-6/°C"))
    };
    let small = said(0.000023).unwrap();
    assert!(small.contains("(for 0.000023 /°C give 23)"), "{small}");
    assert!(said(-0.000023).is_some() && said(23600.0).is_some());
    for ok in [0.0, 0.05, -0.5, 23.6, 200.0] {
        assert_eq!(said(ok), None, "{ok}");
    }
    let far = |t: f64| run(23.6, t).iter().any(|w| w.contains("extrapolated"));
    assert_eq!(
        [500.0, -200.0, 200.0, -60.0].map(far),
        [true, true, false, false]
    );
    let spec = ThermalSpec {
        temps: vec![-300.0],
        ..Default::default()
    };
    let e = make_thermal(&s, 1, &spec).unwrap_err().to_string();
    assert!(e.contains("-273.15"), "{e}");
}

/// 傾けたレンズの後の間隔は座標ブレークの行の厚みになる。鏡筒の係数はそこにも効き、ガラスの中の座標ブレーク（面へ戻る厚み）は
/// 動かさない
#[test]
fn the_housing_expands_the_space_after_a_tilted_lens() {
    let t = "MODE SEQ\nUNIT MM\nENPD 4\nTEMP 20 1\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  DISZ INFINITY\nSURF 1\n  TYPE STANDARD\n  STOP\n  DISZ 20\n\
SURF 2\n  TYPE COORDBRK\n  PARM 3 10\n  DISZ 0\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.02\n  GLAS N-BK7 0 0 1.5 60\n  DISZ 4\n\
SURF 4\n  TYPE COORDBRK\n  DISZ -1\nSURF 5\n  TYPE STANDARD\n  GLAS N-BK7 0 0 1.5 60\n  DISZ 1\n\
SURF 6\n  TYPE STANDARD\n  DISZ 0\nSURF 7\n  TYPE COORDBRK\n  PARM 3 -10\n  DISZ 60\n\
SURF 8\n  TYPE STANDARD\n  DISZ 0\n";
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::build(&zmx::parse_text(t).unwrap(), &opt, &[], None).unwrap();
    let at = |housing: Option<f64>| {
        let spec = ThermalSpec {
            temps: vec![60.0],
            housing_tce: housing,
            ..Default::default()
        };
        let r = make_thermal(&s, 1, &spec).unwrap();
        let v: Vec<f64> = (r.system.config(2).unwrap().surfaces.iter())
            .map(|d| d.t)
            .collect();
        (v, r.warnings)
    };
    let grow = 1.0 + 23.6e-6 * (60.0 - s.temperature);
    let (none, _) = at(None);
    let (al, _) = at(Some(23.6));
    assert_eq!((none[7], none[4]), (60.0, -1.0));
    assert!((al[7] - 60.0 * grow).abs() < 1e-12, "{}", al[7]);
    assert!((al[1] - none[1]) > 0.5 * 20.0 * (grow - 1.0), "{}", al[1]);
    assert_eq!(al[4], -1.0);
}

/// 自由曲面のある系で、作った結果をもう一度掛けても全部の行が同じ値になる
#[test]
fn making_thermal_twice_gives_the_same_rows() {
    use lensbench_core::biconic::XyPoly;
    use lensbench_core::surface::SurfType;
    // A0 の面を同じ形の biconic_xy にした系（半直径の小さい面・大きい面の両方）
    let biconic = |j: usize| {
        let mut rx = load("A0").into_prescription();
        let d = &mut rx.surfaces[j];
        assert!(d.asph().iter().all(|a| *a == 0.0));
        d.set_type(SurfType::BiconicXy);
        *d.xy_mut().unwrap() = Some(XyPoly::from_terms(6.0, &[(2, 1, 1e-4)]).unwrap().into());
        rx.build_raw().unwrap()
    };
    let spec = ThermalSpec {
        temps: vec![0.0, 40.0],
        ..Default::default()
    };
    let mut cases: Vec<(String, System)> = ["A0", "Z0", "Z1", "Z3", "G2"]
        .map(|n| (n.to_string(), load(n)))
        .into();
    cases.extend([1, 2].map(|j| (format!("biconic {j}"), biconic(j))));
    for (name, s) in cases {
        let once = make_thermal(&s, 1, &spec).unwrap().system;
        let twice = make_thermal(&once, 1, &spec).unwrap().system;
        let (a, b) = (once.configs().unwrap(), twice.configs().unwrap());
        assert_eq!(a.rows.len(), b.rows.len(), "{name}");
        for (x, y) in a.rows.iter().zip(&b.rows) {
            assert_eq!(x.param, y.param, "{name}");
            for (u, v) in x.values.iter().zip(&y.values) {
                assert!(
                    (u - v).abs() <= 1e-13 * (1.0 + u.abs()),
                    "{name} {}: {u} then {v}",
                    x.param.name()
                );
            }
        }
    }
}
