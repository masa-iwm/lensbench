//! 右の設定の「面の詳細」（面の表に無い項目）: どの欄を出すかと、値の読み書き。値は serve の `surface_data` の面のデータ
//! （JSON）で、書き換えは項目ごとの新しい値（[`Act::Data`]・[`Act::Fields`]）。
//!
//! - 字の欄（非球面・光学濃度・面タイプの形のデータ）: [`text_fields`]
//! - 開口（種類と数）: [`AP_KINDS`]・[`ap_changed`]・[`ap_with`]
//! - 面の前後の傾き偏心: [`Tilt`]・[`After`]
//! - 複屈折材の板: [`Bire`]
//! - Zernike の項（正規化半径・偏心・係数の表）: [`zern`]・[`ZERN_NUMS`]・[`zern_term`]
//! - バイコーニック + XY 多項式（x の向きの断面・正規化半径・係数の表・まとめて打つ欄）: [`biconic`]・[`xy_with`]・[`XyText`]
//! - 回折格子の溝と次数、Binary 1 の位相: [`phase_nums`]・[`phase_with`]
//! - 面の誤差: [`figure`]
//! - 全部の項目（JSON）: [`all_fields`]・[`changed_fields`]

use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::text::edit_num;
use serde_json::{json, Map, Value};

use lensbench_core::biconic::{term_index, XyPoly};
pub use lensbench_docedit::names::ap_field_label;
use lensbench_docedit::names::xy_name;

use crate::lens_data::{par_label, xy_shown, Act};

pub mod figure;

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
    ("Binary1", "BINARY_1"),
    ("Grating", "DGRATING"),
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

/// 次数 n・m の項の収差の名前（無い項は空）
fn zern_name(n: u32, m: u32) -> &'static str {
    match (n, m) {
        (0, 0) => tr("Piston"),
        (1, 1) => tr("Tilt"),
        (2, 0) => tr("Power"),
        (2, 2) => tr("Astigmatism"),
        (3, 1) => tr("Coma"),
        (3, 3) => tr("Trefoil"),
        (4, 0) => tr("Spherical"),
        (4, 2) => tr("Secondary astigmatism"),
        (4, 4) => tr("Tetrafoil"),
        (5, 1) => tr("Secondary coma"),
        (5, 3) => tr("Secondary trefoil"),
        (5, 5) => tr("Pentafoil"),
        (6, 0) => tr("Secondary spherical"),
        _ => "",
    }
}

/// i 番目（0 から）の項の名前（番号と収差の名前）と説明（次数 n・m と、cos か sin か）
pub fn zern_term(z: &Value, i: usize) -> (String, String) {
    let (n, m, cos) = lensbench_core::freeform::zern_nm(i + 1, z["fringe"] == true);
    let angle = match (m, cos) {
        (0, _) => String::new(),
        (_, true) => " cos".into(),
        (_, false) => " sin".into(),
    };
    let name = format!("Z{} {}", i + 1, zern_name(n, m));
    (
        name.trim_end().to_owned(),
        format!("n = {n}, m = {m}{angle}"),
    )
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

// ---- バイコーニック + XY 多項式 ----

/// バイコーニックの面の、x の向きの断面と XY 多項式の今の値
#[derive(Debug, Clone, PartialEq)]
pub struct Biconic {
    /// x の向きの断面を y と別に持つか
    pub own: bool,
    /// x の向きの曲率半径（0 は平ら）と円錐係数
    pub rx: f64,
    pub kx: f64,
    /// 項の正規化半径
    pub norm: f64,
    /// 項の係数（[`xy_shown`] の数だけ）
    pub coef: Vec<f64>,
}

/// 面のデータ d のバイコーニックの値（ほかの種類の面は None）
pub fn biconic(d: &Value) -> Option<Biconic> {
    if typ_of(d) != "BiconicXy" {
        return None;
    }
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let own = d["x"].is_object();
    let x = if own { &d["x"] } else { d };
    let c = num(&x["c"]);
    let mut coef = Vec::new();
    for t in d["xy"]["terms"].as_array().into_iter().flatten() {
        let at = |i: usize| t[i].as_u64().unwrap_or(0) as u32;
        let k = term_index(at(0), at(1));
        coef.resize(coef.len().max(k + 1), 0.0);
        coef[k] = num(&t[2]);
    }
    coef.resize(xy_shown(coef.len()), 0.0);
    Some(Biconic {
        own,
        rx: if c == 0.0 { 0.0 } else { 1.0 / c },
        kx: num(&x["k"]),
        norm: xy_norm(d),
        coef,
    })
}

/// 項の正規化半径（項の無い面はクリア半径）
fn xy_norm(d: &Value) -> f64 {
    let semi = d["semi"].as_f64().filter(|x| x.is_finite() && *x > 0.0);
    d["xy"]["norm"].as_f64().or(semi).unwrap_or(1.0)
}

/// 「x の向きの断面を別に持つ」の表示名
pub fn own_x_label() -> &'static str {
    tr("X section of its own")
}

/// x の向きの曲率半径を r にする面の値
pub fn rx_value(r: f64) -> Map<String, Value> {
    let c = if r == 0.0 || r.is_infinite() {
        0.0
    } else {
        1.0 / r
    };
    Map::from_iter([("bic_cx".to_string(), json!(c))])
}

/// XY 多項式の係数を coef にする面の値（項の無い面には、見せている正規化半径も書く）
fn coef_value(d: &Value, coef: &[f64]) -> Map<String, Value> {
    let mut m = Map::from_iter([("xy_coef".to_string(), json!(coef))]);
    if d["xy"].is_null() {
        m.insert("xy_norm".into(), json!(xy_norm(d)));
    }
    m
}

/// 面のデータ d の i 番目の項の係数を x にする面の値
pub fn xy_with(d: &Value, i: usize, x: f64) -> Map<String, Value> {
    let mut a = biconic(d).map_or(Vec::new(), |b| b.coef);
    a.resize(a.len().max(i + 1), 0.0);
    a[i] = x;
    coef_value(d, &a)
}

/// XY 多項式の係数を全部まとめて打つ欄
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XyText {
    /// 項ごと（「x2 1e-5; x2y1 -3e-6」。次数を数で「2 1 -3e-6」とも書ける）
    Terms,
    /// アナモルフィック非球面の係数（「AR BR CR DR; AP BP CP DP」）
    Anamorphic,
}

impl XyText {
    pub const ALL: [XyText; 2] = [XyText::Terms, XyText::Anamorphic];

    /// 欄を見分ける名前
    pub fn id(self) -> &'static str {
        match self {
            XyText::Terms => "xy-terms",
            XyText::Anamorphic => "xy-anamorphic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            XyText::Terms => tr("All terms (x2y1 a; …)"),
            XyText::Anamorphic => tr("Anamorphic (AR BR CR DR; AP BP CP DP)"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            XyText::Terms => tr("Every term of the XY polynomial, as a name or two powers and its coefficient in mm. Typing here replaces all the terms"),
            XyText::Anamorphic => tr("Coefficients of an anamorphic asphere, AR ((1 - AP) x² + (1 + AP) y²)² + … (x and y in mm). Typing here replaces all the terms. Empty when the terms are not of this form"),
        }
    }

    fn poly(d: &Value) -> Option<XyPoly> {
        serde_json::from_value(d["xy"].clone()).ok()
    }

    /// 面のデータ d の今の字
    pub fn text(self, d: &Value) -> String {
        let Some(p) = Self::poly(d) else {
            return String::new();
        };
        match self {
            XyText::Terms => (p.terms())
                .map(|(i, j, a)| format!("{} {}", xy_name(term_index(i, j)), coef_text(a)))
                .collect::<Vec<_>>()
                .join("; "),
            XyText::Anamorphic => {
                let Some(rp) = p.to_anamorphic().filter(|_| !p.coef().is_empty()) else {
                    return String::new();
                };
                // 逆算の丸めの端数は見せない
                let short = |x: f64| coef_text(format!("{x:.11e}").parse().unwrap_or(x));
                let list = |k: usize| rp.map(|a| short(a[k])).join(" ");
                format!("{}; {}", list(0), list(1))
            }
        }
    }

    /// 打った字から、面のデータ d の面に書く値
    pub fn read(self, d: &Value, t: &str) -> Result<Map<String, Value>, String> {
        let norm = xy_norm(d);
        let p = match self {
            XyText::Terms => {
                let parts = t.split([';', '\n']).map(str::trim);
                let terms = parts.filter(|p| !p.is_empty()).map(read_term);
                XyPoly::from_terms(norm, &terms.collect::<Result<Vec<_>, _>>()?)?
            }
            XyText::Anamorphic if t.trim().is_empty() => XyPoly::new(norm, Vec::new())?,
            XyText::Anamorphic => {
                let lists = t
                    .split(';')
                    .map(parse_nums)
                    .collect::<Result<Vec<_>, _>>()?;
                let ([r, p], true) = (lists.as_slice(), lists.iter().all(|a| a.len() <= 4)) else {
                    return Err(tr(
                        "Write up to 4 numbers AR BR CR DR, a semicolon, and up to 4 numbers AP BP CP DP",
                    )
                    .into());
                };
                let at = |a: &[f64], n: usize| a.get(n).copied().unwrap_or(0.0);
                let rp: [[f64; 2]; 4] = std::array::from_fn(|n| [at(r, n), at(p, n)]);
                XyPoly::from_anamorphic(norm, &rp)?
            }
        };
        Ok(coef_value(d, p.coef()))
    }
}

/// 係数の字（丸めない。小さい数は指数で）
fn coef_text(x: f64) -> String {
    if x != 0.0 && x.abs() < 1e-3 {
        format!("{x:e}")
    } else {
        edit_num(x)
    }
}

/// 「x2y1 -3e-6」か「2 1 -3e-6」を項 (i, j, a) に
fn read_term(t: &str) -> Result<(u32, u32, f64), String> {
    let bad = || trf("{} is not a term: write x2y1 and its coefficient", &[&t]);
    let words: Vec<&str> = (t.split([',', ' ', '\t']))
        .filter(|x| !x.is_empty())
        .collect();
    let (i, j, a) = match words.as_slice() {
        [name, a] => {
            let (i, j) = read_powers(name).ok_or_else(bad)?;
            (i, j, a)
        }
        [i, j, a] => (
            i.parse().map_err(|_| bad())?,
            j.parse().map_err(|_| bad())?,
            a,
        ),
        _ => return Err(bad()),
    };
    let a = parse_nums(a)?.first().copied().ok_or_else(bad)?;
    Ok((i, j, a))
}

/// 項の名前 x2y1（片方だけの x2・y1、次数を省いた xy も）の次数
fn read_powers(name: &str) -> Option<(u32, u32)> {
    let name = name.to_ascii_lowercase().replace('^', "");
    let (x, y) = match name.find('y') {
        Some(at) => (&name[..at], Some(&name[at + 1..])),
        None => (name.as_str(), None),
    };
    let power = |s: &str| {
        if s.is_empty() {
            Some(1)
        } else {
            s.parse().ok()
        }
    };
    let i = match x.strip_prefix('x') {
        Some(n) => power(n)?,
        None if x.is_empty() => 0,
        None => return None,
    };
    Some((i, y.map_or(Some(0), power)?))
}

/// 面のデータ d に、書いた項目 key の値 v を重ねる（`zern_`・`bic_`・`xy_` の値はそれぞれの項目の中へ）
pub fn overlay(d: &mut Value, key: &str, v: &Value) {
    if key == figure::KEY {
        return figure::overlay(d, v);
    }
    if let Some(k) = key.strip_prefix("zern_") {
        d["zern"][k] = v.clone();
        return;
    }
    if key.starts_with("bic_") && d["x"].is_null() {
        d["x"] = json!({ "c": d["c"], "k": d["k"] });
    }
    if key.starts_with("xy_") && d["xy"].is_null() {
        d["xy"] = json!({ "norm": xy_norm(d), "terms": [] });
    }
    let terms = |v: &Value| {
        let a: Vec<f64> = serde_json::from_value(v.clone()).unwrap_or_default();
        let terms = XyPoly::new(1.0, a).map(|p| p.terms().collect::<Vec<_>>());
        json!(terms.unwrap_or_default())
    };
    match key {
        "bic_free" if v == false => d["x"] = Value::Null,
        "bic_free" => {}
        "bic_cx" => d["x"]["c"] = v.clone(),
        "bic_kx" => d["x"]["k"] = v.clone(),
        "xy_norm" => d["xy"]["norm"] = v.clone(),
        "xy_coef" => d["xy"]["terms"] = terms(v),
        "grating_lines" => d["grating"]["lines_per_mm"] = v.clone(),
        "grating_order" => d["grating"]["order"] = v.clone(),
        "binary1_order" => d["bin1"]["order"] = v.clone(),
        "binary1_norm" => d["bin1"]["poly"]["norm"] = v.clone(),
        "binary1_coef" => d["bin1"]["poly"]["terms"] = terms(v),
        "binary2_order" => d["bin2"]["order"] = v.clone(),
        _ => d[key] = v.clone(),
    }
}

// ---- 回折格子・Binary 1 の位相 ----

/// 回折の面の数の欄 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseNum {
    /// 面の値の名前（[`Act::Data`] の項目）と、係数の並びの何番目か
    pub key: &'static str,
    pub idx: Option<usize>,
    /// 表示名と単位
    pub name: String,
    pub unit: &'static str,
    pub value: f64,
}

/// 面のデータ d の回折の値の欄（回折格子は溝の密度・次数、Binary 1 は次数・正規化半径・位相の係数。ほかの面は空）
pub fn phase_nums(d: &Value) -> Vec<PhaseNum> {
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let one = |key, name: &str, unit, v: &Value| PhaseNum {
        key,
        idx: None,
        name: name.into(),
        unit,
        value: num(v),
    };
    match typ_of(d) {
        "Grating" => {
            let g = &d["grating"];
            vec![
                one(
                    "grating_lines",
                    tr("Lines per mm"),
                    "/mm",
                    &g["lines_per_mm"],
                ),
                one("grating_order", tr("Diffraction order"), "", &g["order"]),
            ]
        }
        "Binary1" => {
            let b = &d["bin1"];
            let norm = tr("Phase normalization radius");
            let mut v = vec![
                one("binary1_order", tr("Diffraction order"), "", &b["order"]),
                one("binary1_norm", norm, "mm", &b["poly"]["norm"]),
            ];
            let coef = phase_coefs(d);
            v.extend(coef.into_iter().enumerate().map(|(i, value)| PhaseNum {
                key: "binary1_coef",
                idx: Some(i),
                name: trf("Phase {}", &[&xy_name(i)]),
                unit: "rad",
                value,
            }));
            v
        }
        _ => Vec::new(),
    }
}

/// [`phase_nums`] の欄の見出し
pub fn phase_title(d: &Value) -> &'static str {
    match typ_of(d) {
        "Grating" => tr("Diffraction grating"),
        _ => tr("Binary 1 phase"),
    }
}

/// Binary 1 の位相の係数（[`xy_shown`] の数だけ）
fn phase_coefs(d: &Value) -> Vec<f64> {
    let poly: Option<XyPoly> = serde_json::from_value(d["bin1"]["poly"].clone()).ok();
    let mut a = poly.map_or(Vec::new(), |p| p.coef().to_vec());
    a.resize(xy_shown(a.len()), 0.0);
    a
}

/// 欄 f の値を x にする面の値
pub fn phase_with(d: &Value, f: &PhaseNum, x: f64) -> Map<String, Value> {
    let v = match f.idx {
        Some(i) => {
            let mut a = phase_coefs(d);
            a.resize(a.len().max(i + 1), 0.0);
            a[i] = x;
            json!(a)
        }
        None => json!(x),
    };
    Map::from_iter([(f.key.to_string(), v)])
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
            .map(|(k, x)| match k.as_str() {
                // 誤差は丸ごとの値（消した項目を残さない）
                figure::KEY => (k, lensbench_project::surface_edit::figure_set(x)),
                _ => (k, x),
            })
            .collect()),
        _ => Err(tr("All fields must be {field: value}").into()),
    }
}
