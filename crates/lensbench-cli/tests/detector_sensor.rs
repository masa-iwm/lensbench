//! 像面の検出器のセンサを暗黙に読む解析: MTF のナイキスト、スポット図の画素、像の模擬の画素と数、要点の表の
//! センサの大きさ・像円・λF/画素。検出器が無ければ今のまま（項目を出さない）

use serde_json::{json, Value};
use std::process::Command;

fn run(args: &[&str]) -> (bool, Value, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap_or(Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// f 25 mm の理想レンズで等倍の結像（物体の高さ 1 mm の視野 → 像の高さ 1 mm）。camera なら像面に
/// 3 × 4 µm の画素 1000 × 800 のカメラ（3 × 3.2 mm、対角 4.39 mm > 像円 2 mm）
fn project(camera: bool) -> Value {
    let mut blocks = vec![
        json!({"type": "stop", "semi": 5}),
        json!({"type": "air", "t": 1}),
        json!({"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]}),
        json!({"type": "air", "t": 50}),
    ];
    if camera {
        blocks.push(json!({"type": "camera", "id": "cam",
            "sensor": {"pixel_um": [3, 4], "pixels": [1000, 800], "qe": 0.5}}));
    }
    json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0], [0, 1]]},
        "object_distance": 49,
        "blocks": blocks
    })
}

/// プロジェクトを一時のフォルダに書いて解析を回す
fn analyze(cmd: &str, camera: bool, extra: &[&str]) -> Value {
    analyze_project(cmd, &format!("{camera}"), &project(camera), extra)
}

fn analyze_project(cmd: &str, name: &str, v: &Value, extra: &[&str]) -> Value {
    let dir = std::env::temp_dir().join(format!("lensbench-detsensor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{cmd}-{name}.json"));
    std::fs::write(&f, v.to_string()).unwrap();
    let p = f.to_str().unwrap();
    let mut a = vec![cmd, p, "--glass-dir", "tests/glass", "--json"];
    a.extend(extra);
    let (ok, v, err) = run(&a);
    let _ = std::fs::remove_file(&f);
    assert!(ok, "{cmd}: {err}");
    v
}

#[test]
fn mtf_gives_the_sensor_nyquist() {
    for cmd in ["mtf", "geo-mtf", "huygens-mtf"] {
        let v = analyze(cmd, true, &["--field", "1"]);
        let n = &v["nyquist"];
        assert!(
            (n[0].as_f64().unwrap() - 0.5 / 3e-3).abs() < 1e-9,
            "{cmd}: {n}"
        );
        assert!(
            (n[1].as_f64().unwrap() - 0.5 / 4e-3).abs() < 1e-9,
            "{cmd}: {n}"
        );
        let v = analyze(cmd, false, &["--field", "1"]);
        assert!(v.get("nyquist").is_none(), "{cmd}");
    }
}

#[test]
fn spot_gives_the_sensor_pixel() {
    let v = analyze("spot", true, &[]);
    assert_eq!(v["pixel_um"], json!([3.0, 4.0]));
    assert!(analyze("spot", false, &[]).get("pixel_um").is_none());
}

#[test]
fn image_sim_takes_the_sensor_pixels() {
    let small = ["--psf-x", "3", "--psf-y", "3", "--aberrations", "none"];
    let v = analyze("image-sim", true, &small);
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(1000), Some(800))
    );
    assert!((v["pixel"].as_f64().unwrap() - 3e-3).abs() < 1e-12);
    assert_eq!(v["detector"], "cam");
    let w = v["warnings"].to_string();
    assert!(w.contains("square pixels of 3 µm"), "{w}");
    // 与えた値は検出器より先（全部与えれば検出器を使わない）
    let mut a = small.to_vec();
    a.extend(["--pixel", "0.01", "--width", "64", "--height", "48"]);
    let v = analyze("image-sim", true, &a);
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(64), Some(48))
    );
    assert!(v.get("detector").is_none());
    let v = analyze("image-sim", false, &small);
    assert!(v.get("detector").is_none());
}

#[test]
fn summary_compares_the_sensor_with_the_image_circle() {
    let v = analyze("system-summary", true, &[]);
    let row = |l: &str| {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["label"] == l)
            .unwrap_or_else(|| panic!("no row {l}: {v}"))["value"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(row("Sensor size"), "3 × 3.2");
    assert_eq!(row("Sensor pixels"), "1000 × 800");
    let circle: f64 = row("Image circle").parse().unwrap();
    assert!((circle - 2.0).abs() < 1e-3, "{circle}");
    // 作動 F 値 ≈ 1 / (2 × 0.05) = 10、λF / 画素（大きい方の 4 µm）≈ 0.55 × 10 / 4
    let lf: f64 = row("λF/pixel").parse().unwrap();
    assert!((lf - 0.55 * 10.0 / 4.0).abs() < 0.02, "{lf}");
    let w = v["warnings"].to_string();
    assert!(w.contains("larger than the image circle"), "{w}");
    let v = analyze("system-summary", false, &[]);
    assert!(!v["rows"].to_string().contains("Sensor"));
}

/// 暗黙に読むだけなので、センサが読めなくても（カタログを渡さないカタログの参照）解析は止めず注意に出す
#[test]
fn unreadable_sensor_does_not_stop_the_analysis() {
    let mut v = project(true);
    let n = v["blocks"].as_array().unwrap().len();
    v["blocks"][n - 1]["sensor"] = json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}});
    let m = analyze_project("mtf", "unresolved", &v, &["--field", "1"]);
    assert!(m.get("nyquist").is_none());
    let w = m["warnings"].to_string();
    assert!(
        w.contains("the sensor of the detector is not used") && w.contains("CAM-5M-GE"),
        "{w}"
    );
    let s = analyze_project("spot", "unresolved", &v, &[]);
    assert!(s.get("pixel_um").is_none());
}

/// 配置図: 像面の検出器のセンサの外形（3 × 3.2 mm の長方形）を描く。断面は像面の上の y ±1.6（xz なら x ±1.5）の線、
/// 3D は長方形の網、STEP は閉じた折れ線。検出器が無ければ描かない
#[test]
fn layout_draws_the_sensor_outline() {
    let dir = std::env::temp_dir().join(format!("lensbench-detlayout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for camera in [true, false] {
        let f = dir.join(format!("p-{camera}.json"));
        std::fs::write(&f, project(camera).to_string()).unwrap();
        let p = f.to_str().unwrap();

        // serve（GUI の図）
        let sv = lensbench_engine::Session::new();
        let call = |m: &str, q: Value| {
            sv.call(m, &q, None)
                .unwrap_or_else(|e| panic!("{m}: {}", e.message))
        };
        call("load", json!({"file": p}));
        let sensor = |v: &Value| {
            v["plates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["kind"] == "sensor")
                .cloned()
        };
        let yz = call("layout", json!({"rays": 3}));
        let xz = call("layout", json!({"rays": 3, "plane": "xz"}));
        let d3 = call("layout", json!({"rays": 3, "plane": "3d"}));
        let m3 = d3["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["kind"] == "sensor")
            .cloned();
        // CLI の書き出し（STEP・SVG）
        let step = dir.join(format!("p-{camera}.step"));
        let svg = dir.join(format!("p-{camera}.svg"));
        let (ok, cli, err) = run(&[
            "layout",
            p,
            "--out",
            step.to_str().unwrap(),
            "--out",
            svg.to_str().unwrap(),
            "--json",
        ]);
        assert!(ok, "{err}");
        let t = std::fs::read_to_string(&step).unwrap();
        if !camera {
            assert!(
                sensor(&yz).is_none() && sensor(&xz).is_none() && m3.is_none(),
                "{yz}"
            );
            assert!(!cli["surfaces"].to_string().contains("\"cam\""), "{cli}");
            assert!(!t.contains("POLYLINE('cam'"));
            continue;
        }
        assert!(cli["surfaces"].to_string().contains("\"cam\""), "{cli}");
        assert!(t.contains("POLYLINE('cam',("), "STEP without the sensor");
        let img = yz["plates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["kind"] == "image")
            .unwrap()["surface"]
            .clone();
        for (v, h) in [(&yz, 1.6), (&xz, 1.5)] {
            let s = sensor(v).unwrap_or_else(|| panic!("{v}"));
            assert_eq!(s["name"], "cam");
            assert_eq!(s["surface"], img);
            let pts = s["pts"].as_array().unwrap();
            assert_eq!(pts.len(), 2, "{s}");
            // 像面は面 1 から 51 mm（絞り 1 + 理想レンズ 50）、縦は ±h
            for (q, sign) in pts.iter().zip([-1.0, 1.0]) {
                assert!((q[0].as_f64().unwrap() - 51.0).abs() < 1e-9, "{s}");
                assert!((q[1].as_f64().unwrap() - sign * h).abs() < 1e-9, "{s}");
            }
        }
        let m3 = m3.unwrap();
        let pos: Vec<f64> = m3["pos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let xs: Vec<f64> = pos.iter().step_by(3).copied().collect();
        let ys: Vec<f64> = pos.iter().skip(1).step_by(3).copied().collect();
        let max = |v: &[f64]| v.iter().fold(f64::MIN, |a, &b| a.max(b));
        assert!(
            (max(&xs) - 1.5).abs() < 1e-9 && (max(&ys) - 1.6).abs() < 1e-9,
            "{m3}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 配置図のセンサがカタログのカメラの参照なら、カタログの品の画素で描く（2448 × 2048 画素の 3.45 µm、縦 7.07 mm）。
/// カタログを渡さなければ描かずに注意
#[test]
fn layout_sensor_from_the_catalog_camera() {
    let mut v = project(true);
    let n = v["blocks"].as_array().unwrap().len();
    v["blocks"][n - 1]["sensor"] = json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}});
    let dir = std::env::temp_dir().join(format!("lensbench-detlayoutcat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let svg = dir.join("p.svg");
    let base = [
        "layout",
        f.to_str().unwrap(),
        "--out",
        svg.to_str().unwrap(),
        "--json",
    ];
    let mut a = base.to_vec();
    a.extend(["--lens-catalog", "examples/lenses/LBD"]);
    let (ok, o, err) = run(&a);
    assert!(ok, "{err}");
    assert!(o["surfaces"].to_string().contains("\"cam\""), "{o}");
    let half = 2048.0 * 3.45e-3 / 2.0;
    let hi = o["bounds_mm"][1][1].as_f64().unwrap();
    assert!((hi - half).abs() < 1e-9, "{o}");
    let (ok, o, err) = run(&base);
    assert!(ok, "{err}");
    assert!(!o["surfaces"].to_string().contains("\"cam\""), "{o}");
    let w = o["notes"].to_string();
    assert!(w.contains("the sensor of the detector is not used"), "{w}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 画素の MTF（pixel_mtf）: 3 × 4 µm の画素の箱の OTF。子午（視野の向き）・球欠の向きの sinc の積をかける。y の視野は
/// 子午が y（4 µm）・球欠が x（3 µm）、x の視野は入れ替わる。part real は符号つきの値（1 / 画素を超えると負）。
/// 検出器が無ければ誤り
#[test]
fn pixel_mtf_multiplies_the_pixel_sinc() {
    let sinc = |x: f64| {
        let a = std::f64::consts::PI * x;
        if x == 0.0 {
            1.0
        } else {
            a.sin() / a
        }
    };
    // NA 0.15 で遮断 0.3 / 0.55 µm ≈ 545 cycles/mm。1 / 画素（333・250）を超える 300・400 では sinc が負
    let mut v = project(true);
    v["fields"]["points"] = json!([[0, 0], [0, 1], [1, 0]]);
    v["aperture"]["value"] = json!(0.15);
    let freqs = ["--freqs", "0,40,80,160,300,400"];
    for (cmd, key, part) in [
        ("mtf", "mtf", None),
        ("mtf", "mtf", Some("real")),
        ("geo-mtf", "geometric_mtf", None),
        ("huygens-mtf", "mtf", None),
    ] {
        let mut a: Vec<&str> = freqs.to_vec();
        if let Some(p) = part {
            a.extend(["--part", p]);
        }
        let base = analyze_project(cmd, "pixbase", &v, &a);
        a.push("--pixel-mtf");
        let pix = analyze_project(cmd, "pix", &v, &a);
        assert_eq!(pix["pixel_mtf_um"], json!([3.0, 4.0]), "{cmd}");
        assert!(base.get("pixel_mtf_um").is_none());
        let mut negative = 0;
        for (k, row) in pix[key].as_array().unwrap().iter().enumerate() {
            // 子午・球欠の画素の幅 [mm]: 視野 3 は x の向き
            let (pt, ps) = if k == 2 { (3e-3, 4e-3) } else { (4e-3, 3e-3) };
            let b = &base[key][k];
            let fs = row["freqs"].as_array().unwrap();
            for (side, p) in [("tangential", pt), ("sagittal", ps)] {
                for (j, f) in fs.iter().enumerate() {
                    let f = f.as_f64().unwrap();
                    // 絶対値は |P|、複素 OTF の実部は符号つきの P
                    let q = if part.is_some() {
                        sinc(f * p)
                    } else {
                        sinc(f * p).abs()
                    };
                    let want = b[side][j].as_f64().unwrap() * q;
                    if q < 0.0 {
                        negative += 1;
                    }
                    let got = row[side][j].as_f64().unwrap();
                    assert!(
                        (got - want).abs() < 1e-12,
                        "{cmd} {part:?} field {} {side} f {f}: {got} vs {want}",
                        k + 1
                    );
                }
            }
        }
        // 実部では 1 / 画素を超えた点で符号つきの P をかけている（modulus と区別できる）
        assert_eq!(part.is_some(), negative > 0, "{cmd} {part:?}");
    }
    let p = project(false);
    let dir = std::env::temp_dir().join(format!("lensbench-detsensor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("pix-none.json");
    std::fs::write(&f, p.to_string()).unwrap();
    let (ok, _, err) = run(&["mtf", f.to_str().unwrap(), "--pixel-mtf", "--json"]);
    let _ = std::fs::remove_file(&f);
    assert!(
        !ok && err.contains("pixel_mtf needs a project with a detector"),
        "{err}"
    );
}
