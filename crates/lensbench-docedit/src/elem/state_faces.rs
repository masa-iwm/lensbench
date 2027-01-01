//! 状態の面の上書き・絞り: プロジェクトの状態の set のブロックの `surface_edits`（ブロックの並びを丸ごと置き換える形）と
//! `stop`（状態の絞りの面）に持つ。要素の欄には持たない。基本の上書きを変えたときは
//! 文書の操作（`SetBlock`）が状態の並びの受け継いだ項目を合わせる。番号と値は、向きを変える状態でも基本の向きのもの

use super::*;

/// 値が同じか（数は 1 と 1.0 を同じに）
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// 値から null の項目を除き、数を小数にそろえたもの（面の誤差は、書いていない項目と null が同じ）
fn plain(v: &Value) -> Value {
    match v {
        Value::Number(n) => serde_json::json!(n.as_f64()),
        Value::Array(a) => a.iter().map(plain).collect(),
        Value::Object(o) => (o.iter().filter(|(_, x)| !x.is_null()))
            .map(|(k, x)| (k.clone(), plain(x)))
            .collect(),
        v => v.clone(),
    }
}

/// ブロックの形の面の上書きの並びを、要素の上書き（面・名前・値）に開く
fn items_of(list: &Value) -> Vec<SurfEdit> {
    list.as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| crate::face_items::edit_items(e).unwrap_or_default())
        .map(|(surface, field, value)| SurfEdit {
            surface,
            field,
            value,
        })
        .collect()
}

fn find<'a>(v: &'a [SurfEdit], surface: usize, field: &str) -> Option<&'a Value> {
    v.iter()
        .find(|e| e.surface == surface && e.field == field)
        .map(|e| &e.value)
}

/// 並び a と b が同じ項目を持つか（順は問わない）
fn same_items(a: &[SurfEdit], b: &[SurfEdit]) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|e| same(find(b, e.surface, &e.field), Some(&e.value)))
}

/// 状態 n の上書きの並びにある、要素 id の面 surface の値 field（基本から受け継いだものも）
pub(crate) fn state_face(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    field: &str,
) -> Option<Value> {
    let set = p.states.iter().find(|s| s.name == n)?.set.get(id)?;
    find(&items_of(set.get("surface_edits")?), surface, field).cloned()
}

/// 状態 n が要素 id の面 surface の値 field に、基本の上書きと違う自分の値を持つか（状態の並びは基本の並びから始めるので、
/// 基本と同じ値は受け継いだもので、状態の値でない）
pub(crate) fn owns_face(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    field: &str,
) -> bool {
    let own = state_face(p, n, id, surface, field);
    let own = own.as_ref();
    own.is_some() && {
        let b = lensbench_project::doc_ops::find_block(&p.blocks, id);
        let base = b.map(|b| b.edits()).unwrap_or_default();
        let base = find(&base, surface, field);
        match field == crate::face_items::FIGURE {
            true => own.map(plain) != base.map(plain),
            false => !same(own, base),
        }
    }
}

/// 状態 n が要素 id の面 surface の形・厚みの値 kind（変数の名前の種類: `c`・`r`・`k`・`t`・非球面などの係数）を、基本と違う値に
/// しているか。surface は状態の系で光が当たる順。状態が要素の中身を丸ごと替えていれば、どの値も。向きを変えていて面の数が
/// 分からなければ、どれかの面に自分の値があれば
pub fn state_changes_shape(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    kind: &str,
) -> bool {
    let set = (p.states.iter().find(|s| s.name == n)).and_then(|s| s.set.get(id));
    if set.is_some_and(|m| m.keys().any(|k| INSIDE.contains(&k.as_str()))) {
        return true;
    }
    let turned = lensbench_project::turn_edits::turned_ids(p, Some(n)).contains(id);
    let count =
        lensbench_project::doc_ops::find_block(&p.blocks, id).and_then(|b| b.written_faces());
    let owns = |f: &str| match (turned, count) {
        (false, _) => owns_face(p, n, id, surface, f),
        (true, Some(count)) => lensbench_project::turn_edits::turned_face(f, surface, count)
            .is_some_and(|i| owns_face(p, n, id, i, f)),
        (true, None) => set.is_some_and(|m| m.contains_key("surface_edits")),
    };
    match kind {
        "c" | "r" | "radius" => owns("r"),
        "k" | "conic" => owns("k") || owns("conic") || owns("shape"),
        "t" => owns("t"),
        "nd" | "vd" | "dpgf" => owns(kind) || owns("material"),
        "errsize" => owns("err_size") || owns("figure_error"),
        "errscale" => owns("err_scale") || owns("figure_error"),
        "errangle" => owns("err_angle") || owns("figure_error"),
        k if k.starts_with("errz") => owns("figure_error"),
        _ => (["asph", "shape", "toroid"].into_iter())
            .chain(ZERN_FIELDS)
            .chain(["bic_free", "bic_cx", "bic_kx", "xy_norm", "xy_coef"])
            .chain(["grating_lines", "grating_order", "binary2_order"])
            .chain(["binary1_order", "binary1_norm", "binary1_coef"])
            .any(owns),
    }
}

/// Zernike の項の値の名前
const ZERN_FIELDS: [&str; 5] = [
    "zern_coef",
    "zern_norm",
    "zern_extrapolate",
    "zern_dx",
    "zern_dy",
];

/// 要素の中身（面の並び・型番）の項目
const INSIDE: [&str; 5] = ["source", "surface", "surfaces", "vendor", "part"];

/// 要素の面 at の基本の種類を ty に替えるとき、状態の並びから、ty が持てない前の種類の値を外す操作。並びは基本から受け継いだ
/// 項目も持つので、それも外す。自分の種類を持つ状態はそのまま
pub(crate) fn drop_kind_ops(
    p: &lensbench_project::Project,
    at: (&str, usize),
    ty: &Value,
) -> Vec<lensbench_project::doc_ops::DocOp> {
    drop_ops(p, at, "type", |f| super::write_face::dropped_by_type(ty, f))
}

/// 要素の面 at の基本の面の誤差に、上書き v（書いた項目だけ）を書くとき、状態の並びから、要らなくなった値を外す操作
/// （[`drop_kind_ops`] と同じ。自分の誤差を持つ状態はそのまま）
pub(crate) fn drop_figure_ops(
    p: &lensbench_project::Project,
    at: (&str, usize),
    v: &Value,
) -> Vec<lensbench_project::doc_ops::DocOp> {
    use crate::face_items::FIGURE;
    let gone = |f: &str| super::write_face::replaced_by(FIGURE, v, f);
    drop_ops(p, at, FIGURE, gone)
}

/// 要素 id の面 surface の値を、状態の並びから外す操作: 値 own を自分で持つ状態のほかで、gone の値（own を除く）
fn drop_ops(
    p: &lensbench_project::Project,
    (id, surface): (&str, usize),
    own: &str,
    gone: impl Fn(&str) -> bool,
) -> Vec<lensbench_project::doc_ops::DocOp> {
    (p.states.iter())
        .filter_map(|s| {
            if owns_face(p, &s.name, id, surface, own) {
                return None;
            }
            let old = |e: &SurfEdit| e.surface == surface && e.field != own && gone(&e.field);
            let mut list = items_of(s.set.get(id)?.get("surface_edits")?);
            let n = list.len();
            list.retain(|e| !old(e));
            let v = crate::face_items::edits_json(&list);
            (list.len() < n).then(|| lensbench_project::doc_ops::DocOp::SetState {
                state: s.name.clone(),
                block: Some(id.to_string()),
                fields: serde_json::Map::from_iter([("surface_edits".to_string(), v)]),
                rows: None,
            })
        })
        .collect()
}

/// 文書 p の状態 n の、要素 id の面 surface の値 field を value にする操作（None は基本の値に戻す）。状態の並びが
/// 無ければ基本の並びから始め、基本と同じ並びになれば状態の並びをやめる。面を持たない要素・文書に無い要素は None
pub fn state_face_ops(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    field: &str,
    value: Option<Value>,
) -> Option<Vec<lensbench_project::doc_ops::DocOp>> {
    use lensbench_project::doc_ops::DocOp;
    let b = lensbench_project::doc_ops::find_block(&p.blocks, id)?;
    b.faces()?;
    let (pk, _) = crate::doc_from::draft(b).ok()?;
    let base = pk.edits();
    let st = p.states.iter().find(|s| s.name == n)?;
    let own = st.set.get(id).and_then(|m| m.get("surface_edits"));
    let mut list = match (own, &value) {
        (Some(v), _) => items_of(v),
        (None, Some(_)) => base.clone(),
        // 状態の並びが無ければ基本の値のまま
        (None, None) => return Some(Vec::new()),
    };
    // 基本の値に戻すときは、その欄だけを戻す
    match value {
        Some(value) => super::write_face::put_item(&mut list, surface, field, value),
        // 材料を戻すときは、基本がモデルガラスの数だけを変えていればその数も
        None => {
            list.retain(|e| !(e.surface == surface && e.field == field));
            let back = |e: &&SurfEdit| {
                e.surface == surface && super::write_face::replaced(field, &e.field)
            };
            for e in base.iter().filter(back) {
                if find(&list, surface, &e.field).is_none() {
                    // 媒質は、状態に残るモデルガラスの数より前に（後に書くと打ち消す）
                    let at = if e.field == "material" { 0 } else { list.len() };
                    list.insert(at, e.clone());
                }
            }
        }
    }
    let v = if same_items(&list, &base) {
        Value::Null
    } else {
        crate::face_items::edits_json(&list)
    };
    if v.is_null() && own.is_none() {
        return Some(Vec::new());
    }
    let mut f = serde_json::Map::new();
    f.insert("surface_edits".into(), v);
    Some(vec![DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields: f,
        rows: None,
    }])
}
