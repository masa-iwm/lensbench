//! セルの欄で打ったソルブ・ピックアップを、serve の `edit` の操作に

use lensbench_gui_base::i18n::{n_, tr};
use serde_json::{json, Value};

use super::{Col, Row};

/// ソルブの種類が曲率のものか
fn curv_kind(k: &str) -> bool {
    lensbench_core::solves::solve_kind_parse(k, 0.0, 0.0, Some(0)).is_ok_and(|x| x.is_curv())
}

/// マクロで決めるソルブの種類（what は [`Col::solve_what`]）
fn macro_kind(what: &str) -> &'static str {
    if what == "c" {
        "macro_curv"
    } else {
        "macro_thick"
    }
}

/// 値 what（[`Col::solve_what`]）に置けるソルブの種類。ZPL マクロのソルブは、プロジェクトにマクロがあるときだけ
pub fn solve_kinds(what: &str, macros: &[String]) -> Vec<&'static str> {
    let mut kinds: Vec<&str> = lensbench_core::solves::SOLVE_KINDS
        .iter()
        .copied()
        .filter(|k| curv_kind(k) == (what == "c"))
        .collect();
    if !macros.is_empty() {
        kinds.push(macro_kind(what));
    }
    kinds
}

/// ソルブの種類の、画面での名前
#[rustfmt::skip]
const SOLVE_NAMES: &[(&str, &str)] = &[
    ("marginal_height", n_("Marginal ray height")),
    ("marginal_height_zone", n_("Real marginal ray height (pupil zone)")),
    ("chief_height", n_("Chief ray height")),
    ("pupil_position", n_("Pupil position")),
    ("edge", n_("Edge thickness")),
    ("opd", n_("OPD")),
    ("position", n_("Distance from a surface")),
    ("compensator", n_("Thickness compensator")),
    ("center_of_curvature", n_("Center of curvature")),
    ("marginal_angle", n_("Marginal ray angle")),
    ("chief_angle", n_("Chief ray angle")),
    ("marginal_normal", n_("Normal to the marginal ray")),
    ("chief_normal", n_("Normal to the chief ray")),
    ("aplanatic", n_("Aplanatic")),
    ("element_power", n_("Element power")),
    ("concentric_surface", n_("Concentric with a surface")),
    ("concentric_radius", n_("Concentric with the center of a radius")),
    ("f_number", n_("F-number")),
    ("macro_curv", n_("Macro")),
    ("macro_thick", n_("Macro")),
];

/// ソルブの種類 kind の名前（表に無ければ鍵のまま）
pub fn solve_name(kind: &str) -> &str {
    let found = SOLVE_NAMES.iter().find(|n| n.0 == kind);
    found.map_or(kind, |n| tr(n.1))
}

/// 種類 kind が値 what のマクロのソルブか（値・param の代わりにマクロを選ぶ）
pub fn is_macro_kind(what: &str, kind: &str) -> bool {
    kind == macro_kind(what)
}

/// 選んだマクロの名前（大文字小文字は見ない）。選んでいなければ断る
fn macro_name<'a>(name: &str, macros: &'a [String]) -> Result<&'a str, String> {
    macros
        .iter()
        .find(|x| x.eq_ignore_ascii_case(name))
        .map(String::as_str)
        .ok_or_else(|| tr("Choose the macro of the solve").to_string())
}

/// ソルブの欄に打った字
#[derive(Debug, Clone, Copy, Default)]
pub struct SolveText<'a> {
    pub kind: &'a str,
    pub value: &'a str,
    pub param: &'a str,
    /// 別の面の番号
    pub other: &'a str,
    /// マクロのソルブで選んだマクロ
    pub macro_name: &'a str,
}

/// 面 j の値 what（[`Col::solve_what`]）にソルブを置く操作（値・param・別の面は書いたものだけ）
pub fn solve_op(j: usize, what: &str, t: &SolveText, macros: &[String]) -> Result<Value, String> {
    let mut op = json!({ "op": "add_solve", "surface": j, "kind": t.kind });
    if is_macro_kind(what, t.kind) {
        op["macro"] = json!(macro_name(t.macro_name, macros)?);
        return Ok(op);
    }
    let f = |s: &str| s.trim().parse::<f64>().ok();
    if let Some(x) = f(t.value) {
        op["value"] = json!(x);
    }
    if let Some(x) = f(t.param) {
        op["param"] = json!(x);
    }
    if let Ok(o) = t.other.trim().parse::<usize>() {
        op["other"] = json!(o);
    }
    Ok(op)
}

/// 面 j の値 what（[`Col::macro_what`]）をマクロで決める操作
pub fn macro_solve_op(
    j: usize,
    what: &str,
    name: &str,
    macros: &[String],
) -> Result<Value, String> {
    let name = macro_name(name, macros)?;
    Ok(json!({ "op": "add_macro_solve", "surface": j, "macro": name, "what": what }))
}

/// 列のピックアップが、名前を写すだけか（ガラス・膜。倍率・オフセットは使わない）
pub fn picks_name(col: Col) -> bool {
    matches!(col, Col::Material | Col::Coating)
}

/// ピックアップの欄に打った字
#[derive(Debug, Clone, Copy, Default)]
pub struct PickText<'a> {
    /// 元の面の番号
    pub src: &'a str,
    pub scale: &'a str,
    pub offset: &'a str,
}

/// 面 j（面タイプ typ）の列 col をピックアップにする操作（ガラスは dn・disp も組で）。曲率半径は曲率 × 倍率で、オフセットは無い
/// （OpticStudio と同じ）
pub fn pickup_ops(j: usize, (col, typ): (Col, &str), t: &PickText) -> Result<Vec<Value>, String> {
    let Some(what) = col.pick_what(typ) else {
        return Ok(Vec::new());
    };
    let src = (t.src.trim().parse::<usize>())
        .map_err(|_| tr("A pickup needs the source surface number").to_string())?;
    let f = |x: &str, d: f64| x.trim().parse::<f64>().unwrap_or(d);
    let (scale, offset) = match col {
        c if picks_name(c) => (1.0, 0.0),
        Col::R => (f(t.scale, 1.0), 0.0),
        _ => (f(t.scale, 1.0), f(t.offset, 0.0)),
    };
    let set = lensbench_gui_base::links::pickup_set(&what);
    Ok(set
        .iter()
        .map(|w| {
            json!({
                "op": "add_pickup", "dst": j, "src": src, "what": w,
                "scale": scale, "offset": offset,
            })
        })
        .collect())
}

/// 面 j（行 r）の列 col のピックアップを外す操作（ガラスは dn・disp の組を）
pub fn drop_pickup_ops(j: usize, col: Col, r: &Row) -> Vec<Value> {
    let what = col.pick_what(&r.typ);
    let set = (what.as_deref()).map_or_else(Vec::new, lensbench_gui_base::links::pickup_set);
    r.pickups
        .iter()
        .filter(|p| set.contains(&p.0.as_str()))
        .map(|p| json!({ "op": "remove_pickup", "dst": j, "what": p.0 }))
        .collect()
}
