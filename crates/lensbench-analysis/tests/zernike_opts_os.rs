//! Zernike の Ref OPD To Vertex・中間の面（Surface）・部分開口（Sx・Sy・Sr）を OpticStudio 2026 R1.01 の出力
//! （tests/seidel_zernike_os/zernike_opts_os.json、非公開側の測定から作る）と比べる。系は A0・D0（tests/refs）と、
//! A0 の絞りを面 1 に移した S1。Full-Field Aberration も同じ測定の表と比べる。
//!
//! OpticStudio と違えた所: 頂点の基準と部分開口を一緒に使うとき、OpticStudio は傾きを部分開口の座標で全体の瞳と同じ
//! 大きさに足す。lensbench は傾きを全体の瞳の座標の関数として足すので、部分開口の座標の傾きは Sr 倍になる（物理的な光路差）

use lensbench_analysis::analysis::{zernike_with, ZernKind, ZernOpts};
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::Value;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A0・D0（tests/refs）と、A0 の絞りを面 1 に移した S1
fn load(name: &str) -> System {
    if name == "S1" {
        let mut s = load("A0");
        s.set_stop(1).unwrap();
        return s;
    }
    let p = root().join("tests/refs").join(name).join("system.zmx");
    zmx::load_with(
        &p,
        &LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root().join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

fn os() -> Value {
    let p = root().join("tests/seidel_zernike_os/zernike_opts_os.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// 名前（A0_zs_f2_sub2 など）から設定を読む
fn case(name: &str) -> (String, ZernKind, usize, usize, ZernOpts, f64, Option<usize>) {
    let p: Vec<&str> = name.split('_').collect();
    let kind = match p[1] {
        "zs" => ZernKind::Standard,
        "zf" => ZernKind::Fringe,
        _ => ZernKind::Annular,
    };
    let field: usize = p[2][1..].parse().unwrap();
    let mut o = ZernOpts::default();
    let mut w = 2;
    let mut surface = None;
    const SUBS: [[f64; 3]; 4] = [
        [0.3, 0.0, 0.5],
        [0.0, 0.4, 0.5],
        [0.2, -0.3, 0.6],
        [0.0, 0.0, 0.5],
    ];
    for q in &p[3..] {
        if *q == "vertex" {
            o.vertex = true;
        } else if let Some(k) = q.strip_prefix("sub") {
            o.sub = Some(match k {
                "_out" | "" => [0.6, 0.0, 0.6],
                k => SUBS[k.parse::<usize>().unwrap()],
            });
        } else if let Some(k) = q.strip_prefix('s') {
            surface = Some(k.parse().unwrap());
        } else if let Some(k) = q.strip_prefix('w') {
            w = k.parse().unwrap();
        }
    }
    let eps = if kind == ZernKind::Annular { 0.3 } else { 0.0 };
    (p[0].to_string(), kind, field, w, o, eps, surface)
}

/// 37 項・格子 64・波長 2（w1 の件は波長 1）。係数は表の 8 桁に計算の違いを足した 1e-7 + 1e-8 × 係数の大きさで一致する。
/// 頂点の基準＋部分開口（A0_zs_f4_vertex_sub2）だけは傾き（Z2・Z3）が違う（下の注意）
#[test]
fn zernike_options_match_opticstudio() {
    let o = os();
    let mut n = 0;
    for (name, v) in o.as_object().unwrap() {
        if !name.contains("_z") {
            continue;
        }
        let (sys, kind, field, w, opts, eps, surface) = case(name);
        let mut s = load(&sys);
        if let Some(k) = surface {
            let at = serde_json::json!({ "surface": k, "offset": "focus" });
            s = (s.image_at(&serde_json::from_value(at).unwrap()).unwrap()).0;
        }
        let f = FieldSel::Index(field - 1);
        let z = zernike_with(&s, f, Some(w - 1), kind, 37, 64, false, eps, &opts)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let oc: Vec<f64> = v["coef"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        assert_eq!(oc.len(), 37, "{name}");
        let scale = oc.iter().map(|x| x.abs()).fold(1.0, f64::max);
        for (i, (a, b)) in z.coef.iter().zip(&oc).enumerate() {
            if name.ends_with("vertex_sub2") && (i == 1 || i == 2) {
                // OpticStudio は部分開口の座標 F の傾きを、全体の瞳の傾きと同じ大きさで足す（部分開口の半径 Sr を掛けない）。
                // 傾きは瞳の座標 P = S + Sr F の関数なので、F の係数は Sr 倍になる（lensbench）
                let plain = oc[i] - o[&name.replace("vertex_", "")]["coef"][i].as_f64().unwrap();
                let mine = a - o[&name.replace("vertex_", "")]["coef"][i].as_f64().unwrap();
                assert!(
                    (mine / plain - 0.6).abs() < 2e-3,
                    "{name} Z{}: {mine} vs {plain}",
                    i + 1
                );
                continue;
            }
            assert!(
                (a - b).abs() <= 1e-7 + 1e-8 * scale,
                "{name} Z{}: lb {a} vs OS {b}",
                i + 1
            );
        }
        // P-V・RMS は当てはめに使った点の値（部分開口の中心の基準でもピストンだけの違いなので同じ）
        // 円環（_za_）の P-V・RMS は OpticStudio が遮蔽の内側も含めた円で出す（seidel_zernike_os と同じ違い）
        if !name.contains("vertex") && !name.contains("_za_") {
            let near = |a: f64, b: &Value, what: &str| {
                let b = b.as_f64().unwrap();
                assert!(
                    (a - b).abs() <= 1e-7 + 1e-7 * b.abs(),
                    "{name} {what}: {a} vs {b}"
                );
            };
            near(z.pv, &v["pv_chief"], "P-V");
            near(z.rms_chief, &v["rms_chief"], "RMS to chief");
            near(z.rms_centroid, &v["rms_centroid"], "RMS to centroid");
        }
        n += 1;
    }
    assert!(n >= 60, "{n} cases");
}

fn run(s: &System, name: &str, p: Value) -> Value {
    let cx = lensbench_analysis::Cx::new(s);
    lensbench_analysis::Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&cx, &p)
        .unwrap()
}

/// OpticStudio の Full-Field Aberration と、同じ設定の full-field-aberration（波長 2、瞳 32、37 項）
#[test]
fn full_field_matches_opticstudio() {
    use serde_json::json;
    let o = os();
    let debug = std::env::var("LB_DEBUG").is_ok();
    let cases: Vec<(&str, Value)> = vec![
        ("A0_ffa_default", json!({})),
        ("D0_ffa_default", json!({})),
        (
            "A0_ffa_PrimaryAstigmatism_Absolute",
            json!({"aberration": "astigmatism"}),
        ),
        (
            "A0_ffa_PrimaryAstigmatism_Relative",
            json!({"aberration": "astigmatism", "display": "relative"}),
        ),
        (
            "A0_ffa_PrimaryAstigmatism_Average",
            json!({"aberration": "astigmatism", "display": "average"}),
        ),
        ("A0_ffa_PrimaryComa_Absolute", json!({"aberration": "coma"})),
        (
            "A0_ffa_PrimaryComa_Relative",
            json!({"aberration": "coma", "display": "relative"}),
        ),
        (
            "A0_ffa_PrimaryComa_Average",
            json!({"aberration": "coma", "display": "average"}),
        ),
        (
            "A0_ffa_term9_rect",
            json!({"aberration": "term", "term": 9, "shape": "rectangular", "nx": 5, "ny": 7}),
        ),
        (
            "A0_ffa_term11_f2",
            json!({"aberration": "term", "term": 11, "field": 2, "half_x": 4.0, "half_y": 4.0, "nx": 5, "ny": 5, "n": 64}),
        ),
        (
            "A0_ffa_defocus_relative_rect",
            json!({"display": "relative", "shape": "rectangular", "nx": 6, "ny": 5}),
        ),
        ("D0_ffa_astig", json!({"aberration": "astigmatism"})),
        (
            "D0_ffa_coma_f4",
            json!({"aberration": "coma", "field": 4, "half_x": 2.0, "half_y": 2.0, "shape": "rectangular", "nx": 5, "ny": 5}),
        ),
    ];
    for (name, mut p) in cases {
        p["wave"] = json!(2);
        let s = load(&name[..2]);
        let v = run(&s, "full-field-aberration", p);
        let t = &o[name]["tables"];
        let (val, ang) = if t.get("Coefficient").is_some() {
            (&t["Coefficient"], None)
        } else {
            (&t["Magnitude"], Some(&t["Angle"]))
        };
        let xs: Vec<f64> = v["x"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let ys: Vec<f64> = v["y"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let ox: Vec<f64> = val["x"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        assert_eq!(xs.len(), ox.len(), "{name}: x");
        let rows = val["rows"].as_array().unwrap();
        assert_eq!(ys.len(), rows.len(), "{name}: y");
        let (mut dv, mut da) = (0.0f64, 0.0f64);
        for (k, r) in rows.iter().enumerate() {
            let oy = r["y"].as_f64().unwrap();
            let iy = ys
                .iter()
                .position(|&y| (y - oy).abs() < 1e-6 * oy.abs().max(1.0))
                .unwrap_or_else(|| panic!("{name}: y {oy}"));
            for (ix, ov) in r["v"].as_array().unwrap().iter().enumerate() {
                assert!(
                    (xs[ix] - ox[ix]).abs() < 1e-6 * ox[ix].abs().max(1.0),
                    "{name}: x {} vs {}",
                    xs[ix],
                    ox[ix]
                );
                let lv = &v["value"][iy][ix];
                match ov.as_f64() {
                    None => assert!(
                        lv.is_null(),
                        "{name} ({}, {oy}): lb {lv} where OS has none",
                        xs[ix]
                    ),
                    Some(ov) => {
                        let lv = lv.as_f64().unwrap_or_else(|| {
                            panic!("{name} ({}, {oy}): lb null, OS {ov}", xs[ix])
                        });
                        dv = dv.max((lv - ov).abs());
                        if let Some(a) = ang {
                            let oa = a["rows"][k]["v"][ix].as_f64().unwrap();
                            let la = v["angle"][iy][ix].as_f64().unwrap();
                            let per = if name.contains("Astig") || name.contains("astig") {
                                180.0
                            } else {
                                360.0
                            };
                            let d = ((la - oa) % per + per * 1.5) % per - per / 2.0;
                            if ov > 1e-3 {
                                da = da.max(d.abs());
                            }
                        }
                    }
                }
            }
        }
        let avg: f64 = o[name]["head"]["Average"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        if debug {
            println!(
                "{name}: value {dv:.2e} angle {da:.2e} deg, average lb {} os {avg}",
                v["average"]
            );
        }
        assert!(dv < 2e-6, "{name}: value {dv}");
        assert!(da < 1e-3, "{name}: angle {da}");
        assert!(
            (v["average"].as_f64().unwrap() - avg).abs() < 6e-5,
            "{name}: average"
        );
    }
}
