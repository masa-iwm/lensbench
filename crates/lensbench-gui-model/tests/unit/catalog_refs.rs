//! カタログのカメラ・光源の品を指す値（センサの参照と写し、光源の参照）

use lensbench_docedit::elem::new_detector;
use lensbench_gui_model::catalog::*;
use lensbench_gui_model::lights::Lights;
use lensbench_project::device_ref::{sensor_ref, SensorRef};
use lensbench_project::light::{LightSource, CAMERA};
use serde_json::{json, Value};

/// 見本のカタログ（examples/lenses/LBD）のカメラ part と、最大の出力が max の光源 L
fn devices(part: &str, max: f64) -> Devices {
    let f = super::expect::root().join("examples/lenses/LBD/devices.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let item = &v["items"][part];
    let sensor = &v["sensors"][item["camera"]["sensor_model"].as_str().unwrap_or_default()];
    let mut light = v["items"]["SLD-840"]["light"].clone();
    light["power_max_w"] = json!(max);
    let rows = json!({ "lenses": [
        {"vendor": "LB", "part": part, "kind": "camera", "camera": item["camera"], "sensor": sensor},
        {"vendor": "LB", "part": "L", "kind": "source", "light": light},
    ]});
    // engine の `split_rows` と同じ形（残りの欄は `rest` の文）
    let rows = rows["lenses"].as_array().unwrap().iter().map(|r| {
        json!({"vendor": r["vendor"], "part": r["part"], "kind": r["kind"], "rest": r.to_string()})
    });
    let rows = parse_lenses(json!({ "lenses": rows.collect::<Vec<_>>() }));
    let d = Devices::of(&rows, true);
    assert_eq!(d.list.len(), 2);
    d
}

fn read(v: &Value) -> SensorRef {
    sensor_ref(v).unwrap().unwrap()
}

#[test]
fn a_camera_becomes_a_reference_and_back_to_values() {
    let devs = devices("CAM-5M-GE", 0.01);
    let cam = devs.find("lb", "cam-5m-ge").unwrap();
    let mut r = read(&cam.sensor_ref());
    assert_eq!(sensor_ref_text(&r), "LB CAM-5M-GE");
    // 参照をやめると、選んだモードの値を写す
    r.mode = Some("8bit".into());
    assert_eq!(sensor_ref_text(&r), "LB CAM-5M-GE, 8bit");
    let v = devs.sensor_without_ref(Some(&r)).unwrap();
    assert_eq!(
        (&v["bits"], &v["pixels"]),
        (&json!(8), &json!([2448, 2048]))
    );
    // 品が一覧に無ければ参照のまま、参照が無ければ新しいカメラの値
    r.catalog.part = "NONE".into();
    assert_eq!(devs.sensor_without_ref(Some(&r)), None);
    let new = new_detector(CAMERA).params["sensor"].clone();
    assert_eq!(devs.sensor_without_ref(None), Some(new));
}

/// 光源の参照を外すと品の値を写す。品の値が分からなければ（読んでいる間・一覧に無い）参照のままにして理由を返す
#[test]
fn a_source_keeps_its_reference_until_the_item_is_known() {
    let devs = devices("CAM-5M-GE", 0.01);
    let d = devs.find("LB", "L").unwrap();
    let mut l = Lights {
        sources: serde_json::from_value(json!([{"id": "S1", "power_w": 0.001}])).unwrap(),
        beams: vec![],
    };
    l.refer(0, d);
    let old = l.clone();
    let reading = l.unrefer(0, None, true).unwrap_err();
    let missing = l.unrefer(0, None, false).unwrap_err();
    assert_eq!(l, old);
    assert_ne!(reading, missing);
    assert!(missing.contains("LB L"), "{missing}");
    l.unrefer(0, Some(d), false).unwrap();
    let s = &l.sources[0];
    assert!(s.catalog.is_none() && s.spectrum.is_some(), "{s:?}");
}

/// カメラを使う: センサを持つ検出器は種類とほかの値を残してセンサだけ、持たない種類・検出器なしは新しいカメラ
#[test]
fn a_camera_goes_into_the_detector() {
    let devs = devices("CAM-5M-GE", 0.01);
    let cam = devs.find("LB", "CAM-5M-GE").unwrap();
    let mut old = new_detector(CAMERA);
    old.id = "cam".into();
    old.params.insert("exposure_s".into(), json!(0.01));
    let d = cam.detector(Some(&old), |k| k == CAMERA);
    assert_eq!(
        (d.id.as_str(), &d.params["exposure_s"]),
        ("cam", &json!(0.01))
    );
    assert_eq!(d.params["sensor"], cam.sensor_ref());
    for now in [None, Some(&new_detector("other"))] {
        let d = cam.detector(now, |k| k == CAMERA);
        assert_eq!((d.kind.as_str(), d.id.as_str()), (CAMERA, ""));
        assert_eq!(d.params["sensor"], cam.sensor_ref());
    }
}

/// 光源の参照のパワーは、品の最大か 1 mW の小さい方
#[test]
fn a_light_source_starts_within_its_power() {
    for (max, power) in [(0.01, 1e-3), (2e-4, 2e-4)] {
        let devs = devices("CAM-5M-GE", max);
        let mut s: LightSource =
            serde_json::from_value(json!({"id": "S1", "power_w": 5.0})).unwrap();
        devs.find("LB", "L").unwrap().refer_from(&mut s);
        assert_eq!(s.power_w, Some(power));
        assert_eq!(s.catalog.unwrap().part, "L");
    }
}
