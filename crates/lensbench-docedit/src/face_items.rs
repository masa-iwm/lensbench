//! BS の口の名前と、面の上書きの項目の名前

use lensbench_project::surface_edit::Signs;
use serde_json::{json, Value};

/// 口の名前（口の先の並びの番号 0・1・2 の順）
pub const PORTS: [&str; 3] = ["B", "C", "D"];

/// 座標ブレークの面の上書きの項目の名前の頭（surface は要素の座標ブレークだけを数えた番号。プロジェクトの
/// surface_edits の coordbrk）
pub const CB_FIELD: &str = "cb:";

/// 面の誤差の値の名前。効くか・大きさ・倍率・角度は `err_` の名前の別の値で、これはその残り（項・格子・大きさの測り方）
pub const FIGURE: &str = "figure_error";

/// 値の名前 field が面の誤差のものか
pub fn is_figure(field: &str) -> bool {
    field == FIGURE || field.starts_with("err_")
}

/// 面の上書き edits の、同じ面の面の誤差の値を 1 つの [`FIGURE`] にまとめたもの（場所は最初の値の所）。大きさの値と測り方の
/// ように、片方だけでは読めない組があるので、ファイルにも中身にもまとめて書く
pub(crate) fn join_figure(edits: &[crate::elem::SurfEdit]) -> Vec<crate::elem::SurfEdit> {
    use lensbench_project::surface_edit::{figure_joined, figure_value};
    let mut out: Vec<crate::elem::SurfEdit> = Vec::new();
    for e in edits {
        let Some(new) = figure_value(&e.field, &e.value) else {
            out.push(e.clone());
            continue;
        };
        let same = |x: &&mut crate::elem::SurfEdit| x.surface == e.surface && x.field == FIGURE;
        match out.iter_mut().find(same) {
            Some(x) => x.value = figure_joined(&x.value, &new),
            None => out.push(crate::elem::SurfEdit {
                surface: e.surface,
                field: FIGURE.into(),
                value: new,
            }),
        }
    }
    out
}

/// プロジェクトの surface_edits の 1 つ e を、要素の上書き（面、名前、値）に。名前は系の面の値の名前で、座標ブレークなら
/// 頭に [`CB_FIELD`]。半径（`semi`・`mech`）は数か "auto" のまま 1 つの名前
pub fn edit_items(e: &Value) -> Result<Vec<(usize, String, Value)>, String> {
    let (i, cb) = match (e["surface"].as_u64(), e["coordinate_break"].as_u64()) {
        (Some(i), None) => (i as usize, false),
        (None, Some(i)) => (i as usize, true),
        _ => return Err("surface_edits: surface or coordinate_break".into()),
    };
    let set = e["set"].as_object().cloned().unwrap_or_default();
    set_items(i, cb, &set)
}

/// 面 i（cb なら座標ブレーク i）の上書きの `set` を (面, GUI の欄の名前, 値) に開く（[`edit_items`]）。1 つの `set` の中では、
/// モデルガラスの数は媒質の後に当たるので、書いた順によらず後に並べる
pub(crate) fn set_items(
    i: usize,
    cb: bool,
    set: &serde_json::Map<String, Value>,
) -> Result<Vec<(usize, String, Value)>, String> {
    let name = |k: &str| {
        if cb {
            format!("{CB_FIELD}{k}")
        } else {
            k.to_string()
        }
    };
    let mut out = Vec::new();
    let late = |k: &str| crate::elem::MODEL_NUMS.contains(&k);
    let (nums, rest): (Vec<_>, Vec<_>) = set.iter().partition(|(k, _)| late(k));
    for (k, v) in rest.into_iter().chain(nums) {
        if matches!(k.as_str(), "semi" | "mech") {
            out.push((
                i,
                name(k),
                if v.is_null() {
                    json!("auto")
                } else {
                    v.clone()
                },
            ));
            continue;
        }
        let one: serde_json::Map<String, Value> = [(k.clone(), v.clone())].into_iter().collect();
        for (f, x) in lensbench_project::surface_edit::set_to_fields(&one, cb, Signs::SAME)? {
            if f == FIGURE {
                let parts = lensbench_project::surface_edit::figure_items(&x);
                out.extend(parts.into_iter().map(|(f, x)| (i, name(f), x)));
                continue;
            }
            // 曲率（`c`。平面の `radius: null` もこの名前で返る）は曲率半径の名前にそろえる。1 つの値に名前が 2 つあると、
            // 両方を書いた読めない文書になる
            let (f, x) = match (f.as_str(), x.as_f64()) {
                ("c", Some(c)) => (
                    "r",
                    if c == 0.0 {
                        json!({"$f": "inf"})
                    } else {
                        json!(1.0 / c)
                    },
                ),
                (f, _) => (f, x.clone()),
            };
            out.push((i, name(f), x));
        }
    }
    Ok(out)
}

/// 面の上書き 1 つの `set`（面の鍵で書けない値は誤り）と、座標ブレークのか
pub(crate) fn edit_set(
    e: &crate::elem::SurfEdit,
) -> Result<(bool, serde_json::Map<String, Value>), String> {
    let (cb, k) = match e.field.strip_prefix(CB_FIELD) {
        Some(k) => (true, k),
        None => (false, e.field.as_str()),
    };
    let one: serde_json::Map<String, Value> =
        [(k.to_string(), e.value.clone())].into_iter().collect();
    lensbench_project::surface_edit::fields_to_set(&one, cb, Signs::SAME).map(|set| (cb, set))
}

/// 面の上書きをブロックの surface_edits の JSON に（1 項目ずつ。面の鍵で書けない値は書かない。書けない値は
/// [`Block::write_face`] が編集のときに断る）
pub fn edits_json(edits: &[crate::elem::SurfEdit]) -> Value {
    Value::Array(
        join_figure(edits)
            .iter()
            .filter_map(|e| {
                let (cb, set) = edit_set(e).ok()?;
                if set.is_empty() {
                    return None;
                }
                Some(if cb {
                    json!({ "coordinate_break": e.surface, "set": set })
                } else {
                    json!({ "surface": e.surface, "set": set })
                })
            })
            .collect(),
    )
}
