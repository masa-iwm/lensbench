//! 面の上書き（`surface_edits` の `set`）: 面の鍵（[`crate::SurfSpec`] の名前）と、系の面の値の名前
//! （[`lensbench_core::edit::SURF_FIELDS`] と面のデータの `before`・`after`）の行き来。
//!
//! `set` の値はブロックを光が進む向きの符号で書く。鏡の後の面では、曲率（`radius`・`c`・`toroid`）と非球面の係数は
//! `sc`、厚さは `st` を掛けた値が系の面の値になる（展開が鏡の後の面を裏返すのと同じ）。`null` は既定へ戻す。

use lensbench_core::surface as cs;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::sysfile_v2::{self as sf};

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
];

/// `set` に書ける面の鍵（面の上書き）
pub const SET_KEYS: &[&str] = &[
    "radius",
    "c",
    "conic",
    "asph",
    "toroid",
    "zernike",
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

/// 同じ面の `zernike` の上書き new に、前の上書き old の、new に無い項目を足す
pub(crate) fn fill_zernike(new: &mut Value, old: &Value) {
    if let (Some(n), Some(o)) = (new.as_object_mut(), old.as_object()) {
        for (k, v) in o {
            n.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

/// 面のデータの `zern`（面の書式の `zernike` と同じ形）を、系の面の値の名前と値に
pub fn zern_fields(v: &Value) -> Vec<(&'static str, Value)> {
    let of = |(k, f): &(&str, &'static str)| Some((*f, v.get(*k)?.clone()));
    ZERNIKE.iter().filter_map(of).collect()
}

fn num(k: &str, v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| format!("{k}: a number"))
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

/// 系 s の面 j に当てる上書きの符号（曲率・非球面 `sc`、厚さ `st`）: j の前の鏡の数が奇数なら −1。鏡の面の厚さは
/// 反射の後の向き
pub fn signs_at(s: &lensbench_core::System, j: usize) -> (f64, f64) {
    let n = s.surfaces[..j].iter().filter(|x| x.is_mirror()).count();
    let sc = if n % 2 == 0 { 1.0 } else { -1.0 };
    let st = if s.surfaces[j].is_mirror() { -sc } else { sc };
    (sc, st)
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
    sc: f64,
    st: f64,
) -> Result<Map<String, Value>, String> {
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
                let a = a
                    .iter()
                    .map(|x| num(k, x).map(|x| x * sc))
                    .collect::<Result<Vec<f64>, _>>()?;
                out.insert("asph".into(), json!(a));
            }
            ("toroid", Value::Object(o)) => {
                let cx = match (o.get("radius_x"), o.get("cx")) {
                    (Some(_), Some(_)) => {
                        return Err("toroid has both radius_x and cx (write one)".into())
                    }
                    (Some(r), None) => {
                        let r = num("radius_x", r)?;
                        if r == 0.0 {
                            0.0
                        } else {
                            1.0 / r
                        }
                    }
                    (None, Some(c)) => num("cx", c)?,
                    (None, None) => return Err("toroid: radius_x or cx".into()),
                };
                if o.keys().any(|x| x != "radius_x" && x != "cx") {
                    return Err("toroid: only radius_x or cx can be set".into());
                }
                out.insert("cx".into(), json!(cx * sc));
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
                    "action: only the focal length of paraxial or the matrix of jones can be set"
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
    sc: f64,
    st: f64,
) -> Result<Map<String, Value>, String> {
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
                let a = a
                    .iter()
                    .map(|x| num("asph", x).map(|x| x * sc))
                    .collect::<Result<Vec<f64>, _>>()?;
                // 係数を消すのは null（空の asph は偶数次非球面にする意味）
                out.insert(
                    "asph".into(),
                    if a.is_empty() { Value::Null } else { json!(a) },
                );
            }
            "cx" => {
                out.insert("toroid".into(), json!({ "cx": num("cx", v)? * sc }));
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
        set_to_fields(&r.set, coordbrk, 1.0, 1.0).map_err(|why| {
            if coordbrk {
                format!("surface_edits: coordinate break {surface}: {why}")
            } else {
                format!("surface_edits: surface {surface}: {why}")
            }
        })?;
        Ok(SurfaceEdit {
            surface,
            coordbrk,
            set: r.set,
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
