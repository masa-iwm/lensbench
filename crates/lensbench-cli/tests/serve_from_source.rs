//! serve の `waves_from_source`・`aperture_from_source`:
//! `waves_from_source`: 光束の光源のスペクトル × 経路の終わりの検出器の QE から系の波長と重みを作り、
//! 当てる文書の操作を返す（系は変えない）。カタログの光源・カメラの参照は品の値と同じ結果。CLI の解析 `source-waves`
//! （Python の `System.source_waves` も同じ解析）は同じ波長と重みを返す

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

/// プロジェクト p を一時のフォルダに書いて CLI の `source-waves` を回す（--json の結果）
fn cli_source_waves(name: &str, p: &Value, extra: &[&str]) -> Value {
    let dir = std::env::temp_dir().join(format!("lensbench-source-waves-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{name}.json"));
    std::fs::write(&f, p.to_string()).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(ROOT)
        .args(["source-waves", f.to_str().unwrap(), "--json"])
        .args(["--lens-catalog", "examples/lenses/LBD"])
        .args(extra)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

/// GUI の「光源から」（serve の `waves_from_source`）と CLI の `source-waves` は同じ波長・重み・主波長。光束を選ぶと
/// その光束の光源と経路の終わりの検出器
#[test]
fn cli_source_waves_is_the_same_as_the_gui_button() {
    let mut p = project(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}, "mode": "8bit"}),
        json!({"id": "sld", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.01}),
    );
    let sv = Session::new();
    open(&sv, p.clone());
    for (params, flags) in [
        (json!({"count": 5}), vec!["--count", "5"]),
        (
            json!({"count": 3, "qe": false}),
            vec!["--count", "3", "--qe=false"],
        ),
    ] {
        let g = call(&sv, "waves_from_source", params);
        let c = cli_source_waves("catalog", &p, &flags);
        for k in ["wavelengths", "primary", "source", "detector", "notes"] {
            assert_eq!(g[k], c[k], "{k}: {g} {c}");
        }
    }
    // 光束 b2 の光源（ガウス）を選ぶ: --beam と、その光束を読み込んだとき（--state）は同じ
    p["sources"].as_array_mut().unwrap().push(gauss_as("g2"));
    p["beams"] = json!([{"name": "b1", "source": "sld"}, {"name": "b2", "source": "g2"}]);
    open(&sv, p.clone());
    let g = call(&sv, "waves_from_source", json!({"beam": "b2", "count": 3}));
    assert_eq!(g["source"], "g2");
    for flags in [["--beam", "b2"], ["--state", "b2"]] {
        let mut f = flags.to_vec();
        f.extend(["--count", "3"]);
        let c = cli_source_waves("beams", &p, &f);
        for k in ["wavelengths", "primary", "source", "detector", "notes"] {
            assert_eq!(g[k], c[k], "{k}: {g} {c}");
        }
        assert_eq!(c["beam"], "b2");
    }
}

/// カラーのカメラ: `--channel g` はセンサの参照で緑を選んだのと同じ波長と重み。色を選ばなければ組の画素の数で平均した
/// QE（緑とは違う）。色の無いセンサ・QE を使わないときの channel は誤り
#[test]
fn cli_source_waves_picks_a_color() {
    let cam = |ch: Option<&str>| {
        let mut r = json!({"catalog": {"vendor": "LB", "part": "CAM-5C-GE"}});
        if let Some(c) = ch {
            r["channel"] = json!(c);
        }
        let led = json!({"id": "led", "power_w": 0.01,
                         "spectrum": {"gaussian": {"center_um": 0.53, "fwhm_um": 0.08}}});
        project(r, led)
    };
    let g = cli_source_waves("color_g", &cam(Some("g")), &["--count", "3"]);
    let all = cli_source_waves("color_all", &cam(None), &["--count", "3", "--channel", "g"]);
    assert_eq!(g["wavelengths"], all["wavelengths"]);
    let mean = cli_source_waves("color_mean", &cam(None), &["--count", "3"]);
    assert_ne!(mean["wavelengths"], g["wavelengths"]);
    for (p, flags, want) in [
        (
            project(flat_sensor(), gauss()),
            vec!["--channel", "r"],
            "only for a color",
        ),
        (cam(None), vec!["--channel", "r", "--qe=false"], "needs qe"),
    ] {
        let dir =
            std::env::temp_dir().join(format!("lensbench-source-waves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bad.json");
        std::fs::write(&f, p.to_string()).unwrap();
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(ROOT)
            .args([
                "source-waves",
                f.to_str().unwrap(),
                "--lens-catalog",
                "examples/lenses/LBD",
            ])
            .args(&flags)
            .output()
            .unwrap();
        let e = String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success() && e.contains(want), "{e}");
    }
}

fn gauss_as(id: &str) -> Value {
    let mut g = gauss();
    g["id"] = json!(id);
    g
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

/// 返事の操作のうち、合わせた印（`fitted`）でない操作
fn edits(v: &Value) -> Vec<Value> {
    v["ops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["fields"].get("fitted").is_none())
        .cloned()
        .collect()
}

/// 最上位のブロックの並び（文書）
fn blocks(sv: &Session) -> Vec<Value> {
    call(sv, "doc_get", json!({}))["project"]["blocks"]
        .as_array()
        .unwrap()
        .clone()
}

/// カバーガラスはカメラのすぐ前に足し、マウントが無ければセンサの位置を変えないよう前の空気を縮める。マウントを
/// 与えると、マウントの最後の面からセンサまでの空気換算の長さ（カバーガラスは t/n）がフランジバック。2 回目は前の板を同じ板に置き換え、変えない
#[test]
fn fit_camera_adds_the_cover_glass_and_sets_the_flange_back() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let rev = sv.rev();
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(sv.rev(), rev);
    assert_eq!(v["window"], json!(["cam_cover"]), "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let n = b.len();
    assert_eq!(b[n - 2]["id"], "cam_cover");
    assert_eq!(v["ops"][0]["op"], "replace_blocks");
    assert_eq!(
        b[n - 2]["source"]["surfaces"][0],
        json!({"t": 0.5, "medium": "N-BK7", "coating": "I.s=1,p=1"})
    );
    let nb = bk7(&sv);
    assert_eq!(b[n - 3]["t"].as_f64(), Some(49.5));
    // フランジバック: 空気 + 0.5 / n = 17.526（機械の長さは 0.5 (1 − 1/n) だけ長い）
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    // 前に足したカバーガラスは同じ品の板に置き換わる（変わらない）
    assert_eq!(v["window"], json!(["cam_cover"]), "{v}");
    assert_eq!(v["camera"], "cam");
    // 前の長さも空気換算（空気 49.5 + 0.5 / n）
    let was = v["flange"]["was_mm"].as_f64().unwrap();
    assert!((was - (49.5 + 0.5 / nb)).abs() < 1e-9, "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let air = b[b.len() - 3]["t"].as_f64().unwrap();
    assert!((air + 0.5 / nb - 17.526).abs() < 1e-9, "{air}");
    let shift = v["flange"]["plates_shift_mm"].as_f64().unwrap();
    assert!((shift - 0.5 * (1.0 - 1.0 / nb)).abs() < 1e-9, "{v}");
    assert_eq!(v["flange"]["standard"], false);
    // 合っていれば変わらない
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert!(
        (v["flange"]["was_mm"].as_f64().unwrap() - 17.526).abs() < 1e-9,
        "{v}"
    );
    assert_eq!(edits(&v), Vec::<Value>::new(), "{v}");
    // 初めからフランジバックとカバーガラスを一度に
    open_glass(&sv, camera_project());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let air = b[b.len() - 3]["t"].as_f64().unwrap();
    assert!((air - (17.526 - 0.5 / nb)).abs() < 1e-9, "{air}");
}

/// 足した板とカメラの間に名前の無い空気があっても、合わせ直せる。GUI は、保存した文書を開くときに要素の間へ厚さ 0 の空気を
/// 入れる（直す前は「板の名前がほかで使われている」と断った）
#[test]
fn fit_camera_refits_with_an_air_between_the_plate_and_the_camera() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    for t in [0.0, 0.25] {
        let mut p = call(&sv, "doc_get", json!({}))["project"].clone();
        let list = p["blocks"].as_array_mut().unwrap();
        let end = list.len() - 1;
        if list[end - 1]["type"] == "air" {
            list.remove(end - 1);
        }
        let end = list.len() - 1;
        list.insert(end, json!({"type": "air", "t": t}));
        let sv = Session::new();
        open_glass(&sv, p);
        let ok = call(&sv, "fit_check", json!({}))["checks"][0]["ok"].clone();
        assert_eq!(ok, json!(t == 0.0));
        let v = call(&sv, "fit_camera", json!({"mount": "L"}));
        assert_eq!(v["window"], json!(["cam_cover"]), "{v}");
        assert_eq!(edits(&v).is_empty(), t == 0.0, "{v}");
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        let b = blocks(&sv);
        let air = |b: &Value| b["t"].as_f64().unwrap();
        // 板の後ろの空気は残り、マウントの後の空気でフランジバックに合う
        assert!((air(&b[b.len() - 2]) - t).abs() < 1e-12);
        let front = air(&b[b.len() - 4]);
        assert!(
            (front + 0.5 / bk7(&sv) + t - 17.526).abs() < 1e-9,
            "{front}"
        );
        let v = call(&sv, "fit_check", json!({}));
        assert_eq!(v["checks"][0]["ok"], true, "{v}");
    }
}

/// 板を足さずに合わせ直すと、前に足した板を外す（直す前は残って、何も言わなかった）。マウントが無ければ、外した分だけ前の
/// 空気が延び、センサの位置は変わらない。合わせた物が残らないので、印も消える
#[test]
fn fit_camera_without_the_plates_takes_them_off() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let none = blocks(&sv);
    for mount in [json!({}), json!({"mount": "L"})] {
        let v = call(&sv, "fit_camera", json!({}));
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        assert!(blocks(&sv).iter().any(|b| b["id"] == "cam_cover"));
        let mut p = mount.clone();
        p["window"] = json!(false);
        let v = call(&sv, "fit_camera", p);
        assert_eq!(v["window"], json!([]), "{v}");
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        let mut want = none.clone();
        let n = want.len();
        let checks = call(&sv, "fit_check", json!({}))["checks"].clone();
        if mount == json!({}) {
            assert_eq!(checks, json!([]));
        } else {
            want[n - 2]["t"] = json!(17.526);
            assert_eq!(checks[0]["ok"], true, "{checks}");
        }
        assert_eq!(blocks(&sv), want, "{mount}");
    }
}

/// BS の口の先のカメラにも合わせる（経路の光が終わる口の並びの中で、板を足し、マウントの後の空気を変える）
#[test]
fn fit_camera_works_at_the_end_of_a_splitter_port() {
    let sv = Session::new();
    let mut p = camera_project();
    let list = p["blocks"].as_array().unwrap().clone();
    let at = list.iter().position(|b| b["id"] == "L").unwrap();
    let (head, tail) = list.split_at(at);
    let mut arm = vec![json!({"type": "air", "t": 5})];
    arm.extend_from_slice(tail);
    let mut top = head.to_vec();
    top.push(
        json!({"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7",
        "ports": {"b": [{"type": "air", "t": 20}], "c": arm}}),
    );
    p["blocks"] = json!(top);
    p["path"] = json!("R");
    open_glass(&sv, p.clone());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert_eq!(v["window"], json!(["cam_cover"]), "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let nb = bk7(&sv);
    let b = blocks(&sv);
    let ports = &b.last().unwrap()["ports"];
    let arm = ports["c"].as_array().unwrap();
    assert_eq!(arm[arm.len() - 2]["id"], "cam_cover", "{ports}");
    let air = arm[arm.len() - 3]["t"].as_f64().unwrap();
    assert!((air + 0.5 / nb - 17.526).abs() < 1e-9, "{air}");
    assert_eq!(ports["b"], json!([{"type": "air", "t": 20.0}]));
    // カメラの無い口で終わる経路では誤り
    p["path"] = json!("T");
    open_glass(&sv, p);
    let e = sv.call("fit_camera", &json!({}), None).unwrap_err();
    assert!(e.message.contains("no camera at the end"), "{}", e.message);
}

/// 主波長での N-BK7 の屈折率（足したカバーガラスの面の後の媒質）
fn bk7(sv: &Session) -> f64 {
    let s = call(sv, "surface", json!({}));
    let f = s["surfaces"].as_array().unwrap();
    f.iter()
        .find(|x| x["material"] == "N-BK7")
        .and_then(|x| x["n"][0].as_f64())
        .unwrap_or_else(|| panic!("{s}"))
}

/// フランジバックは空気換算: 空気中で 17.526 mm 後ろに結ぶレンズは、IRCF（1 mm）とカバーガラス（0.5 mm）を挟んでも
/// 合わせた後の近軸の像がセンサの面に来る（直す前は幾何の長さで合わせ、センサが Σ t(1 − 1/n) だけ前にずれていた）
#[test]
fn fit_camera_puts_the_paraxial_image_on_the_sensor_through_the_plates() {
    let sv = Session::new();
    let mut p = project(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5C-GE"}, "channel": "g"}),
        gauss(),
    );
    p["glass_catalogs"] = json!(["SCHOTT"]);
    // 物体からレンズまで 55 mm（物体 50 mm + 絞りの後の空気 5 mm）、空気中の像の距離 17.526 mm
    p["blocks"][2]["surfaces"][0]["action"]["paraxial"]["f"] = json!(55.0 * 17.526 / 72.526);
    open_glass(&sv, p);
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert_eq!(v["window"], json!(["cam_ircf", "cam_cover"]), "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let n = b.len();
    // 品の順・間隔（IRCF の後ろ 2.5 mm、カバーガラスの後ろ 0.4 mm）
    assert_eq!(b[n - 5]["id"], "cam_ircf");
    assert_eq!(b[n - 4]["t"].as_f64(), Some(2.5));
    assert_eq!(b[n - 2]["t"].as_f64(), Some(0.4));
    // 軸に近い光線は像面（センサ）で軸に戻る
    let (_, arr) = sv
        .call_arrays(
            "trace",
            &json!({"px": [0.0, 0.0], "py": [0.001, -0.001], "field": 1, "wave": 1}),
            None,
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
    let y = &arr.iter().find(|(k, _)| k == "y").unwrap().1;
    // 直す前の合わせ方のずれ（約 0.55 mm）なら、この光線で 1e-4 mm ほどの高さになる
    assert!(y.iter().all(|y| y.abs() < 1e-8), "{y:?}");
    let shift = v["flange"]["plates_shift_mm"].as_f64().unwrap();
    assert!(shift > 0.5 && shift < 0.6, "{v}");
}

/// 足した板は光量を減らさない（板の透過は品の QE・IRCF の透過率で数える）。直す前は膜の無い板の面の反射で、
/// IRCF とカバーガラスの 2 枚で像面のパワーが約 16 % 少なかった（QE と二重に数えていた）
#[test]
fn fit_camera_plates_do_not_lose_power_twice() {
    let sv = Session::new();
    let mut p = project(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5C-GE"}, "channel": "g"}),
        gauss(),
    );
    p["glass_catalogs"] = json!(["SCHOTT"]);
    open_glass(&sv, p);
    let image_w = |sv: &Session| -> f64 {
        let r = call(sv, "analyze", json!({"cmd": "power-budget"}));
        let rows = r["beams"][0]["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        rows.iter()
            .find(|x| x["at"] == "image")
            .and_then(|x| x["power_w"].as_f64())
            .unwrap_or_else(|| panic!("{r}"))
    };
    let before = image_w(&sv);
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(v["window"], json!(["cam_ircf", "cam_cover"]), "{v}");
    let after = image_w(&sv);
    assert!((after - before).abs() <= 1e-12 * before, "{before} {after}");
}

/// 品の板に膜があればその膜で足す（ゴーストに板の反射が出る。損失は系でも数え、注意を出す）。見本の CAM-5M-U3 の
/// カバーガラスは I.99（面ごとに 99 % 通る）
#[test]
fn fit_camera_takes_the_plate_coating_of_the_item() {
    let sv = Session::new();
    let mut p = camera_project();
    p["blocks"][4]["sensor"]["catalog"]["part"] = json!("CAM-5M-U3");
    open_glass(&sv, p);
    let image_w = |sv: &Session| -> f64 {
        let r = call(sv, "analyze", json!({"cmd": "power-budget"}));
        r["beams"][0]["rows"]
            .as_array()
            .and_then(|rows| rows.iter().find(|x| x["at"] == "image"))
            .and_then(|x| x["power_w"].as_f64())
            .unwrap_or_else(|| panic!("{r}"))
    };
    let before = image_w(&sv);
    let v = call(&sv, "fit_camera", json!({}));
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("coatings (I.99, I.99)"),
        "{v}"
    );
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let s = &b[b.len() - 2]["source"]["surfaces"];
    assert_eq!(
        (&s[0]["coating"], &s[1]["coating"]),
        (&json!("I.99"), &json!("I.99"))
    );
    let after = image_w(&sv);
    assert!(
        (after / before - 0.99 * 0.99).abs() < 1e-9,
        "{before} {after}"
    );
}

/// 品にフランジバックが無ければマウントの規格の値（C は 17.526 mm）で合わせ、注意を出す
#[test]
fn fit_camera_takes_the_standard_flange_back_of_the_mount() {
    let sv = Session::new();
    let mut p = camera_project();
    p["blocks"][4]["sensor"]["catalog"]["part"] = json!("CAM-5M-U3");
    open_glass(&sv, p);
    let v = call(&sv, "fit_camera", json!({"mount": "L", "window": false}));
    assert_eq!(v["flange"]["standard"], true, "{v}");
    assert_eq!(v["flange"]["air_mm"].as_f64(), Some(17.526), "{v}");
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("standard value of the C mount"),
        "{v}"
    );
}

/// 足した板の厚さが特許からの推定・板があるか分からない品は、合わせた後の解析の結果にも注意が出る
#[test]
fn estimated_or_unknown_plates_are_noted_in_the_results() {
    let sv = Session::new();
    for (part, plates, want) in [
        (
            "CAM-24X-ILC",
            json!(["cam_cover"]),
            "camera LB CAM-24X-ILC: the cover plate's thickness 2.8 mm is an estimate from lens patents (2.7 to 2.9 mm), not the maker's value",
        ),
        (
            "CAM-2C-NOQE",
            json!([]),
            "camera LB CAM-2C-NOQE: it is unknown whether there are plates in front of the sensor (none are added)",
        ),
    ] {
        let mut p = camera_project();
        p["blocks"].as_array_mut().unwrap().last_mut().unwrap()["sensor"]["catalog"]["part"] =
            json!(part);
        open_glass(&sv, p);
        let v = call(&sv, "fit_camera", json!({"mount": "L"}));
        assert_eq!(v["window"], plates, "{v}");
        assert!(
            v["notes"].as_array().unwrap().iter().any(|n| n == want),
            "{v}"
        );
        assert_eq!(check_notes(&sv), Vec::<String>::new());
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        assert_eq!(check_notes(&sv), [want]);
        let r = call(&sv, "analyze", json!({"cmd": "cardinal"}));
        assert!(
            r["warnings"].as_array().unwrap().iter().any(|n| n == want),
            "{r}"
        );
    }
    // フランジバックだけ合わせたときは、板の注意は出さない（推定の品・分からない品とも）
    for (part, flange) in [("CAM-24X-ILC", 17.7), ("CAM-2C-NOQE", 17.526)] {
        let mut p = camera_project();
        p["blocks"].as_array_mut().unwrap().last_mut().unwrap()["sensor"]["catalog"]["part"] =
            json!(part);
        open_glass(&sv, p);
        let v = call(&sv, "fit_camera", json!({"mount": "L", "window": false}));
        assert_eq!(v["flange"]["flange_back_mm"], flange, "{v}");
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        assert_eq!(check_notes(&sv), Vec::<String>::new(), "{part}");
    }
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
    assert_eq!(edits(&v), Vec::<Value>::new(), "{v}");
    assert!(
        v["notes"][0]
            .as_str()
            .unwrap()
            .contains("has no window plates"),
        "{v}"
    );
    open_glass(&sv, camera_project());
    assert!(err(&sv, "fit_camera", json!({"mount": "X"})).contains("is not a block before"));
    assert!(err(&sv, "fit_camera", json!({"window": false})).contains("nothing to fit"));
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
    let v = call(&sv, "fit_camera", json!({"mount": "G", "window": false}));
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

/// 状態が値を変えている板を外すと、状態の値も一緒に外して知らせる（直す前は「state: no block cam_cover」で断った）。
/// 状態を読み込んでいてもいなくても、マウントがあってもなくても組める。状態で板の厚さが違えば、その分も合わせる
#[test]
fn fit_camera_takes_off_plates_a_state_changes() {
    let sv = Session::new();
    let open_s = |p: &Value, state: Value| {
        call(
            &sv,
            "doc_set",
            json!({"project": p, "state": state, "lens_catalogs": [path("examples/lenses/LBD")],
                   "glass_dirs": [path("tests/glass")]}),
        )
    };
    let mut p = camera_project();
    p["blocks"][3]["id"] = json!("gap");
    open_s(&p, Value::Null);
    let v = call(&sv, "fit_camera", json!({}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let with_plate = call(&sv, "doc_get", json!({}))["project"].clone();
    let source = |t: f64| {
        json!({"surfaces": [
        {"t": t, "medium": "N-BK7"}, {}]})
    };
    // 状態の値、状態 s でのカメラまでの長さの、基本との差（マウントなし。外す前の状態のセンサの位置を保てば差は同じ）
    let same = json!({"cam_cover": {"decenter": [0.1, 0]}});
    let thick = json!({"cam_cover": {"source": source(1.5)}});
    let thick_gap = json!({"cam_cover": {"source": source(1.5)}, "gap": {"t": 40}});
    for (set, moves) in [(&same, false), (&thick, true), (&thick_gap, true)] {
        for state in [Value::Null, json!("s")] {
            for mount in [Value::Null, json!("L")] {
                let what = format!("{set} {state} {mount}");
                let mut p = with_plate.clone();
                p["states"] = json!([{"name": "s", "set": set}]);
                open_s(&p, state.clone());
                let v = call(&sv, "fit_camera", json!({"mount": mount, "window": false}));
                let notes = v["notes"].to_string();
                assert!(
                    notes.contains("state s: its values for cam_cover are removed"),
                    "{what}: {v}"
                );
                call(&sv, "doc_edit", json!({"ops": v["ops"]}));
                let d = call(&sv, "doc_get", json!({}))["project"].clone();
                let b = d["blocks"].as_array().unwrap();
                assert!(b.iter().all(|b| b["id"] != "cam_cover"), "{what}: {d}");
                let own = &d["states"][0]["set"];
                assert!(own.get("cam_cover").is_none(), "{what}: {d}");
                let base = if mount.is_null() { 50.0 } else { 17.526 };
                assert_eq!(b[3]["t"].as_f64(), Some(base), "{what}");
                // 状態の空気は、読み込んだ状態だけ合わせる（板の厚さは状態の 1.5 mm）
                let fitted = !state.is_null();
                if let Some(g) = set.get("gap") {
                    let want = match (fitted, mount.is_null()) {
                        (true, true) => 41.5,
                        (true, false) => 17.526,
                        _ => g["t"].as_f64().unwrap(),
                    };
                    let t = own["gap"]["t"].as_f64().unwrap();
                    assert!((t - want).abs() < 1e-9, "{what}: {t}");
                }
                // 状態のセンサが動くときは知らせる
                let kept = fitted && set.get("gap").is_some();
                assert_eq!(
                    notes.contains("the sensor moves by -1.0000 mm in that state"),
                    moves && mount.is_null() && !kept,
                    "{what}: {notes}"
                );
                // 状態の系が組める
                open_s(&d, json!("s"));
                call(&sv, "system", json!({}));
            }
        }
    }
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
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let nb = bk7(&sv);
    let want = 17.526 - 0.5 / nb;
    let t = v["ops"][1]["fields"]["t"].as_f64().unwrap();
    assert!((t - want).abs() < 1e-9, "{v}");
    assert_eq!(v["ops"][1]["block"], "gap");
    let d = call(&sv, "doc_get", json!({}))["project"].clone();
    assert!(
        (d["blocks"][3]["t"].as_f64().unwrap() - want).abs() < 1e-9,
        "{d}"
    );
    // 状態の系（読み込んだまま）でも基本の系でも、マウントからセンサまでの空気換算の長さがフランジバック
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert_eq!(edits(&v), Vec::<Value>::new(), "{v}");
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
    // 機械の長さはカバーガラスの分 0.5 (1 − 1/n) だけフランジバックより長い
    let mech = 17.526 + 0.5 * (1.0 - 1.0 / nb);
    assert!((len(&sv) - mech).abs() < 1e-9, "{}", len(&sv));
    // マウントなし: 状態の空気もカバーガラスの厚さだけ縮める
    open_s(&p);
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(v["ops"][1]["fields"]["t"].as_f64(), Some(29.5), "{v}");
    // 空気の厚さのほかを変える状態は誤り（マウントからカメラまでの間のブロックで）
    p["states"][0]["set"] = json!({"cam": {"sensor": {"pixel_um": 5}}});
    open_s(&p);
    assert!(err(&sv, "fit_camera", json!({"mount": "L"})).contains("state s changes cam"));
    // マウントのブロック自身に値を当てる状態は誤り（群の shift は像面までの長さを変える）
    p["states"][0]["set"] = json!({"L": {"decenter": [0.1, 0]}});
    open_s(&p);
    assert!(err(&sv, "fit_camera", json!({"mount": "L"})).contains("state s changes L"));
    // 群の中の面のある要素の値は、マウントの最後の面から像面までの長さに依らないので断らない
    let mut g = p.clone();
    g["blocks"][2] = json!({"type": "group", "id": "G", "blocks": [
        {"type": "air", "t": 1}, g["blocks"][2].clone()]});
    g["states"][0]["set"] = json!({"L": {"decenter": [0.1, 0]}});
    open_s(&g);
    let v = call(&sv, "fit_camera", json!({"mount": "G"}));
    assert!(v["flange"]["air_mm"].as_f64().is_some(), "{v}");
    // 群の終わりの空気は像面までの長さに入るので、それを変える状態は誤り
    let mut g = p.clone();
    g["blocks"][2] = json!({"type": "group", "id": "G", "blocks": [
        g["blocks"][2].clone(), {"type": "air", "id": "ga", "t": 2}]});
    g["states"][0]["set"] = json!({"ga": {"t": 3}});
    open_s(&g);
    assert!(err(&sv, "fit_camera", json!({"mount": "G"})).contains("state s changes ga"));
    // マウントの群自身の shift も誤り
    g["states"][0]["set"] = json!({"G": {"shift": -0.4}});
    open_s(&g);
    assert!(err(&sv, "fit_camera", json!({"mount": "G"})).contains("state s changes G"));
    // 群の終わりの入れ子の群の shift は、後の間隔から引く分が群の最後の面の厚さに入り像面までの長さを変えるので誤り
    // （直す前は群の中とみて断らず、状態の系では長さが合わなかった）
    let mut g = p.clone();
    g["blocks"][2] = json!({"type": "group", "id": "G", "blocks": [
        {"type": "air", "t": 1},
        {"type": "group", "id": "H", "blocks": [g["blocks"][2].clone()]}]});
    g["states"][0]["set"] = json!({"H": {"shift": -0.4}});
    open_s(&g);
    assert!(err(&sv, "fit_camera", json!({"mount": "G"})).contains("state s changes H"));
    // 入れ子の群の後ろに群の終わりの空気が続く形、入れ子が 2 段の形でも誤り
    let lens = p["blocks"][2].clone();
    for gb in [
        json!([{"type": "group", "id": "H", "blocks": [lens.clone()]}, {"type": "air", "t": 1}]),
        json!([{"type": "group", "id": "K", "blocks": [
            {"type": "group", "id": "H", "blocks": [lens.clone()]}]}]),
    ] {
        let mut g = p.clone();
        g["blocks"][2] = json!({"type": "group", "id": "G", "blocks": gb});
        g["states"][0]["set"] = json!({"H": {"shift": -0.4}});
        open_s(&g);
        assert!(err(&sv, "fit_camera", json!({"mount": "G"})).contains("state s changes H"));
    }
    // 群の終わりの入れ子の群が空気だけなら、その前の入れ子の群の終わりの空気も像面までの長さに入るので誤り
    // （直す前は空気だけの群で見るのをやめ、断らなかった）
    let mut g = p.clone();
    g["blocks"][2] = json!({"type": "group", "id": "G", "blocks": [
        {"type": "group", "id": "K", "blocks": [lens.clone(), {"type": "air", "id": "ka", "t": 1}]},
        {"type": "group", "blocks": [{"type": "air", "t": 1}]}]});
    g["states"][0]["set"] = json!({"ka": {"t": 2}});
    open_s(&g);
    assert!(err(&sv, "fit_camera", json!({"mount": "G"})).contains("state s changes ka"));
    // 入れ子の群の中の要素は、群の中と同じく断らない
    g["states"][0]["set"] = json!({"L": {"decenter": [0.1, 0]}});
    open_s(&g);
    let v = call(&sv, "fit_camera", json!({"mount": "G"}));
    assert!(v["flange"]["air_mm"].as_f64().is_some(), "{v}");
}

/// 読み込んでいないほかの状態がマウントの後の空気の `t` を持つなら、notes に出す（読み込んだ状態は出さない）
#[test]
fn fit_camera_notes_the_other_states_with_the_same_air() {
    let sv = Session::new();
    let mut p = camera_project();
    p["blocks"][3]["id"] = json!("gap");
    p["states"] = json!([
        {"name": "s", "set": {"gap": {"t": 30}}},
        {"name": "other", "set": {"gap": {"t": 40}}}
    ]);
    call(
        &sv,
        "doc_set",
        json!({"project": p, "state": "s", "lens_catalogs": [path("examples/lenses/LBD")],
               "glass_dirs": [path("tests/glass")]}),
    );
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    let notes: Vec<&str> = v["notes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("state other also sets the air gap")),
        "{v}"
    );
    assert!(!notes.iter().any(|n| n.contains("state s also")), "{v}");
}

/// 文書の合わせた印（`fitted`）の値
fn fitted(sv: &Session) -> Value {
    call(sv, "doc_get", json!({}))["project"]["fitted"].clone()
}

/// fit_check の注意
fn check_notes(sv: &Session) -> Vec<String> {
    let v = call(sv, "fit_check", json!({}));
    v["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_string())
        .collect()
}

/// 文書の検出器のセンサの品を part に替える（ほかは同じ）
fn swap_camera(sv: &Session, part: &str) {
    let mut b = blocks(sv);
    let n = b.len();
    b[n - 1]["sensor"]["catalog"]["part"] = json!(part);
    call(
        sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
}

/// 合わせていない系・カタログでない系では注意が出ない。合わせると印が残り、合っていれば注意は無い
#[test]
fn fit_check_is_quiet_without_fits() {
    let sv = Session::new();
    open(&sv, project(flat_sensor(), gauss()));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    open_glass(&sv, camera_project());
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(
        fitted(&sv),
        json!([{"fit": "camera", "mount": "L", "window": true}])
    );
    assert_eq!(check_notes(&sv), Vec::<String>::new());
}

/// 波長と重み: 検出器のカメラの品を替える（QE の形が変わる）と合っていない、合わせ直すと消える
#[test]
fn fit_check_finds_the_waves_off_after_the_camera_changes() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(
        fitted(&sv),
        json!([{"fit": "waves", "count": 3, "qe": true}])
    );
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    // QE が表の CAM-5M-GE から、平らな QE の CAM-2M-SPEC へ
    swap_camera(&sv, "CAM-2M-SPEC");
    let n = check_notes(&sv);
    assert!(
        n.len() == 1 && n[0].contains("wavelengths and weights no longer match"),
        "{n:?}"
    );
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    // 印は種類と光束ごとに 1 つ
    assert_eq!(fitted(&sv).as_array().map(Vec::len), Some(1));
}

/// 解析の結果の注意（`warnings`）
fn analysis_warnings(v: &Value) -> Vec<String> {
    v["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| n.as_str().unwrap().to_string())
        .collect()
}

/// 合っていない注意は解析の結果の `warnings` にも同じ文で出る（serve の analyze と CLI の `--json`）。合っていれば出ない
#[test]
fn analyses_warn_when_the_fit_is_off() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let v = call(&sv, "waves_from_source", json!({"count": 3}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let a = call(&sv, "analyze", json!({"cmd": "cardinal"}));
    assert_eq!(analysis_warnings(&a), Vec::<String>::new(), "{a}");
    swap_camera(&sv, "CAM-2M-SPEC");
    let want = check_notes(&sv);
    assert_eq!(want.len(), 1, "{want:?}");
    for p in [
        json!({"cmd": "cardinal"}),
        json!({"cmd": "spot", "figure": true}),
    ] {
        let a = call(&sv, "analyze", p);
        assert_eq!(analysis_warnings(&a)[..1], want[..], "{a}");
    }
    // CLI: 同じ文書をファイルにして解析する
    let doc = call(&sv, "doc_get", json!({}))["project"].clone();
    let f = std::env::temp_dir().join(format!("lb_fit_warn_{}.json", std::process::id()));
    std::fs::write(&f, doc.to_string()).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .args(["cardinal", f.to_str().unwrap(), "--json"])
        .args(["--lens-catalog", &path("examples/lenses/LBD")])
        .args(["--glass-dir", &path("tests/glass")])
        .env("LENSBENCH_LANG", "en")
        .output()
        .unwrap();
    std::fs::remove_file(&f).ok();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(analysis_warnings(&v), want, "{v}");
}

/// 開口: 光源のファイバーの NA を替えると合っていない、合わせ直すと消える
#[test]
fn fit_check_finds_the_aperture_off_after_the_source_changes() {
    let sv = Session::new();
    let fib = |na: f64| json!({"id": "fib", "power_w": 0.01, "emission": {"fiber": {"na": na}}});
    open(&sv, project(flat_sensor(), fib(0.12)));
    let v = call(&sv, "aperture_from_source", json!({"scale": 1.5}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "set_project", "fields": {"sources": [fib(0.1)]}}]}),
    );
    let n = check_notes(&sv);
    assert!(
        n.len() == 1 && n[0].contains("NA and apodization no longer match"),
        "{n:?}"
    );
    let v = call(&sv, "aperture_from_source", json!({"scale": 1.5}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
}

/// 板とフランジバック: カメラの品を替える（板が IRCF＋カバーガラスになる）と合っていない、合わせ直すと板が今の品の
/// 板に置き換わって消える。フランジバックだけずれた（手で空気を変えた）ときも出る。マウントの id を変えても印が付いて行き、
/// マウントを消すと印を外す。カタログのカメラでなくなると合わせ直せないと出る
#[test]
fn fit_check_finds_the_camera_off_after_the_item_changes() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    swap_camera(&sv, "CAM-5C-GE");
    let mut b = blocks(&sv);
    let n = b.len();
    b[n - 1]["sensor"]["channel"] = json!("g");
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    let n = check_notes(&sv);
    assert!(
        n.len() == 1 && n[0].contains("no longer matches the camera"),
        "{n:?}"
    );
    let v = call(&sv, "fit_camera", json!({"mount": "L"}));
    assert_eq!(v["window"], json!(["cam_ircf", "cam_cover"]), "{v}");
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    let ids: Vec<&Value> = b.iter().map(|x| &x["id"]).collect();
    assert_eq!(
        ids[ids.len() - 5..],
        [
            &json!("cam_ircf"),
            &json!("cam_ircf_air"),
            &json!("cam_cover"),
            &json!("cam_cover_air"),
            &json!("cam")
        ]
    );
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    // フランジバックの空気を 0.01 mm 変える → 合っていない（許す差は 1 µm）
    let mut b = blocks(&sv);
    let n = b.len();
    let t = b[n - 6]["t"].as_f64().unwrap();
    b[n - 6]["t"] = json!(t + 0.01);
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    assert_eq!(check_notes(&sv).len(), 1);
    // 合わせ直して、マウントの id を変える → 印が付いて行き、合ったまま
    let ops = call(&sv, "fit_camera", json!({"mount": "L"}))["ops"].clone();
    call(&sv, "doc_edit", json!({ "ops": ops }));
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "rename_block", "block": "L", "to": "L9"}]}),
    );
    assert_eq!(fitted(&sv)[0]["mount"], "L9");
    assert_eq!(check_notes(&sv), Vec::<String>::new());
    // カタログのカメラでなくすと合わせ直せない
    let mut b = blocks(&sv);
    let n = b.len();
    b[n - 1]["sensor"] = json!({"pixel_um": 5, "pixels": [101, 101], "qe": 0.5});
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    let n = check_notes(&sv);
    assert!(
        n.len() == 1 && n[0].contains("can't be fitted now"),
        "{n:?}"
    );
    // マウントを消すと印を外す
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "remove_block", "block": "L9"}]}),
    );
    assert_eq!(fitted(&sv), Value::Null);
}

/// マウントなしで合わせ直すと、前の板を取って今の品の板を入れ、センサの位置は変えない
#[test]
fn fit_camera_again_without_a_mount_keeps_the_sensor() {
    let sv = Session::new();
    open_glass(&sv, camera_project());
    let v = call(&sv, "fit_camera", json!({}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    // 展開した系で、像面の前の空気からセンサまで（物体と絞りの後の空気の後）
    let total = |sv: &Session| -> f64 { surface_ts(sv)[2..].iter().sum() };
    assert!((total(&sv) - 50.0).abs() < 1e-9);
    swap_camera(&sv, "CAM-5C-GE");
    let mut b = blocks(&sv);
    let n = b.len();
    b[n - 1]["sensor"]["channel"] = json!("g");
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    let v = call(&sv, "fit_camera", json!({}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let b = blocks(&sv);
    // 空気 50 − (1 + 2.5 + 0.5 + 0.4)
    assert_eq!(b[3]["t"].as_f64(), Some(45.6), "{b:?}");
    assert!((total(&sv) - 50.0).abs() < 1e-9);
}

/// 展開した系の面の厚さ（物体の面から像面の前の面まで）
fn surface_ts(sv: &Session) -> Vec<f64> {
    let s = call(sv, "surface", json!({}));
    let f = s["surfaces"].as_array().unwrap_or_else(|| panic!("{s}"));
    f[..f.len() - 1]
        .iter()
        .map(|x| x["t"].as_f64().unwrap_or_else(|| panic!("{x}")))
        .collect()
}

/// マウントなしで合わせても、展開した系でセンサ（像面）の位置は変わらず、板は品の順と間隔（板の後ろの空気
/// `air_after_mm`）で入る。直す前は板の後ろの空気を玉の最後の面の厚さに書き、系に入らなかったので、センサが
/// Σ air_after_mm（CAM-5C-GE で 2.9 mm）だけ前へ動き、板がセンサに接していた
#[test]
fn fit_camera_without_a_mount_keeps_the_sensor_in_the_unfolded_system() {
    let sv = Session::new();
    let mut p = project(
        json!({"catalog": {"vendor": "LB", "part": "CAM-5C-GE"}, "channel": "g"}),
        gauss(),
    );
    p["glass_catalogs"] = json!(["SCHOTT"]);
    open_glass(&sv, p);
    let before = surface_ts(&sv);
    let z = |t: &[f64]| t[1..].iter().sum::<f64>();
    let v = call(&sv, "fit_camera", json!({}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let after = surface_ts(&sv);
    assert!(
        (z(&after) - z(&before)).abs() < 1e-9,
        "{before:?} {after:?}"
    );
    // IRCF 1 mm・空気 2.5 mm・カバーガラス 0.5 mm・空気 0.4 mm・像面
    let n = after.len();
    assert_eq!(after[n - 4..], [1.0, 2.5, 0.5, 0.4], "{after:?}");
    // 板の間の空気は品の air_after_mm の空気のブロック
    let b = blocks(&sv);
    let ids: Vec<&Value> = b.iter().map(|x| &x["id"]).collect();
    assert_eq!(
        ids[ids.len() - 5..],
        [
            &json!("cam_ircf"),
            &json!("cam_ircf_air"),
            &json!("cam_cover"),
            &json!("cam_cover_air"),
            &json!("cam")
        ]
    );
    assert_eq!(b[b.len() - 4]["t"].as_f64(), Some(2.5));
    assert_eq!(b[b.len() - 2]["t"].as_f64(), Some(0.4));
    // 合わせ直しても変わらない
    let v = call(&sv, "fit_camera", json!({}));
    assert_eq!(edits(&v), Vec::<Value>::new(), "{v}");
    // 板の後ろに空気の無い品（CAM-5M-GE、カバーガラス 0.5 mm だけ）に替えて合わせ直すと、前の板と空気のブロックを
    // 取って置き換え、センサの位置は同じ
    swap_camera(&sv, "CAM-5M-GE");
    let mut b = blocks(&sv);
    let n = b.len();
    b[n - 1]["sensor"]
        .as_object_mut()
        .unwrap()
        .remove("channel");
    call(
        &sv,
        "doc_edit",
        json!({"ops": [{"op": "replace_blocks", "blocks": b}]}),
    );
    let v = call(&sv, "fit_camera", json!({}));
    call(&sv, "doc_edit", json!({"ops": v["ops"]}));
    let again = surface_ts(&sv);
    assert!(
        (z(&again) - z(&before)).abs() < 1e-9,
        "{before:?} {again:?}"
    );
    let b = blocks(&sv);
    let ids: Vec<&Value> = b.iter().map(|x| &x["id"]).collect();
    assert_eq!(ids[ids.len() - 2..], [&json!("cam_cover"), &json!("cam")]);
    assert_eq!(b[b.len() - 3]["t"].as_f64(), Some(49.5), "{b:?}");
}

/// 鏡で折った後のカメラにも、光の進む向きに測った長さで合わせる（鏡の後は、系の厚さの符号が逆になる。BS のキューブと
/// プリズムは、鏡の後でも座標ブレークで向きを戻して置くので、中の厚さは鏡の数の偶奇と合わない）
#[test]
fn fit_camera_counts_lengths_along_the_light_after_folds() {
    let sv = Session::new();
    let fold =
        |id: &str| json!({"type": "mirror", "id": id, "fold": [45, 0], "surface": {"semi": 10}});
    let gap = |t: f64| json!({"type": "air", "t": t});
    let cube = |arm: &str| json!({"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7", "arm": arm});
    let prism =
        || json!({"type": "prism", "id": "P", "kind": "right_angle", "size": 10, "glass": "N-BK7"});
    let m1 = || vec![fold("M1"), gap(30.0)];
    // (マウントの前に足すブロック, マウントの後の空気とカメラの間に足すブロック, その中の空気の長さ, ガラスの長さ)
    let cases = [
        (vec![], vec![], 0.0, 0.0),
        (m1(), vec![], 0.0, 0.0),
        (
            [m1(), vec![fold("M2"), gap(30.0)]].concat(),
            vec![],
            0.0,
            0.0,
        ),
        (vec![cube("r"), gap(30.0)], vec![], 0.0, 0.0),
        (vec![prism(), gap(30.0)], vec![], 0.0, 0.0),
        (vec![], vec![fold("M1"), gap(8.0)], 8.0, 0.0),
        (m1(), vec![fold("M2"), gap(8.0)], 8.0, 0.0),
        (vec![], vec![cube("t"), gap(2.0)], 2.0, 10.0),
        (vec![], vec![cube("r"), gap(2.0)], 2.0, 10.0),
        (m1(), vec![cube("t"), gap(2.0)], 2.0, 10.0),
        (m1(), vec![cube("r"), gap(2.0)], 2.0, 10.0),
        (
            m1(),
            vec![fold("M2"), gap(1.0), cube("r"), gap(2.0)],
            3.0,
            10.0,
        ),
        (vec![], vec![prism(), gap(2.0)], 2.0, 10.0),
        (m1(), vec![prism(), gap(2.0)], 2.0, 10.0),
    ];
    for (before, after, more, glass) in cases {
        let mut p = camera_project();
        let mut list = p["blocks"].as_array().unwrap().clone();
        let at = list.iter().position(|b| b["id"] == "L").unwrap();
        let cam = list.len() - 1;
        list.splice(cam..cam, after.clone());
        list.splice(at..at, before.clone());
        let mount = at + before.len();
        p["blocks"] = json!(list);
        open_glass(&sv, p);
        let v = call(&sv, "fit_camera", json!({"mount": "L"}));
        call(&sv, "doc_edit", json!({"ops": v["ops"]}));
        let what = format!("{before:?} {after:?}: {}", v["flange"]);
        let nb = bk7(&sv);
        let b = blocks(&sv);
        let air = b[mount + 1]["t"].as_f64().unwrap();
        // 空気 + (間のガラス + カバーガラス 0.5) / n = 17.526
        let want = 17.526 - more - (glass + 0.5) / nb;
        assert!((air - want).abs() < 1e-8, "{air} {want} {what}");
        let mech = v["flange"]["mechanical_mm"].as_f64().unwrap();
        assert!((mech - (air + more + glass + 0.5)).abs() < 1e-8, "{what}");
        // 合っていれば変わらない
        let v = call(&sv, "fit_camera", json!({"mount": "L"}));
        assert_eq!(edits(&v), Vec::<Value>::new(), "{what}");
        let was = v["flange"]["was_mm"].as_f64().unwrap();
        assert!((was - 17.526).abs() < 1e-8, "{was} {what}");
    }
}
