//! プロジェクトからカタログのカメラ・光源・ステージを引く参照。検出器の `sensor` に書く `{"catalog": {"vendor", "part"}, "mode", "channel"}`
//! と、光源（`sources`）の `catalog`、範囲（`ranges`）の `stage`。解析はカタログを引ける所（[`resolve_text`]）で参照を値に置き換えた写しを読む
//! （プロジェクトのファイルには参照のまま残る）

use crate::light::Channel;
use crate::{CatalogAccess, PartRef, UserCatalog};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// 検出器の `sensor` に書くカタログのカメラの参照。センサの値（画素・QE・飽和・雑音・ビット数）は品の選んだモードから
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SensorRef {
    /// カメラの品（メーカーと型番）
    pub catalog: PartRef,
    /// 品のモード（`camera.modes` の名前）。省略で品の既定のモード
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// カラーのセンサの色（`r`・`g`・`b`）。カラーの品では要る
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<Channel>,
}

/// 検出器の `sensor` の値がカタログの参照（鍵 `catalog` を持つ）なら、その参照（形の誤りは Err）
pub fn sensor_ref(v: &Value) -> Option<Result<SensorRef, String>> {
    v.get("catalog").filter(|c| !c.is_null())?;
    Some(serde_json::from_value(v.clone()).map_err(|e| format!("sensor catalog reference: {e}")))
}

/// 参照の形を確かめるときに `sensor` の代わりに置く値（種類ごとの確かめを、センサ以外の項目に当てるため）
pub(crate) fn placeholder_sensor() -> Value {
    serde_json::json!({"pixel_um": 1.0, "pixels": [1, 1], "qe": 1.0})
}

/// 品 r を持つ lensbench 形式のカタログ
fn catalog_of(
    cat: &dyn CatalogAccess,
    r: &PartRef,
) -> lensbench_core::Result<std::sync::Arc<UserCatalog>> {
    let item = format!("{}:{}", r.vendor, r.part);
    let f = cat
        .item_file(&r.vendor, &r.part)
        .ok_or_else(|| format!("{item}: no such item in the registered catalogs"))?;
    UserCatalog::load_shared(&f)
}

/// 品の名前（カタログの鍵の大小を区別しない）
fn item_key<'a>(c: &'a UserCatalog, part: &str) -> Option<&'a str> {
    c.items
        .keys()
        .find(|k| k.trim().eq_ignore_ascii_case(part.trim()))
        .map(String::as_str)
}

/// センサの参照 r の値（プロジェクトの `sensor` の形）と注意
pub fn sensor_of(
    cat: &dyn CatalogAccess,
    r: &SensorRef,
) -> lensbench_core::Result<(Value, Vec<String>)> {
    let item = format!("{}:{}", r.catalog.vendor, r.catalog.part);
    let c = catalog_of(cat, &r.catalog)?;
    let key = item_key(&c, &r.catalog.part).ok_or_else(|| format!("{item}: no such item"))?;
    let (s, notes) = c
        .camera_sensor(key, r.mode.as_deref(), r.channel)
        .map_err(|e| format!("{}: {e}", r.catalog.vendor))?;
    let notes = notes
        .into_iter()
        .map(|n| format!("camera {item}: {n}"))
        .collect();
    Ok((serde_json::to_value(s).expect("plain data"), notes))
}

/// カメラの品 r（カバーガラス・フランジバックなど、センサ以外の品の値を読む所）
pub fn camera_item(
    cat: &dyn CatalogAccess,
    r: &PartRef,
) -> lensbench_core::Result<crate::device_item::CameraItem> {
    let item = format!("{}:{}", r.vendor, r.part);
    let c = catalog_of(cat, r)?;
    item_key(&c, &r.part)
        .and_then(|k| c.items.get(k))
        .ok_or_else(|| format!("{item}: no such item"))?
        .camera()
        .cloned()
        .ok_or_else(|| format!("{item} is not a camera").into())
}

/// ステージの品 r（プロジェクトの `ranges` の `stage`）
pub fn stage_item(
    cat: &dyn CatalogAccess,
    r: &PartRef,
) -> lensbench_core::Result<crate::device_item::StageItem> {
    let item = format!("{}:{}", r.vendor, r.part);
    let c = catalog_of(cat, r)?;
    item_key(&c, &r.part)
        .and_then(|k| c.items.get(k))
        .ok_or_else(|| format!("{item}: no such item"))?
        .stage()
        .cloned()
        .ok_or_else(|| format!("{item} is not a stage").into())
}

/// 光源の項目 m（鍵 `catalog` を持つ）を、品の `spectrum`・`emission` を入れた値に置き換える
fn resolve_source(
    cat: &dyn CatalogAccess,
    m: &mut Map<String, Value>,
    notes: &mut Vec<String>,
) -> lensbench_core::Result<()> {
    let id = m
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let r: PartRef = serde_json::from_value(m.get("catalog").cloned().unwrap_or_default())
        .map_err(|e| format!("source {id}: catalog: {e}"))?;
    let item = format!("{}:{}", r.vendor, r.part);
    for k in ["spectrum", "emission", "from_beam"] {
        if m.contains_key(k) {
            return Err(format!(
                "source {id}: {k} comes from the catalog item {item} (leave out {k}, or copy the item and leave out catalog)"
            )
            .into());
        }
    }
    let c = catalog_of(cat, &r)?;
    let it = item_key(&c, &r.part)
        .and_then(|k| c.items.get(k))
        .ok_or_else(|| format!("source {id}: {item}: no such item"))?;
    let l = it
        .light()
        .ok_or_else(|| format!("source {id}: {item} is not a light source"))?;
    m.remove("catalog");
    m.insert(
        "spectrum".into(),
        serde_json::to_value(&l.spectrum).expect("plain data"),
    );
    if let Some(e) = &l.emission {
        m.insert(
            "emission".into(),
            serde_json::to_value(e).expect("plain data"),
        );
    }
    let name = format!("source {id} ({item})");
    match l.spectrum_from.name() {
        // nominal は公称の波長だけの光源。幅の注意は光源から波長を作るとき（source_waves）に 1 つ出るので、ここでは足さない
        "vendor_table" | "nominal" => {}
        "digitized" => notes.push(format!("{name}: the spectrum is read from the vendor's graph")),
        _ => notes.push(format!(
            "{name}: the spectrum is a Gaussian from the specified center and width (no measured spectrum)"
        )),
    }
    if let (Some(max), Some(p)) = (l.power_max_w, m.get("power_w").and_then(Value::as_f64)) {
        if p > max {
            notes.push(format!(
                "{name}: power_w {p} W is more than the item's maximum {max} W"
            ));
        }
    }
    Ok(())
}

/// 値 v の中の、鍵 `sensor` がカタログの参照のものを全部値に置き換える（検出器のブロック・群・BS の口の先・状態の中も）
fn resolve_sensors(
    cat: &dyn CatalogAccess,
    v: &mut Value,
    notes: &mut Vec<String>,
) -> lensbench_core::Result<()> {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("sensor").and_then(sensor_ref) {
                let (s, n) = sensor_of(cat, &r?)?;
                for x in n {
                    if !notes.contains(&x) {
                        notes.push(x);
                    }
                }
                m.insert("sensor".into(), s);
            }
            for (_, x) in m.iter_mut() {
                resolve_sensors(cat, x, notes)?;
            }
        }
        Value::Array(a) => {
            for x in a {
                resolve_sensors(cat, x, notes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// 範囲がステージの品を引くか（プロジェクトの `ranges` の `stage`）
fn has_stage_ranges(v: &Value) -> bool {
    v.get("ranges").and_then(Value::as_array).is_some_and(|a| {
        a.iter()
            .any(|r| r.get("stage").is_some_and(|s| !s.is_null()))
    })
}

/// カタログの参照があるか（センサの参照か、光源の `catalog`、範囲の `stage`）
fn has_refs(v: &Value) -> bool {
    let sources = v.get("sources").and_then(Value::as_array).is_some_and(|a| {
        a.iter()
            .any(|s| s.get("catalog").is_some_and(|c| !c.is_null()))
    });
    fn sensors(v: &Value) -> bool {
        match v {
            Value::Object(m) => {
                m.get("sensor")
                    .is_some_and(|s| s.get("catalog").is_some_and(|c| !c.is_null()))
                    || m.values().any(sensors)
            }
            Value::Array(a) => a.iter().any(sensors),
            _ => false,
        }
    }
    sources || sensors(v) || has_stage_ranges(v)
}

/// プロジェクトファイルの JSON text の、カメラ・光源・ステージのカタログの参照を値に置き換えた写し（参照が無ければそのまま）。
/// カタログは参照があるときだけ cat で引く（引けなければ誤り）。品の値の出どころの注意（読み取った QE・ガウス近似の
/// スペクトルなど）と、出すパワーが品の最大を超える注意は notes へ
pub fn resolve_text<'t, C: CatalogAccess>(
    text: &'t str,
    cat: impl FnOnce() -> lensbench_core::Result<C>,
    notes: &mut Vec<String>,
) -> lensbench_core::Result<Cow<'t, str>> {
    if !text.contains("\"catalog\"") && !text.contains("\"stage\"") {
        return Ok(Cow::Borrowed(text));
    }
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("project: {e}"))?;
    if !has_refs(&v) {
        return Ok(Cow::Borrowed(text));
    }
    resolve_value(&mut v, cat, notes)?;
    Ok(Cow::Owned(serde_json::to_string(&v).expect("plain data")))
}

/// [`resolve_text`] の、読んだ JSON の値 v（プロジェクトか、検出器のブロック 1 つ）を置き換える形
pub fn resolve_value<C: CatalogAccess>(
    v: &mut Value,
    cat: impl FnOnce() -> lensbench_core::Result<C>,
    notes: &mut Vec<String>,
) -> lensbench_core::Result<()> {
    if !has_refs(v) {
        return Ok(());
    }
    let cat = cat()?;
    resolve_sensors(&cat, v, notes)?;
    if has_stage_ranges(v) {
        let mut p = crate::Project::from_json(&v.to_string())?;
        p.resolve_stage_ranges(&cat)?;
        v["ranges"] = serde_json::to_value(&p.ranges).expect("plain data");
    }
    if let Some(a) = v.get_mut("sources").and_then(Value::as_array_mut) {
        for s in a {
            if let Some(m) = s
                .as_object_mut()
                .filter(|m| m.get("catalog").is_some_and(|c| !c.is_null()))
            {
                resolve_source(&cat, m, notes)?;
            }
        }
    }
    Ok(())
}
