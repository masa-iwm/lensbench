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
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("primary wavelength 0.6328"),
        "{v}"
    );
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

/// 理想レンズ L → 空気 50 → カタログのカメラ（LB CAM-5M-GE: カバーガラス N-BK7 0.5 mm、フランジバック 17.526 mm）
fn camera_project() -> Value {
    let mut p = project(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}}),
        gauss(),
    );
    p["glass_catalogs"] = json!(["SCHOTT"]);
    p
}

fn open_glass(sv: &Session, p: Value) {
    call(
        sv,
        "doc_set",
        json!({"project": p, "lens_catalogs": [path("examples/lenses/LBD")],
               "glass_dirs": [path("tests/glass")]}),
    );
}

/// 最上位のブロックの並び（文書）
fn blocks(sv: &Session) -> Vec<Value> {
    call(sv, "doc_get", json!({}))["project"]["blocks"]
        .as_array()
        .unwrap()
        .clone()
}

/// カバーガラスはカメラのすぐ前に足し、マウントが無ければセンサの位置を変えないよう前の空気を縮める。マウントを
/// 与えると、マウントの最後の面からセンサまでがフランジバック（カバーガラスを含む）。2 回目は何も足さない
#[test]
fn fit_camera_adds_the_cover_glass_and_sets_the_flange_back() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let rev = sv.rev();
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(sv.rev(), rev);
    assert_eq!(v["cover_glass"], "cam_cover", "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let n = b.len();
    assert_eq!(b[n - 2]["id"], "cam_cover");
    assert_eq!(v["ops"][0]["op"], "replace_blocks");
    assert_eq!(
        b[n - 2]["source"]["surfaces"][0],
        json!({"t": 0.5, "medium": "N-BK7"})
    );
    assert_eq!(b[n - 3]["t"].as_f64(), Some(49.5));
    // フランジバック: 空気 + 0.5 = 17.526
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert!(
        v["notes"][0].as_str().unwrap().contains("already there"),
        "{v}"
    );
    assert_eq!(v["camera"], "cam");
    assert_eq!(v["flange"]["was_mm"].as_f64(), Some(50.0), "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let air = b[b.len() - 3]["t"].as_f64().unwrap();
    assert!((air + 0.5 - 17.526).abs() < 1e-12, "{air}");
    // 合っていれば変わらない
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert!(
        (v["flange"]["was_mm"].as_f64().unwrap() - 17.526).abs() < 1e-12,
        "{v}"
    );
    // 初めからフランジバックとカバーガラスを一度に
    open_glass(&sv, camera_project());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let air = b[b.len() - 3]["t"].as_f64().unwrap();
    assert!((air - 17.026).abs() < 1e-12, "{air}");
}

#[test]
fn fit_camera_errors() {
    let sv = Session::new();
    // カタログのカメラでない
    open_glass(&sv, project(flat_sensor(), gauss()));
    assert!(err(&sv, "fit_camera", json!({})).contains("not a catalog camera"));
    open_glass(&sv, camera_project());
    assert!(err(&sv, "fit_camera", json!({"mount": "cam"})).contains("is not a block before"));
    // 合っていれば操作は無い（カバーガラスを足さない・マウントを与えない）
    let mut p = camera_project();
    p["blocks"].as_array_mut().unwrap().last_mut().unwrap()["sensor"]["catalog"]["part"] =
        json!("CAM-2M-SPEC");
    open_glass(&sv, p);
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(v["ops"], json!([]), "{v}");
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("has no cover glass"),
        "{v}"
    );
    open_glass(&sv, camera_project());
    assert!(err(&sv, "fit_camera", json!({"mount": "X"})).contains("is not a block before"));
    assert!(err(&sv, "fit_camera", json!({"cover_glass": false})).contains("nothing to fit"));
}

/// 群をマウントにすると群の最後の面から。読み込んだ状態があっても基本の値で合わせ、注意を出す
#[test]
fn fit_camera_takes_a_group_mount_and_the_base_values() {
    let sv = Session::new();
    let mut p = camera_project();
    let b = p["blocks"].as_array_mut().unwrap();
    // [stop, air 5, L, air 50, cam] → [stop, air 5, 群 G（L・空気 2・L2）, air 48, cam]
    let lens = b[2].clone();
    let mut l2 = lens.clone();
    l2["id"] = json!("L2");
    l2["surfaces"] = json!([{"action": {"paraxial": {"f": 1e9}}}]);
    b[2] = json!({"type": "group", "id": "G", "blocks": [lens, {"type": "air", "t": 2}, l2]});
    b[3]["t"] = json!(48);
    p["states"] = json!([{"name": "s", "system": {"object_distance": 60}}]);
    call(
        &sv,
        "doc_set",
        json!({"project": p, "state": "s", "lens_catalogs": [path("examples/lenses/LBD")],
               "glass_dirs": [path("tests/glass")]}),
    );
    let v = call(
        &sv,
        "fit_camera",
        json!({"mount": "G", "cover_glass": false}),
    );
    assert_eq!(v["flange"]["was_mm"].as_f64(), Some(48.0), "{v}");
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("state s does not change"),
        "{v}"
    );
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    assert_eq!(b[3]["t"].as_f64(), Some(17.526), "{b:?}");
}

/// 状態がマウントの後の空気の厚さを変えるなら、基本と状態の両方の値でフランジバックに合わせる（直す前は基本の空気
/// だけを変え、状態の系では合わなかった）。マウントからカメラまでのほかの値を変える状態は誤り
#[test]
fn fit_camera_fits_the_state_air_too() {
    let sv = Session::new();
    let mut p = camera_project();
    p["blocks"][3]["id"] = json!("gap");
    p["states"] = json!([{"name": "s", "set": {"gap": {"t": 30}}}]);
    let open_s = |p: &Value| {
        call(
            &sv,
            "doc_set",
            json!({"project": p, "state": "s", "lens_catalogs": [path("examples/lenses/LBD")],
                   "glass_dirs": [path("tests/glass")]}),
        )
    };
    open_s(&p);
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert_eq!(v["flange"]["was_mm"].as_f64(), Some(50.0), "{v}");
    assert_eq!(
        v["ops"][1],
        json!({"op": "set_state", "state": "s", "block": "gap", "fields": {"t": 17.026}}),
        "{v}"
    );
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let d = call(&sv, "doc_get", json!({}))["project"].clone();
    assert_eq!(d["blocks"][3]["t"].as_f64(), Some(17.026), "{d}");
    // 状態の系（読み込んだまま）でも基本の系でも、マウントからセンサまでがフランジバック
    let v = call(
        &sv,
        "fit_camera",
        json!({"mount": "L", "cover_glass": false}),
    );
    assert_eq!(v["ops"], json!([]), "{v}");
    let sys = call(&sv, "system", json!({}));
    assert_eq!(sys["state"], "s", "{sys}");
    let len = |sv: &Session| -> f64 {
        let s = call(sv, "surface", json!({}));
        let f = s["surfaces"].as_array().unwrap();
        // L の面（2）から像面の前まで
        f[2..f.len() - 1]
            .iter()
            .map(|x| x["t"].as_f64().unwrap())
            .sum()
    };
    assert!((len(&sv) - 17.526).abs() < 1e-9, "{}", len(&sv));
    // マウントなし: 状態の空気もカバーガラスの厚さだけ縮める
    open_s(&p);
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(v["ops"][1]["fields"]["t"].as_f64(), Some(29.5), "{v}");
    // 空気の厚さのほかを変える状態は誤り
    p["states"][0]["set"] = json!({"L": {"decenter": [0.1, 0]}});
    open_s(&p);
    assert!(err(&sv, "fit_camera", json!({"mount": "L"})).contains("state s changes L"));
}
