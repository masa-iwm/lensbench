//! 状態の操作（[`super::DocOp`] の `add_state`・`move_state`・`rename_state`・`remove_state`・`set_state`）

use super::merge;
use serde_json::{Map, Value};

fn states(v: &mut Value) -> Result<&mut Vec<Value>, String> {
    if v.get("states").is_none_or(Value::is_null) {
        v["states"] = Value::Array(Vec::new());
    }
    v["states"]
        .as_array_mut()
        .ok_or_else(|| "states is not a list".into())
}

fn position(v: &[Value], name: &str) -> Option<usize> {
    v.iter().position(|s| s["name"] == name)
}

/// 状態の名前が光束の名前と重なるか
fn beam_named(v: &Value, name: &str) -> bool {
    v["beams"]
        .as_array()
        .is_some_and(|b| b.iter().any(|x| x["name"] == name))
}

pub(super) fn add(
    v: &mut Value,
    name: &str,
    from: &Option<String>,
    after: &Option<String>,
) -> Result<(), String> {
    if name.is_empty() {
        return Err("a state name can't be empty".into());
    }
    if beam_named(v, name) {
        return Err(format!("{} is already a beam name", name));
    }
    let sts = states(v)?;
    if position(sts, name).is_some() {
        return Err(format!("state {name} already exists"));
    }
    let mut st = match from {
        Some(f) => sts[position(sts, f).ok_or_else(|| format!("no state {f}"))?].clone(),
        None => serde_json::json!({}),
    };
    st["name"] = Value::from(name);
    let at = match after {
        Some(a) => position(sts, a).ok_or_else(|| format!("no state {a}"))? + 1,
        None => sts.len(),
    };
    sts.insert(at, st);
    Ok(())
}

pub(super) fn move_to(v: &mut Value, name: &str, after: &Option<String>) -> Result<(), String> {
    let sts = states(v)?;
    let i = position(sts, name).ok_or_else(|| format!("no state {name}"))?;
    if after.as_deref() == Some(name) {
        return Ok(());
    }
    let st = sts.remove(i);
    let at = match after {
        Some(a) => position(sts, a).ok_or_else(|| format!("no state {a}"))? + 1,
        None => 0,
    };
    sts.insert(at, st);
    Ok(())
}

pub(super) fn rename(v: &mut Value, from: &str, to: &str) -> Result<(), String> {
    if to.is_empty() {
        return Err("a state name can't be empty".into());
    }
    if from != to && beam_named(v, to) {
        return Err(format!("{} is already a beam name", to));
    }
    let sts = states(v)?;
    let i = position(sts, from).ok_or_else(|| format!("no state {from}"))?;
    if from != to && position(sts, to).is_some() {
        return Err(format!("state {to} already exists"));
    }
    sts[i]["name"] = Value::from(to);
    for st in sts.iter_mut() {
        for p in st
            .get_mut("picks")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if p["from"] == from {
                p["from"] = Value::from(to);
            }
        }
    }
    for b in v
        .get_mut("beams")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if b["state"] == from {
            b["state"] = Value::from(to);
        }
    }
    if let Some(s) = v.pointer_mut("/gui/view/state").filter(|s| *s == from) {
        *s = Value::from(to);
    }
    Ok(())
}

pub(super) fn remove(v: &mut Value, name: &str) -> Result<(), String> {
    if let Some(b) = v["beams"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["state"] == name)
    {
        return Err(format!(
            "beam {} uses state {}",
            b["name"].as_str().unwrap_or_default(),
            name
        ));
    }
    let sts = states(v)?;
    let i = position(sts, name).ok_or_else(|| format!("no state {name}"))?;
    sts.remove(i);
    for st in sts.iter_mut() {
        if let Some(Value::Array(p)) = st.get_mut("picks") {
            p.retain(|x| x["from"] != name);
        }
    }
    if sts.is_empty() {
        v.as_object_mut().map(|o| o.remove("states"));
    }
    if v.pointer("/gui/view/state").is_some_and(|s| s == name) {
        if let Some(o) = v.pointer_mut("/gui/view").and_then(Value::as_object_mut) {
            o.remove("state");
        }
    }
    Ok(())
}

pub(super) fn set(
    v: &mut Value,
    name: &str,
    block: Option<&str>,
    fields: &Map<String, Value>,
) -> Result<(), String> {
    if let Some(b) = block {
        if !crate::refs::ids(v).contains(b) {
            return Err(format!("no block {b}"));
        }
    } else if fields.contains_key("blocks") || fields.contains_key("states") {
        return Err("set_state can't change blocks or states".into());
    }
    let sts = states(v)?;
    let i = position(sts, name).ok_or_else(|| format!("no state {name}"))?;
    let st = &mut sts[i];
    let (k, o) = match block {
        Some(b) => ("set", st["set"][b].take()),
        None => ("system", st["system"].take()),
    };
    let mut o = match o {
        Value::Object(o) => o,
        _ => Map::new(),
    };
    merge(&mut o, fields);
    let slot = match block {
        Some(b) => &mut st["set"][b],
        None => &mut st["system"],
    };
    *slot = Value::Object(o);
    // 空になった表は書かない
    if slot.as_object().is_some_and(Map::is_empty) {
        if let (Some(b), Some(m)) = (block, st[k].as_object_mut()) {
            m.remove(b);
        }
    }
    if st[k].as_object().is_some_and(Map::is_empty) {
        st.as_object_mut().map(|m| m.remove(k));
    }
    Ok(())
}

/// 状態 name のピックアップを picks に置き換える（空なら `picks` を書かない）
pub(super) fn set_picks(
    v: &mut Value,
    name: &str,
    picks: &[crate::state_picks::StatePick],
) -> Result<(), String> {
    let sts = states(v)?;
    let i = position(sts, name).ok_or_else(|| format!("no state {name}"))?;
    let st = sts[i]
        .as_object_mut()
        .ok_or_else(|| format!("state {name} is not an object"))?;
    if picks.is_empty() {
        st.remove("picks");
    } else {
        st.insert(
            "picks".into(),
            serde_json::to_value(picks).map_err(|e| e.to_string())?,
        );
    }
    Ok(())
}
