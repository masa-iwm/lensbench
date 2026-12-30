//! serve の tolerance: CLI の tolerance と同じ結果、読み込んだ系（set の後）を使うこと、構成の並び。
//! 系はプロセスに 1 つなので、別のテストの実行ファイルにしている。

use lensbench_engine::Session;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(sv: &Session, m: &str, p: Value) -> Value {
    sv.call(m, &p, None)
        .unwrap_or_else(|e| panic!("{m}: {}", e.message))
}

#[test]
fn tolerance_serve() {
    let sv = Session::new();
    let zmx = Path::new(ROOT).join("tests/refs/C0/system.zmx");
    let glass = Path::new(ROOT).join("tests/glass");
    call(
        &sv,
        "load",
        json!({ "file": zmx.display().to_string(), "glass_dirs": [glass.display().to_string()] }),
    );
    let spec = json!({"trials": 4, "seed": 2, "preset": "precision", "compensators": ["6.t"]});
    let r = call(&sv, "tolerance", spec.clone());
    assert!(sv.tolerance_progress().is_none());
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .args([
            "tolerance",
            zmx.to_str().unwrap(),
            "--glass-dir",
            glass.to_str().unwrap(),
            "--json",
        ])
        .args(["--set", &spec.to_string()])
        .output()
        .unwrap();
    assert!(o.status.success());
    let c: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(r["cdf"], c["cdf"]);
    assert_eq!(r["sensitivity"], c["sensitivity"]);
    // set の後の系を使う
    call(&sv, "set", json!({ "values": { "2.t": 6.0 } }));
    let r2 = call(&sv, "tolerance", spec.clone());
    assert_ne!(r2["nominal"], r["nominal"]);
    // 構成の並び（.zmx の構成番号。C0 は 1 つだけなので 1 を 2 回 = 同じ系の 2 構成）
    let mut sp = spec.clone();
    sp["configs"] = json!([1, 1]);
    sp["sensitivity"] = json!(false);
    let r3 = call(&sv, "tolerance", sp);
    assert_eq!(
        r3["terms"].as_array().unwrap().len(),
        2 * r2["terms"].as_array().unwrap().len()
    );
    // .zmx の構成は番号で、並べた番号をそのまま出す
    let label = |r: &Value| r["terms"].as_array().unwrap().last().unwrap()["label"].clone();
    assert!(
        label(&r3).as_str().unwrap().ends_with(" (config 1)"),
        "{r3}"
    );
    assert!(lensbench_engine::Session::new()
        .call("tolerance", &json!({"dist": "foo"}), None)
        .is_err());
}

/// 進み具合・停止・中断は、処理している要求を待たずに別のスレッド（TCP の別の接続）から答える
#[test]
fn progress_and_stop_while_running() {
    let sv = Session::new();
    let zmx = Path::new(ROOT).join("tests/refs/C0/system.zmx");
    let glass = Path::new(ROOT).join("tests/glass");
    call(
        &sv,
        "load",
        json!({ "file": zmx.display().to_string(), "glass_dirs": [glass.display().to_string()] }),
    );
    // 何もしていない
    let p = call(&sv, "progress", json!({}));
    assert_eq!(p["running"], false);
    assert_eq!(p["tolerance"], Value::Null);
    assert_eq!(call(&sv, "cancel", json!({})), false);
    assert!(sv.call("stop", &json!({"what": "foo"}), None).is_err());
    let spec = json!({"trials": 100000, "seed": 2, "preset": "precision", "sensitivity": false, "method": "full"});
    std::thread::scope(|s| {
        let h = s.spawn(|| call(&sv, "tolerance", spec.clone()));
        let t0 = std::time::Instant::now();
        loop {
            let p = call(&sv, "progress", json!({}));
            if p["tolerance"].is_array() {
                assert_eq!(p["running"], true);
                break;
            }
            assert!(t0.elapsed().as_secs() < 60, "進み具合が出ない");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(call(&sv, "stop", json!({"what": "tolerance"})), true);
        let r = h.join().unwrap();
        assert_eq!(r["cancelled"], true);
    });
    assert_eq!(call(&sv, "progress", json!({}))["running"], false);
}

/// プロジェクトの状態を並べた公差の項は、番号でなく状態の名前で出す
#[test]
fn tolerance_terms_are_named_by_the_state() {
    let sv = Session::new();
    let p17 = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    call(&sv, "load", json!({ "file": p17.display().to_string() }));
    let r = call(
        &sv,
        "tolerance",
        json!({ "configs": ["tele", "wide"], "trials": 1, "sensitivity": false, "merit": "none",
            "terms": [{"type": "spot", "field": 1}, {"type": "spot", "field": 1, "config": 2}] }),
    );
    let labels: Vec<&Value> = (r["terms"].as_array().unwrap().iter())
        .map(|t| &t["label"])
        .collect();
    assert_eq!(labels, ["spot #1 (tele)", "spot #2 (wide)"]);
}

/// ズームの動きを足した P17（面は 1 絞り、2-3 G1、4-5 G2、6-7 G3、8 像面）
fn zoom() -> Value {
    let f = Path::new(ROOT).join("examples/projects/P17_zoom_three_groups.json");
    let mut p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    p.as_object_mut().unwrap().remove("states");
    p["motions"] = json!([{ "name": "zoom", "role": "zoom", "axis": "efl", "at": [100, 115, 137],
        "values": { "G2.shift": [0, 2, 5], "G3.shift": [0, 6, 14] } }]);
    p
}

/// 動きに沿った公差は、CLI と serve で同じ結果になり、位置ごとの公称は動きに沿った性能の値と同じ
#[test]
fn tolerance_along_a_motion() {
    let p = zoom();
    let spec = json!({"trials": 20, "preset": "none", "sensitivity": false, "comp_mode": "none",
        "terms": [{"type": "paraxial", "q": "efl", "target": 100}], "along": {"points": 5, "cam": 0.02}});
    let sv = Session::new();
    call(&sv, "doc_set", json!({ "project": p }));
    let r = call(&sv, "tolerance", spec.clone());
    let file = std::env::temp_dir().join(format!("lb_tol_along_{}.json", std::process::id()));
    std::fs::write(&file, p.to_string()).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .args(["tolerance", file.to_str().unwrap(), "--json", "--set"])
        .arg(spec.to_string())
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let c: Value = serde_json::from_slice(&o.stdout).unwrap();
    for k in ["cdf", "configs", "worst_config", "along"] {
        assert_eq!(r[k], c[k], "{k}");
    }
    assert_eq!(c["along"]["axis"], "efl");
    assert_eq!(c["configs"].as_array().unwrap().len(), 5);

    let m = call(
        &sv,
        "analyze",
        json!({ "cmd": "motion-curve", "points": 5 }),
    );
    let at = |v: &Value| -> Vec<f64> {
        (v.as_array().unwrap().iter())
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 1e-9 * b.abs(), "{a} と {b}");
    let efl: Vec<f64> = (r["terms"].as_array().unwrap().iter())
        .filter(|t| t["label"].as_str().unwrap().starts_with("paraxial"))
        .map(|t| t["nominal"].as_f64().unwrap())
        .collect();
    assert_eq!(efl.len(), 5, "{}", r["terms"]);
    let shown = at(&m["effl"]);
    for k in 0..5 {
        near(at(&c["along"]["at"])[k], at(&m["at"])[k]);
        near(efl[k], shown[k]);
    }

    // 使えない組み合わせは誤り
    let mut both = spec.clone();
    both["configs"] = json!([null]);
    let e = sv.call("tolerance", &both, None).unwrap_err().message;
    assert!(e.contains("along and configs"), "{e}");
    let zmx = Path::new(ROOT).join("tests/refs/C0/system.zmx");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .args(["tolerance", zmx.to_str().unwrap(), "--set"])
        .arg(r#"{"along": {}}"#)
        .output()
        .unwrap();
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && e.contains("have motions"), "{e}");
}
