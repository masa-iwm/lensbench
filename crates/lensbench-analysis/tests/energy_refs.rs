//! 包囲エネルギー（encircled）・線像と縁像（line-spread）を OpticStudio 26.1 と照合する
//! （tests/refs/{A0,D0}/energy_os.json、tools/zos-cs の mtffamily --only diff_ee,huygens_ee,geo_ee,fft_lsf,geo_lsf。
//! 包囲エネルギーの曲線は 4 点おき、値は有効数字 6 桁に丸めた）。A6v・E0 の energy_os.json は FFT の sampling 512 で
//! 取り直した回折の包囲エネルギーと FFT の線像・縁像だけ（A6v は全視野、E0 は OS が値を返した軸上の視野の線像・縁像だけ。
//! 収差の大きい E0 の軸外・W2・C0 は OS が 512 で「Sampling too low」を出して値を返さない。W2・C0 は 2048 でも PSF が
//! OS の格子に収まらない）。W2 は OS の幾何の包囲エネルギー（tests/aim_wide/W2/energy_os.json）と比べる。
//!
//! OS と違えた所（物理を優先、docs/analysis.md）と、照合での扱い:
//! - OS の回折の包囲エネルギーは大きい半径で 1 に寄りすぎる: 回折限界の曲線（A0・D0 の軸上では遮蔽のない円形の瞳なので
//!   エアリー像 1 − J0² − J1² そのもの）が、半径 4 µm までは式と 2e-3 で合うのに、50 µm（約 16 λF）で式より 0.009 高い
//!   （PSF の格子の外の光を落としているとみられる）。lensbench は格子の外の光も全光量に入れ、式と 1e-3 で合う。
//!   差は半径とともに増えるので、許容差は回折限界 1e-2・収差のある曲線 1.2e-2（実際 A0 0.011・D0 0.012 の大半がこの分）。
//! - OS の FFT PSF は主光線に垂直な面の上、lensbench は像面の上（検出器の上の分布）。軸外の視野では向きごとに
//!   √(1 − m²)（y）・√(1 − l²)（x）だけ OS の位置が縮む（l, m は主光線の方向余弦）。包囲エネルギーは軸上の視野だけ、
//!   線像・縁像は位置を写して、x・y の一方だけに傾いた視野まで比べる（両方に傾くと垂直な面の格子がせん断して写せない）。
//! - OS の幾何の包囲エネルギーは距離の刻みの 4 つ分ほどより小さい所でならされる（A0 の軸上の焦線のピークで 0.02 低い）。
//!   刻みの 8 つ分（json は 4 点おきに間引いたので 2 点目）から先を比べる。D0 の幾何のスポットは 1e-5 µm より小さく丸めの差だけなので使わない。
//! - OS の Multiply by Diffraction Limit は円（Encircled）だけにかかり、X/Y only・Ensquared では黙って無視する。
//!   lensbench の airy はどの形にも同じ形のエアリー像をかける。照合は円だけ。
//! - OS の線像は最大で 1（lensbench は全光量で積分 1 の密度）なので、最大で割って比べる。OS の「X」は X 軸に平行な線
//!   （y の向きの断面）で、lensbench の lsf_y・esf_y に当たる。
//! - OS の Huygens の包囲エネルギー（瞳 64・像 128）は A0 で「Sampling too low」が出て 0.1〜0.2 違う。D0 の軸上だけを
//!   0.03 で比べる（差の大半は上の格子の倍率と同じもの）。

use crate::common::root;
use lensbench_analysis::{registry::Analyses, registry::Cx};
use lensbench_core::system::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use serde_json::{json, Value};

fn load(name: &str) -> (System, Value) {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let s = zmx::load_with(&root().join(format!("tests/refs/{name}/system.zmx")), &opt).unwrap();
    let p = root().join(format!("tests/refs/{name}/energy_os.json"));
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

/// OS の 1 本の曲線: (位置 [mm], 値)。description が want で始まるもの（"" なら回折限界でない最初のもの）
fn series(a: &Value, want: Option<&str>, col: &str) -> (Vec<f64>, Vec<f64>) {
    let s = a["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| {
            let d = s["description"].as_str().unwrap();
            match want {
                Some(w) => d.starts_with(w),
                None => !d.starts_with("Diff"),
            }
        })
        .unwrap_or_else(|| panic!("{}", a["analysis"]));
    let x = nums(&s["x"]).iter().map(|x| x * 1e-3).collect();
    let cols = s["columns"].as_object().unwrap();
    let y = if col.is_empty() {
        nums(cols.values().next().unwrap())
    } else {
        nums(&cols[col])
    };
    (x, y)
}

fn run(s: &System, name: &str, p: Value) -> Value {
    Analyses::builtin()
        .get(name)
        .unwrap()
        .run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("{name} {p}: {e}"))
}

fn wave_of(tag: &str) -> Option<usize> {
    tag.strip_prefix('w').map(|w| w.parse().unwrap())
}

/// OS の FFT の sampling（瞳の格子）: A0・D0 は 256、取り直した A6v・E0 は 512
fn os_pupil(sys: &str) -> usize {
    if matches!(sys, "A0" | "D0") {
        256
    } else {
        512
    }
}

const SHAPES: [(&str, &str); 4] = [
    ("encircled", "circle"),
    ("xonly", "x"),
    ("yonly", "y"),
    ("ensquared", "square"),
];

/// 回折（FFT）の包囲エネルギーと回折限界の曲線: 軸上の視野（モジュールの説明）。回折限界の円は単色でエアリー像の式と 6e-3（λF/4 から先、OS もエアリー像の式と 4e-3 ほど違う）
#[test]
fn diffraction_encircled_matches_opticstudio() {
    for sys in ["A0", "D0", "A6v"] {
        let (s, os) = load(sys);
        let pupil = os_pupil(sys);
        for (t, shape) in SHAPES {
            for tag in ["poly", "w2"] {
                let a = &os["analyses"]["diff_ee"][format!("{t}_{tag}")];
                let (x, y) = series(a, Some("0.00, 0.00"), "");
                let (_, dl) = series(a, Some("Diff"), "");
                let mut p = json!({ "field": 1, "shape": shape, "pupil": pupil, "diff_limit": true,
                    "max": x[x.len() - 1], "points": x.len() });
                if let Some(w) = wave_of(tag) {
                    p["wave"] = json!(w);
                }
                let r = run(&s, "encircled", p);
                let c = &r["curves"][0];
                let (f, d) = (nums(&c["fraction"]), nums(&c["diff_limit"]));
                let e = (0..x.len())
                    .map(|i| (f[i] - y[i]).abs())
                    .fold(0.0, f64::max);
                let ed = (0..x.len())
                    .map(|i| (d[i] - dl[i]).abs())
                    .fold(0.0, f64::max);
                let v = |r: f64| {
                    let lf = lensbench_analysis::energy::lambda_f(
                        &s,
                        FieldSel::Index(0),
                        wave_of(tag).map_or(s.primary, |w| w - 1),
                    )
                    .unwrap();
                    lensbench_analysis::energy::airy_fraction(
                        lensbench_analysis::energy::EnergyShape::Circle,
                        r,
                        lf,
                    )
                };
                if shape == "circle" && tag != "poly" {
                    // 半径が画素の数個分までは格子の粗さが出る（λF/4 から先を見る）
                    let lf = lensbench_analysis::energy::lambda_f(
                        &s,
                        FieldSel::Index(0),
                        wave_of(tag).map_or(s.primary, |w| w - 1),
                    )
                    .unwrap();
                    let ix: Vec<usize> = (0..x.len()).filter(|&i| x[i] >= 0.25 * lf).collect();
                    let ea = ix
                        .iter()
                        .map(|&i| (d[i] - v(x[i])).abs())
                        .fold(0.0, f64::max);
                    let k = *ix
                        .iter()
                        .max_by(|&&a, &&b| {
                            (d[a] - v(x[a])).abs().total_cmp(&(d[b] - v(x[b])).abs())
                        })
                        .unwrap();
                    assert!(ea < 6e-3, "{sys} {tag}: diffraction limit against the Airy formula {ea} at {} ({} {})", x[k], d[k], v(x[k]));
                }
                // 円は 1.3e-2・1e-2、帯と正方形は格子の向きの影響が大きく 2e-2・1.5e-2
                let (te, td) = if shape == "circle" {
                    (1.3e-2, 1e-2)
                } else {
                    (2e-2, 1.5e-2)
                };
                assert!(e < te && ed < td, "{sys} {t} {tag}: {e} {ed}");
            }
        }
    }
}

/// x の帯の包囲エネルギーを y にだけ傾いた視野で（A6v の視野 2・3）。x の向きは主光線に垂直な面でも縮まないので
/// OS の値とそのまま比べられる。帯は格子を横切るので、max を小さくしても格子は PSF の広がりまで要る
/// （前は max までの格子で帯の光を格子の外で落とし、A6v の視野 3 の主波長で 0.038 低かった）。
/// 差の大半は OS が格子の外の光を落として 1 に寄る分（モジュールの説明）なので、帯と同じ 2e-2
#[test]
fn strip_encircled_off_axis_matches_opticstudio() {
    let (s, os) = load("A6v");
    for tag in ["poly", "w2"] {
        let a = &os["analyses"]["diff_ee"][format!("xonly_{tag}")];
        for (field, want) in [(2, "0.00, 14.00"), (3, "0.00, 20.00")] {
            assert!(chief_lm(&s, field - 1).0.abs() < 1e-12);
            let (x, y) = series(a, Some(want), "");
            let mut p = json!({ "field": field, "shape": "x", "pupil": 512,
                "max": x[x.len() - 1], "points": x.len() });
            if let Some(w) = wave_of(tag) {
                p["wave"] = json!(w);
            }
            let f = nums(&run(&s, "encircled", p)["curves"][0]["fraction"]);
            let e = (0..x.len())
                .map(|i| (f[i] - y[i]).abs())
                .fold(0.0, f64::max);
            assert!(e < 2e-2, "{tag} field {field}: {e}");
        }
    }
}

/// 超広角の W2（tests/aim_wide/W2/energy_os.json、OS の幾何の包囲エネルギー sampling 1024）。W2 のスポットは
/// 回折の大きさよりずっと広く（半径 0.3〜1.5 mm）、OS の FFT の PSF は sampling 2048 でも格子（±0.3 mm）に収まらず
/// 値を返さない（Sampling too low）ので、基準は幾何。
/// - 幾何: 視野 1〜3 を 7e-3（刻みの 2 つ目から。実際は多くが 2e-3 以下、軸上の円だけ焦線の鋭い縁（半径 0.34 mm）で
///   5.1e-3。lensbench の n 512 と 1024 で同じなので OS の刻み 20 µm のならしの分）。視野 4（10°, 78°）は外す: OS が全反射などで止める
///   縁の光線の一部を lensbench はエイミングの解き直しで通す（core の aim_wide、2 波長で 16 本）ので、スポットが広く 0.05 低い
/// - 回折（FFT、自動の格子）: 軸上の主波長を 4e-2。回折は幾何のスポットの鋭い縁（焦線）をならすので縁の近くで 0.03 違うが、
///   全体は幾何に従う（前の版の包囲エネルギーが 0.445 と出ていた系。像の目盛りを参照球で決めた後は幾何に合う）
#[test]
fn wide_angle_encircled_matches_opticstudio_geometric() {
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let dir = root().join("tests/aim_wide/W2");
    let s = zmx::load_with(&dir.join("system.zmx"), &opt).unwrap();
    let os: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("energy_os.json")).unwrap())
            .unwrap();
    let g = &os["analyses"]["geo_ee"];
    for (t, shape) in SHAPES {
        for tag in ["poly", "w1"] {
            let a = &g[format!("{t}_{tag}")];
            let curves: Vec<&Value> = a["series"].as_array().unwrap().iter().collect();
            for field in 1..=3 {
                let x: Vec<f64> = nums(&curves[field - 1]["x"])
                    .iter()
                    .map(|x| x * 1e-3)
                    .collect();
                let y = nums(&curves[field - 1]["columns"]["Fraction"]);
                let mut p = json!({ "field": field, "shape": shape, "method": "geometric", "n": 512,
                    "max": x[x.len() - 1], "points": x.len() });
                if let Some(w) = wave_of(tag) {
                    p["wave"] = json!(w);
                }
                let f = nums(&run(&s, "encircled", p)["curves"][0]["fraction"]);
                let e = (2..x.len())
                    .map(|i| (f[i] - y[i]).abs())
                    .fold(0.0, f64::max);
                assert!(e < 7e-3, "{t} {tag} field {field}: {e}");
            }
        }
    }
    // 回折の円、軸上・主波長: lensbench の自動の範囲の中の OS の点で
    let a = &g["encircled_w1"]["series"][0];
    let (x, y): (Vec<f64>, Vec<f64>) = (
        nums(&a["x"]).iter().map(|x| x * 1e-3).collect(),
        nums(&a["columns"]["Fraction"]),
    );
    let r = run(
        &s,
        "encircled",
        json!({ "field": 1, "wave": 1, "points": 401 }),
    );
    let c = &r["curves"][0];
    let (sz, fr) = (nums(&c["size"]), nums(&c["fraction"]));
    let e = x
        .iter()
        .zip(&y)
        .filter(|(&xi, _)| xi <= sz[sz.len() - 1])
        .map(|(&xi, &yi)| (at(&sz, &fr, xi) - yi).abs())
        .fold(0.0, f64::max);
    assert!(e < 4e-2, "FFT against the geometric: {e}");
}

/// Huygens の包囲エネルギー: D0 の軸上だけ 0.03（モジュールの説明）
#[test]
fn huygens_encircled_matches_opticstudio_roughly() {
    let (s, os) = load("D0");
    for (t, shape) in SHAPES {
        let a = &os["analyses"]["huygens_ee"][format!("{t}_w2")];
        let (x, y) = series(a, Some("0.00, 0.00"), "");
        let p = json!({ "field": 1, "wave": 2, "shape": shape, "method": "huygens", "pupil": 64,
            "max": x[x.len() - 1], "points": x.len() });
        let f = nums(&run(&s, "encircled", p)["curves"][0]["fraction"]);
        let e = (0..x.len())
            .map(|i| (f[i] - y[i]).abs())
            .fold(0.0, f64::max);
        assert!(e < 0.03, "{t}: {e}");
    }
}

/// 幾何の包囲エネルギー: A0 の全視野、刻みの 8 つ分から先を 5e-3。回折限界のかけ算は円だけ 1e-2
#[test]
fn geometric_encircled_matches_opticstudio() {
    let (s, os) = load("A0");
    let g = &os["analyses"]["geo_ee"];
    for (t, shape) in SHAPES {
        for tag in ["poly", "w2"] {
            for dl in [false, true] {
                if dl && shape != "circle" {
                    continue;
                }
                let a = &g[format!("{t}_{tag}{}", if dl { "_dl" } else { "" })];
                let curves: Vec<&Value> = a["series"].as_array().unwrap().iter().collect();
                let x: Vec<f64> = nums(&curves[0]["x"]).iter().map(|x| x * 1e-3).collect();
                let mut p = json!({ "shape": shape, "method": "geometric", "n": 256, "airy": dl,
                    "max": x[x.len() - 1], "points": x.len() });
                if let Some(w) = wave_of(tag) {
                    p["wave"] = json!(w);
                }
                let r = run(&s, "encircled", p);
                for (fi, c) in r["curves"].as_array().unwrap().iter().enumerate() {
                    let y = nums(
                        curves[fi]["columns"]
                            .as_object()
                            .unwrap()
                            .values()
                            .next()
                            .unwrap(),
                    );
                    let f = nums(&c["fraction"]);
                    let e = (2..x.len())
                        .map(|i| (f[i] - y[i]).abs())
                        .fold(0.0, f64::max);
                    let tol = if dl { 1e-2 } else { 5e-3 };
                    assert!(e < tol, "{t} {tag} dl {dl} field {}: {e}", fi + 1);
                }
            }
        }
    }
}

/// 主光線の方向余弦 (l, m)
fn chief_lm(s: &System, field: usize) -> (f64, f64) {
    let t = s
        .try_trace(
            FieldSel::Index(field),
            &[0.0],
            &[0.0],
            Some(s.primary),
            None,
            false,
        )
        .unwrap();
    (t.rays[0].lmn[0], t.rays[0].lmn[1])
}

/// lensbench の曲線（位置 pos）を OS の位置 x へ: OS の位置は主光線に垂直な面で c 倍縮むので、x / c で読む
fn at(pos: &[f64], v: &[f64], x: f64) -> f64 {
    let k = pos.partition_point(|&p| p <= x).clamp(1, pos.len() - 1);
    let (a, b) = (k - 1, k);
    v[a] + (v[b] - v[a]) * (x - pos[a]) / (pos[b] - pos[a])
}

/// FFT の線像・縁像: x か y の一方だけに傾いた視野と軸上、OS の位置を像面へ写して、線像（最大で 1）1e-2・縁像 6e-3
#[test]
fn fft_line_spread_matches_opticstudio() {
    for sys in ["A0", "D0", "A6v", "E0"] {
        let (s, os) = load(sys);
        let l = &os["analyses"]["fft_lsf"];
        let pupil = os_pupil(sys);
        for tag in ["poly", "w2"] {
            for field in 1..=s.fields.len() {
                let (cl, cm) = chief_lm(&s, field - 1);
                // x・y の両方に傾いた主光線（A0・D0 の視野 4）では、垂直な面の格子が像面の x・y に対してずれる（せん断）ので
                // 向きごとの縮みでは写せない
                if cl.abs() > 1e-9 && cm.abs() > 1e-9 {
                    continue;
                }
                let mut p = json!({ "field": field, "pupil": pupil, "points": 2001 });
                if let Some(w) = wave_of(tag) {
                    p["wave"] = json!(w);
                }
                for kind in ["line", "edge"] {
                    for ax in ["x", "y"] {
                        let a = &l[format!("{kind}_{ax}_{tag}_field{field}")];
                        // OS が値を返さなかった視野（E0 の軸外）は json に無い
                        if a.is_null() {
                            continue;
                        }
                        let (x, y) = series(a, None, "");
                        // OS の X は y の向きの断面
                        let (key, c) = match ax {
                            "x" => ("y", (1.0 - cm * cm).sqrt()),
                            _ => ("x", (1.0 - cl * cl).sqrt()),
                        };
                        p["max"] = json!(x[x.len() - 1] / c * 1.01);
                        // 取り直した系（sampling 512）は OS と同じ間隔の像の格子で（OS の 2048 点を 4 点おきに間引いた）。
                        // lensbench の既定の格子（間隔 1 / (2 × 遮断周波数)）では、E0 の多色の鋭い芯（幅 1 µm ほど）で
                        // 格子の点の間の直線の補間が 0.016 低く出る（格子の点の上では合う）
                        if pupil == 512 {
                            p["image"] = json!(2048);
                            p["pixel"] = json!((x[1] - x[0]) / 4.0);
                        }
                        let r = run(&s, "line-spread", p.clone());
                        let row = &r["rows"][0];
                        let pos = nums(&row["position"]);
                        let v = nums(
                            &row[format!("{}_{key}", if kind == "line" { "lsf" } else { "esf" })],
                        );
                        let top = if kind == "line" {
                            v.iter().cloned().fold(0.0, f64::max)
                        } else {
                            1.0
                        };
                        // PSF が OS の格子からはみ出す（同じ向きの線像が格子の端の 5 % でも 1e-2 を超える。E0 の多色）と、OS の線像は
                        // 格子の端の 3 割で折り返しの分だけ上がり（端の点で 0.11・端から 1 割で 0.083、lensbench 0.03・0.068）、縁像は格子の中だけで 0〜1 に
                        // なる（lensbench は格子の外の光も数えて端で 0.007）。そのときは内側の 7 割を比べる
                        let (lx, ly) =
                            series(&l[format!("line_{ax}_{tag}_field{field}")], None, "");
                        let half = lx[0].abs().min(lx[lx.len() - 1].abs());
                        let over = lx
                            .iter()
                            .zip(&ly)
                            .any(|(&xi, &yi)| xi.abs() > 0.95 * half && yi > 1e-2);
                        let reach = if over {
                            0.7 * x[0].abs().min(x[x.len() - 1].abs())
                        } else {
                            f64::INFINITY
                        };
                        let e = x
                            .iter()
                            .zip(&y)
                            .filter(|(&xi, _)| xi.abs() <= reach)
                            .map(|(&xi, &yi)| (at(&pos, &v, xi / c) / top - yi).abs())
                            .fold(0.0, f64::max);
                        // FFT の像の目盛りを参照球の上の位置で決める（2026-12-01 の決定。OS は縁の光線の向きの差のようで、像の目盛りが収差の分だけ違う）ため、収差の大きい A0 の軸外（視野 2・3）だけ線像の許容を 1.5e-2 に
                        let tol = match kind {
                            "line" if matches!(sys, "A0" | "A6v") && field > 1 => 1.5e-2,
                            "line" => 1e-2,
                            // OS の格子の外の光（lensbench は数え、OS は落とす。E0 の多色で端 0.007）だけ縁像がずれる
                            _ if over => 1e-2,
                            _ => 6e-3,
                        };
                        assert!(e < tol, "{sys} {kind} {ax} {tag} field {field}: {e}");
                    }
                }
            }
        }
    }
}

/// 幾何の線像・縁像: A0 の全視野、縁像 2.5e-2・線像（最大で 1、箱の数え方で揺れる）4e-2
#[test]
fn geometric_line_spread_matches_opticstudio() {
    let (s, os) = load("A0");
    let g = &os["analyses"]["geo_lsf"];
    for tag in ["poly", "w2"] {
        for field in 1..=s.fields.len() {
            let a = &g[format!("lineedge_{tag}_field{field}")];
            let (x, _) = series(a, None, "X: LSF");
            let mut p = json!({ "field": field, "method": "geometric", "n": 256,
                "max": x[x.len() - 1], "points": x.len() });
            if let Some(w) = wave_of(tag) {
                p["wave"] = json!(w);
            }
            let r = run(&s, "line-spread", p);
            let row = &r["rows"][0];
            for (os_ax, ax) in [("X", "y"), ("Y", "x")] {
                let (_, ly) = series(a, None, &format!("{os_ax}: LSF"));
                let (_, ey) = series(a, None, &format!("{os_ax}: ERF"));
                let l = nums(&row[format!("lsf_{ax}")]);
                let top = l.iter().cloned().fold(0.0, f64::max);
                let e = nums(&row[format!("esf_{ax}")]);
                let dl = (0..x.len())
                    .map(|i| (l[i] / top - ly[i]).abs())
                    .fold(0.0, f64::max);
                let de = (0..x.len())
                    .map(|i| (e[i] - ey[i]).abs())
                    .fold(0.0, f64::max);
                assert!(
                    dl < 4e-2 && de < 2.5e-2,
                    "{os_ax} {tag} field {field}: {dl} {de}"
                );
            }
        }
    }
}
