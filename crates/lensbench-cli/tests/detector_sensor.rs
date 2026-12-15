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
