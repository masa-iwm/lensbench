//! 右の設定の「面の詳細」（面の表に無い項目）: どの欄を出すかと、値の読み書き。値は serve の `surface_data` の面のデータ
//! （JSON）で、書き換えは項目ごとの新しい値（[`Act::Data`]・[`Act::Fields`]）。
//!
//! - 字の欄（非球面・光学濃度・面タイプの形のデータ）: [`text_fields`]
//! - 開口（種類と数）: [`AP_KINDS`]・[`ap_changed`]・[`ap_with`]
//! - 面の前後の傾き偏心: [`Tilt`]・[`After`]
//! - 複屈折材の板: [`Bire`]
//! - Zernike の項（正規化半径・偏心・係数の表）: [`zern`]・[`ZERN_NUMS`]・[`zern_term`]
//! - 全部の項目（JSON）: [`all_fields`]・[`changed_fields`]

use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::text::edit_num;
use serde_json::{json, Map, Value};

pub use lensbench_docedit::names::ap_field_label;

use crate::lens_data::{par_label, Act};

/// 面データの typ（serde の名前）と .zmx の名前
const TYP_NAMES: &[(&str, &str)] = &[
    ("Standard", "STANDARD"),
    ("EvenAsph", "EVENASPH"),
    ("CoordBrk", "COORDBRK"),
    ("Jones", "JONESMAT"),
    ("Paraxial", "PARAXIAL"),
    ("Toroidal", "TOROIDAL"),
    ("ZernikeStd", "SZERNSAG"),
    ("ZernikeFringe", "FZERNSAG"),
    ("GridSag", "GRID_SAG"),
    ("Fresnel", "FRESNELS"),
    ("CylFresnel", "CFRESNEL"),
    ("Binary2", "BINARY_2"),
    ("OddAsph", "ODDASPHE"),
    ("TiltSurf", "TILTSURF"),
    ("Irregular", "IRREGULA"),
    ("BiconicXy", "BICONICXY"),
    ("Gradium", "GRINSUR8"),
    ("Gradient9", "GRINSUR9"),
    ("Gradient5", "GRINSUR5"),
    ("User", "USER"),
];

/// 面データの typ を .zmx の名前に
pub fn zmx_type(typ: &str) -> &'static str {
    TYP_NAMES
        .iter()
        .find(|x| x.0 == typ)
        .map(|x| x.1)
        .unwrap_or("STANDARD")
}

/// 面のデータ d の typ（serde の名前）
fn typ_of(d: &Value) -> &str {
    d["typ"].as_str().unwrap_or("Standard")
}

/// 面のデータ d の面タイプの .zmx の名前
pub fn type_name(d: &Value) -> &'static str {
    zmx_type(typ_of(d))
}

// ---- 字の欄 ----

/// 字の欄が持つ値の形
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    /// 非球面の係数（数の並び）
    Asph,
    /// 半径の光学濃度の表（「r OD; r OD」）
    Density,
    /// 形のデータ（JSON）
    Json,
}

/// 字で書き換える欄 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextField {
    /// 面のデータの項目
    pub key: &'static str,
    /// 表示名（訳の鍵）
    pub name: &'static str,
    pub kind: TextKind,
}

/// JSON で書き換える面のデータの項目（名前、表示名、使う面タイプ）
const JSON_ITEMS: &[(&str, &str, &[&str])] = &[
    ("grid", n_("Grid Sag grid"), &["GridSag"]),
    ("bin2", n_("Binary 2 phase"), &["Binary2"]),
    ("cylf", "Cylinder Fresnel", &["CylFresnel"]),
    (
        "grin",
        n_("Gradient index (GRIN)"),
        &["Gradium", "Gradient9", "Gradient5"],
    ),
    ("user", n_("User-defined surface"), &["User"]),
];

/// 非球面の係数を使う面タイプのうち、表のパラメータの列に出ない物
const ASPH_TYPES: [&str; 2] = ["GridSag", "User"];

/// 面のデータ d で出す字の欄: 非球面の係数（表のパラメータの列に出ない面タイプと、列より項の多い非球面）、光学濃度、形のデータ（値のある物と、
/// その面タイプで使う物）
pub fn text_fields(d: &Value) -> Vec<TextField> {
    let typ = typ_of(d);
    let in_table = par_label(type_name(d), 1).is_some();
    let terms = d["asph"].as_array().map_or(0, |a| a.len());
    let mut out = Vec::new();
    // 表の列は 8 個までなので、項がそれより多い非球面はここにも全部を出す
    if terms > 8 || (!in_table && (ASPH_TYPES.contains(&typ) || terms > 0)) {
        out.push(TextField {
            key: "asph",
            name: if typ == "OddAsph" {
                n_("Asphere r, r², …")
            } else {
                n_("Asphere r², r⁴, …")
            },
            kind: TextKind::Asph,
        });
    }
    // 半径で変わる光学濃度（偏光追跡の透過）
    out.push(TextField {
        key: "density",
        name: n_("Optical density (r mm OD; …)"),
        kind: TextKind::Density,
    });
    out.extend(
        JSON_ITEMS
            .iter()
            .filter(|(key, _, types)| types.contains(&typ) || !d[*key].is_null())
            .map(|&(key, name, _)| TextField {
                key,
                name,
                kind: TextKind::Json,
            }),
    );
    out
}

impl TextField {
    /// 項目の今の値 v の字
    pub fn text(&self, v: &Value) -> String {
        match self.kind {
            TextKind::Asph => nums_text(v),
            TextKind::Density => density_text(v),
            TextKind::Json => v.to_string(),
        }
    }

    /// 打った字を項目の新しい値に
    pub fn read(&self, t: &str) -> Result<Value, String> {
        match self.kind {
            TextKind::Asph => parse_nums(t).map(|a| json!(a)),
            TextKind::Density => parse_density(t),
            TextKind::Json => serde_json::from_str(t).map_err(|e| e.to_string()),
        }
    }

    /// 面 j のこの項目を v にする操作（非球面は表のセルと同じ書き方で書く）
    pub fn act(&self, j: usize, v: Value) -> Act {
        let m = Map::from_iter([(self.key.to_string(), v)]);
        match self.kind {
            TextKind::Asph => Act::Fields { j, fields: m },
            _ => Act::Data { j, data: m },
        }
    }
}

fn nums_text(v: &Value) -> String {
    let num = |x| {
        lensbench_project::edit_ops::json_num(x)
            .map(edit_num)
            .unwrap_or_default()
    };
    let a = v.as_array().into_iter().flatten();
    a.map(num).collect::<Vec<_>>().join(", ")
}

/// 「1, 2.5, -3」を数の並びに
fn parse_nums(s: &str) -> Result<Vec<f64>, String> {
    s.split([',', ' ', ';'])
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            x.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| trf("{} is not a number", &[&x]))
        })
        .collect()
}

/// 半径の光学濃度の表（[[半径 mm, OD], …]）を「r OD; r OD」の文字に（無ければ空）
fn density_text(v: &Value) -> String {
    let a = v.as_array().into_iter().flatten();
    a.map(|p| nums_text(p).replace(", ", " "))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 「r OD; r OD」の文字を半径の光学濃度の表に（空は表なし = null）。表の中身の確かめは系を組むとき
fn parse_density(s: &str) -> Result<Value, String> {
    let mut out = Vec::new();
    for p in s.split(';').filter(|x| !x.trim().is_empty()) {
        match parse_nums(p)?.as_slice() {
            [r, od] => out.push(json!([r, od])),
            _ => {
                return Err(trf(
                    "optical density: {} is not a pair of radius and OD",
                    &[&p.trim()],
                ))
            }
        }
    }
    Ok(if out.is_empty() {
        Value::Null
    } else {
        Value::Array(out)
    })
}

// ---- 開口 ----

/// 開口の種類（serde の名前、表示名、数の欄の名前）
pub const AP_KINDS: &[(&str, &str, &[&str])] = &[
    ("None", n_("None"), &[]),
    (
        "Circular",
        n_("Circular aperture"),
        &["min", "max", "dx", "dy", "hdx", "hdy"],
    ),
    (
        "Obsc",
        n_("Circular obscuration"),
        &["min", "max", "dx", "dy"],
    ),
    ("Rect", n_("Rectangular"), &["hx", "hy", "dx", "dy"]),
    ("Ellipse", n_("Elliptical"), &["hx", "hy", "dx", "dy"]),
    ("Spider", n_("Spider"), &["width", "arms", "dx", "dy"]),
    ("Floating", n_("Floating"), &["semi"]),
];

/// 開口の種類の表示名
pub fn ap_kind_label(kind: &str) -> &'static str {
    tr(AP_KINDS
        .iter()
        .find(|a| a.0 == kind)
        .map_or("None", |a| a.1))
}

/// 種類 kind の開口の数の欄
pub fn ap_keys(kind: &str) -> &'static [&'static str] {
    AP_KINDS.iter().find(|a| a.0 == kind).map_or(&[], |a| a.2)
}

/// 開口の値（"None" か {種類: {欄: 値}}）の種類と欄の値
pub fn ap_parts(v: &Value) -> (&'static str, Map<String, Value>) {
    for (k, _, _) in AP_KINDS {
        if let Some(Value::Object(o)) = v.get(*k) {
            return (k, o.clone());
        }
    }
    ("None", Map::new())
}

/// 種類 kind の開口の値。欄は vals、無い欄は種類を替える前の大きさ semi（半径・半幅）か 0
pub fn ap_value(kind: &str, vals: &Map<String, Value>, semi: f64) -> Value {
    let keys = ap_keys(kind);
    if keys.is_empty() {
        return json!("None");
    }
    let mut o = Map::new();
    for k in keys {
        let def = match *k {
            "max" | "hx" | "hy" | "semi" => semi,
            "arms" => 4.0,
            "width" => semi / 10.0,
            _ => 0.0,
        };
        let x = vals.get(*k).and_then(Value::as_f64).unwrap_or(def);
        o.insert(
            k.to_string(),
            if *k == "arms" {
                json!(x.max(1.0).round() as u64)
            } else {
                json!(x)
            },
        );
    }
    json!({ kind: o })
}

/// 面のデータ d の、種類を kind に替えた開口の値。前の種類の大きさを引き継ぎ（円の最大半径 ↔ 半幅）、無ければ面の
/// 半直径（それも無ければ 1）
pub fn ap_changed(d: &Value, kind: &str) -> Value {
    let vals = ap_parts(&d["ap"]).1;
    let size = ["max", "hx", "semi"]
        .iter()
        .find_map(|k| vals.get(*k).and_then(Value::as_f64));
    let semi = d["semi"].as_f64().filter(|x| x.is_finite() && *x > 0.0);
    ap_value(kind, &Map::new(), size.or(semi).unwrap_or(1.0))
}

/// 開口の値 now の欄 key を x にした値（種類はそのまま）
pub fn ap_with(now: &Value, key: &str, x: f64) -> Value {
    let (kind, mut vals) = ap_parts(now);
    vals.insert(key.to_string(), json!(x));
    // 欄は面のデータに全部あるので、既定の大きさは使わない
    ap_value(kind, &vals, 1.0)
}

// ---- 面の前後の傾き偏心 ----

/// 傾き偏心の 5 つの数の名前（前の 2 つが mm、後の 3 つが度）
pub const TILT_NAMES: [&str; 5] = ["dx", "dy", "tx", "ty", "tz"];

/// 傾き偏心の順序の表示名（番号の順）
pub fn tilt_orders() -> [&'static str; 2] {
    [tr("Decenter, then tilt"), tr("Tilt, then decenter")]
}

/// 傾き偏心の値 {"d": [dx, dy, tx, ty, tz], "order": 0|1}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tilt {
    pub d: [f64; 5],
    pub order: u8,
}

impl Tilt {
    pub fn of(v: &Value) -> Tilt {
        Tilt {
            d: std::array::from_fn(|i| v["d"][i].as_f64().unwrap_or(0.0)),
            order: v["order"].as_u64().unwrap_or(0) as u8,
        }
    }

    pub fn value(&self) -> Value {
        json!({ "d": self.d, "order": self.order })
    }
}

/// 面の前の傾き偏心（無しは None）
pub fn before(d: &Value) -> Option<Tilt> {
    d["before"].is_object().then(|| Tilt::of(&d["before"]))
}

/// 項目 `before` の値
pub fn before_value(t: Option<Tilt>) -> Value {
    t.map_or(Value::Null, |t| t.value())
}

/// 面の後の傾き偏心
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum After {
    None,
    /// 前の傾き偏心を戻す
    Reverse,
    Tilt(Tilt),
}

impl After {
    /// 選びの並び（「値」は 0 から）
    pub const ALL: [After; 3] = [
        After::None,
        After::Reverse,
        After::Tilt(Tilt {
            d: [0.0; 5],
            order: 0,
        }),
    ];

    /// 面のデータ d の値
    pub fn of(d: &Value) -> After {
        match &d["after"] {
            Value::String(s) if s == "Reverse" => After::Reverse,
            Value::Object(o) if o.contains_key("Tilt") => After::Tilt(Tilt::of(&o["Tilt"])),
            _ => After::None,
        }
    }

    /// [`After::ALL`] の何番目の種類か
    pub fn index(&self) -> usize {
        match self {
            After::None => 0,
            After::Reverse => 1,
            After::Tilt(_) => 2,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            After::None => tr("None"),
            After::Reverse => tr("Reverse the before"),
            After::Tilt(_) => tr("Values"),
        }
    }

    /// 項目 `after` の値
    pub fn value(&self) -> Value {
        match self {
            After::None => json!("None"),
            After::Reverse => json!("Reverse"),
            After::Tilt(t) => json!({ "Tilt": t.value() }),
        }
    }
}

// ---- 複屈折材の板 ----

/// 複屈折材の板（面のデータの bire。ne は材料「名前-E」から作り直す）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bire {
    Off,
    In { mode: u64, axis: [f64; 3] },
    Out,
}

impl Bire {
    /// 選びの並び（「入口」は波長板・y 軸から）
    pub const ALL: [Bire; 3] = [
        Bire::Off,
        Bire::In {
            mode: 2,
            axis: [0.0, 1.0, 0.0],
        },
        Bire::Out,
    ];

    pub fn of(v: &Value) -> Bire {
        match v {
            Value::String(s) if s == "Out" => Bire::Out,
            Value::Object(o) if o.contains_key("In") => Bire::In {
                mode: o["In"]["mode"].as_u64().unwrap_or(2),
                axis: std::array::from_fn(|i| o["In"]["axis"][i].as_f64().unwrap_or(0.0)),
            },
            _ => Bire::Off,
        }
    }

    /// [`Bire::ALL`] の何番目の種類か
    pub fn index(&self) -> usize {
        match self {
            Bire::Off => 0,
            Bire::In { .. } => 1,
            Bire::Out => 2,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Bire::Off => tr("Off"),
            Bire::In { .. } => tr("In"),
            Bire::Out => tr("Out"),
        }
    }

    pub fn value(&self) -> Value {
        match self {
            Bire::Off => Value::Null,
            Bire::In { mode, axis } => json!({ "In": { "mode": mode, "axis": axis } }),
            Bire::Out => json!("Out"),
        }
    }
}

/// 複屈折の mode の選び（値、表示名）
pub fn bire_modes() -> [(u64, &'static str); 4] {
    [
        (2, tr("Wave plate (2)")),
        (0, tr("Ordinary only (0)")),
        (3, tr("Extraordinary path, wave plate (3)")),
        (1, tr("Extraordinary only (1)")),
    ]
}

// ---- Zernike の項 ----

/// 面のデータ d の Zernike の項（Zernike の面と、項を重ねた Grid Sag の面。ほかは None）
pub fn zern(d: &Value) -> Option<&Value> {
    let z = &d["zern"];
    (z.is_object() || matches!(typ_of(d), "ZernikeStd" | "ZernikeFringe")).then_some(z)
}

/// Zernike の項の数の欄 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZernNum {
    /// 面の値の名前（[`Act::Data`] の項目）
    pub key: &'static str,
    /// 面のデータの `zern` の中の名前
    pub item: &'static str,
    /// 表示名（訳の鍵）
    pub name: &'static str,
}

/// 係数のほかの数（どれも mm）
pub const ZERN_NUMS: [ZernNum; 3] = [
    ZernNum {
        key: "zern_norm",
        item: "norm",
        name: n_("Normalization radius"),
    },
    ZernNum {
        key: "zern_dx",
        item: "dx",
        name: n_("Zernike decenter X"),
    },
    ZernNum {
        key: "zern_dy",
        item: "dy",
        name: n_("Zernike decenter Y"),
    },
];

/// 「正規化半径の外にも項を使う」の値の名前（面の値の名前、`zern` の中の名前）と表示名
pub const ZERN_EXTRAPOLATE: (&str, &str) = ("zern_extrapolate", "extrapolate");

pub fn extrapolate_label() -> &'static str {
    tr("Use the terms outside the normalization radius")
}

/// 項 z の係数
pub fn zern_coefs(z: &Value) -> Vec<f64> {
    let a = z["coef"].as_array().into_iter().flatten();
    a.map(|x| x.as_f64().unwrap_or(0.0)).collect()
}

/// 項の数の上限
pub fn zern_max(z: &Value) -> usize {
    lensbench_core::freeform::ZernSag::max_terms(z["fringe"] == true)
}

/// i 番目（0 から）の項の名前と説明（次数 n・m と、cos か sin か）
pub fn zern_term(z: &Value, i: usize) -> (String, String) {
    let (n, m, cos) = lensbench_core::freeform::zern_nm(i + 1, z["fringe"] == true);
    let angle = match (m, cos) {
        (0, _) => String::new(),
        (_, true) => " cos".into(),
        (_, false) => " sin".into(),
    };
    (format!("Z{}", i + 1), format!("n = {n}, m = {m}{angle}"))
}

/// 項 z の i 番目の係数を x にした、`zern_coef` の値
pub fn zern_with(z: &Value, i: usize, x: f64) -> Value {
    let mut a = zern_coefs(z);
    a.resize(a.len().max(i + 1), 0.0);
    a[i] = x;
    json!(a)
}

/// 項 z の項の数を n にした、`zern_coef` の値（増やした項は 0、減らした項は消える）
pub fn zern_resized(z: &Value, n: usize) -> Value {
    let mut a = zern_coefs(z);
    a.resize(n.min(zern_max(z)), 0.0);
    json!(a)
}

/// 面のデータ d に、書いた項目 key の値 v を重ねる（`zern_` の値は `zern` の中へ）
pub fn overlay(d: &mut Value, key: &str, v: &Value) {
    match key.strip_prefix("zern_") {
        Some(k) => d["zern"][k] = v.clone(),
        None => d[key] = v.clone(),
    }
}

// ---- 全部の項目（JSON）----

/// 「全部の項目」に出す面のデータ（絞りと鏡は表で変えるので出さない）
pub fn all_fields(d: &Value) -> Value {
    let mut d = d.clone();
    if let Some(o) = d.as_object_mut() {
        o.remove("stop");
        o.remove("mirror");
    }
    d
}

/// 書き換えた全部の項目の字 t のうち、was から変わった項目
pub fn changed_fields(was: &Value, t: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str::<Value>(t).map_err(|e| e.to_string())? {
        Value::Object(m) => Ok(m
            .into_iter()
            .filter(|(k, x)| was.get(k) != Some(x))
            .collect()),
        _ => Err(tr("All fields must be {field: value}").into()),
    }
}
