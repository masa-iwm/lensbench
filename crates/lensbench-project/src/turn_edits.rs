//! 面の上書きを、ブロックを裏返した（y 軸のまわりに 180° 回した）向きの番号と値に直す。群の反転
//! （[`crate::doc_ops::DocOp::ReverseGroup`]）、向き（`reversed`）を基本と変える状態、そこで見ている面への書き込みが、同じ決まりを使う。
//!
//! `surface_edits` の番号と符号は、ブロックの基本の向きで光が当たる順のもの。状態の並びも基本の向きで書くので、上書きは
//! どの状態でも同じ面に付く。

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::biconic::{term_powers, XyPoly};
use lensbench_core::freeform::zern_odd_x;
use lensbench_core::param::Kind;
use serde_json::{json, Map, Value};

use crate::doc_ops::{find_block, DocOp};
use crate::state_picks::StatePick;
use crate::surface_edit::{type_in, SurfaceEdit};
use crate::value_at::{FaceAt, ValueAt};
use crate::{Block, LensSource, Project, State, SurfAperture};

/// 面の欄を裏返したときの扱い
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Turn {
    /// 値はそのまま、面の番号だけ変わる
    Same,
    /// 符号が変わる
    Odd,
    /// 面の後の間隔のもの（番号が 1 つずれる）
    Gap,
}

/// 面の欄・変数の種類 key の扱い（裏返した値に書けない欄は None）
pub(crate) fn field_turn(key: &str) -> Option<Turn> {
    let asph = |k: &str| {
        k.strip_prefix('a')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    // 位相の項は、x の向きだけが変わる
    if let Ok(Kind::Phase(k)) = Kind::parse(key) {
        let (i, _) = term_powers(k as usize);
        return Some(if i.is_multiple_of(2) {
            Turn::Same
        } else {
            Turn::Odd
        });
    }
    // XY 多項式の項は、z の符号と x の向きが変わる（x の奇数次の項は 2 回変わって元のまま）
    if let Ok(Kind::Xy(k)) = Kind::parse(key) {
        let (i, _) = term_powers(k as usize);
        return Some(if i.is_multiple_of(2) {
            Turn::Odd
        } else {
            Turn::Same
        });
    }
    Some(match key {
        "cx" | "rx" => Turn::Odd,
        // 溝は x に平行なので、y 軸のまわりの 180° で変わらない
        "lines" | "order" => Turn::Same,
        "kx" => Turn::Same,
        "radius" | "r" | "c" | "curv" | "asph" | "dx" | "tx" | "tz" => Turn::Odd,
        k if asph(k) => Turn::Odd,
        "conic" | "k" | "coating" | "semi" | "mech" | "chip" | "ignore" | "comment" | "density"
        | "scatter" | "reflectance" | "dy" | "ty" | "errsize" | "errscale" | "erron"
        | "figure_error_on" | "figure_error_size" | "figure_error_scale" => Turn::Same,
        "errangle" | "figure_error_angle" => Turn::Odd,
        "t" | "thick" | "thickness" | "medium" | "dn" | "disp" | "nd" | "vd" | "dpgf" | "tce" => {
            Turn::Gap
        }
        _ => return None,
    })
}

/// [`field_turn`] で、`asph` の項の名前（`a4` など）は面の係数の並びの読み方 kind で決める
pub(crate) fn kind_turn(key: &str, kind: Option<Coefs>) -> Option<Turn> {
    match (Kind::parse(key), kind) {
        (Ok(Kind::Asph(i)), Some(c)) if !c.asph_odd(i.into()) => Some(Turn::Same),
        _ => field_turn(key),
    }
}

/// 番号 i の面（n 枚の並び）の、扱い turn の欄の新しい番号。最後の面の後の間隔には行き先が無い
pub(crate) fn face_to(i: usize, n: usize, turn: Turn) -> Option<usize> {
    match turn {
        Turn::Gap => n.checked_sub(i + 2),
        _ => n.checked_sub(i + 1),
    }
}

/// [`face_to`] で、最後の面の後の間隔（玉の外のブロックの終わりまでの空気で、裏返しても動かない）はその場に残す
fn face_in_place(i: usize, n: usize, turn: Turn) -> Option<usize> {
    match turn {
        Turn::Gap if i + 1 == n => Some(i),
        _ => face_to(i, n, turn),
    }
}

/// 面の種類で決まる、係数の並び（`asph`・Zernike の項）の読み方。裏返したとき、項ごとに符号が変わるかが違う
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Coefs {
    /// `asph` は冪の係数（標準面・非球面など。Zernike の項は無い）
    #[default]
    Power,
    /// Zernike の項は Fringe の並び
    Fringe,
    /// Zernike の項は Standard の並び
    Standard,
    /// `asph` は平面の傾き [tan α, tan β]
    Tilted,
    /// `asph` は Irregular の [偏心 x・y, 傾き x・y, Zs, Za, Zc, 角度]
    Irregular,
}

impl Coefs {
    fn zernike(fringe: bool) -> Coefs {
        match fringe {
            true => Coefs::Fringe,
            false => Coefs::Standard,
        }
    }

    /// Zernike の項の値 v（`fringe` に並びを書いたもの）から
    pub fn of_fringe(v: &Value) -> Option<Coefs> {
        v["fringe"].as_bool().map(Coefs::zernike)
    }

    /// 面の種類の名前（[`lensbench_core::edit::surf_type_name`]）から
    pub fn of_type(name: &str) -> Coefs {
        match name {
            "FZERNSAG" => Coefs::Fringe,
            "SZERNSAG" => Coefs::Standard,
            "TILTSURF" => Coefs::Tilted,
            "IRREGULA" => Coefs::Irregular,
            _ => Coefs::Power,
        }
    }

    /// 面の書式の種類（`shape`）の名前から
    pub(crate) fn of_shape(name: &str) -> Coefs {
        match name {
            "zernike_fringe" => Coefs::Fringe,
            "zernike_standard" => Coefs::Standard,
            "tilted" => Coefs::Tilted,
            "irregular" => Coefs::Irregular,
            _ => Coefs::Power,
        }
    }

    /// Zernike の項が Fringe の並びか（Zernike の項が無ければ None）
    fn fringe(self) -> Option<bool> {
        match self {
            Coefs::Fringe => Some(true),
            Coefs::Standard => Some(false),
            _ => None,
        }
    }

    /// `asph` の i 番目の値が、裏返すと符号の変わるものか（z を裏返して x を映したときの
    /// [`lensbench_core::surface::Surface::flip_z`]・`mirror_x` と同じ）
    pub(crate) fn asph_odd(self, i: usize) -> bool {
        match self {
            Coefs::Tilted => i == 1,
            // 偏心 y と傾き y だけがそのまま
            Coefs::Irregular => i != 1 && i != 3,
            _ => true,
        }
    }

    /// 光が逆向きに進む所（前のミラーの数が奇数）で、`asph` の i 番目の値の符号が変わるか（z だけを裏返す
    /// [`lensbench_core::surface::Surface::flip_z`] と同じ）
    fn asph_back(self, i: usize) -> bool {
        self != Coefs::Irregular || lensbench_core::form::irregular_z_odd(i)
    }

    /// `asph` の値（idx が無ければ並びの全部が同じとみる）の、系の値と、ブロックを光が進む向きの値の符号の比。s は曲率の比
    pub fn asph_sign(self, idx: Option<usize>, s: f64) -> f64 {
        match idx {
            Some(i) if !self.asph_back(i) => 1.0,
            _ => s,
        }
    }

    /// `asph` の並び a を、系の値とブロックを光が進む向きの値の間で直す（[`Coefs::asph_sign`]。どちらの向きも同じ）
    pub fn asph_signed(self, a: &mut [f64], s: f64) {
        for (i, x) in a.iter_mut().enumerate() {
            *x *= self.asph_sign(Some(i), s);
        }
    }
}

/// 面の係数の並びの読み方（分からなければ None）。並びの読み方が値に書いてないときに引く
type Kinds<'a> = &'a dyn Fn(Terms) -> Option<Coefs>;

/// 係数の並びの持ち主
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Terms {
    /// 面の形
    Shape,
    /// 面の誤差
    Figure,
    /// 面の誤差に足した項
    Added,
}

/// 数か数の並びの符号を変える（自動・無限大の文字、null はそのまま。-0 にしない）
pub(crate) fn negate(v: &Value) -> Value {
    match v {
        Value::Array(a) => a.iter().map(negate).collect(),
        v => v.as_f64().map_or_else(|| v.clone(), |x| json!(0.0 - x)),
    }
}

/// `asph` の並びを裏返す（種類が分からなければ冪の係数として読む）
fn turn_asph(v: &Value, kind: Option<Coefs>) -> Value {
    let Some(a) = v.as_array() else {
        return v.clone();
    };
    let kind = kind.unwrap_or(Coefs::Power);
    let one = |(i, x): (usize, &Value)| match kind.asph_odd(i) {
        true => negate(x),
        false => x.clone(),
    };
    a.iter().enumerate().map(one).collect()
}

/// Zernike の係数の並びを裏返す（z の符号と x の向きが変わるので、x の偶の項の符号が変わる）
fn turn_coef(v: &Value, kind: Option<Coefs>) -> Option<Value> {
    let a = v.as_array()?;
    if a.iter().all(|x| x.as_f64() == Some(0.0)) {
        return Some(v.clone());
    }
    let fringe = kind?.fringe()?;
    let one = |(i, x): (usize, &Value)| match zern_odd_x(i + 1, fringe) {
        true => x.clone(),
        false => negate(x),
    };
    Some(a.iter().enumerate().map(one).collect())
}

/// `zernike` の書いた項目を裏返す
fn turn_zernike(v: &Value, kind: Option<Coefs>) -> Option<Value> {
    let Some(o) = v.as_object() else {
        return Some(v.clone());
    };
    let own = o.get("fringe").and_then(Value::as_bool);
    let kind = own.map(Coefs::zernike).or(kind);
    let mut o = o.clone();
    for (k, x) in &mut o {
        match k.as_str() {
            "coef" if !x.is_null() => *x = turn_coef(x, kind)?,
            "dx" => *x = negate(x),
            _ => {}
        }
    }
    Some(Value::Object(o))
}

/// `biconic`・`toroid` の上書きを裏返す（x の向きの曲率の符号が変わる）
fn turn_biconic(v: &Value) -> Value {
    let mut v = v.clone();
    for (k, x) in v.as_object_mut().into_iter().flatten() {
        if k != "conic_x" {
            *x = negate(x);
        }
    }
    v
}

/// 項の並び（[x の次数, y の次数, 係数]）のうち、x の次数が even の項の符号を変える
fn turn_terms(v: Option<&mut Value>, even: bool) {
    for t in v.and_then(Value::as_array_mut).into_iter().flatten() {
        if t[0].as_u64().is_some_and(|i| i.is_multiple_of(2) == even) {
            t[2] = negate(&t[2]);
        }
    }
}

/// 項の係数の並びのうち、x の次数が even の項の符号を変える
fn turn_poly(v: &Value, even: bool) -> Option<Value> {
    let a: Option<Vec<f64>> = v.as_array()?.iter().map(Value::as_f64).collect();
    let mut p = XyPoly::new(1.0, a?).ok()?;
    if even {
        p.negate();
    }
    p.mirror_x();
    Some(p.coef().iter().map(|x| json!(x + 0.0)).collect())
}

/// Jones 行列（実部・虚部を並べた 2×2）を裏返す: 逆向きに通るので転置、x の向きが変わるので対角でない成分の符号が変わる
fn turn_jones(v: &Value) -> Option<Value> {
    let m = v.as_array().filter(|m| m.len() == 8)?;
    let at = [0, 1, 4, 5, 2, 3, 6, 7];
    let one = |(i, j): (usize, usize)| match (2..6).contains(&i) {
        true => negate(&m[j]),
        false => m[j].clone(),
    };
    Some(at.into_iter().enumerate().map(one).collect())
}

/// `action` の上書きを裏返す。溝・次数・理想レンズの焦点距離はそのまま、位相は x の奇数次の項の符号が変わる
fn turn_action(v: &Value) -> Option<Value> {
    let known = ["grating", "binary1", "binary2", "paraxial", "jones"];
    let o = v.as_object()?;
    if !o.keys().all(|k| known.contains(&k.as_str())) {
        return None;
    }
    let mut v = v.clone();
    turn_terms(v.pointer_mut("/binary1/phase/terms"), false);
    if let Some(m) = v.pointer_mut("/jones/matrix") {
        *m = turn_jones(m)?;
    }
    Some(v)
}

/// `figure_error` の上書き（書いた項目だけ）を裏返す（z の符号と x の向きが変わる）
fn turn_figure(v: &Value, kinds: Kinds) -> Option<Value> {
    use lensbench_core::freeform::GridSag;
    let mut v = v.clone();
    for (k, x) in v.as_object_mut().into_iter().flatten() {
        if x.is_null() {
            continue;
        }
        match k.as_str() {
            "angle" => *x = negate(x),
            "zernike" => *x = turn_zernike(x, kinds(Terms::Figure))?,
            "added" => *x = turn_zernike(x, kinds(Terms::Added))?,
            "grid" => {
                let mut g: GridSag = serde_json::from_value(x["data"].clone()).ok()?;
                g.negate();
                g.mirror_x();
                x["data"] = serde_json::to_value(g).ok()?;
            }
            _ => {}
        }
    }
    Some(v)
}

/// 開口を x について映す
pub(crate) fn mirror_aperture(a: &mut SurfAperture) -> Result<(), String> {
    match a {
        SurfAperture::Circular { dx, hole_dx, .. } => {
            *hole_dx = 0.0 - *hole_dx;
            *dx = 0.0 - *dx;
        }
        SurfAperture::Spider { arms, .. } if *arms % 2 == 1 => {
            return Err("a spider aperture with an odd number of arms can't be reversed".into())
        }
        SurfAperture::Rect { dx, .. }
        | SurfAperture::Ellipse { dx, .. }
        | SurfAperture::Obscuration { dx, .. }
        | SurfAperture::Spider { dx, .. } => *dx = 0.0 - *dx,
        SurfAperture::Floating { .. } => {}
    }
    Ok(())
}

pub(crate) fn mirror_aperture_value(v: &Value) -> Result<Value, String> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let mut a: SurfAperture = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    mirror_aperture(&mut a)?;
    serde_json::to_value(a).map_err(|e| e.to_string())
}

/// 面の鍵 key（[`crate::surface_edit::SET_KEYS`]）の値 v を裏返したもの。裏返せなければ理由か、空の文
fn turned_value(key: &str, v: &Value, kinds: Kinds) -> Result<(Turn, Value), String> {
    let no = String::new;
    Ok(match (key, field_turn(key)) {
        ("aperture", _) => (Turn::Same, mirror_aperture_value(v)?),
        ("shape", _) => (Turn::Same, v.clone()),
        ("asph", _) => (Turn::Odd, turn_asph(v, kinds(Terms::Shape))),
        ("biconic" | "toroid", _) => (Turn::Same, turn_biconic(v)),
        ("xy", _) => {
            let mut v = v.clone();
            turn_terms(v.get_mut("terms"), true);
            (Turn::Same, v)
        }
        ("zernike", _) => {
            let v = turn_zernike(v, kinds(Terms::Shape)).ok_or_else(no)?;
            (Turn::Same, v)
        }
        ("action", _) => (Turn::Same, turn_action(v).ok_or_else(no)?),
        ("figure_error", _) => (Turn::Same, turn_figure(v, kinds).ok_or_else(no)?),
        (_, Some(Turn::Odd)) => (Turn::Odd, negate(v)),
        (_, Some(t)) => (t, v.clone()),
        (_, None) => return Err(no()),
    })
}

/// 系の面の値の名前 field（[`crate::surface_edit::set_to_fields`] の値と、面の表の `ap`・`err_`・`semi_auto`）の、n 枚の並びの
/// 面 i の値 v を、裏返した向きの番号と値に。直せなければ None
pub fn turned_field(
    field: &str,
    i: usize,
    n: usize,
    v: &Value,
    kinds: Kinds,
) -> Option<(usize, Value)> {
    let j = turned_face(field, i, n)?;
    let v = match field {
        "r" | "c" | "cx" | "bic_cx" | "zern_dx" | "err_angle" => negate(v),
        "asph" => turn_asph(v, kinds(Terms::Shape)),
        "zern_coef" => turn_coef(v, kinds(Terms::Shape))?,
        "err_added" => turn_coef(v, kinds(Terms::Added))?,
        "xy_coef" => turn_poly(v, true)?,
        "binary1_coef" => turn_poly(v, false)?,
        "jones" => turn_jones(v)?,
        "aperture" => mirror_aperture_value(v).ok()?,
        "figure_error" => turn_figure(v, kinds)?,
        "before" | "after" => return None,
        _ => v.clone(),
    };
    Some((j, v))
}

/// ピックアップの面の欄 field（[`crate::state_picks`]。並びの値の 1 つなら番号 index）の、n 枚の並びの面 i の値 v を、裏返した
/// 向きの番号と値に。直せなければ None
pub(crate) fn turned_pick(
    (field, index): (&str, Option<usize>),
    i: usize,
    n: usize,
    v: &Value,
    kinds: Kinds,
) -> Option<(usize, Value)> {
    let (turn, v) = match (field, index) {
        ("zernike_coef", Some(k)) => match zern_odd_x(k + 1, kinds(Terms::Shape)?.fringe()?) {
            true => (Turn::Same, v.clone()),
            false => (Turn::Same, negate(v)),
        },
        ("asph", Some(k)) => match kinds(Terms::Shape).is_none_or(|c| c.asph_odd(k)) {
            true => (Turn::Odd, negate(v)),
            false => (Turn::Same, v.clone()),
        },
        ("zernike_coef", None) => (Turn::Same, turn_coef(v, kinds(Terms::Shape))?),
        ("zernike_norm" | "grating_lines" | "grating_order", _) => (Turn::Same, v.clone()),
        ("binary1", _) => {
            let mut v = v.clone();
            turn_terms(v.get_mut("terms"), false);
            (Turn::Same, v)
        }
        _ => turned_value(field, v, kinds).ok()?,
    };
    Some((face_in_place(i, n, turn)?, v))
}

/// 系の面の値の名前 field の、n 枚の並びの面 i の、裏返した向きの番号（[`turned_field`]）
pub fn turned_face(field: &str, i: usize, n: usize) -> Option<usize> {
    let gap = ["t", "material", "medium", "nd", "vd", "dpgf", "dn", "disp"].contains(&field);
    face_in_place(i, n, if gap { Turn::Gap } else { Turn::Same })
}

/// 面 i の上書き list が替える種類（[`type_in`]）の、係数の並びの読み方
pub(crate) fn kind_in(list: &[SurfaceEdit], i: usize) -> Option<Coefs> {
    (list.iter().rev())
        .filter(|e| e.surface == i && !e.coordbrk)
        .find_map(|e| Some(Coefs::of_type(&type_in(&e.set)?)))
}

/// 面の係数の並び: 読み方と、ブロックを光が進む向きの `asph` の値
pub type FaceCoefs = (Coefs, Vec<f64>);

/// 裏返した（y 軸のまわりに 180° 回した）面の並び
pub(crate) fn turned_face_coefs((kind, mut a): FaceCoefs) -> FaceCoefs {
    for (_, x) in a.iter_mut().enumerate().filter(|(k, _)| kind.asph_odd(*k)) {
        *x = 0.0 - *x;
    }
    (kind, a)
}

/// 種類も分かっている並び（[`with_kept`] の source）
pub(crate) fn known((kind, a): FaceCoefs) -> (Option<Coefs>, Vec<f64>) {
    (Some(kind), a)
}

/// 系の面 j の並び（前の鏡の数で符号を直す）
pub(crate) fn face_coefs(s: &lensbench_core::System, j: usize) -> FaceCoefs {
    let signs = crate::surface_edit::signs_at(s, j);
    let mut a = s.surfaces[j].asph().to_vec();
    signs.coefs.asph_signed(&mut a, signs.c);
    (signs.coefs, a)
}

/// 上書き e が `asph` の数を書く（消すのも）か
fn has_numbers(e: &SurfaceEdit) -> bool {
    let empty = |v: &Value| v.as_array().is_some_and(Vec::is_empty);
    e.set.get("asph").is_some_and(|v| !empty(v))
}

/// 上書き list が種類だけを替える（`asph` の数を書かない）面の番号と、最後の種類の上書きの位置・当てる順の種類
fn type_only(list: &[SurfaceEdit]) -> Vec<(usize, usize, Vec<String>)> {
    let given = |i: usize| {
        let of = |e: &&SurfaceEdit| e.surface == i && !e.coordbrk;
        list.iter().filter(of).any(has_numbers)
    };
    let mut out: BTreeMap<usize, (usize, Vec<String>)> = BTreeMap::new();
    for (at, e) in list.iter().enumerate().filter(|(_, e)| !e.coordbrk) {
        if let Some(t) = type_in(&e.set) {
            let x = out.entry(e.surface).or_default();
            x.0 = at;
            x.1.push(t);
        }
    }
    (out.into_iter())
        .filter(|(i, _)| !given(*i))
        .map(|(i, (at, t))| (i, at, t))
        .collect()
}

/// 上書き list に、種類だけを替える上書きがあるか（[`with_kept`] が中身の面の値を要る）
pub(crate) fn keeps_numbers(list: &[SurfaceEdit]) -> bool {
    !type_only(list).is_empty()
}

/// 種類だけを替える上書きは、中身の面の `asph` の数を残す。裏返したときに符号の変わる項が前後の種類で違えば、中身を
/// 裏返した数では合わないので、残る数を上書きに書く（それから [`turned_edits`] で裏返す）。source は、list と同じ向きの中身の面の
/// 並び（分からなければ None で、そのまま。前の種類だけが分からなければ、残る数をいつも書く）
pub(crate) fn with_kept(
    list: &[SurfaceEdit],
    source: &dyn Fn(usize) -> Option<(Option<Coefs>, Vec<f64>)>,
) -> Vec<SurfaceEdit> {
    let mut out = list.to_vec();
    for (i, at, names) in type_only(list) {
        let Some((was, a)) = source(i) else {
            continue;
        };
        let mut d = lensbench_core::surface::Surface::default();
        // 途中の種類が数を持てなければ、そこで消えている
        let mut first = Some(a);
        for t in (names.iter()).filter_map(|n| lensbench_core::edit::surf_type_parse(n).ok()) {
            d.set_type(t);
            if let Some(a) = first.take() {
                d.set_asph(a);
            }
        }
        let now = names.last().map_or(Coefs::Power, |n| Coefs::of_type(n));
        let differs = |(k, x): (usize, &f64)| {
            *x != 0.0 && was.is_none_or(|c| c.asph_odd(k) != now.asph_odd(k))
        };
        if !d.asph().iter().enumerate().any(differs) {
            continue;
        }
        let set = &mut out[at].set;
        // 数のある `asph` だけでは種類が替わらない
        if set.contains_key("asph") {
            set.insert("shape".into(), json!("standard"));
        }
        set.insert("asph".into(), json!(d.asph()));
    }
    out
}

/// n 枚の面のブロックの上書き list を、裏返した向きの番号と値に直す（2 回直すと元に戻る）。place なら最後の面の後の間隔は
/// その場に残し、そうでなければ誤り。kinds は、番号 i の面の係数の並びの読み方（list の種類で分からないとき）
pub fn turned_edits(
    list: &[SurfaceEdit],
    n: usize,
    place: bool,
    kinds: &dyn Fn(usize, Terms) -> Option<Coefs>,
) -> Result<Vec<SurfaceEdit>, String> {
    let mut out: Vec<SurfaceEdit> = Vec::new();
    for e in list {
        let i = e.surface;
        if e.coordbrk {
            return Err("an edited coordinate break can't be reversed".into());
        }
        let of = |t: Terms| {
            let own = (t == Terms::Shape).then(|| kind_in(list, i)).flatten();
            own.or_else(|| kinds(i, t))
        };
        // 間隔の値は別の面へ移るので、1 つの上書きが 2 つになる
        let mut parts: [(usize, Map<String, Value>); 2] = Default::default();
        for (k, x) in &e.set {
            let no = || format!("the edit of {k} on surface {i} can't be reversed");
            let (turn, x) = turned_value(k, x, &of).map_err(|why| match why.is_empty() {
                true => no(),
                false => why,
            })?;
            let to = if place { face_in_place } else { face_to };
            let j = to(i, n, turn).ok_or_else(no)?;
            let part = &mut parts[usize::from(turn == Turn::Gap)];
            part.0 = j;
            part.1.insert(k.clone(), x);
        }
        for (surface, set) in parts {
            if !set.is_empty() {
                out.push(SurfaceEdit {
                    surface,
                    coordbrk: false,
                    set,
                });
            }
        }
    }
    Ok(out)
}

impl Block {
    /// 裏返して置いてあるか（`reversed`）
    pub fn is_reversed(&self) -> bool {
        matches!(
            self,
            Block::Lens { reversed: true, .. } | Block::Import { reversed: true, .. }
        )
    }

    /// 中身に直接書いた面の数（座標ブレークを除く）。カタログ・ファイルの玉など、読まないと分からないものは None
    pub fn written_faces(&self) -> Option<usize> {
        let Block::Lens {
            source: LensSource::Surfaces { surfaces },
            ..
        } = self
        else {
            return None;
        };
        let real = surfaces.iter().filter(|q| q.coordinate_break.is_none());
        Some(real.count())
    }

    /// 中身に直接書いた面 i（今の向きで光が当たる順）の行
    fn written_row(&self, i: usize) -> Option<&crate::SurfSpec> {
        let Block::Lens {
            source: LensSource::Surfaces { surfaces },
            reversed,
            ..
        } = self
        else {
            return None;
        };
        let real: Vec<_> = (surfaces.iter())
            .filter(|q| q.coordinate_break.is_none())
            .collect();
        let k = if *reversed {
            real.len().checked_sub(i + 1)?
        } else {
            i
        };
        real.get(k).copied()
    }

    /// 中身に直接書いた面 i（今の向きで光が当たる順）の、今の向きの係数の並び
    pub(crate) fn written_coefs(&self, i: usize) -> Option<FaceCoefs> {
        let q = self.written_row(i)?;
        let kind = self.written_kind(i, Terms::Shape)?;
        let a = match kind {
            Coefs::Tilted => q.tilted.unwrap_or_default().tan.to_vec(),
            Coefs::Irregular => {
                let x = q.irregular.unwrap_or_default();
                let ([dx, dy], [tx, ty]) = (x.decenter, x.tilt);
                vec![dx, dy, tx, ty, x.zs, x.za, x.zc, x.angle]
            }
            _ => q.asph.clone(),
        };
        Some(match self.is_reversed() {
            true => turned_face_coefs((kind, a)),
            false => (kind, a),
        })
    }

    /// 種類だけを替える上書きに、中身から残る `asph` の数を書く（[`with_kept`]。上書きは今の向きの番号と値のもの）。
    /// 中身と離して、反対の向きの上書きにするときに使う
    pub fn keep_numbers(&mut self) {
        let Some(list) = self.faces().map(|f| &f.surface_edits) else {
            return;
        };
        let v = with_kept(list, &|i| self.written_coefs(i).map(known));
        if let Some(f) = self.faces_mut() {
            f.surface_edits = v;
        }
    }

    /// 中身に直接書いた面 i（今の向きで光が当たる順）の、係数の並びの読み方
    pub fn written_kind(&self, i: usize, of: Terms) -> Option<Coefs> {
        use crate::surface::ShapeKind as S;
        let q = self.written_row(i)?;
        let error = || q.figure_error.as_ref();
        match of {
            Terms::Shape => Some(match q.shape {
                S::ZernikeFringe => Coefs::Fringe,
                S::ZernikeStandard => Coefs::Standard,
                S::Tilted => Coefs::Tilted,
                S::Irregular => Coefs::Irregular,
                _ => Coefs::Power,
            }),
            Terms::Figure => Some(Coefs::zernike(error()?.zern()?.fringe)),
            Terms::Added => Some(Coefs::zernike(error()?.added()?.fringe)),
        }
    }

    /// [`Project::with_state`] が向きを変えたまま、まだ直していない面の上書きを、n 枚の面の今の向きの番号と値に直す
    pub fn settle_edits(&mut self, n: usize) -> Result<(), String> {
        if way(self).1 {
            self.turn_based(n)?;
            if let Some(f) = self.faces_mut() {
                f.edits_turned = false;
            }
        }
        Ok(())
    }

    /// 基本の向きで書いたままの面の上書きを、もう裏返してある n 枚の面の番号と値に直す
    fn turn_based(&mut self, n: usize) -> Result<(), String> {
        // 中身の面は今の向きで数えるので、上書きの番号とは反対から
        if let Some(list) = self.faces().map(|f| &f.surface_edits) {
            let row = |i: usize| self.written_coefs(n.checked_sub(i + 1)?);
            let v = with_kept(list, &|i| row(i).map(|x| known(turned_face_coefs(x))));
            if let Some(f) = self.faces_mut() {
                f.surface_edits = v;
            }
        }
        self.turn_list(n, &|b, i, t| b.written_kind(n.checked_sub(i + 1)?, t))
    }

    /// 今の向きの面の上書きを、n 枚の面を裏返した向きの番号と値に直す（[`turned_edits`]）
    pub fn turn_edits(&mut self, n: usize) -> Result<(), String> {
        self.turn_list(n, &|b, i, t| b.written_kind(i, t))
    }

    fn turn_list(
        &mut self,
        n: usize,
        kinds: &dyn Fn(&Block, usize, Terms) -> Option<Coefs>,
    ) -> Result<(), String> {
        let Some(list) = self.faces().map(|f| &f.surface_edits) else {
            return Ok(());
        };
        let v = turned_edits(list, n, true, &|i, t| kinds(self, i, t))?;
        if let Some(f) = self.faces_mut() {
            f.surface_edits = v;
        }
        Ok(())
    }
}

/// 状態がブロック b の向きを、was から変えた。面の上書きは基本の向きで書いてあるので、今の向きに直す。面の数を読まないと
/// 分からないものは印を付け、系を組むときに直す（[`settle`]）
pub(crate) fn turned_by_state(b: &mut Block, was: (bool, bool)) {
    let (reversed, pending) = was;
    let turned = pending != (b.is_reversed() != reversed);
    let done = turned && (b.written_faces()).is_some_and(|n| b.turn_based(n).is_ok());
    if let Some(f) = b.faces_mut() {
        f.edits_turned = turned && !done && !f.surface_edits.is_empty();
    }
}

/// ブロック b の向きと、まだ直していない上書きの印（[`turned_by_state`] に渡す）
pub(crate) fn way(b: &Block) -> (bool, bool) {
    let pending = b.faces().is_some_and(|f| f.edits_turned);
    (b.is_reversed(), pending)
}

fn pending(blocks: &[Block]) -> bool {
    (blocks.iter()).any(|b| way(b).1 || crate::model::kids(b).into_iter().any(|k| pending(k)))
}

/// [`Project::with_state`] で向きの変わったカタログ・ファイルの玉の面の上書きを、面の数を読んで今の向きの番号に直す
pub fn settle<'p>(
    p: &'p Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
) -> lensbench_core::Result<Cow<'p, Project>> {
    if !pending(&p.blocks) {
        return Ok(Cow::Borrowed(p));
    }
    let mut q = p.clone();
    settle_in(&mut q.blocks, p, env, cache)?;
    Ok(Cow::Owned(q))
}

fn settle_in(
    blocks: &mut [Block],
    p: &Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
) -> lensbench_core::Result<()> {
    for b in blocks {
        if way(b).1 {
            let (n, table) = measured(b, p, env, cache)?;
            let id = crate::block_id(b).to_string();
            if let Some(f) = b.faces_mut() {
                let kinds = |i: usize, t: Terms| table.get(i)?.0[t as usize];
                let list = with_kept(&f.surface_edits, &|i| Some(known(table.get(i)?.1.clone())));
                f.surface_edits = turned_edits(&list, n, true, &kinds)
                    .map_err(|e| format!("surface_edits: block {id}: {e}"))?;
                f.edits_turned = false;
            }
        }
        match b {
            Block::Group { blocks, .. } => settle_in(blocks, p, env, cache)?,
            Block::Splitter { spec, .. } => {
                let k = &mut spec.ports;
                for v in [&mut k.b, &mut k.c, &mut k.d] {
                    settle_in(v, p, env, cache)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// 系の面 d の、係数の並びの読み方
pub fn kind_of(d: &lensbench_core::surface::Surface, of: Terms) -> Option<Coefs> {
    let e = d.figure_error.as_ref();
    let z = match of {
        Terms::Shape => {
            let name = lensbench_core::edit::surf_type_name(d.typ());
            return Some(Coefs::of_type(name));
        }
        Terms::Figure => e?.zern(),
        Terms::Added => e?.added(),
    };
    z.map(|z| Coefs::zernike(z.fringe))
}

/// 面ごとの係数の並びの読み方（[`Terms`] の順）と、`asph` の並び
type Table = Vec<([Option<Coefs>; 3], FaceCoefs)>;

/// ブロック b だけを上書き無しで組んで数えた面の数と、基本の向き（今と反対）の番号の面の係数の並び
fn measured(
    b: &Block,
    p: &Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
) -> lensbench_core::Result<(usize, Table)> {
    let mut one = b.clone();
    *one.faces_mut().ok_or("no surfaces")? = crate::FaceMods::default();
    if let Some(x) = one.place_mut() {
        *x = crate::Place::default();
    }
    if let Block::Lens { at, .. } = &mut one {
        *at = None;
    }
    let mut q: Project = serde_json::from_value(json!({
        "blocks": [{ "type": "stop", "semi": 1.0 }],
        "wavelengths": p.wavelengths,
        "aperture": p.aperture,
    }))
    .map_err(|e| e.to_string())?;
    // 玉のガラス・膜を読む設定
    q.glass_catalogs = p.glass_catalogs.clone();
    q.coatings = p.coatings.clone();
    q.coating_file = p.coating_file.clone();
    q.coating_tables = p.coating_tables.clone();
    q.glass_template = p.glass_template;
    q.glass_stand_ins = p.glass_stand_ins.clone();
    q.environment = p.environment;
    q.blocks.push(one);
    let o = crate::ExpandOpts {
        cache,
        ..crate::ExpandOpts::default()
    };
    let x = crate::expand(&q, env, &o)?;
    let s = &x.system;
    let kinds: Table = (2..s.image())
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .map(|j| {
            let of = |t| kind_of(&s.surfaces[j], t);
            let kinds = [Terms::Shape, Terms::Figure, Terms::Added].map(of);
            (kinds, turned_face_coefs(face_coefs(s, j)))
        })
        .rev()
        .collect();
    Ok((kinds.len(), kinds))
}

/// 状態で向きが変わるブロックの id（基本の文書 p、状態か光束の名前 state）
pub fn turned_ids(p: &Project, state: Option<&str>) -> BTreeSet<String> {
    let Some(st) = state.and_then(|n| p.state_of(n)) else {
        return BTreeSet::new();
    };
    let picked = st.picks.iter().filter_map(|k| match &k.to {
        ValueAt::Item(i) if i.item == "reversed" => Some(&i.block),
        _ => None,
    });
    (st.set.keys().chain(picked))
        .filter(|id| turned_by(p, st, id))
        .cloned()
        .collect()
}

/// 状態 st が、文書 p のブロック id の向き（`reversed`）を、値かピックアップで基本と変えるか
pub fn turned_by(p: &Project, st: &State, id: &str) -> bool {
    let Some(b) = find_block(&p.blocks, id) else {
        return false;
    };
    let picks =
        |k: &StatePick| matches!(&k.to, ValueAt::Item(i) if i.block == id && i.item == "reversed");
    // ピックアップは状態の値の後に当たる
    let to = if st.picks.iter().any(picks) {
        let q = p.state_only(&st.name).ok();
        q.and_then(|q| Some(find_block(&q.blocks, id)?.is_reversed()))
    } else {
        st.set.get(id).and_then(|m| m.get("reversed")?.as_bool())
    };
    to.is_some_and(|r| b.is_reversed() != r)
}

/// 状態 st の面のピックアップのうち、ブロック id の面を指すものを、id の n 枚の面を裏返した向きに直した並び（無ければ None）。
/// kinds は、番号 i の面の係数の並びの読み方
fn turned_picks(
    st: &State,
    id: &str,
    n: impl Fn(&str) -> Result<usize, String>,
    kinds: &dyn Fn(usize, Terms) -> Option<Coefs>,
) -> Result<Option<Vec<StatePick>>, String> {
    let here = |v: &ValueAt| v.block() == Some(id);
    let inside = |v: &ValueAt| matches!(v, ValueAt::Item(i) if i.item.split('/').next() == Some("surface_edits"));
    let mut out = st.picks.clone();
    let mut any = false;
    for k in &mut out {
        let src = k.src().clone();
        let no = || format!("state {}: a pickup of {} can't be reversed", st.name, k.to);
        if (here(&k.to) && inside(&k.to)) || (here(&src) && inside(&src)) {
            return Err(no());
        }
        let face = |v: &ValueAt| match v {
            ValueAt::Face(f) if f.block == id => Some(f.clone()),
            _ => None,
        };
        let (to, from) = (face(&k.to), face(&src));
        if to.is_none() && from.is_none() {
            continue;
        }
        any = true;
        // まとめた値は、同じ欄どうしなら両方が同じように裏返る
        let whole = |f: &FaceAt| {
            let many = [
                "asph",
                "zernike_coef",
                "biconic",
                "xy",
                "binary1",
                "aperture",
            ];
            f.index.is_none() && many.contains(&f.field.as_str())
        };
        if [&to, &from].into_iter().flatten().any(whole) {
            let same = |a: &FaceAt, b: &FaceAt| a.field == b.field && a.index == b.index;
            if !matches!((&to, &from), (Some(a), Some(b)) if same(a, b)) {
                return Err(no());
            }
        }
        // 番号を直し、数の符号が変わるかを返す
        let turn = |f: &FaceAt, state: &str| -> Result<(ValueAt, bool), String> {
            let n = n(state)?;
            if whole(f) {
                let surface = face_to(f.surface, n, Turn::Same).ok_or_else(no)?;
                return Ok((
                    ValueAt::Face(FaceAt {
                        surface,
                        ..f.clone()
                    }),
                    false,
                ));
            }
            let of = |t| kinds(f.surface, t);
            let (surface, one) =
                turned_pick((&f.field, f.index), f.surface, n, &json!(1.0), &of).ok_or_else(no)?;
            let odd = one.as_f64().is_some_and(|x| x < 0.0);
            Ok((
                ValueAt::Face(FaceAt {
                    surface,
                    ..f.clone()
                }),
                odd,
            ))
        };
        let own_src = k.src.is_some();
        let (mut odd_to, mut odd_from) = (false, false);
        let (mut new_to, mut new_src) = (k.to.clone(), src.clone());
        if let Some(f) = &to {
            (new_to, odd_to) = turn(f, &st.name)?;
        }
        if let Some(f) = &from {
            (new_src, odd_from) = turn(f, &k.from)?;
        }
        if odd_to != odd_from {
            k.scale = 0.0 - k.scale;
        }
        if odd_to {
            k.offset = 0.0 - k.offset;
        }
        k.to = new_to;
        k.src = (own_src || new_src != k.to).then_some(new_src);
    }
    Ok(any.then_some(out))
}

/// ブロック id の基本の向きを反対にする操作。面の上書きと面のピックアップは基本の向きで書いてあるので、基本と全部の状態の
/// ものを一緒に裏返す（どれも同じ面に付いたままで、自分で向きを書いている状態は変わらない）。見ている状態 state の系での、
/// 光が当たる順の面の並び（上書きの後のもの。値もその向き）を shown に渡す（中身に面を書いた玉では使わない）。面の数が分からず、直せない値があれば誤り
pub fn turn_base(
    p: &Project,
    id: &str,
    (state, shown): (Option<&str>, Option<&[FaceCoefs]>),
) -> Result<Vec<DocOp>, String> {
    let b = find_block(&p.blocks, id).ok_or_else(|| format!("no block {id}"))?;
    let here = state.and_then(|n| p.state_of(n));
    let own_source = |st: &State| st.set.get(id).is_some_and(|m| m.contains_key("source"));
    // 基本の向きで光が当たる順の並び
    let mut shown: Option<Vec<FaceCoefs>> = shown.filter(|v| !v.is_empty()).map(<[_]>::to_vec);
    if let Some(v) = shown
        .as_mut()
        .filter(|_| here.is_some_and(|s| turned_by(p, s, id)))
    {
        v.reverse();
        for x in v {
            *x = turned_face_coefs(std::mem::take(x));
        }
    }
    // 見ている系で種類を上書きした面は、中身の種類が分からない
    let set = here.and_then(|s| s.set.get(id)?.get("surface_edits"));
    let set = set.and_then(|v| serde_json::from_value::<Vec<SurfaceEdit>>(v.clone()).ok());
    let list = (set.as_deref()).or(b.faces().map(|f| &f.surface_edits[..]));
    let own_kind = |i: usize| kind_in(list.unwrap_or_default(), i).is_some();
    let unknown = || {
        format!(
            "the number of surfaces of {id} is not known, so its surface edits can't be reversed"
        )
    };
    // 状態 st（None は基本）の中身のブロックと、面の数
    let of = |st: Option<&State>| -> Result<(Cow<Block>, usize), String> {
        let st = st.filter(|s| own_source(s));
        let c = match st {
            Some(s) => {
                let q = p.state_only(&s.name).map_err(|e| e.to_string())?;
                Cow::Owned(find_block(&q.blocks, id).ok_or_else(unknown)?.clone())
            }
            None => Cow::Borrowed(b),
        };
        let same = here.filter(|s| own_source(s)).map(|s| &s.name) == st.map(|s| &s.name);
        let known = shown.as_ref().filter(|_| same).map(Vec::len);
        let n = c.written_faces().or(known).ok_or_else(unknown)?;
        Ok((c, n))
    };
    let kind = |st: Option<&State>, i: usize, t: Terms| {
        let (c, n) = of(st).ok()?;
        if c.written_faces().is_some() {
            // 行の並びは、その中身の今の向きで数える
            let j = if c.is_reversed() == b.is_reversed() {
                i
            } else {
                n.checked_sub(i + 1)?
            };
            return c.written_kind(j, t);
        }
        (shown.as_ref())
            .filter(|_| t == Terms::Shape && !own_kind(i))?
            .get(i)
            .map(|x| x.0)
    };
    // 中身の面の、b の向きの係数の並び
    let row = |st: Option<&State>, i: usize| {
        let (c, n) = of(st).ok()?;
        if c.written_faces().is_none() {
            // 見ている系で種類だけを替えた面は、残った数だけが分かる
            let (kind, a) = shown.as_ref()?.get(i)?.clone();
            let list = list.unwrap_or_default();
            let given = list
                .iter()
                .any(|e| e.surface == i && !e.coordbrk && has_numbers(e));
            return (!given).then(|| ((!own_kind(i)).then_some(kind), a));
        }
        if c.is_reversed() == b.is_reversed() {
            return c.written_coefs(i).map(known);
        }
        (c.written_coefs(n.checked_sub(i + 1)?)).map(|x| known(turned_face_coefs(x)))
    };
    let turned = |list: &Value, st: Option<&State>| -> Result<Value, String> {
        let list: Vec<SurfaceEdit> =
            serde_json::from_value(list.clone()).map_err(|e| e.to_string())?;
        if list.is_empty() {
            return Ok(json!([]));
        }
        let (_, n) = of(st)?;
        // 種類は、この並びに無ければ中身の面から（状態の並びは基本の並びと置き換わるので、基本の上書きの種類は効かない）
        let list = with_kept(&list, &|i| row(st, i));
        let v = turned_edits(&list, n, true, &|i, t| kind(st, i, t))?;
        serde_json::to_value(v).map_err(|e| e.to_string())
    };
    let mut fields = Map::new();
    let on = match b.is_reversed() {
        true => Value::Null,
        false => Value::from(true),
    };
    fields.insert("reversed".into(), on);
    let edits = b
        .faces()
        .map(|f| &f.surface_edits)
        .filter(|v| !v.is_empty());
    if let Some(v) = edits {
        let v = serde_json::to_value(v).map_err(|e| e.to_string())?;
        fields.insert("surface_edits".into(), turned(&v, None)?);
    }
    let mut ops = vec![DocOp::SetBlock {
        block: id.to_string(),
        fields,
    }];
    for st in &p.states {
        if let Some(v) = st.set.get(id).and_then(|m| m.get("surface_edits")) {
            let new = turned(v, Some(st))?;
            // 同じ値でも書く（基本の変更を状態へ写す操作が、基本と同じになった並びを消すため）
            ops.push(DocOp::SetState {
                state: st.name.clone(),
                block: Some(id.to_string()),
                fields: Map::from_iter([("surface_edits".to_string(), new)]),
                rows: None,
            });
        }
        let count = |name: &str| of(p.states.iter().find(|s| s.name == name)).map(|x| x.1);
        let kinds = |i: usize, t: Terms| {
            let own = |v: &[SurfaceEdit]| (t == Terms::Shape).then(|| kind_in(v, i)).flatten();
            let set = st.set.get(id).and_then(|m| m.get("surface_edits"));
            let set = set.and_then(|v| serde_json::from_value::<Vec<SurfaceEdit>>(v.clone()).ok());
            let list = set.as_deref().or(b.faces().map(|f| &f.surface_edits[..]));
            list.and_then(own).or_else(|| kind(Some(st), i, t))
        };
        if let Some(picks) = turned_picks(st, id, count, &kinds)? {
            ops.push(DocOp::SetPicks {
                state: st.name.clone(),
                picks,
            });
        }
    }
    Ok(ops)
}
