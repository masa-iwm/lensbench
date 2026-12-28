//! 波長の色で重ねる図（color-psf・color-focus）: 色の合わせ方と、点像・断面の重心と広がりがスポットと合うこと

use lensbench_analysis::color::{spectral_rgb, wave_colors};
use lensbench_analysis::registry::{Analyses, Cx};
use lensbench_analysis::{analysis, sweep};
use lensbench_core::{FieldSel, System, Waves};
use serde_json::{json, Value};

pub(super) fn system(name: &str) -> System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join(format!("tests/refs/{name}/system.zmx")), &opt)
        .unwrap()
}

pub(super) fn run(s: &System, name: &str, p: Value) -> Value {
    let a = Analyses::builtin().get(name).unwrap();
    a.run_json(&Cx::new(s), &p)
        .unwrap_or_else(|e| panic!("{name} {p}: {e}"))
}

pub(super) fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

/// 位置 x の重み w の (和, 平均, 標準偏差)
fn moments(x: &[f64], w: &[f64]) -> (f64, f64, f64) {
    let sum: f64 = w.iter().sum();
    let mean = x.iter().zip(w).map(|(x, w)| x * w).sum::<f64>() / sum;
    let var = (x.iter().zip(w))
        .map(|(x, w)| (x - mean).powi(2) * w)
        .sum::<f64>()
        / sum;
    (sum, mean, var.sqrt())
}

/// 波長の色は、青・緑・赤の順に B・G・R がいちばん強い。取り分を掛けて足すと白、1 波長ならその波長の色のまま。
/// 見えない波長は、短い側を青・長い側を赤にして注意を出す
#[test]
fn the_colors_add_up_to_white() {
    for (lam, ch) in [(0.45, 2), (0.53, 1), (0.65, 0)] {
        let c = spectral_rgb(lam);
        assert_eq!(c[ch], 1.0, "{lam}: {c:?}");
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)), "{lam}: {c:?}");
    }
    let mut s = system("A0");
    let all: Vec<usize> = (0..s.wavelengths.len()).collect();
    s.edit(|p| {
        p.weights = vec![1.0, 3.0, 2.0];
        Ok(())
    })
    .unwrap();
    let (c, notes) = wave_colors(&s, &all).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    for ch in 0..3 {
        let sum: f64 = c.iter().map(|c| c.share * c.rgb[ch]).sum();
        assert!((sum - 1.0).abs() < 1e-12, "{ch}: {sum}");
    }
    let (one, _) = wave_colors(&s, &[2]).unwrap();
    let red = one[0].rgb;
    assert!(red[0] == 1.0 && red[1] < 0.1 && red[2] < 0.1, "{red:?}");
    // 赤外
    s.edit(|p| {
        p.wavelengths = vec![0.9, 1.0, 1.1];
        Ok(())
    })
    .unwrap();
    let (c, notes) = wave_colors(&s, &all).unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        c[0].rgb[2] > c[0].rgb[0] && c[2].rgb[0] > c[2].rgb[2],
        "{c:?}"
    );
}

/// 1 波長の点像の画素の重心と広がりは、光線のスポット（主波長の主光線から）と同じ。画像の中の光の割合は 1
#[test]
fn point_images_match_the_spot() {
    let s = system("A0");
    for (field, wave) in [(2, 1), (4, 3)] {
        let p = json!({ "field": field, "waves": [wave], "method": "geometric" });
        let v = run(&s, "color-psf", p);
        let (n, px) = (
            v["size"].as_u64().unwrap() as usize,
            v["pixel"].as_f64().unwrap(),
        );
        let r = &v["rows"][0];
        let ch = r["image"].as_array().unwrap();
        let brightest = ch.iter().map(nums).max_by(|a, b| {
            let top = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
            top(a).total_cmp(&top(b))
        });
        let img = brightest.unwrap();
        let mid = (n / 2) as f64;
        let at = |f: &dyn Fn(usize) -> f64| (0..n * n).map(f).collect::<Vec<f64>>();
        let (_, mx, sx) = moments(&at(&|k| ((k % n) as f64 - mid) * px), &img);
        let (_, my, sy) = moments(&at(&|k| (mid - (k / n) as f64) * px), &img);
        let w = &r["waves"][0];
        let (dx, dy, rms) = (&w["dx"], &w["dy"], &w["rms"]);
        let rms = rms.as_f64().unwrap();
        assert!((mx - dx.as_f64().unwrap()).abs() < 0.01 * rms, "{mx} {dx}");
        assert!((my - dy.as_f64().unwrap()).abs() < 0.01 * rms, "{my} {dy}");
        assert!((sx.hypot(sy) / rms - 1.0).abs() < 0.01, "{sx} {sy} {rms}");
        assert!((r["inside"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{r}");
    }
    // 回折の点像も、焦点から離れた視野では光線の密度と同じ所に光がある
    let sum = |m: &str| {
        let v = run(
            &s,
            "color-psf",
            json!({ "field": 2, "method": m, "cells": 16, "half": 0.5 }),
        );
        let r = &v["rows"][0];
        let k = r["peak"].as_f64().unwrap();
        r["image"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(nums)
            .map(|x| x * k)
            .collect::<Vec<f64>>()
    };
    let (a, b) = (sum("fft"), sum("geometric"));
    let off: f64 =
        a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f64>() / b.iter().sum::<f64>();
    assert!(off < 0.1, "{off}");
}

/// 断面の列の重心からの広がりは、像面をずらしたスポットの RMS（y・x）と同じ。まっすぐ伸ばす道（平らな像面）と、
/// ずらした系を追い直す道（曲がった像面）は同じ値
#[test]
fn section_columns_match_the_defocused_spot() {
    let s = system("A0");
    let f = FieldSel::Index(1);
    let w = 2;
    for across in ["y", "x"] {
        let p = json!({ "field": 2, "waves": [w + 1], "range": 1.0, "points": 5, "across": across, "bands": 400 });
        let v = run(&s, "color-focus", p.clone());
        let z = nums(&v["shift"]);
        assert_eq!(z, [-1.0, -0.5, 0.0, 0.5, 1.0]);
        let half = v["half"].as_f64().unwrap();
        let red = nums(&v["rows"][0]["image"][0]);
        let y: Vec<f64> = (0..400)
            .map(|k| half * (1.0 - (2 * k + 1) as f64 / 400.0))
            .collect();
        for (i, &z) in z.iter().enumerate() {
            let col: Vec<f64> = (0..400).map(|k| red[k * 5 + i]).collect();
            let (_, mean, sd) = moments(&y, &col);
            let d = sweep::defocus(&s, z).unwrap();
            let sp = analysis::spot(&d, f, Waves::One(w), 6).unwrap();
            let c = d
                .try_trace(f, &[0.0], &[0.0], Some(s.primary), None, false)
                .unwrap();
            let (pos, at) = match across {
                "y" => (&sp.y, c.rays[0].xyz[1]),
                _ => (&sp.x, c.rays[0].xyz[0]),
            };
            let (_, m, want) = moments(pos, &sp.weight);
            assert!((sd / want - 1.0).abs() < 0.01, "{across} {z}: {sd} {want}");
            assert!(
                (mean - (m - at)).abs() < 0.01 * want,
                "{across} {z}: {mean} {m} {at}"
            );
        }
        let mut bent = s.clone();
        bent.edit(|p| {
            p.surfaces.last_mut().unwrap().c = 1e-13;
            Ok(())
        })
        .unwrap();
        let b = run(&bent, "color-focus", p);
        let other = nums(&b["rows"][0]["image"][0]);
        let off: f64 = red.iter().zip(&other).map(|(a, b)| (a - b).abs()).sum();
        assert!(off < 1e-3 * red.iter().sum::<f64>(), "{across}: {off}");
    }
}

/// 省いた範囲には、どの視野・波長の最良の像面も入る。波長ごとの最良の像面は 1 波長の best-focus と同じ
#[test]
fn the_automatic_range_holds_every_focus() {
    let s = system("A0");
    let v = run(&s, "color-focus", json!({ "points": 3, "bands": 11 }));
    let end = nums(&v["shift"])[2];
    let t = s.surfaces[s.image() - 1].t;
    for (f, r) in v["rows"].as_array().unwrap().iter().enumerate() {
        for (w, b) in r["waves"].as_array().unwrap().iter().enumerate() {
            let z = b["best_focus"].as_f64().unwrap();
            assert!(z.abs() < end, "{f} {w}: {z} {end}");
            let want = sweep::best_spot_focus(&s, &[f], Waves::One(w), 6).unwrap();
            assert_eq!(z, want.thickness - t);
        }
    }
}

/// 使えない設定は誤り、光の来ない視野は飛ばして注意
#[test]
fn settings_are_checked() {
    let s = system("A0");
    for (name, p) in [
        ("color-psf", json!({ "waves": [9] })),
        ("color-psf", json!({ "half": 0.0 })),
        ("color-psf", json!({ "gamma": 0.0 })),
        ("color-focus", json!({ "range": -1.0 })),
        ("color-focus", json!({ "field": 9 })),
    ] {
        let a = Analyses::builtin().get(name).unwrap();
        assert!(a.run_json(&Cx::new(&s), &p).is_err(), "{name} {p}");
    }
    let mut cut = s.clone();
    cut.edit(|p| {
        // 視野 3 は最初の面を大きく外れる向き
        p.fields[2].y = 80.0;
        Ok(())
    })
    .unwrap();
    for name in ["color-psf", "color-focus"] {
        let v = run(&cut, name, json!({ "method": "geometric" }));
        assert_eq!(v["rows"].as_array().unwrap().len(), 3, "{name}");
        assert!(
            v["warnings"][0].as_str().unwrap().starts_with("field 3: "),
            "{name}: {}",
            v["warnings"]
        );
    }
}

/// 像面のずらしは光の進む向きに正: 最後の間に平面鏡を置いた系（間隔は負になる）でも、スルーフォーカスの曲線・断面・RMS は
/// 鏡の無い系と同じ
#[test]
fn image_shifts_follow_the_light_after_a_mirror() {
    let load = |tail: &str| {
        let zmx = format!(
            "MODE SEQ\nUNIT MM\nENPD 20\nFTYP 0 0 2 1 0 0 0\nXFLN 0 0\nYFLN 0 2\nWAVM 1 0.486 1\nWAVM 2 0.656 1\nPWAV 1\n\
             SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
             SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.01\n  DISZ 4\n  GLAS ___BLANK 1 0 1.5168 64.17\n\
             SURF 2\n  TYPE STANDARD\n  CURV -0.01\n{tail}"
        );
        let path = std::path::Path::new("t.zmx");
        lensbench_formats::zmx::load_text_with(&zmx, path, &Default::default()).unwrap()
    };
    let flat = |j: usize, t: f64, glass: &str| {
        format!("SURF {j}\n  TYPE STANDARD\n  CURV 0\n  DISZ {t}\n{glass}")
    };
    let plain = load(&format!("  DISZ 94\n{}", flat(3, 0.0, "")));
    let mirror = "  GLAS MIRROR 0 0 1.5 40\n";
    let folded = load(&format!(
        "  DISZ 60\n{}{}",
        flat(3, -34.0, mirror),
        flat(4, 0.0, "")
    ));
    // 鏡の後を y 軸のまわりに 180° 回して正の間隔で続けた、同じ系（像の左右は逆になる）
    let turned = load(&format!(
        "  DISZ 60\n{}SURF 4\n  TYPE COORDBRK\n  CURV 0\n  PARM 4 180\n  DISZ 34\n{}",
        flat(3, 0.0, mirror),
        flat(5, 0.0, "")
    ));
    fn close(a: &Value, b: &Value, at: &str) {
        match (a, b) {
            (Value::Array(x), Value::Array(y)) => {
                assert_eq!(x.len(), y.len(), "{at}");
                for (i, (x, y)) in x.iter().zip(y).enumerate() {
                    close(x, y, &format!("{at}[{i}]"));
                }
            }
            (Value::Object(x), Value::Object(y)) => {
                for (k, x) in x {
                    close(x, &y[k], &format!("{at}.{k}"));
                }
            }
            (Value::Number(x), Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                assert!((x - y).abs() < 1e-6 * (1.0 + x.abs()), "{at}: {x} {y}");
            }
            _ => assert_eq!(a, b, "{at}"),
        }
    }
    let both = |name: &str, p: Value, key: &str| {
        let (a, b) = (run(&plain, name, p.clone()), run(&folded, name, p.clone()));
        close(&a[key], &b[key], &format!("{name} {p} {key}"));
        if key != "rows" {
            let c = run(&turned, name, p.clone());
            close(&a[key], &c[key], &format!("{name} {p} {key} turned"));
        }
        a[key].clone()
    };
    for method in ["fft", "huygens", "geometric"] {
        let p = json!({ "freqs": [10.0], "range": 1.0, "points": 5, "method": method });
        let v = both("mtf-focus", p, "through_focus");
        // 両端で値が違う（向きを取り違えると落ちる）
        let t = |i: usize| v[i]["tangential"].as_f64().unwrap();
        assert!((t(0) - t(4)).abs() > 0.02, "{method}: {} {}", t(0), t(4));
    }
    let p = json!({ "vs": "focus", "range": 1.0, "points": 5 });
    both("rms", p, "rms");
    let p = json!({ "range": 2.0, "points": 5, "bands": 11, "rays": 500 });
    both("color-focus", p, "rows");
    both("bokeh", json!({ "shift": [-1.0, 1.0] }), "rows");
}
