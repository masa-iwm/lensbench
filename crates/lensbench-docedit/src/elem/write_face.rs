//! レンズデータの表で変えた面の値を、要素の中身に書く（文書モデル）。中身が面そのものの要素（自作の玉・
//! 平板・鏡・絞り・面の並び）は欄を書き換え（平板の半径は 2 面で 1 つの欄なので面ごとには上書き）、中身を変えない要素（カタログの玉・.zmx の玉・取り込み・BS・書けない
//! ブロック）と、欄で書けない値だけ面の上書き（`edits`）にする

use super::*;
use crate::face_items::{is_figure, join_figure, FIGURE};
use lensbench_core::material::Material;

/// 面の曲率半径の値（数・null・{"$f": "inf"}）。平面は 0
fn radius_of(v: &Value) -> Option<f64> {
    match v {
        Value::Null => Some(0.0),
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("inf" | "-inf") => Some(0.0),
            _ => None,
        },
        _ => v.as_f64().map(|r| if r.is_finite() { r } else { 0.0 }),
    }
}

/// 面の表の 1 行に値 key を書く。書けたか
fn write_row(row: &mut SurfRow, key: &str, v: &Value, sign: f64) -> bool {
    // 面の誤差は面の種類と別の項目なので、どの種類の面の行にも書ける
    if key == FIGURE {
        return row.kind == SurfKind::Standard && write_figure(row, v, sign);
    }
    // 欄で値を変えられない面（Grid Sag・反射の回折格子など）は、どの値も上書きにする
    if row.special() {
        return false;
    }
    // クリア半径は標準でない面（偏光子・波長板・Jones）の行にも書く（数も auto も同じ所に）
    if key == "semi" {
        return write_semi(row, v);
    }
    if row.kind != SurfKind::Standard {
        return false;
    }
    let act = act_of(&row.more);
    match key {
        // 理想レンズは形を、回折格子は非球面の係数を持たない
        "r" | "c" | "k" | "asph" if act == Some("paraxial") => false,
        "asph" if act == Some("grating") => false,
        "r" => radius_of(v).map(|r| row.radius = sign * r).is_some(),
        // 曲率（0 は平面: 半径 0 の約束）
        "c" => v
            .as_f64()
            .map(|c| row.radius = if c == 0.0 { 0.0 } else { sign / c })
            .is_some(),
        "k" => v.as_f64().map(|k| row.conic = k).is_some(),
        "semi_auto" => v.as_bool().map(|b| row.semi_auto = b).is_some(),
        // 欄の無い SurfSpec の値（more）。空にすると外す
        "comment" | "coating" => match v {
            Value::String(t) => {
                set_more(row, key, (!t.is_empty()).then(|| json!(t)));
                true
            }
            Value::Null => {
                set_more(row, key, None);
                true
            }
            _ => false,
        },
        // 半径の光学濃度の表（null で外す）
        "density" => match v {
            Value::Array(_) => {
                set_more(row, key, Some(v.clone()));
                true
            }
            Value::Null => {
                set_more(row, key, None);
                true
            }
            _ => false,
        },
        // 非球面の係数（反転した玉では形が逆なので符号も逆）
        "asph" if !row.is_biconic() => match v {
            Value::Array(a) => {
                let Some(c) = a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>() else {
                    return false;
                };
                let c: Vec<f64> = c.iter().map(|x| sign * x).collect();
                set_more(row, "asph", c.iter().any(|x| *x != 0.0).then(|| json!(c)));
                true
            }
            Value::Null => {
                set_more(row, "asph", None);
                true
            }
            _ => false,
        },
        // トロイダルの x の曲率
        "cx" if row.more.get("shape").and_then(Value::as_str) == Some("toroid") => (v.as_f64())
            .map(|c| set_more(row, "toroid", Some(json!({ "cx": sign * c + 0.0 }))))
            .is_some(),
        "type" => v.as_str().is_some_and(|t| write_type(row, t)),
        k if k.starts_with("zern_") && row.is_zernike() => write_zern(row, k, v, sign),
        k if row.is_biconic() && k.starts_with("bic_") => write_x_section(row, k, v, sign),
        k if row.is_biconic() && k.starts_with("xy_") => write_xy(row, k, v, sign),
        k => act.is_some_and(|a| write_act(row, a, k, v, sign)),
    }
}

/// 面の誤差の値 v（書いた項目だけ）を面の行に書く。足りない項目があって読めなければ書かない
fn write_figure(row: &mut SurfRow, v: &Value, sign: f64) -> bool {
    let now = row.more.get(FIGURE);
    // 反転した玉では、見ている形は y 軸のまわりに 180° 回した形
    let Ok(v) = lensbench_project::surface_edit::figure_row(now, v, sign < 0.0) else {
        return false;
    };
    set_more(row, FIGURE, (!v.is_null()).then_some(v));
    true
}

/// 面の行のクリア半径を書く: 数なら固定、"auto" なら自動（数を書いたときと同じく行に書く）
fn write_semi(row: &mut SurfRow, v: &Value) -> bool {
    if v == "auto" {
        row.semi_auto = true;
        return true;
    }
    v.as_f64()
        .filter(|s| *s >= 0.0)
        .map(|s| {
            row.semi = s;
            row.semi_auto = false;
        })
        .is_some()
}

/// more の鍵 k を v にする（None なら外す）
fn set_more(row: &mut SurfRow, k: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            row.more.insert(k.into(), v);
        }
        None => {
            row.more.remove(k);
        }
    }
}

/// モデルガラスの数の、面の値の名前（nd・νd・ΔPgF）
pub const MODEL_NUMS: [&str; 3] = ["nd", "vd", "dpgf"];

/// 材料の字 glass がモデルガラスなら、数 key（[`MODEL_NUMS`]）を v にした字
pub(crate) fn glass_with(glass: &str, key: &str, v: &Value) -> Option<String> {
    let mut m = Material::parse(glass);
    m.set_model(key, v.as_f64()?).then(|| m.name())
}

/// 面の後の値（厚さ・ガラス）を行に書く。書けたか
fn write_after(row: &mut SurfRow, key: &str, v: &Value) -> bool {
    if row.special() {
        return false;
    }
    match key {
        "t" => v.as_f64().map(|t| row.t = t).is_some(),
        "material" => match v {
            Value::Null => {
                row.glass.clear();
                true
            }
            Value::String(s) => {
                row.glass = s.trim().to_string();
                true
            }
            _ => false,
        },
        "nd" | "vd" | "dpgf" => match glass_with(&row.glass, key, v) {
            Some(g) => {
                row.glass = g;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// 面の種類ごとの値の、名前の頭
const KIND_VALUES: [&str; 6] = ["zern_", "bic_", "xy_", "grating_", "binary", "focal"];

/// 値 field を書くと、同じ面の前の上書き old が要らなくなるか（材料を替えると、前の材料の数だけの上書きも。面の種類を
/// 替えると、前の種類の Zernike の項・x の向きの断面・XY 多項式・回折・理想レンズの焦点距離・トロイダルの x の曲率の上書きも）
pub(crate) fn replaced(field: &str, old: &str) -> bool {
    old == field
        || (field == "material" && MODEL_NUMS.contains(&old))
        || (field == "type" && (old == "cx" || KIND_VALUES.iter().any(|p| old.starts_with(p))))
}

/// 面の種類を ty（.zmx の名前）に替えたら外す値か: 前の種類だけの値（[`replaced`]）と、ty が持てなければ非球面の係数
pub(crate) fn dropped_by_type(ty: &Value, old: &str) -> bool {
    let holds_asph = || {
        let t = lensbench_core::edit::surf_type_parse(ty.as_str().unwrap_or_default());
        t.is_ok_and(|t| {
            let mut d = lensbench_core::surface::Surface::default();
            d.set_type(t);
            d.asph_mut().is_some()
        })
    };
    replaced("type", old) || (old == "asph" && !holds_asph())
}

/// 面の誤差の値 field に value を書くと、面の誤差の前の上書き old が無くなるか: 誤差を外せば全部、大きさ（`size`）と倍率
/// （`scale`）は一方だけ
fn figure_replaced(field: &str, value: &Value, old: &str) -> bool {
    match (field, old) {
        ("err_size", "err_scale") | ("err_scale", "err_size") => true,
        (FIGURE, _) if value.is_null() => is_figure(old),
        (FIGURE, "err_size") => value.get("size").is_some_and(Value::is_null),
        (FIGURE, "err_scale") => value.get("size").is_some_and(Value::is_object),
        (FIGURE, "err_added") => value.get("added").is_some(),
        _ => false,
    }
}

/// 値 field に value を書くと、前の上書き old が無くなるか
pub(crate) fn replaced_by(field: &str, value: &Value, old: &str) -> bool {
    replaced(field, old)
        || figure_replaced(field, value, old)
        || (field == "type" && dropped_by_type(value, old))
}

/// Zernike の項の値 key（`zern_` の名前）を面の行に書く（項の無い行には項を作る。正規化半径は 0 のままでは組めない）
fn write_zern(row: &mut SurfRow, key: &str, v: &Value, sign: f64) -> bool {
    use lensbench_core::freeform::ZernSag;
    let fringe = row.more.get("shape").and_then(Value::as_str) == Some("zernike_fringe");
    let mut z = match row.more.get("zernike") {
        None => ZernSag::new(fringe, 0.0, Vec::new(), true),
        Some(z) => match serde_json::from_value(z.clone()) {
            Ok(z) => z,
            Err(_) => return false,
        },
    };
    // 反転した玉では、見ている形は y 軸のまわりに 180° 回した形
    let turn = |z: &mut ZernSag| {
        if sign < 0.0 {
            z.negate();
            z.mirror_x();
        }
    };
    turn(&mut z);
    let ok = match (key, v, v.as_f64()) {
        ("zern_coef", Value::Array(a), _) => {
            let a: Option<Vec<f64>> = a.iter().map(Value::as_f64).collect();
            a.map(|a| z.coef = a).is_some()
        }
        ("zern_extrapolate", Value::Bool(b), _) => {
            z.extrapolate = *b;
            true
        }
        ("zern_norm", _, Some(x)) => {
            z.norm = x;
            true
        }
        ("zern_dx", _, Some(x)) => {
            z.dx = x;
            true
        }
        ("zern_dy", _, Some(x)) => {
            z.dy = x;
            true
        }
        _ => false,
    };
    if !ok {
        return false;
    }
    turn(&mut z);
    // -0 を文書に残さない
    z.coef.iter_mut().for_each(|a| *a += 0.0);
    z.dx += 0.0;
    let Ok(v) = serde_json::to_value(&z) else {
        return false;
    };
    set_more(row, "zernike", Some(v));
    true
}

/// バイコーニックの面の x の向きの断面の値 key（`bic_` の名前）を面の行に書く（断面の無い行では、もう一方の値は y の向き
/// の値から始める）
fn write_x_section(row: &mut SurfRow, key: &str, v: &Value, sign: f64) -> bool {
    let c = if row.radius != 0.0 {
        1.0 / row.radius
    } else {
        0.0
    };
    let of = |b: &Value| {
        let num = |k: &str| b.get(k).and_then(Value::as_f64);
        let cx = num("cx").or_else(|| num("radius_x").filter(|r| *r != 0.0).map(|r| 1.0 / r));
        [cx.unwrap_or(0.0), num("conic_x").unwrap_or(0.0)]
    };
    let [mut cx, mut kx] = row.more.get("biconic").map_or([c, row.conic], of);
    match (key, v.as_f64(), v.as_bool()) {
        // y の向きと同じ
        ("bic_free", _, Some(false)) => {
            set_more(row, "biconic", None);
            return true;
        }
        ("bic_free", _, Some(true)) => {}
        ("bic_cx", Some(x), _) => cx = sign * x + 0.0,
        ("bic_kx", Some(x), _) => kx = x,
        _ => return false,
    }
    set_more(row, "biconic", Some(json!({ "cx": cx, "conic_x": kx })));
    true
}

/// XY 多項式の値 key（`xy_` の名前）を面の行に書く（項の無い行には項を作る。正規化半径は書くまでクリア半径）
fn write_xy(row: &mut SurfRow, key: &str, v: &Value, sign: f64) -> bool {
    use lensbench_core::biconic::XyPoly;
    let semi = if row.semi > 0.0 { row.semi } else { 1.0 };
    let now = match row.more.get("xy") {
        None => XyPoly::new(semi, Vec::new()),
        Some(p) => serde_json::from_value(p.clone()).map_err(|e| e.to_string()),
    };
    let Ok(now) = now else {
        return false;
    };
    let new = match (key, v, v.as_f64()) {
        ("xy_norm", _, Some(x)) => XyPoly::new(x, now.coef().to_vec()),
        ("xy_coef", Value::Array(a), _) => {
            let Some(a) = a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>() else {
                return false;
            };
            // 反転した玉では、見ている形は y 軸のまわりに 180° 回した形
            XyPoly::new(now.norm(), a).map(|mut p| {
                if sign < 0.0 {
                    p.negate();
                    p.mirror_x();
                }
                p
            })
        }
        _ => return false,
    };
    let Some(v) = new.ok().and_then(|p| serde_json::to_value(p).ok()) else {
        return false;
    };
    set_more(row, "xy", Some(v));
    true
}

/// 値も面の行に書ける形（行の `shape`）と、種類の名前（.zmx の名前）
const ROW_SHAPES: &[(&str, &str)] = &[
    ("odd_asphere", "ODDASPHE"),
    ("toroid", "TOROIDAL"),
    ("zernike_standard", "SZERNSAG"),
    ("zernike_fringe", "FZERNSAG"),
    ("biconic_xy", "BICONICXY"),
];

/// 値も面の行に書ける働き（行の `action` の鍵）と、種類の名前（.zmx の名前）
const ROW_ACTS: [(&str, &str); 4] = [
    ("paraxial", "PARAXIAL"),
    ("binary2", "BINARY_2"),
    ("binary1", "BINARY_1"),
    ("grating", "DGRATING"),
];

/// 行の値を変えられる働き（[`ROW_ACTS`]。反射してから働く面は除く）があれば、その名前
pub(super) fn act_of(row: &serde_json::Map<String, Value>) -> Option<&'static str> {
    let a = row.get("action")?;
    let (k, _) = ROW_ACTS.iter().find(|(k, _)| a.get(k).is_some())?;
    (a[k].get("mirror") != Some(&Value::Bool(true))).then_some(*k)
}

/// 働き act の値 key を面の行に書く。位相の項は、裏返した玉では x について奇数次の項の符号が逆（焦点距離・溝・次数は同じ）
fn write_act(row: &mut SurfRow, act: &str, key: &str, v: &Value, sign: f64) -> bool {
    use lensbench_core::biconic::XyPoly;
    let at = match (act, key) {
        ("paraxial", "focal") => "/paraxial/f",
        ("grating", "grating_lines") => "/grating/lines_per_mm",
        ("grating", "grating_order") => "/grating/order",
        ("binary1", "binary1_order") => "/binary1/phase/order",
        ("binary1", "binary1_norm") => "/binary1/phase/norm",
        ("binary1", "binary1_coef") => "/binary1/phase/terms",
        ("binary2", "binary2_order") => "/binary2/phase/order",
        _ => return false,
    };
    let v = if key == "binary1_coef" {
        let a = v.as_array().into_iter().flatten().map(Value::as_f64);
        let p = a.collect::<Option<Vec<f64>>>().map(|a| XyPoly::new(1.0, a));
        let Some(Ok(mut p)) = p else {
            return false;
        };
        if sign < 0.0 {
            p.mirror_x();
        }
        json!(p.terms().collect::<Vec<_>>())
    } else {
        match v.as_f64() {
            Some(x) if key != "binary1_norm" || x > 0.0 => json!(x),
            _ => return false,
        }
    };
    // 位相の無い Binary 1・2 の面には書く所が無い
    let Some((at, last)) = at.rsplit_once('/') else {
        return false;
    };
    let action = row.more.get_mut("action");
    let Some(o) = action.and_then(|a| a.pointer_mut(at)?.as_object_mut()) else {
        return false;
    };
    o.insert(last.into(), v);
    true
}

/// 種類を決める働き（反射のほか: 理想レンズ・回折の位相・フレネルなど）が行にあるか
fn acts(row: &serde_json::Map<String, Value>) -> bool {
    (row.get("action")).is_some_and(|a| !a.is_null() && a.as_str() != Some("reflect"))
}

/// 面の行 row（SurfSpec の JSON）の種類の名前（値も行に書ける種類だけ）
pub(crate) fn row_type(row: &Value) -> Option<&'static str> {
    if let Some(o) = row.as_object().filter(|o| acts(o)) {
        let act = act_of(o)?;
        return ROW_ACTS.iter().find(|x| x.0 == act).map(|x| x.1);
    }
    match row.get("shape").and_then(Value::as_str) {
        None | Some("standard") if row.get("asph").is_some_and(|a| !a.is_null()) => {
            Some("EVENASPH")
        }
        None | Some("standard") => Some("STANDARD"),
        Some(shape) => (ROW_SHAPES.iter().find(|x| x.0 == shape)).map(|x| x.1),
    }
}

/// 面の種類 t（.zmx の名前）を面の行に書く。書けるのは、値も行に書ける形（標準・偶数次非球面・Odd Asphere・トロイダル・
/// Zernike・バイコーニック）と働き（回折格子・Binary 1・理想レンズ）の間の替えだけ。行に書いた種類は面に付いて動くので、
/// レンズの向きを変える状態でも同じ面に効く（上書きは光が当たる順の番号に効く）。項の値は続けて書く（[`write_zern`]・
/// [`write_xy`]・[`write_act`]）
fn write_type(row: &mut SurfRow, t: &str) -> bool {
    let act = act_of(&row.more);
    if act.is_none() && acts(&row.more) {
        return false;
    }
    let shape = ROW_SHAPES.iter().find(|(_, n)| *n == t).map(|x| x.0);
    let new = match t {
        "STANDARD" | "EVENASPH" => None,
        _ if shape.is_some() => None,
        "DGRATING" => Some(("grating", json!({ "lines_per_mm": 0.0, "order": 1.0 }))),
        // 正規化半径の初めの値は、クリア半径
        "BINARY_1" => {
            let norm = if row.semi > 0.0 { row.semi } else { 1.0 };
            let phase = json!({ "order": 1.0, "norm": norm, "terms": [] });
            Some(("binary1", json!({ "phase": phase })))
        }
        "PARAXIAL" => Some(("paraxial", json!({ "f": 0.0 }))),
        // Binary 2 の位相はここでは作れない
        "BINARY_2" if act == Some("binary2") => return true,
        _ => return false,
    };
    if row.more.get("shape").and_then(Value::as_str) != shape {
        // 前の種類・前の順の係数は、新しい種類の値を書くまで残さない
        for k in ["shape", "zernike", "biconic", "xy", "toroid"] {
            set_more(row, k, None);
        }
        set_more(row, "shape", shape.map(|s| json!(s)));
    }
    if act != new.as_ref().map(|x| x.0) {
        set_more(row, "action", new.map(|(k, v)| json!({ k: v })));
    }
    match t {
        "PARAXIAL" => {
            (row.radius, row.conic) = (0.0, 0.0);
            set_more(row, "asph", None);
        }
        "STANDARD" | "BICONICXY" | "DGRATING" => set_more(row, "asph", None),
        "EVENASPH" => {
            row.more.entry("asph").or_insert_with(|| json!([0.0]));
        }
        _ => {}
    }
    true
}

/// 面の値を書く（レンズデータの表から）・面を足す・消す・番号の付け替え（要素のブロック [`lensbench_project::Block`] に）
pub trait WriteFace {
    /// 面の値の上書きを足す（同じ面・同じ値の前の上書きは置き換える）
    fn set_edit(&mut self, surface: usize, field: &str, value: Value);
    /// 基本の面 surface の値 field の上書き
    fn base_edit(&self, surface: usize, field: &str) -> Option<Value>;
    /// 要素の面 rel（座標ブレークを除いた番号、系の並びの向き）の値 key を変える。中身に書けなければ面の上書き。
    /// 上書きでも書けない値（カタログの玉・取り込みの面を、上書きで書けない種類にするなど）は誤りで、何も変えない
    fn write_face(&mut self, rel: usize, key: &str, value: Value) -> Result<(), String>;
    /// 面の上書きのうち、keep でなくて中身に書けるものを中身に移す
    fn bake_edits(&mut self, keep: &dyn Fn(&SurfEdit) -> bool);
    /// 向きを変える状態で見ている要素に f を当てる: turned なら反対向きにして f を当て、向きを戻す。面の上書き・絞り・
    /// 操作の番号（光が当たる順）は変えないので、f の中の番号は見ている並びのもの
    fn seen<T>(&mut self, turned: bool, f: impl FnOnce(&mut Self) -> T) -> T
    where
        Self: Sized;
    /// [`WriteFace::seen`] と同じで、面の上書き・絞り・操作の番号も同じ面を指すように付け替える（面を足す・消すとき）
    fn seen_faces<T>(&mut self, turned: bool, f: impl FnOnce(&mut Self) -> T) -> T
    where
        Self: Sized;
    /// 中身（種類ごとの欄）に書く。書けたか
    fn write_source(&mut self, rel: usize, key: &str, v: &Value) -> bool;
    /// 自作の玉の面に書く。反転した玉は、系の面 rel が面の表の後ろから rel 番目（半径の符号も逆）
    fn write_lens(&mut self, rel: usize, key: &str, v: &Value) -> bool;

    /// 要素に面を足す（レンズデータの表の挿入）。pos は系の並びの向きで、足す面の前にある要素の面の数
    /// （座標ブレークを除く）。足した面は厚さ 0 の平面で、前後と同じ媒質にするので系は変わらない
    fn insert_rows(&mut self, pos: usize) -> Result<(), String>;
    /// 要素の面 rel（系の並びの向き、座標ブレークを除く）を消す（レンズデータの表の削除）
    fn delete_rows(&mut self, rel: usize) -> Result<(), String>;
    /// 面を足す（[`Self::insert_rows`]）。この要素の面の上書き・絞り・ソルブ・ピックアップは番号をずらして残す
    fn insert_face(&mut self, pos: usize) -> Result<(), String>;
    /// 面 rel の写し（値と面の上書き）をすぐ後ろに足す。絞り・ソルブ・ピックアップは写さない
    fn copy_face(&mut self, rel: usize) -> Result<(), String>;
    /// 面を消す（[`Self::delete_rows`]）。消した面の上書き・操作は外し、後ろの面の番号を詰める
    fn delete_face(&mut self, rel: usize) -> Result<(), String>;
    /// この要素の面（座標ブレークを除く番号）を map で付け替える。None になった面の上書き・操作は外す
    fn shift_faces(&mut self, map: &dyn Fn(usize) -> Option<usize>);
    /// 面の並びの行ごとの座標ブレークか
    fn cb_rows(&self) -> Vec<bool>;
    /// 面の並びの行を足した（add）・消した（del）・種類を変えた後に、前の行の種類 before から番号を付け替える。
    /// 変わったらその付け替え
    fn rows_changed(
        &mut self,
        before: &[bool],
        add: Option<usize>,
        del: Option<usize>,
    ) -> Option<RowRemap>;
    /// この要素の面・座標ブレークの番号を m で付け替える（上書き・ピックアップ・絞り・自分の面の操作）。
    /// ほかの要素からの参照は文書の操作（`renumber_surfaces`）が付け替える
    fn shift_rows(&mut self, m: &RowRemap);
}

/// 面の上書きを 1 つ足す（[`WriteFace::set_edit`]）
fn put_edit(b: &mut Block, surface: usize, field: &str, value: Value) {
    b.with_edits(|v| put_item(v, surface, field, value));
}

/// 面の上書きの並び v に、面 surface の値 field を書く（要らなくなる前の上書きは外す）。面の誤差は書いた項目だけなので、
/// 前の上書きに重ねる
pub(crate) fn put_item(v: &mut Vec<SurfEdit>, surface: usize, field: &str, value: Value) {
    let old = (v.iter()).find(|e| field == FIGURE && e.surface == surface && e.field == FIGURE);
    let new = match old {
        Some(e) => lensbench_project::surface_edit::figure_joined(&e.value, &value),
        None => value.clone(),
    };
    v.retain(|e| !(e.surface == surface && replaced_by(field, &value, &e.field)));
    v.push(SurfEdit {
        surface,
        field: field.into(),
        value: new,
    });
}

impl WriteFace for Block {
    fn set_edit(&mut self, surface: usize, field: &str, value: Value) {
        if field == FIGURE {
            for (f, x) in lensbench_project::surface_edit::figure_items(&value) {
                put_edit(self, surface, f, x);
            }
            return;
        }
        put_edit(self, surface, field, value);
    }

    fn base_edit(&self, surface: usize, field: &str) -> Option<Value> {
        self.edits()
            .into_iter()
            .find(|e| e.surface == surface && e.field == field)
            .map(|e| e.value)
    }

    fn write_face(&mut self, rel: usize, key: &str, value: Value) -> Result<(), String> {
        // 面のデータの開口（core の形）は、要素の面の上書きの開口（プロジェクトの形）に
        let (key, value) = if key == "ap" {
            (
                "aperture",
                lensbench_project::surface_edit::ap_to_aperture(&value)?,
            )
        } else {
            (key, value)
        };
        // 面の誤差の値は 1 つの形で。誤差の上書きがもうある面は、中身と分けて持たずに上書きのまま変える
        if let Some(part) = lensbench_project::surface_edit::figure_value(key, &value) {
            let ours = |e: &SurfEdit| e.surface == rel && is_figure(&e.field);
            if self.edits().iter().any(ours) || !self.write_source(rel, FIGURE, &part) {
                lensbench_project::surface_edit::figure_signed(&part, 1.0)?;
                self.set_edit(rel, FIGURE, part);
            }
            return Ok(());
        }
        // 材料を上書きしている面のモデルガラスの数は、その上書きの材料に
        let over = self.base_edit(rel, "material");
        if let Some(g) =
            (over.as_ref().and_then(Value::as_str)).and_then(|g| glass_with(g, key, &value))
        {
            self.set_edit(rel, "material", Value::from(g));
            return Ok(());
        }
        if self.write_source(rel, key, &value) {
            // 中身に書いた値を、前の上書きが隠さないように（クリア半径は固定・自動の上書きも）
            let same = |f: &str| replaced_by(key, &value, f) || (key == "semi" && f == "semi_auto");
            self.with_edits(|v| v.retain(|e| !(e.surface == rel && same(&e.field))));
        } else {
            let e = SurfEdit {
                surface: rel,
                field: key.to_string(),
                value: value.clone(),
            };
            if let Err(why) = crate::face_items::edit_set(&e) {
                return Err(crate::i18n::trf(
                    "{}: this element keeps its contents; unlock it and make it a custom lens to change this",
                    &[&why],
                ));
            }
            self.set_edit(rel, key, value);
        }
        Ok(())
    }

    fn seen<T>(&mut self, turned: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        if !turned {
            return f(self);
        }
        let own = self.reversed();
        self.set_reversed(!own);
        let r = f(self);
        self.set_reversed(own);
        r
    }

    fn seen_faces<T>(&mut self, turned: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        if !turned {
            return f(self);
        }
        let mirror = |b: &mut Block| {
            let n = b.lens_rows().len();
            b.shift_faces(&|i| Some(n.checked_sub(i + 1).unwrap_or(i)));
        };
        mirror(self);
        let r = self.seen(true, f);
        mirror(self);
        r
    }

    fn bake_edits(&mut self, keep_edit: &dyn Fn(&SurfEdit) -> bool) {
        if !self.has_edits() {
            return;
        }
        let edits = join_figure(&self.edits());
        let mut keep = Vec::new();
        for e in edits {
            if keep_edit(&e) || !self.write_source(e.surface, &e.field, &e.value) {
                keep.push(e);
            }
        }
        self.set_edits(&keep);
    }

    fn write_source(&mut self, rel: usize, key: &str, v: &Value) -> bool {
        // 座標ブレークの値は上書きで持つ
        if key.starts_with(crate::face_items::CB_FIELD) {
            return false;
        }
        // 欄で書けないブロック（玉の中の Jones の面など）は中身を書き直さない（書き直すと欄に無い形・項目が落ちる）
        if !crate::doc_from::fits_fields(self) {
            return false;
        }
        match self.kind() {
            ElemKind::Lens => self.write_lens(rel, key, v),
            ElemKind::Surfaces => {
                // 面の並びの面 rel は、座標ブレークを除いて数えた rel 番目の行（向きは変えない）
                let mut rows = self.surf_rows();
                let n = rows.len();
                let Some(i) = (0..n)
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(rel)
                else {
                    return false;
                };
                let row = &mut rows[i];
                // 媒質は分け直し（[`crate::reshape`]）で変える。最後の面の後は要素の後の空気。偏光子・波長板・Jones の
                // 面は厚さ・半径だけ（形は持てない）。種類ごとの値は要素の設定欄で
                let ok = match key {
                    "t" => i + 1 < n && write_after(row, key, v),
                    _ => write_row(row, key, v, 1.0),
                };
                if ok {
                    self.set_surf_rows(&rows);
                }
                ok
            }
            ElemKind::Plate => match (rel, key) {
                (0, "t") => v
                    .as_f64()
                    .map(|t| {
                        let c = self.custom();
                        self.set_custom(&CustomLens { t, ..c })
                    })
                    .is_some(),
                (0, "nd" | "vd" | "dpgf") => {
                    let c = self.custom();
                    glass_with(&c.glass, key, v)
                        .map(|glass| self.set_custom(&CustomLens { glass, ..c }))
                        .is_some()
                }
                (0, "material") => v
                    .as_str()
                    .map(|g| {
                        let c = self.custom();
                        let glass = g.trim().to_string();
                        self.set_custom(&CustomLens { glass, ..c })
                    })
                    .is_some(),
                _ => false,
            },
            // 行で書いた鏡（Zernike など）は欄を使わないので、面の上書きに回す
            ElemKind::Mirror
                if self.mirror_shaped().is_some() || self.mirror_source().is_some() =>
            {
                false
            }
            ElemKind::Mirror => match (rel, key) {
                (0, "r") => radius_of(v)
                    .map(|r| {
                        let m = self.mirror();
                        self.set_mirror(MirrorData { radius: r, ..m })
                    })
                    .is_some(),
                (0, "k") => v
                    .as_f64()
                    .map(|k| {
                        let m = self.mirror();
                        self.set_mirror(MirrorData { conic: k, ..m })
                    })
                    .is_some(),
                (0, "semi") => v
                    .as_f64()
                    .filter(|s| *s >= 0.0)
                    .map(|s| self.set_semi(s))
                    .is_some(),
                _ => false,
            },
            ElemKind::Stop => match (rel, key) {
                (0, "semi") => v
                    .as_f64()
                    .filter(|s| *s > 0.0)
                    .map(|s| self.set_semi(s))
                    .is_some(),
                _ => false,
            },
            _ => false,
        }
    }

    fn write_lens(&mut self, rel: usize, key: &str, v: &Value) -> bool {
        let mut rows = self.lens_rows();
        let n = rows.len();
        if rel >= n {
            return false;
        }
        let (face, sign) = if self.reversed() {
            (n - 1 - rel, -1.0)
        } else {
            (rel, 1.0)
        };
        let ok = match key {
            // 面の後の値: 反転した玉では、系の面 rel の後は表の面 face の前（face−1 の後）
            "t" | "material" | "nd" | "vd" | "dpgf" => {
                let after = if self.reversed() {
                    face.checked_sub(1)
                } else {
                    Some(face)
                };
                // 最後の面の後は要素の後の空気（呼ぶ側で扱う）。玉の中の空気（ガラスを空に）は玉のブロックに書けない
                // ので面の上書きのまま（前と同じく系の上で空気になる）
                let air = key == "material" && v.as_str().is_none_or(|g| g.trim().is_empty());
                match after.filter(|&i| i + 1 < n && !air) {
                    Some(i) => write_after(&mut rows[i], key, v),
                    None => false,
                }
            }
            _ => write_row(&mut rows[face], key, v, sign),
        };
        if !ok {
            return false;
        }
        self.set_lens_rows(&rows);
        true
    }

    fn insert_rows(&mut self, pos: usize) -> Result<(), String> {
        match self.kind() {
            ElemKind::Lens => {
                let mut rows = self.lens_rows();
                let n = rows.len();
                if pos > n {
                    return Err(tr("Surface outside the elements").into());
                }
                let at = if self.reversed() { n - pos } else { pos };
                // 足した面は厚さ 0。玉の中は前の面の後のガラスの平面。両端は端の面の形を写し、端の面は同じガラスの
                // 間の面（屈折しない）になる（玉のブロックは面の間にガラスが要るので空気は挟めない）
                let mut new = SurfRow {
                    semi: rows[at.min(n - 1)].semi,
                    semi_auto: rows[at.min(n - 1)].semi_auto,
                    ..Default::default()
                };
                if at == 0 {
                    new.radius = rows[0].radius;
                    new.conic = rows[0].conic;
                    new.glass = rows[0].glass.clone();
                    rows.insert(0, new);
                } else if at == n {
                    new.radius = rows[n - 1].radius;
                    new.conic = rows[n - 1].conic;
                    rows[n - 1].glass = rows[n - 2].glass.clone();
                    rows[n - 1].t = 0.0;
                    rows.push(new);
                } else {
                    new.glass = rows[at - 1].glass.clone();
                    rows.insert(at, new);
                }
                self.set_lens_rows(&rows);
                Ok(())
            }
            ElemKind::Surfaces => {
                let mut rows = self.surf_rows();
                let at = (0..rows.len())
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(pos)
                    .unwrap_or(rows.len());
                // ガラスの中に足した面の後も同じガラス
                let glass = (rows[..at].iter().rev())
                    .find(|r| r.kind != SurfKind::Coordbrk)
                    .map(|r| r.glass.clone());
                let mut new = SurfRow::added();
                new.glass = glass.unwrap_or_default();
                rows.insert(at, new);
                self.set_surf_rows(&rows);
                Ok(())
            }
            _ => Err(tr(
                "Surfaces can be added or removed only in a custom lens or a surface list",
            )
            .into()),
        }
    }

    fn delete_rows(&mut self, rel: usize) -> Result<(), String> {
        match self.kind() {
            ElemKind::Lens => {
                let mut rows = self.lens_rows();
                let n = rows.len();
                if n <= 2 {
                    return Err(tr("A lens needs at least 2 surfaces (to delete the whole lens, select all its surfaces or use the tree)").into());
                }
                if rel >= n {
                    return Err(tr("Surface outside the elements").into());
                }
                let at = if self.reversed() { n - 1 - rel } else { rel };
                rows.remove(at);
                // 最後の面の後は空気（要素の後の空気）
                if let Some(last) = rows.last_mut() {
                    last.glass.clear();
                }
                self.set_lens_rows(&rows);
                Ok(())
            }
            ElemKind::Surfaces => {
                let mut rows = self.surf_rows();
                let i = (0..rows.len())
                    .filter(|&i| rows[i].kind != SurfKind::Coordbrk)
                    .nth(rel)
                    .ok_or_else(|| tr("Surface outside the elements").to_string())?;
                if rows.len() <= 1 {
                    return Err(tr("A surface list needs at least 1 surface").into());
                }
                rows.remove(i);
                // 最後の面の後は空気
                let last = rows.iter_mut().rev().find(|r| r.kind != SurfKind::Coordbrk);
                if let Some(r) = last {
                    r.glass.clear();
                }
                self.set_surf_rows(&rows);
                Ok(())
            }
            _ => Err(tr(
                "Surfaces can be added or removed only in a custom lens or a surface list",
            )
            .into()),
        }
    }

    fn insert_face(&mut self, pos: usize) -> Result<(), String> {
        let n = self.lens_rows().len();
        self.insert_rows(pos)?;
        self.shift_faces(&|i| Some(if i >= pos { i + 1 } else { i }));
        // 玉の端に足すと、空気との境目は足した面に移る。端の面の膜の上書きも新しい端の面へ（透過・偏光を変えない）
        if self.kind() == ElemKind::Lens && (pos == 0 || pos == n) {
            let (from, to) = if pos == 0 { (1, 0) } else { (n - 1, n) };
            self.with_edits(|v| {
                for e in v.iter_mut() {
                    if e.surface == from && e.field == "coating" {
                        e.surface = to;
                    }
                }
            });
        }
        Ok(())
    }

    fn copy_face(&mut self, rel: usize) -> Result<(), String> {
        let rows = self.lens_rows();
        let n = rows.len();
        // 端の後に足すときの形・ガラス・膜の移し方は面を足すときと同じ
        self.insert_face(rel + 1)?;
        match self.kind() {
            ElemKind::Lens if rel + 1 < n => {
                // 裏返した玉では、系で面の後のガラス・厚さは中身の 1 つ前の行が持つ
                let (from, at, gap) = if self.reversed() {
                    (n - 1 - rel, n - 1 - rel, n - 2 - rel)
                } else {
                    (rel, rel + 1, rel)
                };
                let mut new = rows[from].clone();
                new.glass.clone_from(&rows[gap].glass);
                new.t = rows[gap].t;
                let mut out = rows;
                out.insert(at, new);
                self.set_lens_rows(&out);
            }
            ElemKind::Lens => {
                // 最後の面: 形は端の面の写し、ガラスと厚さは足した行のまま
                let mut out = self.lens_rows();
                let (end, old) = if self.reversed() { (0, 0) } else { (n, n - 1) };
                out[end] = SurfRow {
                    glass: out[end].glass.clone(),
                    t: out[end].t,
                    ..rows[old].clone()
                };
                self.set_lens_rows(&out);
            }
            _ => {
                let mut out = self.surf_rows();
                let faces: Vec<usize> = (0..out.len())
                    .filter(|&i| out[i].kind != SurfKind::Coordbrk)
                    .collect();
                if let (Some(&a), Some(&b)) = (faces.get(rel), faces.get(rel + 1)) {
                    out[b] = out[a].clone();
                    self.set_surf_rows(&out);
                }
            }
        }
        self.with_edits(|v| {
            let mut new: Vec<SurfEdit> = v
                .iter()
                .filter(|e| e.surface == rel && !e.field.starts_with(crate::face_items::CB_FIELD))
                .cloned()
                .collect();
            new.iter_mut().for_each(|e| e.surface = rel + 1);
            v.extend(new);
        });
        Ok(())
    }

    fn delete_face(&mut self, rel: usize) -> Result<(), String> {
        self.delete_rows(rel)?;
        self.shift_faces(&|i| match i.cmp(&rel) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        });
        Ok(())
    }

    fn shift_faces(&mut self, map: &dyn Fn(usize) -> Option<usize>) {
        let remap = |v: &mut Vec<SurfEdit>| {
            // 座標ブレークの上書きは座標ブレークの番号なので面の付け替えでは変えない
            v.retain_mut(|e| match map(e.surface) {
                _ if e.field.starts_with(crate::face_items::CB_FIELD) => true,
                Some(i) => {
                    e.surface = i;
                    true
                }
                None => false,
            })
        };
        self.with_edits(|v| remap(v));
        self.set_stop(self.stop().and_then(map));
        let own = |r: &mut BlockRef| match r {
            BlockRef::Sys(Ref::Index(i)) => map(*i).map(|j| *i = j).is_some(),
            _ => true,
        };
        if let Some(o) = self.ops_mut() {
            o.retain_mut(|o| map_refs(o, &own));
        }
    }

    fn cb_rows(&self) -> Vec<bool> {
        self.surf_rows()
            .iter()
            .map(|r| r.kind == SurfKind::Coordbrk)
            .collect()
    }

    fn rows_changed(
        &mut self,
        before: &[bool],
        add: Option<usize>,
        del: Option<usize>,
    ) -> Option<RowRemap> {
        let row = |r: usize| -> Option<usize> {
            match (add, del) {
                (Some(i), _) => Some(r + usize::from(r >= i)),
                (_, Some(i)) => (r != i).then(|| r - usize::from(r > i)),
                _ => Some(r),
            }
        };
        let m = RowRemap::of(before, &self.cb_rows(), &row);
        if m.is_identity() {
            return None;
        }
        self.shift_rows(&m);
        Some(m)
    }

    fn shift_rows(&mut self, m: &RowRemap) {
        self.shift_faces(&|i| m.face_of(i));
        let remap = |v: &mut Vec<SurfEdit>| {
            v.retain_mut(|e| {
                if !e.field.starts_with(crate::face_items::CB_FIELD) {
                    return true;
                }
                match m.cb_of(e.surface) {
                    Some(i) => {
                        e.surface = i;
                        true
                    }
                    None => false,
                }
            })
        };
        self.with_edits(|v| remap(v));
    }
}

/// 面の並びの行を付け替えた（足す・消す・種類を変える）ときの、面（座標ブレークを除く番号）と座標ブレーク
/// （座標ブレークだけの番号）の付け替え。添字は前の番号、値は後の番号（無くなれば None）
#[derive(Debug, Clone, PartialEq)]
pub struct RowRemap {
    pub face: Vec<Option<usize>>,
    pub cb: Vec<Option<usize>>,
}

impl RowRemap {
    /// old・new は前と後の行ごとの座標ブレークか、row は前の行 → 後の行。種類が変わった行は無くなる
    pub fn of(old: &[bool], new: &[bool], row: &dyn Fn(usize) -> Option<usize>) -> RowRemap {
        let index =
            |kinds: &[bool], r: usize| kinds[..r].iter().filter(|&&c| c == kinds[r]).count();
        let mut out = RowRemap {
            face: Vec::new(),
            cb: Vec::new(),
        };
        for (r, &c) in old.iter().enumerate() {
            let to = row(r)
                .filter(|&n| new.get(n) == Some(&c))
                .map(|n| index(new, n));
            if c {
                out.cb.push(to);
            } else {
                out.face.push(to);
            }
        }
        out
    }

    /// 番号が変わらない
    pub fn is_identity(&self) -> bool {
        let same = |v: &[Option<usize>]| v.iter().enumerate().all(|(i, x)| *x == Some(i));
        same(&self.face) && same(&self.cb)
    }

    pub fn face_of(&self, i: usize) -> Option<usize> {
        self.face.get(i).copied().flatten()
    }

    pub fn cb_of(&self, i: usize) -> Option<usize> {
        self.cb.get(i).copied().flatten()
    }
}

/// 操作の面を f で書き換える。f が false を返した面があれば false（その操作は外す）
fn map_refs(o: &mut SurfaceOp, f: &dyn Fn(&mut BlockRef) -> bool) -> bool {
    match o {
        SurfaceOp::AddMacroSolve(s) => f(&mut s.surface),
        SurfaceOp::AddSolve(s) => f(&mut s.surface) && s.other.as_mut().is_none_or(f),
        SurfaceOp::AddPickup(s) => f(&mut s.dst) && f(&mut s.src),
        SurfaceOp::RemoveSolve { surface, .. } => f(surface),
        SurfaceOp::RemoveMacroSolve { surface, .. } => f(surface),
        SurfaceOp::RemovePickup { dst, .. } => f(dst),
    }
}
