//! BS の経路のあるプロジェクトの非順次の追跡（`nsc`）: 経路ごとの系を 1 つの場面に正しく重ねるか、口の先のカメラの
//! センサを検出器の大きさに使うか。レイアウト図（`layout`）の経路・光束の重ね描きも同じ

use serde_json::{json, Value};
use std::process::Command;

/// プロジェクト v を一時のフォルダに書いて解析 cmd を回す
fn run(cmd: &str, name: &str, v: &Value, extra: &[&str]) -> Value {
    let dir = std::env::temp_dir().join(format!("lensbench-nscproj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{name}.json"));
    std::fs::write(&f, v.to_string()).unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args([cmd, f.to_str().unwrap()])
        .args(["--glass-dir", "tests/glass", "--json"])
        .args(extra)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

/// レンズとキューブの BS。透過の口 B は 20 mm 先のカメラ（4 × 3 mm）、反射の口 C は 35 mm 先で終わる
fn project() -> Value {
    json!({
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 5},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 60, "semi": 6, "t": 3, "medium": "N-BK7"},
                {"radius": -60, "semi": 6}]}},
            {"type": "air", "t": 10},
            {"type": "splitter", "id": "BS", "form": "cube", "size": 12.7, "glass": "N-BK7",
             "ratio": 0.5,
             "ports": {
                "b": [{"type": "air", "t": 20},
                      {"type": "camera", "id": "cam",
                       "sensor": {"pixel_um": 10, "pixels": [400, 300], "qe": 0.5}}],
                "c": [{"type": "air", "t": 35}]}}
        ]
    })
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v}"))
}

/// グローバル座標の基準の面を像面にしても（経路ごとに像面の場所が違う）、部品は 1 つずつで、パワーは変わらない
#[test]
fn global_reference_does_not_move_the_paths_apart() {
    let v = project();
    let args = ["--grid", "9", "--sequential", "--layout-rays", "3"];
    let a = run("nsc", "surface1", &v, &args);
    let mut w = v.clone();
    w["glrs"] = json!("image");
    for path in ["T", "R"] {
        let b = run(
            "nsc",
            &format!("image-{path}"),
            &w,
            &[&args[..], &["--beam-path", path]].concat(),
        );
        assert_eq!(a["scene"], b["scene"], "{path}");
        for k in ["source_w", "detected_w", "absorbed_w", "escaped_w"] {
            let (x, y) = (num(&a["budget"][k]), num(&b["budget"][k]));
            assert!((x - y).abs() < 1e-9, "{path} {k}: {x} {y}");
        }
        // 主の 2 つの経路は場面の系そのもの
        for name in ["path T", "path R"] {
            let hit = |r: &Value| r["sequential"]["name"] == name;
            assert!(b["paths"].as_array().unwrap().iter().any(hit), "{name}");
        }
        // 図に描く枝は、見ている系の座標（像面の頂点が原点）。反射の無い枝・1 回の枝が、その経路の像面で終わる
        let refl = u64::from(path == "R");
        let ends: Vec<f64> = (b["rays"].as_array().unwrap().iter())
            .filter(|r| r["reflections"] == refl)
            .map(|r| num(&r["pts"].as_array().unwrap().last().unwrap()[2]))
            .collect();
        assert!(!ends.is_empty(), "{path}");
        assert!(ends.iter().any(|z| z.abs() < 1e-9), "{path}: {ends:?}");
    }
}

/// 系が 1 つだけの場面（光束が 1 本・BS なし）でも、光源と部品を同じ座標に置き、枝は見ている系の座標（像面が原点）で終わる
#[test]
fn global_reference_moves_the_source_with_a_single_system() {
    let mut beam = project();
    beam["fields"]["points"] = json!([[0, 0], [0, 3]]);
    let mut plain = beam.clone();
    beam["beams"] = json!([{"name": "t", "path": "T"}]);
    let blocks = plain["blocks"].as_array_mut().unwrap();
    let bs = blocks.pop().unwrap();
    blocks.extend(bs["ports"]["b"].as_array().unwrap().iter().cloned());
    for (name, v) in [("one-beam", beam), ("no-splitter", plain)] {
        let args = ["--grid", "9", "--layout-rays", "3"];
        let a = run("nsc", name, &v, &args);
        for (k, at) in [json!("image"), json!({"block": "L", "surface": 0})]
            .into_iter()
            .enumerate()
        {
            let mut w = v.clone();
            w["glrs"] = at;
            let b = run("nsc", &format!("{name}-{k}"), &w, &args);
            for k in ["source_w", "detected_w", "absorbed_w", "escaped_w"] {
                let (x, y) = (num(&a["budget"][k]), num(&b["budget"][k]));
                assert!((x - y).abs() < 1e-9, "{name} {k}: {x} {y}");
            }
            if w["glrs"] == "image" {
                let ends = (b["rays"].as_array().unwrap().iter())
                    .map(|r| num(&r["pts"].as_array().unwrap().last().unwrap()[2]));
                assert!(ends.into_iter().any(|z| z.abs() < 1e-9), "{name}");
            }
        }
    }
}

/// `half` を省くと、口の先のカメラのセンサが検出器の大きさになる。カメラの無い口は像面の大きさのまま
#[test]
fn port_camera_sets_the_detector_size() {
    let v = project();
    let halves = |r: &Value| -> Vec<Value> {
        (r["detectors"].as_array().unwrap().iter())
            .map(|d| d["half_mm"].clone())
            .collect()
    };
    let r = run("nsc", "camera", &v, &["--grid", "5"]);
    let h = halves(&r);
    assert_eq!(h.len(), 2, "{h:?}");
    assert_eq!(h[0], json!([2.0, 1.5]));
    assert_eq!(h[1][0], h[1][1]);
    let r = run("nsc", "given", &v, &["--grid", "5", "--half", "1"]);
    assert_eq!(halves(&r), [json!([1.0, 1.0]), json!([1.0, 1.0])]);
    let r = run("pst", "pst", &v, &["--angles", "0", "--grid", "5"]);
    assert_eq!(r["detector"]["half_mm"], json!([2.0, 1.5]));
}

/// レイアウト図に経路・光束を重ねても、基準の面を像面にしたときに部品が 2 つに分かれない。座標は見ている経路の系のもの
#[test]
fn overlaid_layout_keeps_one_place_for_each_part() {
    let mut v = project();
    v["states"] = json!([{"name": "a"}, {"name": "b", "set": {"L": {"on": false, "off": "air"}}}]);
    v["beams"] = json!([{"name": "t", "path": "T"}, {"name": "r", "path": "R"}]);
    let mut w = v.clone();
    w["glrs"] = json!("image");
    let out = std::env::temp_dir().join(format!("lensbench-paths-{}.svg", std::process::id()));
    let draw = |name: &str, v: &Value, sel: &[&str]| {
        let args = [&["--out", out.to_str().unwrap()][..], sel].concat();
        let r = run("layout", name, v, &args);
        let n = r["solids"].as_array().unwrap().len();
        let b = [&r["bounds_mm"][0], &r["bounds_mm"][1]].map(|p| [0, 1, 2].map(|i| num(&p[i])));
        (n, b)
    };
    let near = |a: [[f64; 3]; 2], b: [[f64; 3]; 2]| {
        (a.iter().flatten().zip(b.iter().flatten())).all(|(x, y)| (x - y).abs() < 1e-6)
    };
    // 経路 T の像面は最初の面から z = 50.7
    let back = |b: [[f64; 3]; 2]| b.map(|p| [p[0], p[1], p[2] - 50.7]);
    for (name, sel) in [
        ("paths", &["--beam-paths", "all"][..]),
        ("beams", &["--beams", "all"]),
        ("states", &["--states", "a,b", "--beam-paths", "all"]),
    ] {
        let (n, b) = draw(name, &v, sel);
        let (m, c) = draw(&format!("{name}-image"), &w, sel);
        assert_eq!(n, m, "{name}");
        assert!(near(back(b), c), "{name}: {b:?} {c:?}");
    }
    // 見ている経路を R にすると、経路 R だけの図と同じ所に R の部品と光線がある
    let sel = ["--beam-paths", "all"];
    let (n, _) = draw("paths", &v, &sel);
    let (m, c) = draw("paths-r", &w, &[&sel[..], &["--beam-path", "R"]].concat());
    let (_, r) = draw("only-r", &w, &["--beam-path", "R"]);
    assert_eq!(n, m);
    let holds = (0..3).all(|i| c[0][i] <= r[0][i] + 1e-6 && r[1][i] <= c[1][i] + 1e-6);
    assert!(holds, "{c:?} {r:?}");
    std::fs::remove_file(&out).ok();
}
