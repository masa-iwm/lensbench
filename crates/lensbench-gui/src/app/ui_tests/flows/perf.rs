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
        // 窓の無い運転では、計測の入力（raw_input_hook）は手で渡す
        let mut raw = egui::RawInput::default();
        if let Some(p) = &mut d.h.state_mut().perf {
            p.input(&mut raw);
        }
        raw.events.into_iter().for_each(|e| d.h.event(e));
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
    // 何もしないフレームとポインタを動かすフレームを 200 ずつ（遅い機械では時間で切り上げて 20 以上）、値を 20 回変えて結果まで
    for k in ["idle", "hover"] {
        let n = v[k]["n"].as_u64().unwrap();
        assert!((20..=200).contains(&n), "{v}");
        let (ui, frame) = (&v[k]["ui_ms"], &v[k]["frame_ms"]);
        assert!(
            ui["med"].as_f64().unwrap() > 0.0 && ui["med"].as_f64() <= ui["max"].as_f64(),
            "{v}"
        );
        // 1 フレーム（次のフレームの始まりまで）は画面を組む時間より短くない
        assert!(frame["med"].as_f64() >= ui["med"].as_f64(), "{v}");
    }
    let n = crate::app::perf_probe::EDITS;
    assert_eq!(v["edit"]["settled_ms"].as_array().unwrap().len(), n, "{v}");
    // 結果が出そろうまでのフレームの数（変えた後 3 フレーム以上）
    let frames = v["edit"]["settled_frames"].as_array().unwrap();
    assert_eq!(frames.len(), n, "{v}");
    assert!(frames.iter().all(|f| f.as_u64().unwrap() >= 3), "{v}");
    // 1 回ごとの画面を組む時間の合計は、結果が出そろうまでの時間に収まる
    let ui = v["edit"]["settled_ui_ms"].as_array().unwrap();
    let all = v["edit"]["settled_ms"].as_array().unwrap();
    assert_eq!(ui.len(), n, "{v}");
    assert!(
        ui.iter()
            .zip(all)
            .all(|(u, a)| u.as_f64() > Some(0.0) && u.as_f64() <= a.as_f64()),
        "{v}"
    );
    // 図の要素を引いている間: 文書が動き、図が追い、カードも更新される
    let p = &v["pull"];
    let num = |k: &str| p[k].as_u64().unwrap();
    assert!(num("changes") > 0 && num("cards") > 0, "{p}");
    assert!((1..=num("changes")).contains(&num("figures")), "{p}");
    assert!(p["follow_ms"]["med"].as_f64() > Some(0.0), "{p}");
    assert!(p["seconds"].as_f64() >= Some(4.0), "{p}");
    assert_eq!(v["edit"]["frames"]["n"].as_u64().unwrap(), {
        let f = v["edit"]["settled_frames"].as_array().unwrap();
        // 値を変えたフレームは、結果を待つフレームの数に入らない
        f.iter().map(|n| n.as_u64().unwrap() + 1).sum::<u64>()
    });
    // 解析ごとの計算の時間
    let ana = v["analysis"].as_array().unwrap();
    assert_eq!(ana.len() as u64, v["analyses"].as_u64().unwrap(), "{v}");
    assert!(
        ana.iter()
            .all(|a| a["cmd"].is_string() && a["ms"].as_f64() >= Some(0.0)),
        "{v}"
    );
    assert!(
        v["settled_s"].as_f64() >= v["first_frame_s"].as_f64(),
        "{v}"
    );
    assert!(v["analyses"].as_u64().unwrap() > 0, "{v}");
    // 計測の後は聞かずに閉じられる
    assert!(d.app().c.close_ok && d.app().perf.is_none());
}
