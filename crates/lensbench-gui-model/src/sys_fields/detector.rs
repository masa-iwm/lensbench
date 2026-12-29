//! 検出器の欄: カメラの項目・センサがカタログのカメラの参照か・光源とカメラに合わせる計算の頼み方と、返事の読み方

use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::SysParts;
use lensbench_gui_base::i18n::tr;
use lensbench_project::device_ref::sensor_ref;
use serde_json::{json, Map, Value};

/// カメラの欄の項目（`lensbench_project::light::Camera` の項目）
pub fn camera_specs() -> Vec<Value> {
    let f = |name: &str, ty: &str, unit: &str, doc: &str, required: bool| json!({"name": name, "type": ty, "default": null, "unit": unit, "doc": doc, "required": required});
    let mut v = vec![
        f(
            "sensor.pixel_um",
            "nums",
            "µm",
            tr("Pixel size [µm] (x, y; one value for square pixels)"),
            true,
        ),
        f("sensor.pixels", "nums", "", tr("Pixel count (x, y)"), true),
        f(
            "sensor.qe",
            "json",
            "",
            tr("Quantum efficiency (a number or [[wavelength µm, QE], …])"),
            true,
        ),
        f(
            "sensor.full_well",
            "num",
            "e-",
            tr("Full well [e-] (0 or empty: no saturation)"),
            false,
        ),
        f(
            "sensor.read_noise",
            "num",
            "e-",
            tr("Read noise [e- rms]"),
            false,
        ),
        f(
            "sensor.bits",
            "count",
            "",
            tr("AD bits (0 or empty: not quantized)"),
            false,
        ),
        f("exposure_s", "num", "s", tr("Exposure time [s]"), false),
        f(
            "exposure_target_e",
            "num",
            "e-",
            tr("Exposure target [e-]: electrons of the brightest pixel per exposure"),
            false,
        ),
    ];
    v[0]["len"] = json!(2);
    v[1]["len"] = json!(2);
    v[6]["conflicts"] = json!(["exposure_target_e"]);
    v[7]["conflicts"] = json!(["exposure_s"]);
    v
}

/// 検出器の項目 params のセンサが、カタログのカメラの参照か（参照なら `sensor.` の欄は出さない）
pub fn sensor_is_ref(params: &Map<String, Value>) -> bool {
    params.get("sensor").and_then(sensor_ref).is_some()
}

/// 欄から読んだ項目 `new` に、欄に出さないセンサの参照を元の項目 `was` から残す
pub fn keep_sensor(was: &Map<String, Value>, new: &mut Map<String, Value>) {
    if let Some(r) = was.get("sensor").filter(|_| sensor_is_ref(was)) {
        new.insert("sensor".into(), r.clone());
    }
}

/// マウントの面にできる要素の id（検出器と同じ並びの、空気と検出器でない物）
pub fn mount_ids(d: &SysDoc) -> Vec<String> {
    let own = d.detector().map_or("", |d| d.id.as_str());
    let blocks = d.exit_list().unwrap_or_default().iter();
    blocks
        .filter(|b| !matches!(b, lensbench_project::Block::Air { .. }))
        .map(|b| b.id())
        .filter(|i| !i.is_empty() && *i != own)
        .map(str::to_string)
        .collect()
}

/// 今の経路の終わりのカメラの前に、「カメラに合わせる」で足した板があるか
pub fn has_plates(d: &SysDoc) -> bool {
    use lensbench_project::fit_mark::{plate_type, CAMERA};
    let own = d.detector().map(|d| d.id.as_str());
    let own = own.filter(|i| !i.is_empty()).unwrap_or(CAMERA);
    let mut blocks = d.exit_list().unwrap_or_default().iter();
    blocks.any(|b| plate_type(own, b.id()) == Some("lens"))
}

/// 「光源から」で作る波長の数（初めの値・下限・上限）
pub const FIT_COUNT: (usize, usize, usize) = (5, 1, 24);
/// 「開口を光源から」のファイバーの NA の倍率（初めの値・下限・上限）
pub const FIT_SCALE: (f64, f64, f64) = (1.0, 0.1, 5.0);

/// 「カメラに合わせる」の頼み（serve の `fit_camera` の params）: センサの前の板を足すか、マウントの面にする要素。
/// どちらも無ければ、前に足した板（had、[`has_plates`]）を外すほかに、することが無い
pub fn fit_params(window: bool, mount: Option<&str>, had: bool) -> Option<Value> {
    let mut p = json!({ "window": window });
    if let Some(m) = mount {
        p["mount"] = json!(m);
    }
    (window || mount.is_some() || had).then_some(p)
}

/// serve の `fit_check` の `checks` のうち、種類 kind（`waves`・`aperture`・`camera`）の合っていない物の注意
pub fn fit_problems(checks: &[Value], kind: &str) -> Vec<String> {
    let bad = checks
        .iter()
        .filter(|c| c["fit"] == kind && c["ok"] == false);
    bad.map(|c| {
        let note = c["note"].as_str();
        note.map(lensbench_core::i18n::tr).unwrap_or_default()
    })
    .collect()
}

/// serve の返事の注意（訳す）
pub fn notes_of(v: &Value) -> Vec<String> {
    let notes = v["notes"].as_array().into_iter().flatten();
    notes
        .filter_map(|n| n.as_str().map(lensbench_core::i18n::tr))
        .collect()
}
