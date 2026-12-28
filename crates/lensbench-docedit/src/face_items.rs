//! BS の口の名前と、面の上書きの項目の名前

use serde_json::{json, Value};

/// 口の名前（口の先の並びの番号 0・1・2 の順）
pub const PORTS: [&str; 3] = ["B", "C", "D"];

/// 座標ブレークの面の上書きの項目の名前の頭（surface は要素の座標ブレークだけを数えた番号。プロジェクトの
/// surface_edits の coordbrk）
pub const CB_FIELD: &str = "cb:";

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
        for (f, x) in lensbench_project::surface_edit::set_to_fields(&one, cb, 1.0, 1.0)? {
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
    lensbench_project::surface_edit::fields_to_set(&one, cb, 1.0, 1.0).map(|set| (cb, set))
}

/// 面の上書きをブロックの surface_edits の JSON に（1 項目ずつ。面の鍵で書けない値は書かない。書けない値は
/// [`Block::write_face`] が編集のときに断る）
pub fn edits_json(edits: &[crate::elem::SurfEdit]) -> Value {
    Value::Array(
        edits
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
