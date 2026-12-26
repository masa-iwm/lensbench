//! 状態の面の上書き・絞り: プロジェクトの状態の set のブロックの `surface_edits`（ブロックの並びを丸ごと置き換える形）と
//! `stop`（状態の絞りの面）に持つ。要素の欄には持たない。基本の上書きを変えたときは
//! 文書の操作（`SetBlock`）が状態の並びの受け継いだ項目を合わせる

use super::*;

/// 値が同じか（数は 1 と 1.0 を同じに）
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        _ => a == b,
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

/// 状態 n が要素 id の面 surface の値 field に、基本の上書きと違う自分の値を持つか（状態の並びは基本の並びから始めるので、
/// 基本と同じ値は受け継いだもので、状態の値でない）
pub(crate) fn owns_face(
    p: &lensbench_project::Project,
    n: &str,
    id: &str,
    surface: usize,
    field: &str,
) -> bool {
    let own = (p.states.iter().find(|s| s.name == n))
        .and_then(|s| s.set.get(id)?.get("surface_edits"))
        .map(items_of);
    let own = own.as_ref().and_then(|v| find(v, surface, field));
    own.is_some() && {
        let b = lensbench_project::doc_ops::find_block(&p.blocks, id);
        let base = b.map(|b| b.edits()).unwrap_or_default();
        !same(own, find(&base, surface, field))
    }
}

/// 状態 n が要素 id の面 surface の形・厚みの値 kind（変数の名前の種類: `c`・`r`・`k`・`t`・非球面などの係数）を、基本と違う値に
/// しているか。状態が要素の中身を丸ごと替えていれば、どの値も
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
    let owns = |f: &str| owns_face(p, n, id, surface, f);
    match kind {
        "c" | "r" | "radius" => owns("r"),
        "k" | "conic" => owns("k") || owns("conic") || owns("shape"),
        "t" => owns("t"),
        _ => ["asph", "shape", "toroid"].into_iter().any(owns),
    }
}

/// 要素の中身（面の並び・型番）の項目
const INSIDE: [&str; 5] = ["source", "surface", "surfaces", "vendor", "part"];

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
    let pk = crate::doc_from::block_of(&serde_json::to_value(b).ok()?).ok()?;
    let base = pk.edits();
    let st = p.states.iter().find(|s| s.name == n)?;
    let own = st.set.get(id).and_then(|m| m.get("surface_edits"));
    let mut list = match (own, &value) {
        (Some(v), _) => items_of(v),
        (None, Some(_)) => base.clone(),
        // 状態の並びが無ければ基本の値のまま
        (None, None) => return Some(Vec::new()),
    };
    list.retain(|e| !(e.surface == surface && e.field == field));
    match value {
        Some(value) => list.push(SurfEdit {
            surface,
            field: field.into(),
            value,
        }),
        None => list.extend(
            base.iter()
                .find(|e| e.surface == surface && e.field == field)
                .cloned(),
        ),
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
