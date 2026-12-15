//! MTF の残り（FFT MTF・スルーフォーカスの Type、Huygens Surface MTF、幾何 MTF・RMS の Use Polarization）を OpticStudio 2026 R1.01 と
//! 照合する（tests/refs/{A0,D0}/mtf_type_os.json。測定は tools/zos-cs の mtffamily --sampling 256 --huygens 64,128
//! --only fft_mtf_type,fft_sweep_type,huygens_surface_mtf,pol_weight、抜き出しは非公開側の refs/mtf_type/to_json.py）。
//!
//! OS と違えた所と、照合での扱い:
//! - 位相: OS も lensbench も度（lensbench の既定の phase_unit deg）。位相は part phase の値をそのまま比べる。
//! - FFT MTF vs Field には OS の設定に Type が無い（lensbench の mtf-field の part は足した物）。
//! - Huygens Surface MTF の Type に OS は位相を持たない（実部・虚部だけ）。A0 は瞳 64・像 128 では OS も lensbench も PSF が
//!   格子に収まらず（スポットの RMS 22 µm に格子 97 µm）値が標本の取り方で決まるので、照合は D0 だけ。
//! - Use Polarization: 膜の無い A0 ではフレネル損失の瞳での変わり方だけが効き、差は小さい（RMS で 0.1%、幾何 MTF で 2e-3）。
//!   偏光あり・なしの差（OS と lensbench それぞれの）を比べる。多色の RMS 波面だけ OS と lensbench の差の付き方が 25% 違う
//!   （単色は 3%。多色の波長の重みのとり方の違いと見られる）。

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
    let p = root().join(format!("tests/refs/{name}/mtf_type_os.json"));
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

/// "real_w2" などから (Type, 波長の番号)
fn split(t: &str) -> (&str, Option<u64>) {
    let (ty, tag) = t.split_once('_').unwrap();
    (ty, tag.strip_prefix('w').map(|w| w.parse().unwrap()))
}

/// 位相の差 [度]（360° の巻き込みを除く）
fn dphase(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// lensbench の複素 OTF（実部・虚部）と位相 ph [度]（part phase の値）を OS の Type の値に
fn os_value(ty: &str, re: f64, im: f64, ph: f64) -> f64 {
    match ty {
        "modulation" => re.hypot(im),
        "real" => re,
        "imaginary" => im,
        _ => ph,
    }
}

/// 位相の許容差 [度]: 複素 OTF の差 4e-3 が絶対値 m の点で作る角 4e-3 / m（0.05 未満の点は比べない）
fn phase_tol(m: f64) -> Option<f64> {
    (m >= 0.05).then(|| (4e-3 / m).to_degrees())
}

/// 許容差の倍率: FFT の像の目盛りを参照球の上の位置で決める（2026-12-01 の決定。OS は縁の光線の向きの差のようで、像の目盛りが収差の分だけ違う）ため、収差の大きい A0 の軸外（視野 2・3）だけ 2.5 倍（ほかは 1）
fn a0_off_axis(sys: &str, field: usize) -> f64 {
    if sys == "A0" && field > 1 {
        2.5
    } else {
        1.0
    }
}

/// OS の 1 つの Type の曲線（視野ごと、子午・球欠）と lensbench の値（re, im の組）の差の、許容差（4e-3、位相は [`phase_tol`]）に
/// 対する比の最大
fn curve_diff(ty: &str, os: &Value, re: &[f64], im: &[f64], ph: &[f64], k: &str) -> f64 {
    let o = nums(&os[k]);
    (0..o.len())
        .filter_map(|i| {
            let v = os_value(ty, re[i], im[i], ph[i]);
            if ty == "phase" {
                Some(dphase(v, o[i]) / phase_tol(re[i].hypot(im[i]))?)
            } else {
                Some((v - o[i]).abs() / 4e-3)
            }
        })
        .fold(0.0, f64::max)
}

/// FFT MTF の Type（OS は sampling 256、axes pupil）: 実部・虚部・絶対値は 4e-3、位相は 4e-3 / 絶対値 [rad] を度にした値。虚部の符号は OS と同じ（PSF の変換
/// ∫ I exp(−2πi f x)）
#[test]
fn fft_mtf_type_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (t, curves) in os["fft_mtf_type"].as_object().unwrap() {
            let (ty, w) = split(t);
            for (fi, c) in curves.as_array().unwrap().iter().enumerate() {
                let x = nums(&c["x"]);
                let mut p = json!({ "field": fi + 1, "freqs": x, "axes": "pupil" });
                if let Some(w) = w {
                    p["wave"] = json!(w);
                }
                let get = |part: &str| {
                    let mut p = p.clone();
                    p["part"] = json!(part);
                    run(&s, "mtf", p)
                };
                let (re, im, ph) = (get("real"), get("imaginary"), get("phase"));
                assert_eq!(ph["phase_unit"], "deg");
                for k in ["tangential", "sagittal"] {
                    let col = |v: &Value| nums(&v["mtf"][0][k]);
                    let e = curve_diff(ty, c, &col(&re), &col(&im), &col(&ph), k);
                    assert!(
                        e < a0_off_axis(sys, fi + 1),
                        "{sys} {t} field {} {k}: {e} of the tolerance",
                        fi + 1
                    );
                }
            }
        }
    }
}

/// FFT スルーフォーカス MTF の Type（2 番目の周波数、像面のずらし ±delta_focus を 300 点、json は 5 点おき）。ここではさらに 3 点おきに、
/// 像面をずらした系の mtf で比べる（mtf-focus と同じ値）。許容差は fft_mtf_type と同じ
#[test]
fn through_focus_type_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        let f = nums(&os["frequencies"])[1];
        for (t, curves) in os["through_focus_type"].as_object().unwrap() {
            let (ty, w) = split(t);
            for (fi, c) in curves.as_array().unwrap().iter().enumerate() {
                let x = nums(&c["x"]);
                let (ot, osg) = (nums(&c["tangential"]), nums(&c["sagittal"]));
                for i in (0..x.len()).step_by(3) {
                    let d = lensbench_analysis::sweep::defocus(&s, x[i]).unwrap();
                    let mut p = json!({ "field": fi + 1, "freqs": [f], "axes": "pupil" });
                    if let Some(w) = w {
                        p["wave"] = json!(w);
                    }
                    let get = |part: &str| {
                        let mut p = p.clone();
                        p["part"] = json!(part);
                        run(&d, "mtf", p)
                    };
                    let (re, im, ph) = (get("real"), get("imaginary"), get("phase"));
                    for (k, o) in [("tangential", ot[i]), ("sagittal", osg[i])] {
                        let at = |v: &Value| v["mtf"][0][k][0].as_f64().unwrap();
                        let (r, m) = (at(&re), at(&im));
                        let v = os_value(ty, r, m, at(&ph));
                        let (e, tol) = if ty == "phase" {
                            let Some(tol) = phase_tol(r.hypot(m)) else {
                                continue;
                            };
                            (dphase(v, o), tol)
                        } else {
                            ((v - o).abs(), 4e-3)
                        };
                        assert!(
                            e < tol * a0_off_axis(sys, fi + 1),
                            "{sys} {t} field {} dz {} {k}: {v} vs {o}",
                            fi + 1,
                            x[i]
                        );
                    }
                }
            }
        }
    }
}

/// Huygens Surface MTF（D0、瞳 64・像 128、像の間隔は OS の自動の値 1 / (128 dx)）: 0 周波数を通る x・y の断面の中心から 20 点を 1e-2
/// （FFT Surface MTF と同じ程度。OS の 0 周波数の値は 1）。虚部は 0
#[test]
fn huygens_surface_mtf_matches_opticstudio() {
    let (s, os) = load("D0");
    for (t, g) in os["huygens_surface_mtf"].as_object().unwrap() {
        let parts: Vec<&str> = t.split('_').collect();
        let (ty, tag) = (parts[0], parts[1]);
        let fi: u64 = parts[2].trim_start_matches("field").parse().unwrap();
        let dx = g["dx"].as_f64().unwrap();
        let mut p = json!({ "field": fi, "method": "huygens", "pupil": 64, "image": 128,
            "pixel": 1.0 / (128.0 * dx), "part": if ty == "mtf" { "modulus" } else { ty } });
        if let Some(w) = tag.strip_prefix('w') {
            p["wave"] = json!(w.parse::<u64>().unwrap());
        }
        let r = run(&s, "surface-mtf", p);
        let sf = &r["surfaces"][0];
        let (fx, fy) = (nums(&sf["fx"]), nums(&sf["fy"]));
        assert!((fx[1] - fx[0] - dx).abs() < 1e-9 * dx, "{t}");
        let v = sf["values"].as_array().unwrap();
        let (cx, cy) = (
            fx.iter().position(|&x| x == 0.0).unwrap(),
            fy.iter().position(|&x| x == 0.0).unwrap(),
        );
        let c = g["center"].as_u64().unwrap() as usize;
        let (orow, ocol) = (nums(&g["row"]), nums(&g["col"]));
        let mut e: f64 = 0.0;
        for k in 0..20 {
            for sg in [-1isize, 1] {
                let d = sg * k as isize;
                let (o, l) = ((c as isize + d) as usize, (cx as isize + d) as usize);
                e = e.max((orow[o] - v[cy][l].as_f64().unwrap()).abs());
                let l = (cy as isize + d) as usize;
                e = e.max((ocol[o] - v[l][cx].as_f64().unwrap()).abs());
            }
        }
        assert!(e < 1e-2, "{t}: {e}");
    }
}

/// Use Polarization（A0）: 幾何 MTF（sampling 256、axes pupil）は偏光ありの値が 2e-3、偏光あり・なしの差が 5e-4 で合う。
/// RMS vs Field（重心基準、GaussQuad 6 リング）のスポットは偏光ありの値が相対 2e-4、波面は 1e-4（多色の波長の重みは振幅の
/// 透過率。光量の透過率では 2.4e-4 ずれる）
#[test]
fn polarization_weights_match_opticstudio() {
    let (s, os) = load("A0");
    let pw = &os["pol_weight"];
    for tag in ["poly", "w2"] {
        let w = tag.strip_prefix('w').map(|w| w.parse::<u64>().unwrap());
        let (c0, c1) = (&pw[format!("geo_{tag}")], &pw[format!("geo_pol_{tag}")]);
        for fi in 0..4 {
            let x = nums(&c1[fi]["x"]);
            let geo = |pol: bool| {
                let mut p = json!({ "field": fi + 1, "freqs": x, "axes": "pupil", "n": 256, "polarization": pol });
                if let Some(w) = w {
                    p["wave"] = json!(w);
                }
                nums(&run(&s, "geo-mtf", p)["geometric_mtf"][0]["tangential"])
            };
            let (m0, m1) = (geo(false), geo(true));
            let (o0, o1) = (nums(&c0[fi]["tangential"]), nums(&c1[fi]["tangential"]));
            for i in 0..x.len() {
                assert!(
                    (m1[i] - o1[i]).abs() < 2e-3,
                    "{tag} field {} f {}: {} {}",
                    fi + 1,
                    x[i],
                    m1[i],
                    o1[i]
                );
                let (dl, doo) = (m1[i] - m0[i], o1[i] - o0[i]);
                assert!(
                    (dl - doo).abs() < 5e-4,
                    "{tag} field {} f {}: shift {dl} vs {doo}",
                    fi + 1,
                    x[i]
                );
            }
        }
        for (data, key, tol) in [("SpotRadius", "spot", 2e-4), ("Wavefront", "wfe", 1e-4)] {
            let o = &pw[format!("rms_{data}_pol_{tag}")];
            let col = if w.is_some() {
                o["labels"][0].as_str().unwrap().to_string()
            } else {
                "Poly".to_string()
            };
            let ov = nums(&o["columns"][&col]);
            let n = ov.len();
            let mut p = json!({ "points": n, "polarization": true, "rings": 6 });
            if let Some(w) = w {
                p["wave"] = json!(w);
                p["field_wave"] = json!(true);
            }
            let r = run(&s, "rms", p);
            // OS のスポットは µm
            let sc = if key == "spot" { 1e-3 } else { 1.0 };
            let top = ov.iter().cloned().fold(0.0, f64::max) * sc;
            for (i, &o) in ov.iter().enumerate() {
                let m = r["rms"][i][key].as_f64().unwrap();
                assert!(
                    (m - o * sc).abs() < tol * top,
                    "{tag} {data} {i}: {m} vs {}",
                    o * sc
                );
            }
        }
    }
}

/// 矩形波の MTF（OS の FFT MTF の Type Square Wave、sampling 256、axes pupil）: 正弦波の MTF の Coltman の級数
/// 4/π Σ (−1)^((k−1)/2) M(k f)/k（奇数 k、遮断周波数まで）。許容差は fft_mtf_type と同じ 4e-3（A0 の軸外は [`a0_off_axis`] 倍）
#[test]
fn square_wave_mtf_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (tag, curves) in os["square"].as_object().unwrap() {
            let w = tag.strip_prefix('w').map(|w| w.parse::<u64>().unwrap());
            for (fi, c) in curves.as_array().unwrap().iter().enumerate() {
                let x = nums(&c["x"]);
                let mut p =
                    json!({ "field": fi + 1, "freqs": x, "axes": "pupil", "part": "square" });
                if let Some(w) = w {
                    p["wave"] = json!(w);
                }
                let r = run(&s, "mtf", p);
                assert_eq!(r["part"], "square");
                for k in ["tangential", "sagittal"] {
                    let (m, o) = (nums(&r["mtf"][0][k]), nums(&c[k]));
                    let e = m
                        .iter()
                        .zip(&o)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0, f64::max);
                    let tol = 4e-3 * a0_off_axis(sys, fi + 1);
                    assert!(e < tol, "{sys} {tag} field {} {k}: {e}", fi + 1);
                }
            }
        }
    }
}

/// Show Diffraction Limit（OS の FFT MTF の先頭の series）: 円形の瞳の回折限界の MTF（軸上の遮断周波数、多色は波長の重みで
/// 平均）と、その矩形波の MTF。OS の曲線は解析式より最大 2.7e-3 低い（A0・D0 で同じ形のずれ。OS は瞳を格子で標本化して
/// 求めているとみられる）ので許容差 3e-3（矩形波は級数で足し合わさって 3.5e-3 になるので 4e-3）
#[test]
fn diffraction_limit_matches_opticstudio() {
    for sys in ["A0", "D0"] {
        let (s, os) = load(sys);
        for (key, c) in os["diff_limit"].as_object().unwrap() {
            let (part, tag) = key.split_once('_').unwrap();
            let x = nums(&c["x"]);
            let mut p = json!({ "field": 1, "freqs": x, "axes": "pupil", "show_diff_limit": true });
            if part == "square" {
                p["part"] = json!("square");
            }
            if let Some(w) = tag.strip_prefix('w') {
                p["wave"] = json!(w.parse::<u64>().unwrap());
            }
            let r = run(&s, "mtf", p);
            let d = &r["diffraction_limit"];
            assert_eq!(nums(&d["freqs"]), x);
            for k in ["tangential", "sagittal"] {
                let (m, o) = (nums(&d[k]), nums(&c[k]));
                let e = m
                    .iter()
                    .zip(&o)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                let tol = if part == "square" { 4e-3 } else { 3e-3 };
                assert!(e < tol, "{sys} {key} {k}: {e}");
            }
        }
    }
}

/// huygens-mtf の part（OS 2026 R1.01 の Huygens MTF の Type は Modulation だけなので OS と比べられない）: 実部・虚部は
/// 回折 MTF（mtf の part、位相の基準は主光線の像点で同じ）と、Huygens MTF と回折 MTF の絶対値の差と同じ程度で合い、
/// 実部・虚部から作る絶対値は part modulus の値と同じ（調和周波数の間は補間なので 1e-3）。A0 視野 2（コマで虚部が 0.47 まで）で、
/// 回折 MTF との差は実部 8e-3・虚部 2e-3
#[test]
fn huygens_mtf_part_agrees_with_fft() {
    let (s, _) = load("A0");
    {
        let (field, wave) = (2, Some(2));
        let freqs: Vec<f64> = (0..6).map(|k| k as f64 * 10.0).collect();
        let get = |name: &str, part: &str| {
            let mut p = json!({ "field": field, "freqs": freqs, "part": part });
            if name == "huygens-mtf" {
                p["pupil"] = json!(128);
                p["image"] = json!(256);
                p["pixel"] = json!(1e-3);
                p["device"] = json!("cpu");
            }
            if let Some(w) = wave {
                p["wave"] = json!(w);
            }
            run(&s, name, p)
        };
        for k in ["tangential", "sagittal"] {
            let col = |v: &Value| nums(&v["mtf"][0][k]);
            let (hm, hr, hi) = (
                col(&get("huygens-mtf", "modulus")),
                col(&get("huygens-mtf", "real")),
                col(&get("huygens-mtf", "imaginary")),
            );
            let (fr, fi) = (col(&get("mtf", "real")), col(&get("mtf", "imaginary")));
            if k == "tangential" {
                assert!(hi.iter().any(|v| v.abs() > 0.4), "{k}: {hi:?}");
            }
            for i in 0..freqs.len() {
                let f = freqs[i];
                assert!(
                    (hr[i].hypot(hi[i]) - hm[i]).abs() < 1e-3,
                    "{k} {f}: {} {} {}",
                    hm[i],
                    hr[i],
                    hi[i]
                );
                assert!(
                    (hr[i] - fr[i]).abs() < 1.5e-2,
                    "{k} {f}: real {} vs {}",
                    hr[i],
                    fr[i]
                );
                assert!(
                    (hi[i] - fi[i]).abs() < 1e-2,
                    "{k} {f}: imaginary {} vs {}",
                    hi[i],
                    fi[i]
                );
            }
        }
    }
}

/// 自動の点数の上限 n_max（GUI が 256 を渡す）: 波面の傾きが上限より多くを求める視野だけ上限で求め、注意を出す。上限が
/// 足りれば上限なしと同じ値で注意なし。n を書けば使わない
#[test]
fn mtf_n_max_caps_only_the_automatic_points() {
    let (s, _) = load("A0");
    let base = run(&s, "mtf", json!({"freq_steps": 4}));
    let pupils = |v: &Value| -> Vec<u64> {
        v["mtf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["pupil"].as_u64().unwrap())
            .collect()
    };
    let auto = pupils(&base);
    let top = *auto.iter().max().unwrap();
    assert!(top > 16, "{auto:?}");
    let same = run(&s, "mtf", json!({"freq_steps": 4, "n_max": top}));
    assert_eq!(same["mtf"], base["mtf"]);
    assert!(
        same["warnings"].as_array().is_none_or(|w| w.is_empty()),
        "{}",
        same["warnings"]
    );
    let cap = run(&s, "mtf", json!({"freq_steps": 4, "n_max": 16}));
    assert!(pupils(&cap).iter().all(|&n| n == 16), "{:?}", pupils(&cap));
    let w = cap["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 1, "{w:?}");
    let w = w[0].as_str().unwrap();
    assert!(
        w.contains("capped at n_max 16")
            && w.contains(&format!("asks for {top}"))
            && w.contains("may be wrong"),
        "{w}"
    );
    let given = run(&s, "mtf", json!({"freq_steps": 4, "n_max": 16, "n": 32}));
    assert!(pupils(&given).iter().all(|&n| n == 32));
    let e = Analyses::builtin()
        .get("mtf")
        .unwrap()
        .run_json(&Cx::new(&s), &json!({"n_max": 8}))
        .unwrap_err();
    assert!(e.to_string().contains("n_max"), "{e}");
}

/// 上限で止めても半分の点数との差が小さい系（例題 C0 は自動で 539 点、上限 512 で止めた値は上限なしと 1e-11 も
/// 違わない）では、差を添えて「誤りかもしれない」とは言わない
#[test]
fn mtf_n_max_close_to_full_does_not_say_wrong() {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join("tests/refs/C0/system.zmx"), &opt).unwrap();
    let cap = run(&s, "mtf", json!({"n_max": 512}));
    let w = cap["warnings"].as_array().unwrap();
    let w: Vec<&str> = w.iter().filter_map(Value::as_str).collect();
    let capped: Vec<&&str> = w
        .iter()
        .filter(|x| x.contains("capped at n_max 512"))
        .collect();
    assert_eq!(capped.len(), 1, "{w:?}");
    assert!(
        capped[0].contains("close to the fully sampled one") && !capped[0].contains("may be wrong"),
        "{}",
        capped[0]
    );
}
