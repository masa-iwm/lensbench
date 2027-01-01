//! 面の上書き（`surface_edits` の `set`）: 面の鍵（[`crate::SurfSpec`] の名前）と、系の面の値の名前
//! （[`lensbench_core::edit::SURF_FIELDS`] と面のデータの `before`・`after`）の行き来。
//!
//! `set` の値はブロックを光が進む向きの符号で書く。鏡の後の面では、[`Signs`] を掛けた値が系の面の値になる（展開が鏡の後の面を
//! 裏返すのと同じ）。`null` は既定へ戻す。

use lensbench_core::biconic::{XSection, XyPoly};
use lensbench_core::diffract::{Binary1, Grating};
use lensbench_core::figure::FigureError;
use lensbench_core::freeform::GridSag;
use lensbench_core::surface as cs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use crate::sysfile_v2::{self as sf};
use crate::turn_edits::Coefs;

/// 面の書式の `shape` の名前と系の面の種類の名前（形だけで決まる種類）
const SHAPES: &[(&str, &str)] = &[
    ("standard", "STANDARD"),
    ("odd_asphere", "ODDASPHE"),
    ("toroid", "TOROIDAL"),
    ("zernike_standard", "SZERNSAG"),
    ("zernike_fringe", "FZERNSAG"),
    ("grid_sag", "GRID_SAG"),
    ("tilted", "TILTSURF"),
    ("irregular", "IRREGULA"),
    ("user", "USERSHAPE"),
    ("biconic_xy", "BICONICXY"),
];

/// `set` に書ける面の鍵（面の上書き）
pub const SET_KEYS: &[&str] = &[
    "radius",
    "c",
    "conic",
    "asph",
    "toroid",
    "zernike",
    "biconic",
    "xy",
    "shape",
    "medium",
    "coating",
    "semi",
    "mech",
    "chip",
    "ignore",
    "comment",
    "t",
    "dn",
    "disp",
    "nd",
    "vd",
    "dpgf",
    "aperture",
    "density",
    "figure_error",
    "before",
    "after",
    "action",
    "scatter",
    "reflectance",
];

/// 座標ブレークの上書きの `set` に書ける鍵
pub const CB_SET_KEYS: &[&str] = &[
    "coordinate_break",
    "t",
    "semi",
    "aperture",
    "ignore",
    "comment",
];

/// 面の書式の `zernike` のうち上書きで変えられる項目と、系の面の値の名前（Fringe か Standard かは `shape`）
const ZERNIKE: &[(&str, &str)] = &[
    ("coef", "zern_coef"),
    ("norm", "zern_norm"),
    ("extrapolate", "zern_extrapolate"),
    ("dx", "zern_dx"),
    ("dy", "zern_dy"),
];

/// 面の行の `zernike` の値を、上書きの値に（種類は `shape` で書くので持たない。項の無い行は null）
pub fn zernike_set(mut row: Value) -> Value {
    if let Some(o) = row.as_object_mut() {
        o.remove("fringe");
    }
    row
}

/// 面の行の `biconic` の値を、上書きの値に。省いた円錐係数（0）も書く（書かなければ前の値が残る）
pub fn biconic_set(mut row: Value) -> Value {
    if let Some(o) = row.as_object_mut() {
        o.entry("conic_x").or_insert(json!(0.0));
    }
    row
}

/// `action` のうち、値を項目ごとに書く働き
const ACTION_PARTS: [&str; 3] = ["grating", "binary1", "binary2"];

/// 面の行の `action` の値を、上書きの値に（反射型かは媒質で決まるので持たない）
pub fn action_set(mut row: Value) -> Value {
    for k in ACTION_PARTS {
        if let Some(o) = row.get_mut(k).and_then(Value::as_object_mut) {
            o.remove("mirror");
        }
    }
    row
}

/// 回折の働き kind（[`ACTION_PARTS`]）の上書き o を系の面の値の名前に。値の無い格子と Binary 1 は、面の種類だけを変える
/// （値があれば、当てるときに種類も合わせる。[`phase_type`]）
fn phase_fields(
    kind: &str,
    o: &Map<String, Value>,
    out: &mut Map<String, Value>,
) -> Result<(), String> {
    let mut put = |f: &str, v: Value| out.insert(f.into(), v);
    let phase = match (kind, o.get("phase")) {
        ("grating", _) => {
            if o.is_empty() {
                put("type", json!("DGRATING"));
            }
            for (k, v) in o {
                match k.as_str() {
                    "lines_per_mm" => put("grating_lines", json!(num("grating.lines_per_mm", v)?)),
                    "order" => put("grating_order", json!(num("grating.order", v)?)),
                    _ => {
                        return Err(format!(
                            "grating can't set {k} (it can set lines_per_mm order)"
                        ))
                    }
                };
            }
            return Ok(());
        }
        (_, p) => p,
    };
    if let Some(k) = o.keys().find(|k| *k != "phase") {
        return Err(format!("{kind} can't set {k} (it can set phase)"));
    }
    let phase = match phase {
        Some(Value::Object(p)) if kind != "binary1" || !p.is_empty() => p,
        None | Some(Value::Object(_)) if kind == "binary1" => {
            put("type", json!("BINARY_1"));
            return Ok(());
        }
        _ => return Err(format!("{kind}: phase")),
    };
    for (k, v) in phase {
        match (kind, k.as_str()) {
            (_, "order") => put(&format!("{kind}_order"), json!(num("phase.order", v)?)),
            ("binary1", "norm") => put("binary1_norm", json!(num("phase.norm", v)?)),
            ("binary1", "terms") => {
                let t: Vec<(u32, u32, f64)> =
                    serde_json::from_value(v.clone()).map_err(|e| format!("phase.terms: {e}"))?;
                put("binary1_coef", json!(XyPoly::from_terms(1.0, &t)?.coef()))
            }
            ("binary1", _) => {
                return Err(format!("phase can't set {k} (it can set order norm terms)"))
            }
            _ => return Err(format!("phase can't set {k} (it can set order)")),
        };
    }
    Ok(())
}

/// 面の値の名前 field を持つのが回折格子か Binary 1 だけなら、その種類の名前
pub(crate) fn phase_type(field: &str) -> Option<&'static str> {
    match field {
        f if f.starts_with("grating_") => Some("DGRATING"),
        f if f.starts_with("binary1_") => Some("BINARY_1"),
        _ => None,
    }
}

/// 上書き `set` が面の種類を替えるなら、その種類の名前（`shape`・空の `asph`・種類の決まる `action`）
pub(crate) fn type_in(set: &Map<String, Value>) -> Option<String> {
    let only = |k: &str| Some(Map::from_iter([(k.to_string(), set.get(k)?.clone())]));
    let of = |k: &str| {
        let f = set_to_fields(&only(k)?, false, Signs::SAME).ok()?;
        if let Some(t) = f.get("type") {
            return t.as_str().map(str::to_string);
        }
        let t = f.keys().find_map(|k| match k.as_str() {
            "focal" => Some("PARAXIAL"),
            "jones" => Some("JONESMAT"),
            k => phase_type(k),
        });
        t.map(str::to_string)
    };
    let empty = |v: &Value| v.as_array().is_some_and(Vec::is_empty);
    let even = || {
        let v = set.get("asph").filter(|v| empty(v));
        v.map(|_| "EVENASPH".to_string())
    };
    of("shape").or_else(|| of("action")).or_else(even)
}

/// 面 surface の上書き edits に Binary 1 の位相の項があって、正規化半径がどこにも無いか
pub(crate) fn lacks_norm(edits: &[SurfaceEdit], surface: usize) -> bool {
    let has = |k: &str| {
        (edits.iter().filter(|e| !e.coordbrk && e.surface == surface)).any(|e| {
            let v = e.set.get("action").and_then(|a| a.get("binary1"));
            v.and_then(|b| b.get("phase")?.get(k))
                .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        })
    };
    has("terms") && !has("norm")
}

/// 上書きの `action` の、回折の働きの名前と値（ほかの働きは None）
fn phase_part(o: &Map<String, Value>) -> Option<(&'static str, &Map<String, Value>)> {
    ACTION_PARTS
        .iter()
        .find_map(|k| Some((*k, o.get(*k)?.as_object()?)))
}

/// 面の値の名前 f（`grating_` などで始まる）の値を、上書きの `action` に足す（[`phase_fields`] の逆）
fn phase_set(f: &str, v: &Value, out: &mut Map<String, Value>) -> Result<(), String> {
    let Some((kind, key)) = f.split_once('_') else {
        return Err(format!("surface value {f}"));
    };
    let action = out.entry("action").or_insert_with(|| json!({}));
    let v = match key {
        "coef" => {
            let a = v.as_array().ok_or("binary1_coef: a list")?;
            let a: Result<Vec<f64>, _> = a.iter().map(|x| num(f, x)).collect();
            json!(XyPoly::new(1.0, a?)?.terms().collect::<Vec<_>>())
        }
        _ => json!(num(f, v)?),
    };
    match key {
        "lines" => action[kind]["lines_per_mm"] = v,
        "coef" => action[kind]["phase"]["terms"] = v,
        _ if kind == "grating" => action[kind][key] = v,
        _ => action[kind]["phase"][key] = v,
    }
    Ok(())
}

/// 面のデータ（`surface_data`）の `grating`・`bin1` の値 v を、面の値の名前と値に
pub fn phase_data_fields(key: &str, v: &Value) -> Result<Map<String, Value>, String> {
    let bad = |e: serde_json::Error| format!("{key}: {e}");
    let out = match key {
        "grating" => {
            let g: Grating = serde_json::from_value(v.clone()).map_err(bad)?;
            json!({ "grating_lines": g.lines_per_mm, "grating_order": g.order })
        }
        _ => {
            let b: Binary1 = serde_json::from_value(v.clone()).map_err(bad)?;
            json!({ "binary1_order": b.order, "binary1_norm": b.poly.norm(), "binary1_coef": b.poly.coef() })
        }
    };
    Ok(match out {
        Value::Object(m) => m,
        _ => Map::new(),
    })
}

/// 項目ごとに書く上書きの鍵（書いた項目だけを変える）
pub(crate) const PART_KEYS: [&str; 5] = ["zernike", "biconic", "xy", "action", "figure_error"];

/// 同じ面の [`PART_KEYS`] の鍵 key の上書き new に、前の上書き old の、new に無い項目を足す
pub(crate) fn fill_parts(key: &str, new: &mut Value, old: &Value) {
    if key == "figure_error" {
        if new.is_object() && old.is_object() {
            *new = joined_figure(old, new, true);
        }
        return;
    }
    if let (Some(n), Some(o)) = (new.as_object_mut(), old.as_object()) {
        // x の向きの曲率は radius_x か cx の一方
        let curved = n.contains_key("radius_x") || n.contains_key("cx");
        for (k, v) in o {
            if curved && matches!(k.as_str(), "radius_x" | "cx") {
                continue;
            }
            // 働きの値（回折格子の溝など）は中身も項目ごと。別の働きは足さない
            if ACTION_PARTS.contains(&k.as_str()) || k == "phase" {
                if let Some(x) = n.get_mut(k) {
                    fill_parts(k, x, v);
                }
                continue;
            }
            if matches!(k.as_str(), "paraxial" | "jones") {
                continue;
            }
            n.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

/// 面の誤差 old に、上書き new の書いた項目だけを当てた値（`zernike`・`added`・`size` は中の項目ごと、`grid` は丸ごと。`null` の項目は
/// 外す）。大きさ（`size`）と倍率（`scale`）は片方だけなので、書いたほうが勝つ。keep なら、外す項目を `null` のまま残す
fn joined_figure(old: &Value, new: &Value, keep: bool) -> Value {
    let Some(set) = new.as_object() else {
        return Value::Null;
    };
    let mut out = old.as_object().cloned().unwrap_or_default();
    let has = |k: &str| set.get(k).is_some_and(|v| !v.is_null());
    for (a, b) in [("size", "scale"), ("scale", "size")] {
        if has(a) && !set.contains_key(b) {
            out.remove(b);
        }
    }
    let put = |out: &mut Map<String, Value>, k: &str, v: &Value| {
        if v.is_null() && !keep {
            out.remove(k);
        } else {
            out.insert(k.into(), v.clone());
        }
    };
    for (k, v) in set {
        match (k.as_str(), v.as_object(), out.get_mut(k)) {
            ("zernike" | "added" | "size", Some(v), Some(Value::Object(now))) => {
                v.iter().for_each(|(k, v)| put(now, k, v));
            }
            _ => put(&mut out, k, v),
        }
    }
    Value::Object(out)
}

/// 面の誤差の上書き v の、係数と格子の値に符号 sc を掛ける（大きさ・倍率・角度は光の向きによらない）。鍵と値の形も確かめる
fn figure_part(v: &Value, sc: f64) -> Result<Value, String> {
    // 書いていない項目は見本の値で読む
    let terms = json!({
        "fringe": true, "norm": 1.0, "coef": [0.0, 0.0, 0.0, 0.0, 1e-3],
        "extrapolate": true, "dx": 0.0, "dy": 0.0,
    });
    let sample = json!({
        "zernike": terms, "added": terms,
        "size": { "measure": "rms", "value": 1.0, "wavelength": 0.6328 },
    });
    if !v.is_object() {
        return Err("figure_error: an object or null".into());
    }
    let all = joined_figure(&sample, v, false);
    // 中身と大きさを別に読む（書いていない方が見本の値なので、組み合わせると測る円に格子の点が無いことがある）
    let (mut body, mut size) = (all.clone(), all);
    if let (Some(b), Some(s)) = (body.as_object_mut(), size.as_object_mut()) {
        b.remove("size");
        if b.get("zernike").is_none() && b.get("grid").is_none() {
            b.insert("zernike".into(), sample["zernike"].clone());
        }
        s.remove("grid");
        s.insert("zernike".into(), sample["zernike"].clone());
    }
    for x in [body, size] {
        serde_json::from_value::<FigureError>(x).map_err(|e| format!("figure_error: {e}"))?;
    }
    let mut v = v.clone();
    if sc < 0.0 {
        for a in ["/zernike/coef", "/added/coef"] {
            v.pointer_mut(a).into_iter().for_each(negate);
        }
        if let Some(d) = v.pointer_mut("/grid/data") {
            // 点は詰めた文字列なので、格子に読んで変える
            let bad = |e: serde_json::Error| format!("figure_error: {e}");
            let mut g: GridSag = serde_json::from_value(d.take()).map_err(bad)?;
            g.negate();
            g.z.iter_mut().flatten().for_each(|a| *a += 0.0);
            *d = serde_json::to_value(g).map_err(bad)?;
        }
    }
    Ok(v)
}

/// 面の上書きの値 set の面の誤差の格子が、点を数の並びで書いていれば、詰めた文字列に直す（読めなければそのまま）。
/// 上書きは JSON の値のまま持つので、読むときにそろえる（文書の編集で写す・基本と状態を比べるため）
fn pack_grid(set: &mut Map<String, Value>) {
    let d = (set.get_mut("figure_error")).and_then(|e| e.pointer_mut("/grid/data"));
    let Some(d) = d.filter(|d| d["z"].is_array() || d["nodata"].is_array()) else {
        return;
    };
    if let Some(v) = (serde_json::from_value::<GridSag>(d.clone()).ok())
        .and_then(|g| serde_json::to_value(g).ok())
    {
        *d = v;
    }
}

/// 状態の `set` を読む（面の上書きの格子は [`pack_grid`]）
pub(crate) fn read_state_set<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, Map<String, Value>>, D::Error> {
    let mut all = BTreeMap::<String, Map<String, Value>>::deserialize(d)?;
    let edits = (all.values_mut()).filter_map(|m| m.get_mut("surface_edits")?.as_array_mut());
    for e in edits.flatten() {
        if let Some(set) = e.get_mut("set").and_then(Value::as_object_mut) {
            pack_grid(set);
        }
    }
    Ok(all)
}

/// 数と、並びの中の数の符号を変える（-0 にしない）
fn negate(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(negate),
        _ => {
            if let Some(x) = v.as_f64() {
                *v = json!(0.0 - x);
            }
        }
    }
}

/// 面の誤差の値 v（書いた項目だけ）の、係数と格子の値に符号 sc を掛けたもの。値の形も確かめる
pub fn figure_signed(v: &Value, sc: f64) -> Result<Value, String> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    figure_part(v, sc)
}

/// 面の誤差の値 name（`figure_error` か、`err_` の名前）の、`figure_error` の中の書き方（面の誤差の値でなければ None）
pub fn figure_value(name: &str, v: &Value) -> Option<Value> {
    Some(match name {
        "figure_error" => v.clone(),
        "err_on" => json!({ "on": v }),
        "err_size" => json!({ "size": { "value": v } }),
        "err_scale" => json!({ "scale": v }),
        "err_angle" => json!({ "angle": v }),
        "err_added" => json!({ "added": { "coef": v } }),
        _ => return None,
    })
}

/// `figure_error` の上書き v（書いた項目だけ）を、状態ごとに変えられる値（`err_on`・`err_size`・`err_scale`・`err_angle`）と、
/// 残りの `figure_error` に分ける。残りが先（[`figure_value`] で書き直して順に重ねれば元に戻る）
pub fn figure_items(v: &Value) -> Vec<(&'static str, Value)> {
    let Some(o) = v.as_object() else {
        return vec![("figure_error", v.clone())];
    };
    let mut rest = o.clone();
    let mut out = Vec::new();
    for (k, name) in [
        ("on", "err_on"),
        ("scale", "err_scale"),
        ("angle", "err_angle"),
    ] {
        if let Some(x) = rest.get(k).filter(|x| !x.is_null()).cloned() {
            rest.remove(k);
            out.push((name, x));
        }
    }
    if let Some(Value::Object(size)) = rest.get_mut("size") {
        if let Some(x) = size.remove("value") {
            out.push(("err_size", x));
        }
        if size.is_empty() {
            rest.remove("size");
        }
    }
    if !rest.is_empty() {
        out.insert(0, ("figure_error", Value::Object(rest)));
    }
    out
}

/// `figure_error` の上書き old の後に new を書いた、1 つの上書き（外す項目は `null` のまま残す）
pub fn figure_joined(old: &Value, new: &Value) -> Value {
    joined_figure(old, new, true)
}

/// 面の行の `figure_error` の値 now に、上書き part（書いた項目だけ）を当てた値。turned なら、part は面を裏から見た形
/// （y 軸のまわりに 180° 回した形）
pub fn figure_row(now: Option<&Value>, part: &Value, turned: bool) -> Result<Value, String> {
    let read = |v: &Value| {
        serde_json::from_value::<FigureError>(v.clone()).map_err(|e| format!("figure_error: {e}"))
    };
    let turn = |e: &mut FigureError| {
        if turned {
            e.negate();
            e.mirror_x();
        }
    };
    let mut old = now.map(read).transpose()?;
    old.iter_mut().for_each(turn);
    let v = figure_data(old.as_ref(), part)?;
    if v.is_null() {
        return Ok(v);
    }
    let mut e = read(&v)?;
    turn(&mut e);
    let mut v = serde_json::to_value(e).map_err(|e| e.to_string())?;
    // -0 を文書に残さない
    for at in [
        "/zernike/coef",
        "/zernike/dx",
        "/added/coef",
        "/added/dx",
        "/angle",
    ] {
        if let Some(x) = v.pointer_mut(at) {
            negate(x);
            negate(x);
        }
    }
    Ok(v)
}

/// 上書き part（[`set_to_fields`] の `figure_error`）を今の面の誤差 now に当てた、面のデータの値
pub(crate) fn figure_data(now: Option<&FigureError>, part: &Value) -> Result<Value, String> {
    if part.is_null() {
        return Ok(Value::Null);
    }
    let old = serde_json::to_value(now).map_err(|e| e.to_string())?;
    let e: FigureError = serde_json::from_value(joined_figure(&old, part, false))
        .map_err(|e| format!("figure_error: {e}"))?;
    serde_json::to_value(e).map_err(|e| e.to_string())
}

/// 面の行・面のデータの `figure_error` の値を、前の誤差によらずに丸ごと替える上書きの値に（無い項目は `null` か省いたときの値）
pub fn figure_set(mut row: Value) -> Value {
    if let Some(o) = row.as_object_mut() {
        for k in ["zernike", "grid", "added", "size"] {
            o.entry(k).or_insert(Value::Null);
        }
        if o["size"].is_null() {
            o.entry("scale").or_insert(json!(1.0));
        }
        o.entry("angle").or_insert(json!(0.0));
        o.entry("on").or_insert(json!(true));
        if let Some(s) = o.get_mut("size").and_then(Value::as_object_mut) {
            for k in ["wavelength", "radius"] {
                s.entry(k).or_insert(Value::Null);
            }
            s.entry("unit").or_insert(json!("um"));
        }
    }
    row
}

/// 面のデータの `zern`（面の書式の `zernike` と同じ形）を、系の面の値の名前と値に
pub fn zern_fields(v: &Value) -> Vec<(&'static str, Value)> {
    let of = |(k, f): &(&str, &'static str)| Some((*f, v.get(*k)?.clone()));
    ZERNIKE.iter().filter_map(of).collect()
}

/// 面のデータ（`surface_data`）のバイコーニックの項目 key（`x` か `xy`）の値 v を、面の値の名前と値に（null は、x の向きが
/// y と同じ・項が無い）
pub fn biconic_fields(key: &str, v: &Value) -> Result<Map<String, Value>, String> {
    let bad = |e: serde_json::Error| format!("{key}: {e}");
    let out = match (key, v) {
        ("x", Value::Null) => json!({ "bic_free": false }),
        ("x", v) => {
            let x: XSection = serde_json::from_value(v.clone()).map_err(bad)?;
            json!({ "bic_free": true, "bic_cx": x.c, "bic_kx": x.k })
        }
        (_, Value::Null) => json!({ "xy_coef": [] }),
        (_, v) => {
            let p: XyPoly = serde_json::from_value(v.clone()).map_err(bad)?;
            json!({ "xy_norm": p.norm(), "xy_coef": p.coef() })
        }
    };
    Ok(match out {
        Value::Object(m) => m,
        _ => Map::new(),
    })
}

fn num(k: &str, v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{k}: a number"))
}

/// `biconic` の上書きで変えられる項目
const BICONIC: [&str; 3] = ["radius_x", "cx", "conic_x"];

/// 上書き key の値 o の x の向きの曲率（書いていなければ None）
fn curv_x_of(key: &str, o: &Map<String, Value>) -> Result<Option<f64>, String> {
    let of = |k: &str| o.get(k).map(|v| num(k, v)).transpose();
    crate::surface::curv_x(key, of("radius_x")?, of("cx")?)
}

fn scaled(k: &str, v: &Value, s: f64) -> Result<Value, String> {
    Ok(json!(num(k, v)? * s))
}

/// 自動にできる半径（`semi`・`mech`）: 数は固定、"auto" か null は自動
fn semi_like(out: &mut Map<String, Value>, k: &str, v: &Value) -> Result<(), String> {
    let auto = format!("{k}_auto");
    match v {
        Value::Null => {
            out.insert(auto, json!(true));
        }
        Value::String(s) if s == "auto" => {
            out.insert(auto, json!(true));
        }
        _ => {
            out.insert(k.into(), json!(num(k, v)?));
            out.insert(auto, json!(false));
        }
    }
    Ok(())
}

/// 前後の傾き偏心（面の鍵の形）を面のデータの値に
fn tilt_data(k: &str, v: &Value) -> Result<Value, String> {
    let core = match (k, v) {
        (_, Value::Null) => cs::After::None,
        ("after", Value::String(s)) if s == "reverse" => cs::After::Reverse,
        _ => {
            let t: sf::Tilt = serde_json::from_value(v.clone()).map_err(|e| format!("{k}: {e}"))?;
            if t.order > 1 {
                return Err(format!("{k} order {} (0 or 1)", t.order));
            }
            cs::After::Tilt(sf::read::core_tilt(&t))
        }
    };
    let x = match (k, core) {
        ("before", cs::After::None) => Value::Null,
        ("before", cs::After::Tilt(t)) => serde_json::to_value(t).map_err(|e| e.to_string())?,
        ("before", cs::After::Reverse) => return Err("before can't be \"reverse\"".into()),
        (_, a) => serde_json::to_value(a).map_err(|e| e.to_string())?,
    };
    Ok(x)
}

/// 面の上書きの値に掛けると系の面の値になる符号（逆も同じ）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Signs {
    /// 曲率と、非球面・Zernike・XY 多項式の係数
    pub c: f64,
    /// 厚さ
    pub t: f64,
    /// 面の `asph` の並びの読み方（Irregular の偏心と項の角度は光の向きによらない）。上書きが種類も書けばそちら
    pub coefs: Coefs,
}

impl Signs {
    /// 符号の変わらない所（鏡の前）
    pub const SAME: Signs = Signs {
        c: 1.0,
        t: 1.0,
        coefs: Coefs::Power,
    };
}

/// 系 s の面 j に当てる上書きの符号: j の前の鏡の数が奇数なら −1。鏡の面の厚さは反射の後の向き
pub fn signs_at(s: &lensbench_core::System, j: usize) -> Signs {
    let n = s.surfaces[..j].iter().filter(|x| x.is_mirror()).count();
    let sc = if n % 2 == 0 { 1.0 } else { -1.0 };
    let st = if s.surfaces[j].is_mirror() { -sc } else { sc };
    let coefs = Coefs::of_type(lensbench_core::edit::surf_type_name(s.surfaces[j].typ()));
    Signs {
        c: sc,
        t: st,
        coefs,
    }
}

/// 面のデータの開口（core の `Aperture` の形、`surface_data` の `ap`）を、面の上書きの `aperture`（プロジェクトの形）に。
/// 浮動の開口は面のクリア半径に従う
pub fn ap_to_aperture(v: &Value) -> Result<Value, String> {
    let ap: cs::Aperture = serde_json::from_value(v.clone()).map_err(|e| format!("ap: {e}"))?;
    let d = cs::Surface {
        ap,
        semi_auto: true,
        ..Default::default()
    };
    let a = sf::write::aperture(&d).map(crate::model::SurfAperture::of_row);
    serde_json::to_value(a).map_err(|e| e.to_string())
}

/// 面の上書き `set` を系の面の値の名前に（`cb` は座標ブレークの上書き）
pub fn set_to_fields(
    set: &Map<String, Value>,
    cb: bool,
    signs: Signs,
) -> Result<Map<String, Value>, String> {
    let Signs { c: sc, t: st, .. } = signs;
    let coefs = match set.get("shape") {
        Some(v) => Coefs::of_shape(v.as_str().unwrap_or_default()),
        None => signs.coefs,
    };
    let keys = if cb { CB_SET_KEYS } else { SET_KEYS };
    if set.contains_key("radius") && set.contains_key("c") {
        return Err("radius and c (write one)".into());
    }
    let mut out = Map::new();
    for (k, v) in set {
        if !keys.contains(&k.as_str()) {
            let what = if cb {
                "a coordinate break edit"
            } else {
                "a surface edit"
            };
            return Err(format!(
                "{what} can't set {k} (it can set {})",
                keys.join(" ")
            ));
        }
        match (k.as_str(), v) {
            ("radius", Value::Null) | ("c", Value::Null) => {
                out.insert("c".into(), json!(0.0));
            }
            ("radius", _) => {
                let r = num(k, v)?;
                out.insert("r".into(), json!(r * sc));
            }
            ("c", _) => {
                out.insert("c".into(), scaled(k, v, sc)?);
            }
            ("conic", Value::Null) => {
                out.insert("k".into(), json!(0.0));
            }
            ("conic", _) => {
                out.insert("k".into(), json!(num(k, v)?));
            }
            ("asph", Value::Null) => {
                out.insert("asph".into(), json!([]));
            }
            // 空の asph は「偶数次非球面にする」（面の書式で標準面に asph を書くのと同じ。係数は後から）
            ("asph", Value::Array(a)) if a.is_empty() => {
                out.insert("type".into(), json!("EVENASPH"));
            }
            ("asph", Value::Array(a)) => {
                let mut a = (a.iter().map(|x| num(k, x))).collect::<Result<Vec<f64>, _>>()?;
                coefs.asph_signed(&mut a, sc);
                out.insert("asph".into(), json!(a));
            }
            ("toroid", Value::Object(o)) => {
                let cx = curv_x_of("toroid", o)?.ok_or("toroid: radius_x or cx")?;
                if o.keys().any(|x| x != "radius_x" && x != "cx") {
                    return Err("toroid: only radius_x or cx can be set".into());
                }
                out.insert("cx".into(), json!(cx * sc));
            }
            // x の向きも y の向きと同じ
            ("biconic", Value::Null) => {
                out.insert("bic_free".into(), json!(false));
            }
            ("biconic", Value::Object(o)) => {
                if let Some(k) = o.keys().find(|k| !BICONIC.contains(&k.as_str())) {
                    let names = BICONIC.join(" ");
                    return Err(format!("biconic can't set {k} (it can set {names})"));
                }
                if let Some(cx) = curv_x_of("biconic", o)? {
                    out.insert("bic_cx".into(), json!(cx * sc));
                }
                if let Some(k) = o.get("conic_x") {
                    out.insert("bic_kx".into(), json!(num("biconic.conic_x", k)?));
                }
            }
            ("xy", Value::Null) => {
                out.insert("xy_coef".into(), json!([]));
            }
            ("xy", Value::Object(o)) => {
                for (k, v) in o {
                    match k.as_str() {
                        "norm" => {
                            out.insert("xy_norm".into(), json!(num("xy.norm", v)?));
                        }
                        "terms" => {
                            let t: Vec<(u32, u32, f64)> = serde_json::from_value(v.clone())
                                .map_err(|e| format!("xy.terms: {e}"))?;
                            let p = XyPoly::from_terms(1.0, &t)?;
                            let a: Vec<f64> = p.coef().iter().map(|a| a * sc).collect();
                            out.insert("xy_coef".into(), json!(a));
                        }
                        _ => return Err(format!("xy can't set {k} (it can set norm terms)")),
                    }
                }
            }
            // 項の無い形（ほかの項目はそのまま）
            ("zernike", Value::Null) => {
                out.insert("zern_coef".into(), json!([]));
            }
            // 書いた項目だけを変える
            ("zernike", Value::Object(o)) => {
                for (k, v) in o {
                    let Some((_, f)) = ZERNIKE.iter().find(|x| x.0 == k) else {
                        let names: Vec<&str> = ZERNIKE.iter().map(|x| x.0).collect();
                        return Err(format!(
                            "zernike can't set {k} (it can set {})",
                            names.join(" ")
                        ));
                    };
                    let what = format!("zernike.{k}");
                    let x = match (*k == "coef", *k == "extrapolate", v) {
                        (true, _, Value::Array(a)) => a
                            .iter()
                            .map(|x| scaled(&what, x, sc))
                            .collect::<Result<Value, _>>()?,
                        (true, ..) => return Err(format!("{what}: a list of numbers")),
                        (_, true, Value::Bool(_)) => v.clone(),
                        (_, true, _) => return Err(format!("{what}: true or false")),
                        _ => json!(num(&what, v)?),
                    };
                    out.insert((*f).into(), x);
                }
            }
            ("figure_error", Value::Null) => {
                out.insert(k.clone(), Value::Null);
            }
            // 書いた項目だけを変える（面の今の誤差には [`figure_data`] で当てる）
            ("figure_error", Value::Object(_)) => {
                out.insert(k.clone(), figure_part(v, sc)?);
            }
            ("shape", Value::Null) => {
                out.insert("type".into(), json!("STANDARD"));
            }
            ("shape", Value::String(n)) => {
                let t = SHAPES.iter().find(|(a, _)| a == n).ok_or_else(|| {
                    let names: Vec<&str> = SHAPES.iter().map(|(a, _)| *a).collect();
                    format!(
                        "shape {n} can't be set by a surface edit (it can be {})",
                        names.join(" ")
                    )
                })?;
                out.insert("type".into(), json!(t.1));
            }
            ("medium", Value::Null) => {
                out.insert("material".into(), json!(""));
            }
            // 名前・屈折率の数・モデルガラス {n, v}（面の行の medium と同じ）
            ("medium", _) => {
                let m: crate::surface::MediumSpec =
                    serde_json::from_value(v.clone()).map_err(|e| format!("medium: {e}"))?;
                out.insert("material".into(), json!(m.material()?.name()));
            }
            ("coating" | "comment", Value::Null) => {
                out.insert(k.clone(), json!(""));
            }
            ("ignore", Value::Null) => {
                out.insert(k.clone(), json!(false));
            }
            // モデルガラスの数だけを変える（ほかの数は、面の媒質のまま）
            ("nd" | "vd" | "dpgf", _) => {
                out.insert(k.clone(), json!(num(k, v)?));
            }
            ("chip" | "dn" | "disp", Value::Null) => {
                out.insert(k.clone(), json!(0.0));
            }
            (
                "coating" | "comment" | "ignore" | "chip" | "dn" | "disp" | "aperture" | "density",
                _,
            ) => {
                out.insert(k.clone(), v.clone());
            }
            ("semi" | "mech", _) => semi_like(&mut out, k, v)?,
            ("t", _) => {
                out.insert("t".into(), scaled(k, v, st)?);
            }
            ("before" | "after", _) => {
                out.insert(k.clone(), tilt_data(k, v)?);
            }
            // 値の無い paraxial・jones は面の種類だけを変える
            ("action", Value::Object(o)) if o.len() == 1 && phase_part(o).is_some() => {
                if let Some((kind, o)) = phase_part(o) {
                    phase_fields(kind, o, &mut out)?;
                }
            }
            ("action", Value::Object(o)) => match (o.get("paraxial"), o.get("jones")) {
                (Some(p), None) if o.len() == 1 => match p.get("f") {
                    Some(f) => {
                        out.insert("focal".into(), json!(num("paraxial.f", f)?));
                    }
                    None => {
                        out.insert("type".into(), json!("PARAXIAL"));
                    }
                },
                (None, Some(j)) if o.len() == 1 => match j.get("matrix") {
                    Some(m) => {
                        out.insert("jones".into(), m.clone());
                    }
                    None => {
                        out.insert("type".into(), json!("JONESMAT"));
                    }
                },
                _ => return Err(
                    "action: only the focal length of paraxial, the matrix of jones, or the values of grating, binary1 and binary2 can be set"
                        .into(),
                ),
            },
            ("coordinate_break", Value::Object(o)) => {
                let t: sf::Tilt = serde_json::from_value(v.clone())
                    .map_err(|e| format!("coordinate_break: {e}"))?;
                let c = sf::read::core_tilt(&t);
                if o.contains_key("decenter") || o.contains_key("tilt") {
                    out.insert("cb".into(), json!(c.d));
                }
                if o.contains_key("order") {
                    if c.order > 1 {
                        return Err(format!("coordinate break order {} (0 or 1)", c.order));
                    }
                    out.insert("cb_order".into(), json!(c.order));
                }
            }
            // 仕上げは系の面の値でない（[`finish_of`]、展開が系の仕上げにする）
            ("scatter" | "reflectance", _) => {}
            _ => return Err(format!("{k}: not a value of this key ({v})")),
        }
    }
    finish_of(set)?;
    Ok(out)
}

/// 面の上書きの仕上げ（`reflectance`・`scatter`、非順次の追跡だけ）
pub fn finish_of(
    set: &Map<String, Value>,
) -> Result<(Option<f64>, Option<lensbench_core::scatter::Scatter>), String> {
    let r = match set.get("reflectance") {
        None | Some(Value::Null) => None,
        Some(v) => Some(num("reflectance", v)?),
    };
    let sc = match set.get("scatter") {
        None | Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value(v.clone()).map_err(|e| format!("scatter: {e}"))?),
    };
    Ok((r, sc))
}

/// 系の面の値の名前（[`lensbench_core::edit::SURF_FIELDS`]）の変更を、面の上書き `set` に（[`set_to_fields`] の逆）
pub fn fields_to_set(
    fields: &Map<String, Value>,
    cb: bool,
    signs: Signs,
) -> Result<Map<String, Value>, String> {
    let Signs { c: sc, t: st, .. } = signs;
    let typ = fields.get("type").and_then(Value::as_str);
    let coefs = typ.map_or(signs.coefs, Coefs::of_type);
    let mut out = Map::new();
    let flip = |v: &Value, s: f64| -> Result<Value, String> { Ok(json!(num("value", v)? * s)) };
    for (k, v) in fields {
        match k.as_str() {
            "r" => {
                let r = radius_value(v)?;
                out.remove("c");
                if r == 0.0 {
                    out.insert("radius".into(), Value::Null);
                } else {
                    out.insert("radius".into(), json!(r * sc));
                }
            }
            "c" => {
                out.remove("radius");
                out.insert("c".into(), flip(v, sc)?);
            }
            "k" => {
                out.insert("conic".into(), v.clone());
            }
            "asph" => {
                let a = v.as_array().ok_or("asph: a list")?;
                let mut a = (a.iter().map(|x| num("asph", x))).collect::<Result<Vec<f64>, _>>()?;
                coefs.asph_signed(&mut a, sc);
                // 係数を消すのは null（空の asph は偶数次非球面にする意味）
                out.insert(
                    "asph".into(),
                    if a.is_empty() { Value::Null } else { json!(a) },
                );
            }
            "cx" => {
                out.insert("toroid".into(), json!({ "cx": num("cx", v)? * sc }));
            }
            // y の向きと同じなら null（曲率・円錐係数の値は使わない）
            "bic_free" if v == false => {
                out.insert("biconic".into(), Value::Null);
            }
            // 断面は値で書く（値なしでは文書に何も残らず、組み直すと y と同じ面に戻る）
            "bic_free" if fields.contains_key("bic_cx") || fields.contains_key("bic_kx") => {}
            "bic_free" => return Err("bic_free: give bic_cx or bic_kx too".into()),
            "bic_cx" | "bic_kx" if fields.get("bic_free") == Some(&json!(false)) => {}
            "bic_cx" => {
                out.entry("biconic").or_insert_with(|| json!({}))["cx"] = flip(v, sc)?;
            }
            "bic_kx" => {
                out.entry("biconic").or_insert_with(|| json!({}))["conic_x"] = v.clone();
            }
            "xy_norm" => {
                out.entry("xy").or_insert_with(|| json!({}))["norm"] = v.clone();
            }
            "xy_coef" => {
                let a = v.as_array().ok_or("xy_coef: a list")?;
                let a = (a.iter().map(|x| num("xy_coef", x).map(|x| x * sc)))
                    .collect::<Result<Vec<f64>, _>>()?;
                let p = XyPoly::new(1.0, a)?;
                let t: Vec<_> = p.terms().collect();
                out.entry("xy").or_insert_with(|| json!({}))["terms"] = json!(t);
            }
            f if f.starts_with("grating_") || f.starts_with("binary") => {
                phase_set(f, v, &mut out)?;
            }
            "err_on" | "err_scale" | "err_angle" => {
                let e = out.entry("figure_error").or_insert_with(|| json!({}));
                e[&k["err_".len()..]] = v.clone();
            }
            "err_added" => {
                let a = v.as_array().ok_or("err_added: a list")?;
                let a =
                    (a.iter().map(|x| num("err_added", x).map(|x| x * sc)))
                        .collect::<Result<Vec<f64>, _>>()?;
                let e = out.entry("figure_error").or_insert_with(|| json!({}));
                e["added"] = json!({ "coef": a });
            }
            "err_size" => {
                let e = out.entry("figure_error").or_insert_with(|| json!({}));
                e["size"] = json!({ "value": v });
            }
            "figure_error" => {
                let mut v = if v.is_null() {
                    Value::Null
                } else {
                    figure_part(v, sc)?
                };
                // 大きさなどの値も一緒なら、そちらを当てる
                if let Some(part) = out.get(k) {
                    fill_parts(k, &mut v, &Value::Null);
                    if v.is_object() {
                        v = joined_figure(&v, part, true);
                    }
                }
                out.insert(k.clone(), v);
            }
            f if f.starts_with("zern_") => {
                let Some((k, _)) = ZERNIKE.iter().find(|x| x.1 == f) else {
                    return Err(format!("surface value {f}"));
                };
                let x = match v {
                    Value::Array(a) => a.iter().map(|x| flip(x, sc)).collect::<Result<_, _>>()?,
                    v => v.clone(),
                };
                out.entry("zernike").or_insert_with(|| json!({}))[*k] = x;
            }
            "material" => {
                let m = v.as_str().map(str::trim).unwrap_or_default();
                out.insert(
                    "medium".into(),
                    crate::surface::medium_json(m).unwrap_or(Value::Null),
                );
            }
            "semi" | "mech" => {
                out.insert(k.clone(), v.clone());
            }
            "semi_auto" | "mech_auto" => {
                let base = &k[..k.len() - 5];
                if v == true {
                    out.insert(base.into(), json!("auto"));
                } else if let Some(x) = fields.get(base) {
                    out.insert(base.into(), x.clone());
                }
            }
            "t" => {
                out.insert("t".into(), flip(v, st)?);
            }
            "focal" => {
                out.insert("action".into(), json!({ "paraxial": { "f": v } }));
            }
            "jones" => {
                out.insert("action".into(), json!({ "jones": { "matrix": v } }));
            }
            // 面の種類: 形の種類は shape、偶数次非球面は空の asph、paraxial・jones は値の無い action
            "type" if !cb => {
                let t = v.as_str().ok_or("type: a name")?;
                let t = lensbench_core::edit::surf_type_parse(t).map_err(|e| e.to_string())?;
                let t = lensbench_core::edit::surf_type_name(t);
                let (key, x) = match t {
                    "EVENASPH" => ("asph", json!([])),
                    "PARAXIAL" => ("action", json!({ "paraxial": {} })),
                    "JONESMAT" => ("action", json!({ "jones": {} })),
                    "DGRATING" => ("action", json!({ "grating": {} })),
                    "BINARY_1" => ("action", json!({ "binary1": {} })),
                    _ => match SHAPES.iter().find(|(_, n)| *n == t) {
                        Some((a, _)) => ("shape", json!(a)),
                        None => {
                            return Err(format!(
                                "surface type {t} can't be written as a surface edit"
                            ))
                        }
                    },
                };
                // 同じ面の係数・値があればそちらを残す（種類はそれで決まる。消した係数は種類に負ける）
                let e = out.entry(key).or_insert(Value::Null);
                if e.is_null() {
                    *e = x;
                }
            }
            "cb" if cb => {
                let a = v.as_array().ok_or("cb: 5 numbers")?;
                let mut d = [0.0; 5];
                for (i, x) in a.iter().take(5).enumerate() {
                    d[i] = num("cb", x)?;
                }
                let e = out.entry("coordinate_break").or_insert_with(|| json!({}));
                e["decenter"] = json!([d[0], d[1]]);
                e["tilt"] = json!([d[2], d[3], d[4]]);
            }
            "cb_order" if cb => {
                let o = v.as_u64().ok_or("cb_order: 0 or 1")?;
                out.entry("coordinate_break").or_insert_with(|| json!({}))["order"] = json!(o);
            }
            "coating" | "comment" | "ignore" | "chip" | "dn" | "disp" | "nd" | "vd" | "dpgf"
            | "aperture" | "density" => {
                out.insert(k.clone(), v.clone());
            }
            // 面のデータの前後の傾き偏心（系の面の形）
            "before" | "after" => {
                let a: cs::After = if v.is_null() {
                    cs::After::None
                } else if k == "before" {
                    cs::After::Tilt(
                        serde_json::from_value(v.clone()).map_err(|e| format!("{k}: {e}"))?,
                    )
                } else {
                    serde_json::from_value(v.clone()).map_err(|e| format!("{k}: {e}"))?
                };
                let x = match a {
                    cs::After::None => Value::Null,
                    cs::After::Reverse => json!("reverse"),
                    cs::After::Tilt(t) => {
                        serde_json::to_value(sf::write::tilt(&t)).map_err(|e| e.to_string())?
                    }
                };
                out.insert(k.clone(), x);
            }
            _ => {
                return Err(format!(
                    "surface value {k} can't be written as a surface edit"
                ))
            }
        }
    }
    // 偶数次非球面の名前は shape に無い。係数だけでは元の種類（Irregular など）のままなので、標準面 + 係数で書く
    let even = typ.and_then(|t| lensbench_core::edit::surf_type_parse(t).ok())
        == Some(lensbench_core::surface::SurfType::EvenAsph);
    let some = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty());
    if !cb && even && out.get("asph").is_some_and(some) {
        out.insert("shape".into(), json!("standard"));
    }
    Ok(out)
}

/// 曲率半径の値（数・null・`{"$f": "inf"}`）。平面は 0
fn radius_value(v: &Value) -> Result<f64, String> {
    match v {
        Value::Null => Ok(0.0),
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("inf" | "-inf") => Ok(0.0),
            _ => Err(format!("r: {v}")),
        },
        _ => v
            .as_f64()
            .map(|r| if r.is_finite() { r } else { 0.0 })
            .ok_or_else(|| format!("r: {v}")),
    }
}

/// ブロックの面の値の上書き（[`crate::FaceMods::surface_edits`]）。ファイルでは `{"surface": i, "set": {…}}`（面は
/// ブロックの面のうち座標ブレークを除いて数えた番号、0 始まり）か `{"coordinate_break": i, "set": {…}}`（ブロックの
/// 座標ブレークだけを数えた番号。置き方の入口・戻りの座標ブレークは数えない。往復するブロックでは使えない）。
/// `set` は面の鍵（[`SET_KEYS`]）で、値はブロックを光が進む向きの符号（鏡の後の符号は展開が付ける）。
/// `null` は既定へ戻す
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "SurfaceEditRepr", into = "SurfaceEditRepr")]
pub struct SurfaceEdit {
    pub surface: usize,
    /// 座標ブレークの面を指す（surface は座標ブレークだけを数えた番号）
    pub coordbrk: bool,
    pub set: Map<String, Value>,
}

/// 展開の中だけの印（番号・状態の絞り）は比べない
impl PartialEq for crate::FaceMods {
    fn eq(&self, o: &Self) -> bool {
        self.stop == o.stop
            && self.surface_edits == o.surface_edits
            && self.surface_ops == o.surface_ops
            && self.edits_turned == o.edits_turned
    }
}

/// [`SurfaceEdit`] のファイルの形
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceEditRepr {
    /// ブロックの面（座標ブレークを除いて 0 から）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<usize>,
    /// ブロックの座標ブレーク（座標ブレークだけを数えて 0 から）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_break: Option<usize>,
    /// 変える面の値（面の鍵。`null` は既定へ）
    pub set: Map<String, Value>,
}

impl TryFrom<SurfaceEditRepr> for SurfaceEdit {
    type Error = String;
    fn try_from(r: SurfaceEditRepr) -> Result<Self, String> {
        let (surface, coordbrk) = match (r.surface, r.coordinate_break) {
            (Some(i), None) => (i, false),
            (None, Some(i)) => (i, true),
            _ => return Err("a surface edit has surface or coordinate_break (one of them)".into()),
        };
        // 鍵と値の形はここで確かめる（綴りの誤りを読むときに出す）
        set_to_fields(&r.set, coordbrk, Signs::SAME).map_err(|why| {
            if coordbrk {
                format!("surface_edits: coordinate break {surface}: {why}")
            } else {
                format!("surface_edits: surface {surface}: {why}")
            }
        })?;
        let mut set = r.set;
        pack_grid(&mut set);
        Ok(SurfaceEdit {
            surface,
            coordbrk,
            set,
        })
    }
}

impl From<SurfaceEdit> for SurfaceEditRepr {
    fn from(e: SurfaceEdit) -> Self {
        SurfaceEditRepr {
            surface: (!e.coordbrk).then_some(e.surface),
            coordinate_break: e.coordbrk.then_some(e.surface),
            set: e.set,
        }
    }
}

impl JsonSchema for SurfaceEdit {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SurfaceEdit".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        SurfaceEditRepr::json_schema(g)
    }
}
