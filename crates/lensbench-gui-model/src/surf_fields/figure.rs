//! 面の誤差（面のデータの `figure_error`）の欄: 見せる値と、変えたときに書く値。書く値は、変えた項目だけを持つ
//! `figure_error` の 1 項目（[`lensbench_project::surface_edit::figure_joined`] の決まりで今の誤差に当たる）。
//!
//! 測った格子は大きいので、描くたびに誤差の全体を読み直さない（[`figure`] は JSON の要る所だけを見る）

pub use lensbench_core::figure::SizeUnit;
use lensbench_core::figure::{FigureError, Measure};
use lensbench_core::freeform::{GridSag, ZernSag};
use lensbench_core::surface::SurfType;
use lensbench_docedit::face_error::number_in;
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::num::Step;
use lensbench_project::surface_edit::{figure_row, figure_set};
use serde_json::{json, Map, Value};

use crate::lens_data::Row;

/// 面のデータ・面の値の項目の名前
pub const KEY: &str = "figure_error";

/// 足した誤差の、初めの項の数（係数は全部 0）
const NEW_TERMS: usize = 16;

/// 縞・波長で測った大きさの、初めの波長 [µm]（He-Ne）
const TEST_WAVE: f64 = 0.6328;

/// 形のボタンで付ける大きさ（PV、[`TEST_WAVE`] の波長で λ/4）
const NEW_SIZE: f64 = 0.25;

/// 名前で選べる形: 表示名と、Fringe の項の番号（1 から）
pub const SHAPES: [(&str, usize); 5] = [
    (n_("Astigmatism"), 5),
    (n_("Coma"), 7),
    (n_("Trefoil"), 10),
    (n_("Spherical"), 9),
    (n_("Power"), 4),
];

/// 大きさの決め方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// 書いた値に倍率を掛ける
    Scale,
    Pv,
    Rms,
}

impl Basis {
    pub const ALL: [Basis; 3] = [Basis::Scale, Basis::Pv, Basis::Rms];

    pub fn label(self) -> &'static str {
        match self {
            Basis::Scale => tr("Scale of the data"),
            Basis::Pv => "PV",
            Basis::Rms => "RMS",
        }
    }

    fn measure(self) -> Option<Measure> {
        match self {
            Basis::Scale => None,
            Basis::Pv => Some(Measure::Pv),
            Basis::Rms => Some(Measure::Rms),
        }
    }
}

/// 大きさの単位の選び
pub const UNITS: [SizeUnit; 3] = [SizeUnit::Um, SizeUnit::Wave, SizeUnit::Fringe];

pub fn unit_label(u: SizeUnit) -> &'static str {
    match u {
        SizeUnit::Um => "µm",
        SizeUnit::Wave => tr("waves"),
        SizeUnit::Fringe => tr("fringes (λ/2)"),
    }
}

/// 面の誤差の、欄に見せる値
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    pub on: bool,
    pub basis: Basis,
    /// 倍率か、大きさ（単位は `unit`）
    pub value: f64,
    pub unit: SizeUnit,
    /// 測った波長 [µm]
    pub wavelength: f64,
    /// 測る円の半径 [mm]（0 は自動）
    pub radius: f64,
    pub angle: f64,
    /// Zernike の項の数（項が無ければ None）
    pub terms: Option<usize>,
    pub fringe: bool,
    /// 測ったデータの説明（無ければ None）
    pub grid: Option<String>,
    /// 公差の不規則性がそのまま足した項があるか
    pub added: bool,
    /// 形がまだ無いか（測ったデータが無く、項の係数が全部 0）
    pub flat: bool,
}

/// 数の欄の、誤差の中の項目
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// 倍率か大きさ
    Value,
    Wavelength,
    Radius,
    Angle,
}

/// 数の欄 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num {
    pub item: Item,
    pub name: &'static str,
    pub hint: &'static str,
    pub unit: &'static str,
    pub step: Step,
    pub value: f64,
    /// 状態ごとに変えられる値の名前
    pub field: Option<&'static str>,
}

impl Num {
    /// 数の後ろに続けて書く単位
    pub fn suffix(&self) -> String {
        match self.unit {
            "" => String::new(),
            "°" => "°".into(),
            u => format!(" {u}"),
        }
    }
}

impl Figure {
    /// 出す数の欄（並びの順。波長は波・縞のとき、測る半径は大きさで決めるときだけ）
    pub fn nums(&self) -> Vec<Num> {
        let scale = self.basis == Basis::Scale;
        let num = |item, name, hint, unit, step, value, field| Num {
            item,
            name,
            hint,
            unit,
            step,
            value,
            field,
        };
        let mut v = vec![match scale {
            true => num(
                Item::Value,
                tr("Scale"),
                "",
                "",
                Step::Digits,
                self.value,
                Some("err_scale"),
            ),
            false => num(
                Item::Value,
                tr("Size"),
                "",
                unit_label(self.unit),
                Step::Digits,
                self.value,
                Some("err_size"),
            ),
        }];
        if !scale && self.unit != SizeUnit::Um {
            v.push(num(
                Item::Wavelength,
                tr("Test wavelength"),
                "",
                "µm",
                Step::Digits,
                self.wavelength,
                None,
            ));
        }
        if !scale {
            v.push(num(
                Item::Radius,
                tr("Radius measured over (0 = auto)"),
                tr("The size is measured inside this circle. 0 uses the normalization radius of the terms (data only: the circle inside the grid)"),
                "mm",
                Step::Digits,
                self.radius,
                None,
            ));
        }
        v.push(num(
            Item::Angle,
            tr("Angle"),
            tr("Turns the error about the vertex"),
            "°",
            Step::Offset,
            self.angle,
            Some("err_angle"),
        ));
        v
    }

    /// 数の欄 item を x に
    pub fn with_num(&self, item: Item, x: f64) -> Map<String, Value> {
        match item {
            Item::Value => with_value(self.basis, x),
            Item::Wavelength => with_wavelength(x),
            Item::Radius => with_radius(x),
            Item::Angle => with_angle(x),
        }
    }
}

/// 面のデータ d の面に誤差を足せるか（面の形で光を曲げる種類だけ）
pub fn takes(d: &Value) -> bool {
    let t = serde_json::from_value::<SurfType>(d["typ"].clone());
    t.is_ok_and(SurfType::takes_figure_error)
}

/// 面のデータ d の誤差（無ければ None）
pub fn figure(d: &Value) -> Option<Figure> {
    let e = &d[KEY];
    if !e.is_object() {
        return None;
    }
    let num = |v: &Value, or: f64| v.as_f64().unwrap_or(or);
    let size = &e["size"];
    let basis = match size["measure"].as_str() {
        Some("pv") => Basis::Pv,
        Some(_) => Basis::Rms,
        None => Basis::Scale,
    };
    let grid = &e["grid"];
    let z = &e["zernike"];
    Some(Figure {
        on: e["on"] != false,
        basis,
        value: match basis {
            Basis::Scale => num(&e["scale"], 1.0),
            _ => num(&size["value"], 0.0),
        },
        unit: serde_json::from_value(size["unit"].clone()).unwrap_or_default(),
        wavelength: num(&size["wavelength"], TEST_WAVE),
        radius: num(&size["radius"], 0.0),
        angle: num(&e["angle"], 0.0),
        terms: z.is_object().then(|| super::zern_coefs(z).len()),
        fringe: z["fringe"] == true,
        grid: grid.is_object().then(|| grid_text(grid)),
        added: e["added"].is_object(),
        flat: !grid.is_object()
            && !e["added"].is_object()
            && super::zern_coefs(z).iter().all(|c| *c == 0.0),
    })
}

/// 測ったデータの説明: ファイルの名前と、点の数・間隔
fn grid_text(g: &Value) -> String {
    let d = &g["data"];
    let n = |k: &str| d[k].as_u64().unwrap_or(0);
    let mm = |k: &str| lensbench_core::text::fmt_num(d[k].as_f64().unwrap_or(0.0));
    let text = trf(
        "{} × {} points, {} × {} mm apart",
        &[&n("nx"), &n("ny"), &mm("dx"), &mm("dy")],
    );
    match g["file"].as_str().unwrap_or_default() {
        "" => text,
        file => format!("{file} ({text})"),
    }
}

/// 誤差の項目 v だけを変える、面のデータの値
fn set(v: Value) -> Map<String, Value> {
    Map::from_iter([(KEY.to_string(), v)])
}

/// 効くか
pub fn with_on(on: bool) -> Map<String, Value> {
    set(json!({ "on": on }))
}

/// 角度 [deg]
fn with_angle(deg: f64) -> Map<String, Value> {
    set(json!({ "angle": deg }))
}

/// 倍率か大きさの値（今の決め方 basis の）
fn with_value(basis: Basis, x: f64) -> Map<String, Value> {
    set(match basis {
        Basis::Scale => json!({ "scale": x }),
        _ => json!({ "size": { "value": x } }),
    })
}

/// 測った波長 [µm]
fn with_wavelength(um: f64) -> Map<String, Value> {
    set(json!({ "size": { "wavelength": um } }))
}

/// 測る円の半径 [mm]（0 は自動）
fn with_radius(mm: f64) -> Map<String, Value> {
    let r = if mm > 0.0 { json!(mm) } else { Value::Null };
    set(json!({ "size": { "radius": r } }))
}

/// 面の誤差を外す
pub fn removed() -> Map<String, Value> {
    set(Value::Null)
}

/// 新しい誤差（ほかの項目は省いたときの値。前の誤差によらない）
fn fresh(part: Value) -> Map<String, Value> {
    set(figure_set(part))
}

/// 面のデータ d の面に足す、係数 coef の Zernike の項（Fringe の順。正規化半径はクリア半径）
fn terms(d: &Value, coef: &[f64]) -> Value {
    let semi = d["semi"].as_f64().filter(|x| x.is_finite() && *x > 0.0);
    json!({
        "fringe": true, "norm": semi.unwrap_or(1.0), "coef": coef,
        "extrapolate": true, "dx": 0.0, "dy": 0.0,
    })
}

/// 面のデータ d の誤差を、項 term（[`SHAPES`] の番号）だけの形で PV λ/4 に（前の誤差によらない）
pub fn with_shape(d: &Value, term: usize) -> Map<String, Value> {
    let mut coef = [0.0; NEW_TERMS];
    // 大きさは PV で決まるので、係数は 0 でなければよい
    coef[term - 1] = 1e-3;
    fresh(json!({
        "zernike": terms(d, &coef),
        "size": {
            "measure": "pv", "unit": "wave", "wavelength": TEST_WAVE, "value": NEW_SIZE,
        },
    }))
}

/// 形のボタンの説明
pub fn shape_hint() -> &'static str {
    tr("Sets this shape with a size of λ/4 PV at 0.6328 µm. Change the size and the angle below")
}

/// 面のデータ d に Zernike の項を足す（Fringe の順、係数 0。正規化半径はクリア半径）
pub fn with_terms(d: &Value) -> Map<String, Value> {
    let part = json!({ "zernike": terms(d, &[0.0; NEW_TERMS]) });
    match d[KEY].is_object() {
        true => set(part),
        false => fresh(part),
    }
}

/// 面のデータ d の誤差から、項 `zernike` か格子 `grid` を外す（ほかに何も無ければ誤差ごと）
pub fn without(d: &Value, item: &str) -> Map<String, Value> {
    let rest = ["zernike", "grid", "added"]
        .iter()
        .any(|k| *k != item && d[KEY][*k].is_object());
    match rest {
        true => set(json!({ item: null })),
        false => removed(),
    }
}

/// 測ったデータのファイル p を読んで、面のデータ d の誤差の格子にする
pub fn read_grid(d: &Value, p: &std::path::Path) -> Result<Map<String, Value>, String> {
    let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
    let text = lensbench_core::vfs::read_to_string(p).map_err(|e| format!("{name}: {e}"))?;
    with_grid(d, &name, &text)
}

/// 測ったデータの .DAT（名前 file、中身 text）を、面のデータ d の誤差の格子にする
fn with_grid(d: &Value, file: &str, text: &str) -> Result<Map<String, Value>, String> {
    let g = GridSag::from_dat(text).map_err(|e| format!("{file}: {e}"))?;
    let part = json!({ "grid": { "data": g, "file": file } });
    Ok(match d[KEY].is_object() {
        true => set(part),
        false => fresh(part),
    })
}

/// Zernike の欄（[`super::ZERN_NUMS`] など）の面の値の名前 key の変更 v を、面のデータ d の誤差の項に
pub fn with_term(d: &Value, key: &str, v: Value) -> Map<String, Value> {
    with_term_item(d, key.trim_start_matches("zern_"), v)
}

/// 面のデータ d の誤差の Zernike の項の、項目 item（`norm`・`dx`・`dy`・`extrapolate`・`coef`）を v に。項の全部を書く
/// （選んだほかの面の、項の無い誤差にも同じ項を付けられるように）
fn with_term_item(d: &Value, item: &str, v: Value) -> Map<String, Value> {
    let mut z = d[KEY]["zernike"].clone();
    z[item] = v;
    set(json!({ "zernike": z }))
}

fn read(d: &Value) -> Result<FigureError, String> {
    serde_json::from_value(d[KEY].clone()).map_err(|e| e.to_string())
}

/// Zernike の項の順を変える（同じ形の係数に直す）
pub fn with_order(d: &Value, fringe: bool) -> Result<Map<String, Value>, String> {
    let z: ZernSag =
        serde_json::from_value(d[KEY]["zernike"].clone()).map_err(|e| e.to_string())?;
    let z = z.with_order(fringe).map_err(|j| {
        trf(
            "{} has no term that matches Z{} of this surface. Set it to 0 first",
            &[&"Fringe", &j],
        )
    })?;
    Ok(set(json!({ "zernike": z })))
}

/// 大きさの決め方を変える（誤差の形も大きさも変わらない値にする）
pub fn with_basis(d: &Value, basis: Basis) -> Result<Map<String, Value>, String> {
    let e = read(d)?;
    let Some(m) = basis.measure() else {
        let x = number_in(&e, &json!({ "size": null }))?;
        return Ok(set(json!({ "size": null, "scale": x })));
    };
    let s = e.size();
    let mut size = json!({
        "measure": m, "unit": s.map_or(SizeUnit::Um, |s| s.unit),
        "wavelength": s.and_then(|s| s.wavelength), "radius": s.and_then(|s| s.radius),
    });
    size["value"] = json!(number_in(&e, &json!({ "size": size }))?);
    Ok(set(json!({ "size": size })))
}

/// 大きさの単位を変える（大きさは変えない）
pub fn with_unit(d: &Value, unit: SizeUnit) -> Result<Map<String, Value>, String> {
    let e = read(d)?;
    let Some(old) = e.size() else {
        return Ok(Map::new());
    };
    let mut new = *old;
    new.unit = unit;
    if unit != SizeUnit::Um {
        new.wavelength = old.wavelength.or(Some(TEST_WAVE));
    }
    let value = number_in(&e, &json!({ "size": new }))?;
    let mut size = json!({ "unit": unit, "value": value });
    if let Some(w) = new.wavelength {
        size["wavelength"] = json!(w);
    }
    Ok(set(json!({ "size": size })))
}

/// 大きさの決め方・単位を変える変更 data を、選んだほかの面に当てる形に: 数は面ごとに違うので書かず、面ごとに換算させる
/// （測る円もその面のまま）。ほかの変更はそのまま
pub fn for_others(data: &Map<String, Value>) -> Map<String, Value> {
    let mut data = data.clone();
    let Some(Value::Object(v)) = data.get_mut(KEY) else {
        return data;
    };
    if v.keys().any(|k| !matches!(k.as_str(), "size" | "scale")) {
        return data;
    }
    match v.get_mut("size") {
        Some(Value::Null) => {
            v.remove("scale");
        }
        Some(Value::Object(s)) if s.contains_key("measure") || s.contains_key("unit") => {
            s.remove("value");
            s.remove("radius");
        }
        _ => {}
    }
    data
}

/// 面のデータ d に、書いた値 v を重ねる
pub(super) fn overlay(d: &mut Value, v: &Value) {
    let now = Some(&d[KEY]).filter(|e| e.is_object());
    if let Ok(new) = figure_row(now, v, false) {
        d[KEY] = new;
    }
}

/// 面のデータ d の誤差の全部を書く値（前の誤差によらない）
pub fn whole(d: &Value) -> Value {
    figure_set(d[KEY].clone())
}

/// 誤差の変更 old の後に new を書けば、old は要らないか（old の変える項目を new が全部書き直す）
pub fn covers(new: &Value, old: &Value) -> bool {
    match (new, old) {
        (Value::Object(n), Value::Object(o)) => o
            .iter()
            .all(|(k, x)| n.get(k).is_some_and(|y| covers(y, x))),
        // 中の項目だけの変更は、外した項目を戻さない
        (Value::Object(_), Value::Null) => false,
        _ => true,
    }
}

/// 面のデータの変更 data のうち誤差を、今の面のデータ d に当てた全部の値に（変えた項目だけを読まない `set_surface_data` に
/// 渡すとき）
pub fn filled(d: &Value, data: &mut Map<String, Value>) {
    if let Some(v) = data.get_mut(KEY) {
        let mut d = json!({ KEY: d[KEY] });
        overlay(&mut d, v);
        *v = d[KEY].take();
    }
}

/// 面のデータの変更 data を、行 r の面にも当てられるか（何行かに同じ変更をするとき。誤差の一部だけの変更は、その値のある面だけ）
pub fn fits(r: &Row, data: &Map<String, Value>) -> bool {
    let Some(v) = data.get(KEY) else { return true };
    let new = v.get("on").is_some() && (v.get("zernike").or(v.get("grid"))).is_some();
    match (&r.err, v) {
        // 誤差の全体
        _ if new => {
            lensbench_core::edit::surf_type_parse(&r.typ).is_ok_and(SurfType::takes_figure_error)
        }
        // 測り方の無い大きさの値は、大きさで決めている誤差だけ
        (Some(e), v) if v["size"].is_object() && v["size"].get("measure").is_none() => {
            e.size.is_some()
        }
        (Some(e), v) if v.get("scale").is_some() && v.get("size").is_none() => e.scale.is_some(),
        (e, _) => e.is_some(),
    }
}

/// 測ったデータを読むボタンの表示名と説明
pub fn load_label() -> &'static str {
    tr("Load measured data…")
}

pub fn load_hint() -> &'static str {
    tr("Reads the sag of a Grid Sag .DAT file (OpticStudio). z of the data is along z of the surface")
}

/// 公差の不規則性の項があるときの断り書き
pub fn added_note() -> &'static str {
    tr("This error also has terms added by a tolerance (irregularity). Edit them in All fields (JSON)")
}

/// 大きさの決め方の欄の名前
pub fn basis_name() -> &'static str {
    tr("Size given by")
}

/// 誤差を効かせる印の表示名
pub fn on_label() -> &'static str {
    tr("Apply the figure error")
}

/// 誤差の欄の説明（面の矢高の量で、近軸の量には入らない）
pub fn about() -> &'static str {
    tr("A sag error added to the surface shape, whatever the surface type. All real rays see it; paraxial values (focal length, solves, pupils) keep the design shape. Sizes are of the surface, not of the wavefront")
}

/// 項の順の選びの名前（Fringe か）
pub const ORDERS: [(bool, &str); 2] = [(true, "Fringe"), (false, "Standard")];
