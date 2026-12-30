//! 公差の感度・逆感度・補償のしかたを OpticStudio の公差解析と比べる（tests/tolerance_os/A0: A0 に RSCE の評価関数と
//! 手で組んだ公差の表を入れた系と、OpticStudio 2026 R1.01 の結果 os.json）。
//!
//! 公差の表は .zmx の TOL の行から [`lensbench_design::tol_zmx`] で読む。写し方: TRAD → 面の曲率半径 `s.r`、TTHI s s → 厚さ `s.t`（後ろの面をずらす）、TEDX・TEDY・TETX・TETY → 玉の
//! 偏心・傾き（回転の中心は玉の前の頂点で OpticStudio の既定と同じ）、TSTX → 面の傾き `s.tx`、TIND → `s.nd`、
//! TABB → `s.vd`（どちらもモデルガラスの式で波長ごとの変化を決める。OpticStudio と同じ解釈）、COMP → 補償子 `8.t`。
//! TIND・TABB は面のガラスの nd・vd のずれ（dnd・dvd）にし、モデルガラスの式の差を波長ごとにそのまま足すので、
//! ほかの公差と同じ精度で合う。

use lensbench_core::System;
use lensbench_design::montecarlo::run;
use lensbench_design::tol_zmx;
use lensbench_design::tolerance::{out_opts, result_json, spec_from_json};
use lensbench_formats::zmx::{self, tol, LoadOptions};
use serde_json::{json, Value};
use std::collections::HashMap;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dir() -> std::path::PathBuf {
    root().join("tests/tolerance_os/A0")
}

fn load() -> System {
    zmx::load_with(
        &dir().join("system.zmx"),
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn os() -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir().join("os.json")).unwrap()).unwrap()
}

/// .zmx の評価関数（RSCE 3 行）を写した項
fn terms(s: &System) -> Vec<Value> {
    let mf = lensbench_formats::zmx::merit::merit_function(&dir().join("system.zmx")).unwrap();
    let z = lensbench_design::merit_zmx::terms_from_zmx(
        &mf,
        s.primary + 1,
        s.image(),
        &lensbench_design::merit_zmx::ZmxSys::of(s),
    );
    assert!(z.notes.is_empty(), "{:?}", z.notes);
    assert_eq!(z.terms.len(), 3);
    z.terms
}

/// 実行 run の設定（逆感度・補償のしかた）
fn spec_for(s: &System, run: &Value) -> Value {
    // 公差の表は .zmx の TOL の行から読み込み（tol_zmx）、範囲だけ実行の前の値（逆感度の x の実行は倍率が違う）にする
    let mut cfg = vec![s.clone()];
    let z = tol_zmx::tols_from_zmx(
        &tol::tolerance_data(&dir().join("system.zmx")).unwrap(),
        &mut cfg,
    );
    assert!(z.notes.is_empty(), "{:?}", z.notes);
    assert_eq!(
        z.compensators,
        vec![json!({"param": "8.t", "lo": -5.0, "hi": 5.0})]
    );
    let rows = run["rows"].as_array().unwrap();
    assert_eq!(z.tols.len(), rows.len());
    let tols: Vec<Value> = z
        .tols
        .iter()
        .zip(rows)
        .map(|(t, r)| {
            let ints: Vec<u64> = r["ints"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap())
                .collect();
            let label = format!(
                "{} {} {}",
                r["type"].as_str().unwrap(),
                ints[0],
                ints.get(1).copied().unwrap_or(0)
            );
            assert_eq!(t["label"], json!(label));
            let mut t = t.clone();
            t["lo"] = r["before"][0].clone();
            t["hi"] = r["before"][1].clone();
            t
        })
        .collect();
    let comp_mode = match run["comp"].as_str().unwrap() {
        "OptimizeAll_DLS" => "optimize",
        "ParaxialFocus" => "paraxial",
        "None" => "none",
        x => panic!("{x}"),
    };
    let mut v = json!({
        "preset": "none", "merit": "none", "method": "full", "terms": terms(s), "tols": tols,
        "compensators": z.compensators, "comp_mode": comp_mode, "trials": 0,
        "comp_iters": 30,
    });
    match run["mode"].as_str().unwrap() {
        "InverseLimit" => v["inverse"] = json!({"limit": run["value"]}),
        "InverseIncrement" => v["inverse"] = json!({"increment": run["value"]}),
        _ => {}
    }
    v
}

/// 実行 name を lensbench で回し、（公称、RSS の見積り、公差の label → 感度の行）にする
fn lensbench_run(name: &str) -> (f64, Option<f64>, HashMap<String, Value>) {
    let s = load();
    let o = os();
    let run_v = &o["runs"][name];
    let v = spec_for(&s, run_v);
    let spec = spec_from_json(&v, vec![s], &HashMap::new()).unwrap();
    let r = run(&spec).unwrap();
    let out = result_json(&spec, &r, &out_opts(&json!({})).unwrap());
    let nominal = out["nominal"]["merit"].as_f64().unwrap();
    let m = out["sensitivity"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["label"].as_str().unwrap().to_string(), x.clone()))
        .collect();
    (nominal, out["rss_estimate"].as_f64(), m)
}

/// 許す差
struct Tol {
    /// 評価の差 / 評価の変化（変化が公称の 1e-2 より小さい項目は公称の 1e-2 で割る）
    crit: f64,
    /// 締めた値の相対差
    value: f64,
    /// 補償子の値の差 [mm]
    comp: f64,
}

const TOL: Tol = Tol {
    crit: 5e-4,
    value: 1e-5,
    comp: 1e-4,
};

/// 実行 name の公称・各公差の評価・締めた値・補償子を比べ、いちばん大きい差を返す（許す差を超えたら落とす）
fn compare(name: &str, tol: &Tol) {
    let o = os();
    let run_v = &o["runs"][name];
    let (nominal, rss, m) = lensbench_run(name);
    let n_os = run_v["nominal"].as_f64().unwrap();
    println!("{name}: nominal lensbench {nominal:.8} OS {n_os:.8}");
    assert!(
        (nominal - n_os).abs() <= 1e-7,
        "{name} nominal {nominal} {n_os}"
    );
    let mut by_ty: std::collections::BTreeMap<String, (f64, String, f64, String)> =
        Default::default();
    let mut worst_comp = 0.0f64;
    for r in run_v["rows"].as_array().unwrap() {
        let ints: Vec<u64> = r["ints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap())
            .collect();
        let ty = r["type"].as_str().unwrap();
        let label = format!("{ty} {} {}", ints[0], ints.get(1).copied().unwrap_or(0));
        let x = &m[&label];
        let sides = [("min", "lo", 0), ("max", "hi", 1)];
        for (side, k, ci) in sides {
            let os_v = r[side][0].as_f64().unwrap();
            let os_c = r[side][1].as_f64().unwrap();
            let lb_v = x[k].as_f64().unwrap();
            let lb_c = x[&format!("merit_{k}")].as_f64().unwrap();
            // OS は 8 桁で出すので 1e-8 の丸めを除く
            let dc = ((lb_c - os_c).abs() - 1e-8).max(0.0) / ((os_c - n_os).abs().max(1e-2 * n_os));
            let dv = (lb_v - os_v).abs() / os_v.abs().max(1e-12);
            let vmsg = format!("{label} {side}: lensbench {lb_v:.8} OS {os_v:.8}");
            // 補償子（OS は 6 桁で出す。評価の底が平らなので、値は評価ほど合わない）
            if let Some(c) = r["comp"].as_array() {
                let os_k = c[ci].as_f64().unwrap();
                let lb_k = x[&format!("comp_{k}")][0].as_f64().unwrap();
                assert!(
                    (lb_k - os_k).abs() <= tol.comp,
                    "{name} {label} {side} comp: lensbench {lb_k:.6} OS {os_k:.6}"
                );
                worst_comp = worst_comp.max((lb_k - os_k).abs());
            } else {
                assert!(x[&format!("comp_{k}")].is_null(), "{name} {label}: comp");
            }
            assert!(
                dc <= tol.crit,
                "{name} {label} {side}: criterion lensbench {lb_c:.8} OS {os_c:.8} ({dc:.3e})"
            );
            assert!(dv <= tol.value, "{name} {vmsg} ({dv:.3e})");
            let e = by_ty
                .entry(ty.to_string())
                .or_insert((0.0, String::new(), 0.0, String::new()));
            if dc > e.0 {
                e.0 = dc;
                e.1 = format!("{label} {side}: lensbench {lb_c:.8} OS {os_c:.8}");
            }
            if dv > e.2 {
                e.2 = dv;
                e.3 = vmsg;
            }
        }
    }
    // RSS の見積り: OpticStudio の Estimated change は √Σ (lo 側の変化² + hi 側の変化²)/2（出力と 8 桁で一致）
    let os_rss: f64 = run_v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let a = r["min"][1].as_f64().unwrap() - n_os;
            let b = r["max"][1].as_f64().unwrap() - n_os;
            (a * a + b * b) / 2.0
        })
        .sum::<f64>()
        .sqrt();
    let lb_rss = rss.unwrap() - nominal;
    println!("  RSS change: lensbench {lb_rss:.8} OS {os_rss:.8}");
    assert!(
        (lb_rss - os_rss).abs() <= tol.crit * os_rss,
        "{name} RSS {lb_rss} {os_rss}"
    );
    for (t, e) in &by_ty {
        println!(
            "  {t}: crit {:.3e} ({}) | value {:.3e} ({})",
            e.0, e.1, e.2, e.3
        );
    }
    println!("  comp: {worst_comp:.2e}");
}

/// 感度（補償子 DLS・補償しない）、逆感度（Limit・Increment、DLS・近軸の焦点）。x は公差を 10 倍にした系
#[test]
fn matches_opticstudio() {
    for n in [
        "R1", "R2", "R3", "R4", "R5", "R1x", "R2x", "R3x", "R4x", "R5x",
    ] {
        compare(n, &TOL);
    }
}

/// 近軸の焦点の補償（Paraxial Focus）は像面の前の厚さ（面 8、TTHI 8 8）の公差を打ち消す。OpticStudio 2026 R1.01 の
/// 感度（±0.05、評価の変化 "−側 / +側"）: 補償なし −0.00143802 / +0.00189914、Paraxial Focus 0 / 0、
/// TTHI 2 2 は Paraxial Focus で +0.00023466 / −0.00014259（公称 0.01885881）
#[test]
fn paraxial_focus_cancels_the_last_thickness() {
    let s = load();
    let sens = |mode: &str| {
        let v = json!({
            "preset": "none", "merit": "none", "method": "full", "terms": terms(&s),
            "tols": [
                {"label": "TTHI 8 8", "param": "8.t", "lo": -0.05, "hi": 0.05},
                {"label": "TTHI 2 2", "param": "2.t", "lo": -0.05, "hi": 0.05},
            ],
            "compensators": ["8.t"], "comp_mode": mode, "trials": 0,
        });
        let spec = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
        let r = run(&spec).unwrap();
        let out = result_json(&spec, &r, &out_opts(&json!({})).unwrap());
        let n = out["nominal"]["merit"].as_f64().unwrap();
        assert!((n - 0.01885881).abs() < 1e-7, "{mode} nominal {n}");
        let row = |label: &str| {
            let x = out["sensitivity"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["label"] == label)
                .unwrap()
                .clone();
            [
                x["merit_lo"].as_f64().unwrap() - n,
                x["merit_hi"].as_f64().unwrap() - n,
            ]
        };
        (row("TTHI 8 8"), row("TTHI 2 2"))
    };
    let close = |a: [f64; 2], b: [f64; 2], what: &str| {
        for k in 0..2 {
            assert!(
                (a[k] - b[k]).abs() <= 2e-8,
                "{what}: lensbench {a:?} OS {b:?}"
            );
        }
    };
    let (last, _) = sens("none");
    close(last, [-0.00143802, 0.00189914], "none TTHI 8 8");
    let (last, t2) = sens("paraxial");
    close(last, [0.0, 0.0], "paraxial TTHI 8 8");
    close(t2, [0.00023466, -0.00014259], "paraxial TTHI 2 2");
}

/// tests/tolerance_os/A0_1334: A0 に縞・不規則性・半径の向きの偏心の公差（TFRN・TIRX・TIRY・TIRR・TEXI・TEZI・TSDR・TEDR、
/// 各行の後に SAVE）を入れた系と、OpticStudio 2026 R1.01 の感度（補償なし、評価関数 = RSCE 3 行）の os.json（S1）
fn load_1334() -> (System, Vec<Value>, Value) {
    let d = root().join("tests/tolerance_os/A0_1334");
    let f = d.join("s1.zmx");
    let s = zmx::load_with(
        &f,
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let mut cfg = vec![s];
    let z = tol_zmx::tols_from_zmx(&tol::tolerance_data(&f).unwrap(), &mut cfg);
    assert!(z.notes.is_empty(), "{:?}", z.notes);
    let mf = lensbench_formats::zmx::merit::merit_function(&f).unwrap();
    let s = cfg.pop().unwrap();
    let t = lensbench_design::merit_zmx::terms_from_zmx(
        &mf,
        s.primary + 1,
        s.image(),
        &lensbench_design::merit_zmx::ZmxSys::of(&s),
    );
    let v = json!({
        "preset": "none", "merit": "none", "method": "full", "terms": t.terms, "tols": z.tols,
        "comp_mode": "none", "trials": 0,
    });
    let o: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("os.json")).unwrap()).unwrap();
    (s, vec![v], o["S1"].clone())
}

/// 縞の公差（試験の波長は主波長）・TIR・Irregular の不規則性・Zernike の不規則性・半径の向きの偏心の感度が、
/// OpticStudio の評価の丸め（8 桁）まで同じ
#[test]
fn surface_form_tolerances_match_opticstudio() {
    let (s, v, os) = load_1334();
    let spec = spec_from_json(&v[0], vec![s], &HashMap::new()).unwrap();
    let r = run(&spec).unwrap();
    let out = result_json(&spec, &r, &out_opts(&json!({})).unwrap());
    let n = out["nominal"]["merit"].as_f64().unwrap();
    assert!((n - os["nominal"].as_f64().unwrap()).abs() < 1e-8);
    let sens = out["sensitivity"].as_array().unwrap();
    let rows = os["rows"].as_array().unwrap();
    // 向きの補助（角度・成分）は感度に出ない
    assert_eq!(sens.len(), rows.len());
    for r in rows {
        let ty = r["type"].as_str().unwrap();
        let a = r["ints"][0].as_u64().unwrap();
        let x = sens
            .iter()
            .find(|x| {
                let l: Vec<&str> = x["label"].as_str().unwrap().split(' ').collect();
                l[0] == ty && l[1] == a.to_string()
            })
            .unwrap_or_else(|| panic!("{ty} {a}"));
        for (k, side) in [("merit_lo", "min"), ("merit_hi", "max")] {
            let lb = x[k].as_f64().unwrap();
            let o = r[side][1].as_f64().unwrap();
            println!("{ty} {a} {side}: lensbench {lb:.10} OS {o:.8}");
            if matches!(ty, "TEXI" | "TEZI") {
                // 近軸の量に入れるかの違いだけ、OpticStudio と違う（下の試験）
                assert!((lb - o).abs() > 5e-5, "{ty} {a} {side}: {lb} {o}");
                continue;
            }
            assert!((lb - o).abs() < 6e-9, "{ty} {a} {side}: {lb} {o}");
        }
    }
}

/// TEXI・TEZI: OpticStudio は面を Zernike Sag にするので、ρ² の項が近軸の後ろ焦点のソルブ（面 7 の MAZH）と瞳も動かす。
/// 面の誤差は近軸の量に入れないので動かない。違いはそれだけ: 同じ項の Zernike Sag の面なら OpticStudio と 8 桁まで同じで、
/// ソルブを外し、光束を絞りの大きさで決めれば（近軸の瞳を使わない）、面の誤差と Zernike Sag の面が同じ
#[test]
fn zernike_tolerances_differ_from_opticstudio_only_in_the_paraxial_values() {
    use lensbench_core::freeform::ZernSag;
    use lensbench_core::surface::SurfType;
    use lensbench_core::system::{Aiming, ApertureKind};
    let (s, v, os) = load_1334();
    let run_with = |s: &System, tols: &[Value]| {
        let mut v = v[0].clone();
        v["tols"] = json!(tols);
        let spec = spec_from_json(&v, vec![s.clone()], &HashMap::new()).unwrap();
        let r = run(&spec).unwrap();
        result_json(&spec, &r, &out_opts(&json!({})).unwrap())["sensitivity"][0].clone()
    };
    let fixed = |s: &System| {
        let mut s = s.clone();
        s.edit(|rx| {
            rx.solves.clear();
            // 項の円（半直径）は変えず、光線がその中に入る大きさに絞る（Fringe の Zernike Sag は円の外へ延ばさない）
            for d in rx.surfaces.iter_mut() {
                d.semi_auto = false;
            }
            rx.aiming = Aiming::Real;
            rx.aperture = (ApertureKind::Float, 2.5);
            let stop = rx.stop();
            rx.surfaces[stop].semi = 2.5;
            Ok(())
        })
        .unwrap();
        s
    };
    let items = v[0]["tols"].as_array().unwrap();
    for (label, j, fringe, from, to) in [
        ("TEXI 3", 3, true, 4, 9),
        ("TEXI 7", 7, true, 2, 37),
        ("TEZI 4", 4, false, 4, 15),
    ] {
        let of = |x: &&Value| x["label"].as_str().is_some_and(|l| l.starts_with(label));
        let irr = items.iter().find(of).unwrap().clone();
        // 同じ公差を Zernike Sag の面の係数に（1 項は値/√n）
        let mut z = s.clone();
        z.edit(|rx| {
            let d = &mut rx.surfaces[j];
            let semi = d.semi;
            d.set_type(if fringe {
                SurfType::ZernikeFringe
            } else {
                SurfType::ZernikeStd
            });
            d.semi = semi;
            let sag = ZernSag::new(fringe, semi, vec![0.0; to], !fringe);
            *d.zern_mut().unwrap() = Some(std::sync::Arc::new(sag));
            Ok(())
        })
        .unwrap();
        let f = 1e-3 / ((to - from + 1) as f64).sqrt();
        let names: Vec<String> = (from..=to).map(|n| format!("{j}.z{n}")).collect();
        let coef = json!({
            "label": label, "params": names,
            "lo": irr["lo"].as_f64().unwrap() * f, "hi": irr["hi"].as_f64().unwrap() * f,
        });
        let row = os["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| format!("{} {}", r["type"].as_str().unwrap(), r["ints"][0]) == label);
        let sag = run_with(&z, std::slice::from_ref(&coef));
        let (free, same) = (run_with(&fixed(&s), &[irr]), run_with(&fixed(&z), &[coef]));
        for (k, side) in [("merit_lo", "min"), ("merit_hi", "max")] {
            let (a, b) = (
                sag[k].as_f64().unwrap(),
                row.unwrap()[side][1].as_f64().unwrap(),
            );
            assert!((a - b).abs() < 6e-9, "{label} {side}: {a} {b}");
            let (a, b) = (free[k].as_f64().unwrap(), same[k].as_f64().unwrap());
            assert!((a - b).abs() < 1e-12, "{label} {side}: {a} {b}");
        }
    }
}

/// 試行の向き: TEZI は係数の向きが乱数で RMS がいつも上限、TSDR・TEDR は向きが一様で大きさが上限以下、TIRR は非点収差の
/// 角度が 0〜360°（OpticStudio のモンテカルロの系と同じ扱い）
#[test]
fn surface_form_tolerances_draw_directions() {
    use lensbench_core::param::{Kind, Param};
    use lensbench_design::montecarlo::{draw_trial, perturbed};
    let (s, mut v, _) = load_1334();
    v[0]["trials"] = json!(20);
    let spec = spec_from_json(&v[0], vec![s.clone()], &HashMap::new()).unwrap();
    let z4 = |c: &System| -> Vec<f64> {
        (4..=15)
            .map(|k| c.get_param(Param::new(4, Kind::ErrTerm(k))).unwrap())
            .collect()
    };
    let (mut dirs, mut angles, mut astig) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..20 {
        let d = draw_trial(&spec, i).unwrap();
        let c = &perturbed(&spec, &d).unwrap()[0];
        let z = z4(c);
        let rms = z.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!((rms - 2e-5).abs() < 1e-15, "trial {i}: TEZI RMS {rms}");
        dirs.push(z[0] / rms);
        let (dx, dy) = (
            c.get_param(Param::new(6, Kind::Dx)).unwrap(),
            c.get_param(Param::new(6, Kind::Dy)).unwrap(),
        );
        assert!(dx.hypot(dy) <= 0.02 + 1e-15, "trial {i}: TSDR {dx} {dy}");
        angles.push(dy.atan2(dx));
        // TIRR の非点収差（項 5・6）は、球面収差（項 11）と割合が同じで、角度だけ試行ごとに違う
        let t = |n| c.get_param(Param::new(2, Kind::ErrTerm(n))).unwrap();
        let (a5, a6, a11) = (t(5), t(6), t(11));
        let ratio = a5.hypot(a6) / a11.abs();
        let want = 6.0 * 5f64.sqrt() / (2.0 * 6f64.sqrt());
        assert!((ratio - want).abs() < 1e-9, "trial {i}: TIRR {ratio}");
        astig.push(a5.atan2(a6));
    }
    // 向きはばらつく（同じ向きばかりでない）
    let spread = |x: &[f64]| {
        x.iter().cloned().fold(f64::MIN, f64::max) - x.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(
        spread(&dirs) > 0.5 && spread(&angles) > 3.0 && spread(&astig) > 3.0,
        "{dirs:?} {angles:?} {astig:?}"
    );
}

/// A0_1334 の系（s1.zmx。マルチコンフィグの表は THIC 3 の 1 行）の公差の行を rows にした系と、補償なし・試行 0 の設定と注意
fn load_1334_rows(rows: &[&str]) -> (System, Value, Vec<String>) {
    let d = root().join("tests/tolerance_os/A0_1334");
    let f = d.join("s1.zmx");
    let b = std::fs::read(&f).unwrap();
    let w: Vec<u16> = b
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let src = String::from_utf16_lossy(&w);
    let mut lines: Vec<&str> = src.trim_start_matches('\u{feff}').lines().collect();
    let at = lines.iter().position(|l| l.starts_with("TOL ")).unwrap();
    lines.retain(|l| !l.starts_with("TOL "));
    lines.splice(at..at, rows.iter().copied());
    let txt = lines.join("\n");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_text_with(&txt, &f, &opt).unwrap();
    let mut cfg = vec![s];
    let z = tol_zmx::tols_from_zmx(&tol::tolerance_data_text(&txt).unwrap(), &mut cfg);
    let mf = lensbench_formats::zmx::merit::merit_function_text(&txt).unwrap();
    let s = cfg.pop().unwrap();
    let t = lensbench_design::merit_zmx::terms_from_zmx(
        &mf,
        s.primary + 1,
        s.image(),
        &lensbench_design::merit_zmx::ZmxSys::of(&s),
    );
    let v = json!({
        "preset": "none", "merit": "none", "method": "full", "terms": t.terms, "tols": z.tols,
        "comp_mode": "none", "trials": 0,
    });
    (s, v, z.notes)
}

/// 転がり（面 Int3 の曲率中心のまわりの玉の傾き。TRL* は TIR から角度）・マルチコンフィグの値・半直径・MPVT 2・3（注意つきで前の
/// 頂点）の感度が OpticStudio と同じ。TARX・TARR は Int3 が玉の前の面のとき OpticStudio が Min の側を計算できない
/// （"Cannot pickup curvature"）ので Max だけ（os.json の S4_01_TARX・S4_03_TARR は Summary の Max の行）。S5 の MPVT 4・1 の後の
/// TETX 6 7・TETY 6 7 は比べない（OpticStudio 26.1 は感度では MPVT を無視して前の頂点に置き、モンテカルロの系だけで使う。
/// lensbench はどちらでも中点・後ろの頂点）
#[test]
fn roll_and_other_tolerances_match_opticstudio() {
    let o: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("tests/tolerance_os/A0_1334/os.json")).unwrap(),
    )
    .unwrap();
    let row = |s: &str| format!("TOL {s} 0 0 0 0");
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("S4_01_TARX", vec![row("TARX 1 2 -0.05 0.05 1")]),
        ("S4_02_TARY", vec![row("TARY 3 4 -0.05 0.05 4")]),
        ("S4_03_TARR", vec![row("TARR 6 7 0 0.05 6")]),
        ("S4_04_TRLX", vec![row("TRLX 1 2 -0.01 0.01 2")]),
        ("S4_06_TRLR", vec![row("TRLR 6 7 0 0.01 7")]),
        ("S4_10_TMCO", vec![row("TMCO 1 1 -0.05 0.05 0")]),
        ("S4_11_TSDI", vec![row("TSDI 1 0 -0.5 0.5 0")]),
        (
            "S5",
            [
                "MPVT 2 0 0 0 0",
                "TETX 1 2 -0.1 0.1 0",
                "MPVT 3 0 0 0 0",
                "TETX 3 4 -0.1 0.1 0",
            ]
            .iter()
            .map(|s| row(s))
            .collect(),
        ),
    ];
    for (name, rows) in cases {
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let (s, v, notes) = load_1334_rows(&rows);
        // MPVT 2・3 は注意つきで前の頂点
        let pivots = if name == "S5" { 2 } else { 0 };
        assert_eq!(notes.len(), pivots, "{name}: {notes:?}");
        let spec = spec_from_json(&v, vec![s], &HashMap::new()).unwrap();
        let r = run(&spec).unwrap();
        let out = result_json(&spec, &r, &out_opts(&json!({})).unwrap());
        let os = &o[name];
        let n = out["nominal"]["merit"].as_f64().unwrap();
        assert!((n - os["nominal"].as_f64().unwrap()).abs() < 1e-8, "{name}");
        let sens = out["sensitivity"].as_array().unwrap();
        let orows: Vec<&Value> = os["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["ints"][0].as_u64() != Some(6) || name != "S5")
            .collect();
        assert_eq!(sens.len(), orows.len(), "{name}");
        for (x, r) in sens.iter().zip(orows) {
            // 感度は並べ替えられるのでラベルで引く
            let ints: Vec<String> = r["ints"]
                .as_array()
                .unwrap()
                .iter()
                .take(2)
                .map(|i| i.to_string())
                .collect();
            let want = format!("{} {}", r["type"].as_str().unwrap(), ints.join(" "));
            let x = sens
                .iter()
                .find(|x| x["label"].as_str().unwrap().starts_with(&want))
                .unwrap_or_else(|| panic!("{name}: {want} in {x}"));
            for (k, side) in [("merit_lo", "min"), ("merit_hi", "max")] {
                let Some(ov) = r.get(side) else { continue };
                let lb = x[k].as_f64().unwrap();
                let ov = ov[1].as_f64().unwrap();
                println!("{name} {want} {side}: lensbench {lb:.10} OS {ov:.8}");
                assert!((lb - ov).abs() < 6e-9, "{name} {want} {side}: {lb} {ov}");
            }
        }
    }
}
