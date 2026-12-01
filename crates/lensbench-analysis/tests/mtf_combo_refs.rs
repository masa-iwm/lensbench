//! 幾何のスルーフォーカス MTF・MTF vs 視野（mtf-focus・mtf-field の method geometric）を OpticStudio 26.1 と照合する
//! （tests/refs/{A0,D0}/mtf_combo_os.json、tools/zos-cs の mtffamily --only geo_through_focus,geo_mtf_vs_field。
//! MTF Map・RMS Field Map は fft_mtf_map,geo_mtf_map,rms_field_map。スルーフォーカスは 5 点おき、MTF vs 視野は FieldDensity の点、値は有効数字 6 桁に丸めた）。
//!
//! OS と違えた所と、照合での扱い:
//! - OS の幾何 MTF の子午・球欠は瞳の y・x の向き（lensbench の axes pupil）。x と y の両方に傾いた視野だけ違う。
//! - OS の MTF vs 視野は 0〜1 の FieldDensity 点で求めて 300 点に 3 次スプラインで補う。json は FieldDensity 点に戻してあり、
//!   lensbench も同じ点で求める。
//! - D0 の高い周波数（遮断の 0.5）のピントを大きく外した所: 光線の点はほぼ一様な円板で、幾何 MTF は 2 J1(v)/v の形で
//!   0 を通るが、OS は 0 まで下がらず 0.1 ほど高い（lensbench は瞳のガウス求積で n によらず同じ値）。D0 は遮断の 0.25 まで比べる。
//! - OS の Geometric MTF Map は回折限界の MTF を常にかける（設定に無い）。lensbench は diff_limit で選ぶ（照合は true）。
//! - MTF Map の既定の幅は最大の視野の半径の 0.7 倍、RMS Field Map は √2 倍（視野の円に内接する正方形）で OS と同じ。
//! - OS の FFT Surface MTF は 0 周波数の値が 1 にならない（0.98〜0.995。中心の行と列で中心の値も違う）。形を比べるため
//!   OS の値をその断面の中心の値で割る。OS の格子の中心は (N/2 − 1) 番目（PSF と同じ）。x の周波数の間隔は lensbench の
//!   主光線に垂直な面（plane chief）と合う。
//! - y に傾いた視野の y の断面（子午）: OS の y の周波数の目盛りは、OS 自身の FFT MTF の子午（像面の上の周波数 f）と比べて
//!   f cos θ′ の所に f の値が出る（θ′ は像空間の主光線と像面の法線の角。A0 の 14° の視野で 1.077 倍、20° で 1.15 倍の
//!   ずれで、目盛りを直すと OS どうしが 2e-3 で合う）。lensbench の plane chief は垂直な面の周波数 f / cos θ′ で、
//!   1 次元の mtf の子午と 1e-3 で合う。目盛りの違いは OS に合わせない（2026-11-30 の決定）。照合は OS の目盛り u を
//!   lensbench の u / cos² θ′ に読み替える。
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

/// OS の格子（values[行][列]）と lensbench の地図の差の最大（A0・D0 は回転対称で行の向きは確かめられない）
fn grid_diff(os: &Value, mine: &Value) -> f64 {
    let o = os.as_array().unwrap();
    let m = mine.as_array().unwrap();
    let mut e: f64 = 0.0;
    for (iy, row) in o.iter().enumerate() {
        let r = &m[iy];
        for (ix, v) in nums(row).iter().enumerate() {
            e = e.max((r[ix].as_f64().unwrap() - v).abs());
        }
    }
    e
}

/// MTF Map（FFT・幾何）: 11 × 11 の視野で 1e-3。OS の幾何 MTF Map は回折限界をかける（設定に無く常に）
#[test]
fn mtf_map_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (key, method) in [("fft_mtf_map", "fft"), ("geo_mtf_map", "geometric")] {
            for (t, a) in os["analyses"][key].as_object().unwrap() {
                let g = &a["grids"][0];
                let nx = g["nx"].as_u64().unwrap();
                let ny = g["ny"].as_u64().unwrap();
                let wx = g["dx"].as_f64().unwrap() * (nx - 1) as f64;
                let wy = g["dy"].as_f64().unwrap() * (ny - 1) as f64;
                let freq = a["settings"]["Frequency"].as_f64().unwrap();
                let tag = t.split('_').nth(1).unwrap();
                let mut p = json!({ "freqs": [freq], "method": method, "nx": nx, "ny": ny, "axes": "pupil" });
                if method == "geometric" {
                    p["n"] = json!(256);
                    p["diff_limit"] = json!(true);
                }
                if let Some(w) = tag.strip_prefix('w') {
                    p["wave"] = json!(w.parse::<u64>().unwrap());
                }
                let r = run(&s, "mtf-map", p);
                let x = nums(&r["x"]);
                assert!(
                    (x[0] - g["min_x"].as_f64().unwrap()).abs() < 1e-4
                        && (x[x.len() - 1] - x[0] - wx).abs() < 1e-4,
                    "{x:?}"
                );
                let col = if t.starts_with("tangential") {
                    "tangential"
                } else {
                    "sagittal"
                };
                assert!(
                    (nums(&r["y"])[0] - g["min_y"].as_f64().unwrap()).abs() < 1e-4,
                    "{wy}"
                );
                let e = grid_diff(&g["values"], &r["maps"][0][col]);
                // FFT の像の目盛りを参照球の上の位置で決める（2026-12-01 の決定。OS は縁の光線の向きの差のようで、像の目盛りが収差の分だけ違う）ため、収差の大きい A0 の軸外（視野 2・3）だけでなく、MTF Map は格子の全体なので A0 は 2e-3
                let tol = if sys == "A0" { 2e-3 } else { 1e-3 };
                assert!(e < tol, "{sys} {key} {t}: {e}");
            }
        }
    }
}

/// RMS Field Map（スポット半径・波面、重心基準）: 11 × 11 の視野で中心の行の最大に対して 1e-3（D0 のスポットはごく小さいので 1e-6 レンズ単位を足す）
#[test]
fn rms_field_map_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (t, a) in os["analyses"]["rms_field_map"].as_object().unwrap() {
            let g = &a["grids"][0];
            let nx = g["nx"].as_u64().unwrap();
            let tag = t.split('_').nth(1).unwrap();
            let mut p = json!({ "nx": nx, "ny": g["ny"], "rings": 20 });
            if let Some(w) = tag.strip_prefix('w') {
                p["wave"] = json!(w.parse::<u64>().unwrap());
            }
            let r = run(&s, "rms-map", p);
            let x = nums(&r["x"]);
            assert!((x[0] - g["min_x"].as_f64().unwrap()).abs() < 1e-4, "{x:?}");
            let col = if t.starts_with("Spot") { "spot" } else { "wfe" };
            let o = nums(&g["values"][5]);
            let top = o.iter().cloned().fold(0.0, f64::max);
            let e = grid_diff(&g["values"], &r[col]);
            assert!(e < 1e-3 * top + 1e-6, "{sys} {t}: {e} of {top}");
        }
    }
}

/// FFT Surface MTF（plane chief）: 中心の行・列（0 周波数を通る x・y の断面）を OS のその断面の中心の値で割って比べる。
/// y の断面は OS の目盛り u を lensbench の u / cos² θ′ に読み替える（モジュールの説明）
#[test]
fn surface_mtf_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (t, a) in os["analyses"]["fft_surface_mtf"].as_object().unwrap() {
            let g = &a["grids"][0];
            let (tag, f) = t.split_once("_field").unwrap();
            let fi: usize = f.parse().unwrap();
            let mut p = json!({ "field": fi, "pupil": 256, "plane": "chief" });
            if let Some(w) = tag.strip_prefix('w') {
                p["wave"] = json!(w.parse::<u64>().unwrap());
            }
            let r = run(&s, "surface-mtf", p);
            let sf = &r["surfaces"][0];
            let (fx, fy) = (nums(&sf["fx"]), nums(&sf["fy"]));
            let v = sf["values"].as_array().unwrap();
            let cy = fy.iter().position(|&x| x == 0.0).unwrap();
            let cx = fx.iter().position(|&x| x == 0.0).unwrap();
            let row = nums(&v[cy]);
            let col: Vec<f64> = v.iter().map(|q| q[cx].as_f64().unwrap()).collect();
            let (orow, ocol) = (nums(&g["center_row"]), nums(&g["center_col"]));
            let ci = (0..orow.len())
                .max_by(|&a, &b| orow[a].total_cmp(&orow[b]))
                .unwrap();
            let pk = orow[ci];
            let orow: Vec<f64> = orow.iter().map(|x| x / pk).collect();
            let ocol: Vec<f64> = ocol.iter().map(|x| x / ocol[ci]).collect();
            let dx = g["dx"].as_f64().unwrap() / g["decimated"].as_f64().unwrap();
            // 主波長の主光線の像空間の向き（平らな像面の法線は z）
            let c = s
                .try_trace(
                    lensbench_core::FieldSel::Index(fi - 1),
                    &[0.0],
                    &[0.0],
                    Some(s.primary),
                    None,
                    false,
                )
                .unwrap();
            let cos = c.rays[0].lmn[2].abs();
            let (er, ec) = (
                diff_at(&row, &fx, &orow, ci, dx),
                diff_at(&col, &fy, &ocol, ci, dx / (cos * cos)),
            );
            let fxv = os["fields"][fi - 1]["x"].as_f64().unwrap();
            // 軸上と y だけに傾いた視野は、x の断面と目盛りを読み替えた y の断面（どちらも 2e-3〜1e-2）
            if fxv == 0.0 {
                // FFT の像の目盛りを参照球の上の位置で決める（2026-12-01 の決定。OS は縁の光線の向きの差のようで、像の目盛りが収差の分だけ違う）ため、収差の大きい A0 の軸外（視野 2・3）だけy の断面を 1.5e-2 に
                let tc = if sys == "A0" && fi > 1 { 1.5e-2 } else { 1e-2 };
                assert!(er < 1e-2 && ec < tc, "{sys} {t}: {er} {ec} (cos {cos})");
            }
            assert!(
                (fx[1] - fx[0] - dx).abs() < 2e-2 * dx,
                "{sys} {t}: {} {dx}",
                fx[1] - fx[0]
            );
            assert!((0.98..1.0).contains(&pk), "{sys} {t}: {pk}");
        }
    }
}

/// OS の点 k（周波数 (k − c)·d）の値 o[k] と、lensbench の格子 (f, mine) をその周波数で線形補間した値の差の最大
pub(crate) fn diff_at(mine: &[f64], f: &[f64], o: &[f64], c: usize, d: f64) -> f64 {
    (0..o.len())
        .filter_map(|k| {
            let u = (k as f64 - c as f64) * d;
            let j = f.partition_point(|&x| x <= u).checked_sub(1)?;
            let (a, b) = (*f.get(j)?, *f.get(j + 1)?);
            let m = mine[j] + (mine[j + 1] - mine[j]) * (u - a) / (b - a);
            Some((m - o[k]).abs())
        })
        .fold(0.0, f64::max)
}
