//! 幾何のスルーフォーカス MTF・MTF vs 視野（mtf-focus・mtf-field の method geometric）を OpticStudio 26.1 と照合する
//! （tests/refs/{A0,D0}/mtf_combo_os.json、tools/zos-cs の mtffamily --only geo_through_focus,geo_mtf_vs_field。
//! スルーフォーカスは 5 点おき、MTF vs 視野は FieldDensity の点、値は有効数字 6 桁に丸めた）。
//!
//! OS と違えた所と、照合での扱い:
//! - OS の幾何 MTF の子午・球欠は瞳の y・x の向き（lensbench の axes pupil）。x と y の両方に傾いた視野だけ違う。
//! - OS の MTF vs 視野は 0〜1 の FieldDensity 点で求めて 300 点に 3 次スプラインで補う。json は FieldDensity 点に戻してあり、
//!   lensbench も同じ点で求める。
//! - D0 の高い周波数（遮断の 0.5）のピントを大きく外した所: 光線の点はほぼ一様な円板で、幾何 MTF は 2 J1(v)/v の形で
//!   0 を通るが、OS は 0 まで下がらず 0.1 ほど高い（lensbench は瞳のガウス求積で n によらず同じ値）。D0 は遮断の 0.25 まで比べる。
//! - Huygens のスルーフォーカス・MTF vs 視野は OS が遅く（1 系 10 分を超える）測っていない。`defs::tests` で huygens-mtf と
//!   同じ値になることだけ見る。

use crate::common::root;
use lensbench_analysis::{registry::Analyses, registry::Cx};
use lensbench_core::system::System;
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};

fn load(name: &str) -> (System, Value) {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap();
    let p = root().join(format!("tests/refs/{name}/mtf_combo_os.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    (s, v)
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn run(s: &System, name: &str, p: Value) -> Value {
    Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("{name} {p}: {e}"))
}

/// "poly_f1_dl" などの名前から (波長, 周波数の番号, 回折限界をかけるか)
fn parse(t: &str) -> (Option<u64>, Option<usize>, bool) {
    let mut it = t.split('_');
    let w = it
        .next()
        .unwrap()
        .strip_prefix('w')
        .map(|w| w.parse().unwrap());
    let mut f = None;
    let mut dl = false;
    for x in it {
        if x == "dl" {
            dl = true;
        } else if let Some(k) = x.strip_prefix('f') {
            f = Some(k.parse().unwrap());
        }
    }
    (w, f, dl)
}

/// 幾何のスルーフォーカス MTF: 全視野・子午と球欠で 1e-2
#[test]
fn geometric_through_focus_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (t, a) in os["analyses"]["geo_through_focus"].as_object().unwrap() {
            let (w, f, dl) = parse(t);
            if sys == "D0" && f == Some(3) {
                continue; // モジュールの説明
            }
            let freq = a["settings"]["Frequency"].as_f64().unwrap();
            for (k, se) in a["series"].as_array().unwrap().iter().enumerate() {
                let x = nums(&se["x"]);
                let mut p = json!({ "field": k + 1, "freqs": [freq], "method": "geometric", "n": 256,
                    "diff_limit": dl, "axes": "pupil", "range": -x[0], "points": x.len() });
                if let Some(w) = w {
                    p["wave"] = json!(w);
                }
                let r = run(&s, "mtf-focus", p);
                let rows = r["through_focus"].as_array().unwrap();
                assert_eq!(rows.len(), x.len());
                for (col, key) in [("Tangential", "tangential"), ("Sagittal", "sagittal")] {
                    let o = nums(&se["columns"][col]);
                    let e = (0..x.len())
                        .map(|i| (rows[i][key].as_f64().unwrap() - o[i]).abs())
                        .fold(0.0, f64::max);
                    assert!(e < 1e-2, "{sys} {t} field {} {col}: {e}", k + 1);
                }
            }
        }
    }
}

/// 幾何の MTF vs 視野: FieldDensity の点で 2e-3
#[test]
fn geometric_mtf_vs_field_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (t, a) in os["analyses"]["geo_mtf_vs_field"].as_object().unwrap() {
            let (w, _, dl) = parse(t);
            let series = a["series"].as_array().unwrap();
            let freqs: Vec<f64> = series
                .iter()
                .map(|se| {
                    let d = se["description"].as_str().unwrap();
                    let v = d.split(':').nth(1).unwrap().split("cycles").next().unwrap();
                    v.trim().parse().unwrap()
                })
                .collect();
            let h = nums(&series[0]["x"]);
            let mut p = json!({ "freqs": freqs, "method": "geometric", "n": 256, "diff_limit": dl,
                "axes": "pupil", "points": h.len() });
            if let Some(w) = w {
                p["wave"] = json!(w);
            }
            let r = run(&s, "mtf-field", p);
            let rows = r["field_mtf"].as_array().unwrap();
            for (k, se) in series.iter().enumerate() {
                let mine: Vec<&Value> = rows
                    .iter()
                    .filter(|q| (q["freq"].as_f64().unwrap() - freqs[k]).abs() < 1e-9)
                    .collect();
                assert_eq!(mine.len(), h.len());
                for (col, key) in [("Tangential", "tangential"), ("Sagittal", "sagittal")] {
                    let o = nums(&se["columns"][col]);
                    let e = (0..h.len())
                        .map(|i| {
                            assert!((mine[i]["h"].as_f64().unwrap() - h[i]).abs() < 1e-5);
                            (mine[i][key].as_f64().unwrap() - o[i]).abs()
                        })
                        .fold(0.0, f64::max);
                    assert!(e < 2e-3, "{sys} {t} {} {col}: {e}", freqs[k]);
                }
            }
        }
    }
}
