//! serve の `waves_from_source`・`aperture_from_source`:
//! `waves_from_source`: 光束の光源のスペクトル × 経路の終わりの検出器の QE から系の波長と重みを作り、
//! 当てる文書の操作を返す（系は変えない）。カタログの光源・カメラの参照は品の値と同じ結果

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn path(f: &str) -> String {
    Path::new(ROOT).join(f).display().to_string()
}

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

fn err(sv: &Session, m: &str, p: Value) -> String {
    match sv.call(m, &p, None) {
        Ok(v) => panic!("{m} should fail: {v}"),
        Err(e) => e.message,
    }
}

/// ガウス形の光源（840 nm、FWHM 30 nm）→ 理想レンズ → 像面のカメラ（QE は sensor）
fn project(sensor: Value, source: Value) -> Value {
    json!({
        "wavelengths": [{"um": 0.6328}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 50,
        "sources": [source],
        "blocks": [
            {"type": "stop", "semi": 10},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
            {"type": "air", "t": 50},
            {"type": "camera", "id": "cam", "sensor": sensor}
        ]
    })
}

fn gauss() -> Value {
    json!({"id": "sld", "power_w": 0.01,
           "spectrum": {"gaussian": {"center_um": 0.84, "fwhm_um": 0.03}}})
}

fn flat_sensor() -> Value {
    json!({"pixel_um": 5, "pixels": [100, 100], "qe": 0.5})
}

fn open(sv: &Session, p: Value) {
    call(
        sv,
        "doc_set",
        json!({"project": p, "lens_catalogs": [path("examples/lenses/LBD")]}),
    );
}

fn weights(v: &Value) -> Vec<f64> {
    v["wavelengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.get("weight").and_then(Value::as_f64).unwrap_or(1.0))
        .collect()
}

#[test]
fn waves_from_a_gaussian_source_and_the_camera_qe() {
    let sv = Session::new();
    open(&sv, project(flat_sensor(), gauss()));
    let rev = sv.rev();
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    // 系は変えない
    assert_eq!(sv.rev(), rev);
    assert_eq!(
        (v["source"].as_str(), v["detector"].as_str()),
        (Some("sld"), Some("cam"))
    );
    let w = v["wavelengths"].as_array().unwrap();
    assert_eq!(w.len(), 3, "{v}");
    assert_eq!(v["primary"], 2);
    // QE が平らでも電子の数（× λ）なので長い側が少し重く、中の波長も少し長い
    let mid = w[1]["um"].as_f64().unwrap();
    assert!(mid > 0.84 && mid < 0.8405, "{v}");
    let ws = weights(&v);
    assert!(ws[2] > ws[0] && ws[1] == 1.0, "{ws:?}");
    // QE を使わなければ光源のパワーのまま（対称）
    let p = call(&sv, "waves_from_source", json!({"count": 3, "qe": false}));
    let pw = weights(&p);
    assert_eq!(pw[0], pw[2]);
    assert_eq!(p["wavelengths"][1]["um"], 0.84);
    assert_eq!(p["detector"], Value::Null);
    // 返した操作を当てると文書の波長になる
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let d = call(&sv, "doc_get", json!({}))["project"].clone();
    assert_eq!(d["wavelengths"], v["wavelengths"]);
    assert_eq!(d["primary"], 2);
    let s = call(&sv, "system", json!({}));
    assert_eq!(s["wavelengths_um"].as_array().map(Vec::len), Some(3), "{s}");
}

/// カタログの光源・カメラの参照は、品の値を書いたプロジェクトと同じ波長と重み。QE の表は品のセンサのもの
#[test]
fn catalog_source_and_camera_give_the_same_waves_as_their_values() {
    let devices: Value = serde_json::from_str(
        &std::fs::read_to_string(path("examples/lenses/LBD/devices.json")).unwrap(),
    )
    .unwrap();
    let sn = &devices["sensors"]["LB-S5M"];
    let light = &devices["items"]["SLD-840"]["light"];
    let sv = Session::new();
    open(
        &sv,
        project(
            json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}, "mode": "8bit"}),
            json!({"id": "sld", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.01}),
        ),
    );
    let a = call(&sv, "waves_from_source", json!({"count": 5}));
    open(
        &sv,
        project(
            json!({"pixel_um": sn["pixel_um"], "pixels": sn["pixels"], "qe": sn["qe"]}),
            json!({"id": "sld", "power_w": 0.01, "spectrum": light["spectrum"]}),
        ),
    );
    let b = call(&sv, "waves_from_source", json!({"count": 5}));
    assert_eq!(a["wavelengths"], b["wavelengths"]);
    // QE は長い側で下がるので、重みの重心は光源の中心 840 nm より短い
    let ws = weights(&a);
    let um: Vec<f64> = a["wavelengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["um"].as_f64().unwrap())
        .collect();
    let c = ws.iter().zip(&um).map(|(w, l)| w * l).sum::<f64>() / ws.iter().sum::<f64>();
    assert!(c < 0.838 && c > 0.82, "{c} {a}");
}

#[test]
fn waves_from_source_errors() {
    let sv = Session::new();
    // .zmx には光源が無い
    call(
        &sv,
        "load",
        json!({"file": path("tests/refs/A0/system.zmx"), "glass_dirs": [path("tests/glass")]}),
    );
    assert!(err(&sv, "waves_from_source", json!({})).contains("needs a project"));
    // スペクトルの無い光源
    let mut p = project(flat_sensor(), gauss());
    p["sources"][0].as_object_mut().unwrap().remove("spectrum");
    open(&sv, p);
    assert!(err(&sv, "waves_from_source", json!({})).contains("has no spectrum"));
    open(&sv, project(flat_sensor(), gauss()));
    assert!(err(&sv, "waves_from_source", json!({"count": 0})).contains("1 to 24"));
    assert!(err(&sv, "waves_from_source", json!({"beam": "x"})).contains("no beam x"));
    assert!(err(&sv, "waves_from_source", json!({"n": 3})).contains("unknown key n"));
}

/// 系の状態が波長を自分の値で持てば、返す操作はその状態の `set_state`（基本の波長は変えない）
#[test]
fn a_state_with_its_own_wavelengths_gets_set_state() {
    let sv = Session::new();
    let mut p = project(flat_sensor(), gauss());
    p["states"] =
        json!([{"name": "own", "system": {"wavelengths": [{"um": 0.55}]}}, {"name": "base"}]);
    call(
        &sv,
        "doc_set",
        json!({"project": p, "state": "own", "lens_catalogs": [path("examples/lenses/LBD")]}),
    );
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    assert_eq!(v["state"], "own", "{v}");
    assert_eq!(v["ops"][0]["op"], "set_state", "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let d = call(&sv, "doc_get", json!({}))["project"].clone();
    assert_eq!(d["states"][0]["system"]["wavelengths"], v["wavelengths"]);
    assert_eq!(d["wavelengths"], json!([{"um": 0.6328}]));
    let s = call(&sv, "system", json!({}));
    assert_eq!(s["wavelengths_um"].as_array().map(Vec::len), Some(3), "{s}");
    // 自分の値を持たない状態は基本の値
    call(
        &sv,
        "doc_set",
        json!({"project": d, "state": "base", "lens_catalogs": [path("examples/lenses/LBD")]}),
    );
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    assert_eq!(
        (&v["state"], &v["ops"][0]["op"]),
        (&Value::Null, &json!("set_project")),
        "{v}"
    );
}

/// ファイバーの光源の NA を物体側の NA に、縁が 1/e² のガウスのアポダイゼーションに。scale で開口を広げると G = scale²。
/// MFD の光源は主波長の λ/(π w₀)、カタログの SLD-840（MFD 5 µm）も同じ。状態が開口を持てば set_state
#[test]
fn aperture_from_a_fiber_source() {
    let sv = Session::new();
    let fib = |e: Value| json!({"id": "fib", "power_w": 0.01, "emission": {"fiber": e}});
    open(&sv, project(flat_sensor(), fib(json!({"na": 0.12}))));
    let rev = sv.rev();
    let v = call(&sv, "aperture_from_source", json!({}));
    assert_eq!(sv.rev(), rev);
    assert_eq!(
        (v["na"].as_f64(), v["gaussian"].as_f64()),
        (Some(0.12), Some(1.0)),
        "{v}"
    );
    let v2 = call(&sv, "aperture_from_source", json!({"scale": 1.5}));
    assert_eq!(v2["gaussian"].as_f64(), Some(2.25), "{v2}");
    assert!((v2["na"].as_f64().unwrap() - 0.18).abs() < 1e-12, "{v2}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let d = call(&sv, "doc_get", json!({}))["project"].clone();
    assert_eq!(d["aperture"], json!({"type": "na", "value": 0.12}));
    assert_eq!(d["apodization"], json!({"gaussian": 1.0}));
    // MFD: 主波長 0.6328 µm、w₀ 2.5 µm
    open(&sv, project(flat_sensor(), fib(json!({"mfd_um": 5.0}))));
    let v = call(&sv, "aperture_from_source", json!({}));
    let want = 0.6328 / (std::f64::consts::PI * 2.5);
    assert!(
        (v["na"].as_f64().unwrap() - want).abs() < 1e-6 * want,
        "{v}"
    );
    // カタログの SLD-840（MFD 5 µm）
    open(
        &sv,
        project(
            flat_sensor(),
            json!({"id": "fib", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.01}),
        ),
    );
    let c = call(&sv, "aperture_from_source", json!({}));
    assert_eq!(c["na"], v["na"]);
    // 状態が開口を持てば set_state
    let mut p = project(flat_sensor(), fib(json!({"na": 0.1})));
    p["states"] = json!([{"name": "s", "system": {"aperture": {"type": "na", "value": 0.05}}}]);
    call(
        &sv,
        "doc_set",
        json!({"project": p, "state": "s", "lens_catalogs": [path("examples/lenses/LBD")]}),
    );
    let v = call(&sv, "aperture_from_source", json!({}));
    assert_eq!(
        (&v["state"], &v["ops"][0]["op"]),
        (&json!("s"), &json!("set_state")),
        "{v}"
    );
    // ファイバーでない光源・無限遠の物体・scale 0 は誤り
    open(&sv, project(flat_sensor(), gauss()));
    assert!(err(&sv, "aperture_from_source", json!({})).contains("is not a fiber"));
    let mut p = project(flat_sensor(), fib(json!({"na": 0.1})));
    p.as_object_mut().unwrap().remove("object_distance");
    p["aperture"] = json!({"type": "epd", "value": 5});
    p["fields"] = json!({"type": "angle", "points": [[0, 0]]});
    open(&sv, p);
    assert!(err(&sv, "aperture_from_source", json!({})).contains("finite object"));
    assert!(err(&sv, "aperture_from_source", json!({"scale": 0})).contains("more than 0"));
}
