//! 基本の材料をモデルガラスでなくす変更と、モデルガラスの数だけ（`nd`・`vd`・`dpgf`）を変えている状態: 数だけの上書きは
//! モデルガラスにしか当てられないので、その状態には、変更の前の材料（状態の数を当てたモデルガラス）を書いて残す

use super::follow::{build, items, Key, MODEL_NUMS};
use crate::surface::MediumSpec;
use lensbench_core::material::Material;
use serde_json::{json, Map, Value};

/// ブロックの JSON b の中身の、面 i の後の材料（面の番号は光の通る順）。面の並びを直接書いたブロックだけ分かる
fn inside(b: &Value, i: usize) -> Option<Material> {
    let rows = b["source"].get("surfaces").or_else(|| b.get("surfaces"))?;
    let rows: Vec<&Value> = (rows.as_array()?.iter())
        .filter(|r| r.get("coordinate_break").is_none_or(Value::is_null))
        .collect();
    let k = match b["reversed"].as_bool() {
        Some(true) => rows.len().checked_sub(i + 2)?,
        _ => i,
    };
    material(&rows.get(k)?["medium"])
}

fn material(v: &Value) -> Option<Material> {
    match v {
        Value::Null => Some(Material::Air),
        v => {
            let m: MediumSpec = serde_json::from_value(v.clone()).ok()?;
            m.material().ok()
        }
    }
}

/// 状態の項目 set を当てたブロック b の、面 i の後の媒質（数だけの上書きを当てる前）と、数だけの上書き
fn medium(b: &Value, set: &Map<String, Value>, i: u64) -> (Option<Material>, Vec<(Key, f64)>) {
    let mut b = b.clone();
    if let Some(o) = b.as_object_mut() {
        super::merge(o, set);
    }
    let edits = items(&b["surface_edits"]);
    let here = |k: &Key| k.0 == Some(i);
    let own = edits.iter().find(|(k, _)| here(k) && k.2 == "medium");
    let nums = (edits.iter())
        .filter(|(k, _)| here(k) && MODEL_NUMS.contains(&k.2.as_str()))
        .filter_map(|(k, x)| Some((k.clone(), x.as_f64()?)))
        .collect();
    let m = match own {
        Some((_, v)) => material(v),
        None => usize::try_from(i).ok().and_then(|i| inside(&b, i)),
    };
    (m, nums)
}

/// モデルガラスの数だけを変えている状態があるか
pub(super) fn any(states: &Value, id: &str) -> bool {
    (states.as_array().into_iter().flatten())
        .filter_map(|s| s.get("set")?.get(id)?.get("surface_edits"))
        .any(|l| (items(l).iter()).any(|(k, _)| MODEL_NUMS.contains(&k.2.as_str())))
}

/// ブロック id の JSON が old から new に変わった。was は変わる前の状態の並び
pub(super) fn keep(
    v: &mut Value,
    id: &str,
    was: &Value,
    old: &Value,
    new: &Value,
) -> Result<(), String> {
    let states = v.get_mut("states").and_then(Value::as_array_mut);
    let was = was.as_array().map(Vec::as_slice).unwrap_or_default();
    for (st, was) in states.into_iter().flatten().zip(was) {
        let name = st["name"].as_str().unwrap_or_default().to_string();
        let set = st.get_mut("set").and_then(|s| s.get_mut(id));
        let (Some(set), Some(before)) = (
            set.and_then(Value::as_object_mut),
            was["set"].get(id).and_then(Value::as_object),
        ) else {
            continue;
        };
        let Some(list) = set.get("surface_edits") else {
            continue;
        };
        let mut list = items(list);
        let mut faces: Vec<u64> = (list.iter())
            .filter(|(k, _)| MODEL_NUMS.contains(&k.2.as_str()))
            .filter_map(|(k, _)| k.0)
            .collect();
        faces.dedup();
        let mut changed = false;
        for i in faces {
            let (now, nums) = medium(new, set, i);
            if nums.is_empty() || matches!(now, None | Some(Material::Model { .. })) {
                continue;
            }
            let (then, own) = medium(old, before, i);
            let m = match then {
                Some(mut m @ Material::Model { .. }) => {
                    for (k, x) in &own {
                        m.set_model(&k.2, *x);
                    }
                    m
                }
                // 前から当てられない数
                Some(_) => continue,
                None => {
                    return Err(format!(
                        "state {name} changes only a number of the model glass of surface {i} of block {id}, and the new material is not a model glass (write the material of that state first)"
                    ))
                }
            };
            let Material::Model { nd, vd, dpgf } = m else {
                continue;
            };
            list.retain(|(k, _)| !(k.0 == Some(i) && MODEL_NUMS.contains(&k.2.as_str())));
            let mut glass = json!({ "n": nd, "v": vd });
            if dpgf != 0.0 {
                glass["dpgf"] = json!(dpgf);
            }
            // 受け継いだ基本の媒質も、状態の材料に替える
            list.retain(|(k, _)| !(k.0 == Some(i) && k.2 == "medium"));
            list.push(((Some(i), None, "medium".into()), glass));
            changed = true;
        }
        if changed {
            set.insert("surface_edits".into(), build(&list));
        }
    }
    Ok(())
}
