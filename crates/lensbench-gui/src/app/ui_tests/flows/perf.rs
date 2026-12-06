//! 速さの計測（`--perf`）: 段を終わりまで進み、結果の JSON を書く

use super::*;

#[test]
fn flow_perf_probe_writes_the_report() {
    let out = std::env::temp_dir().join(format!("lensbench-perf-test-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let mut a = open("tests/refs/A0/system.zmx");
    a.perf = Some(out.clone());
    let mut d = Drive::new("perf", a);
    let t0 = Instant::now();
    while !out.exists() {
        d.h.run_steps(1);
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the probe did not finish: {}",
            d.app().test_state()
        );
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let _ = std::fs::remove_file(&out);
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(v["file"], json!("system.zmx"), "{v}");
    // 何もしないフレームとポインタを動かすフレームを 200 ずつ、値を 5 回変えて結果まで
    for k in ["idle", "hover"] {
        assert_eq!(v[k]["n"], json!(200), "{v}");
        let (ui, frame) = (&v[k]["ui_ms"], &v[k]["frame_ms"]);
        assert!(
            ui["med"].as_f64().unwrap() > 0.0 && ui["med"].as_f64() <= ui["max"].as_f64(),
            "{v}"
        );
        // 1 フレーム（次のフレームの始まりまで）は画面を組む時間より短くない
        assert!(frame["med"].as_f64() >= ui["med"].as_f64(), "{v}");
    }
    assert_eq!(v["edit"]["settled_ms"].as_array().unwrap().len(), 5, "{v}");
    assert!(
        v["settled_s"].as_f64() >= v["first_frame_s"].as_f64(),
        "{v}"
    );
    assert!(v["analyses"].as_u64().unwrap() > 0, "{v}");
    // 計測の後は聞かずに閉じられる
    assert!(d.app().c.close_ok && d.app().perf.is_none());
}
