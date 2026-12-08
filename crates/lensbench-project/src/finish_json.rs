//! プロジェクトの JSON の仕上げの一覧（[`crate::finish::FinishSpec`] の形、`face`・`edge`・`mech` と `reflect`・
//! `scatter`）と、面の行・面の上書き・絞り・玉の縁・機構部品の項目に書いた仕上げとの行き来。版 1 の `finishes` の
//! 変換（[`crate::upgrade`]）と、仕上げを一覧で持つ組合せ（GUI）が使う

use serde_json::{json, Map, Value};

/// 版 1 の `finishes` を分けて消す。書き直したら true
pub(crate) fn finishes_v1(v: &mut Value, notes: &mut Vec<String>) -> Result<bool, String> {
    if v.get("format").and_then(Value::as_str) == Some(crate::sysfile::FORMAT) {
        return Ok(false);
    }
    let Some(Value::Array(list)) = v.as_object_mut().and_then(|o| o.remove("finishes")) else {
        return Ok(false);
    };
    notes.extend(spread(v, list));
    Ok(true)
}

/// 仕上げの一覧を、プロジェクト v のブロック・機構部品の項目に書く。書けないもの（無いブロック・機構部品、玉の
/// ブロックでない縁、座標ブレーク）は捨てて、その注意を返す
pub fn spread(v: &mut Value, list: Vec<Value>) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(o) = v.as_object_mut() else {
        return notes;
    };
    for f in list {
        if let Err(e) = spread_one(o, &f) {
            notes.push(format!("{e}; the finish was dropped"));
        }
    }
    notes
}

fn spread_one(o: &mut Map<String, Value>, f: &Value) -> Result<(), String> {
    let mut vals = Map::new();
    if let Some(r) = f.get("reflect") {
        vals.insert("reflectance".into(), r.clone());
    }
    if let Some(s) = f.get("scatter") {
        vals.insert("scatter".into(), s.clone());
    }
    if let Some(m) = f.get("mech").and_then(Value::as_str) {
        let item = o
            .get_mut("mechanics")
            .and_then(Value::as_array_mut)
            .and_then(|ms| mech_named(ms, m))
            .ok_or_else(|| format!("finishes: no mechanical part {m}"))?;
        merge(item, vals);
    } else if let Some(b) = f.get("face") {
        let (id, i) = face_of(b)?;
        let blk =
            find(o.get_mut("blocks"), &id).ok_or_else(|| format!("finishes: no block {id}"))?;
        put_face(blk, i, vals)?;
    } else if let Some(b) = f.get("edge") {
        let (id, _) = face_of(b)?;
        let blk =
            find(o.get_mut("blocks"), &id).ok_or_else(|| format!("finishes: no block {id}"))?;
        if blk.get("type").and_then(Value::as_str) != Some("lens") {
            return Err(format!(
                "finishes: block {id} is not a lens (an edge finish goes on a lens block)"
            ));
        }
        merge(entry(blk, "edge"), vals);
    } else {
        return Err("finishes: give one of face, edge and mech".into());
    }
    Ok(())
}

/// プロジェクト v のブロック・機構部品の項目に書いた仕上げを一覧にして、項目からは消す（[`spread`] の逆）。
/// 面の上書きは仕上げを消して空になれば消す
pub fn gather(v: &mut Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(b) = v.get_mut("blocks") {
        gather_blocks(b, &mut out);
    }
    if let Some(Value::Array(ms)) = v.get_mut("mechanics") {
        for k in 0..ms.len() {
            let name = mech_name(&ms[k], k);
            if let Some(m) = ms[k].as_object_mut() {
                if let Some(x) = take(m) {
                    out.push(with(json!({"mech": name}), x));
                }
            }
        }
    }
    out
}

/// 項目 o の仕上げ（`reflectance`・`scatter`）を取り出して、一覧の形（`reflect`・`scatter`）に
fn take(o: &mut Map<String, Value>) -> Option<Map<String, Value>> {
    let mut x = Map::new();
    if let Some(r) = o.remove("reflectance") {
        x.insert("reflect".into(), r);
    }
    if let Some(s) = o.remove("scatter") {
        x.insert("scatter".into(), s);
    }
    (!x.is_empty()).then_some(x)
}

fn with(mut f: Value, x: Map<String, Value>) -> Value {
    if let Some(o) = f.as_object_mut() {
        o.extend(x);
    }
    f
}

fn at(id: &str, i: usize) -> Value {
    json!({"block": id, "surface": i})
}

fn gather_blocks(v: &mut Value, out: &mut Vec<Value>) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| gather_blocks(x, out)),
        Value::Object(o) => {
            for k in ["blocks", "ports", "b", "c", "d"] {
                if let Some(x) = o.get_mut(k) {
                    gather_blocks(x, out);
                }
            }
            if o.get("type").is_none() {
                return;
            }
            let id = o
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let ty = o
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let rev = o.get("reversed").and_then(Value::as_bool) == Some(true);
            let rows = match ty.as_str() {
                "lens" => o.get_mut("source").and_then(|s| s.get_mut("surfaces")),
                "surfaces" => o.get_mut("surfaces"),
                _ => None,
            };
            if let Some(Value::Array(rows)) = rows {
                let mut faces: Vec<&mut Value> = rows
                    .iter_mut()
                    .filter(|q| q.get("coordinate_break").is_none())
                    .collect();
                let n = faces.len();
                for (k, q) in faces.iter_mut().enumerate() {
                    let i = if rev { n - 1 - k } else { k };
                    if let Some(x) = q.as_object_mut().and_then(take) {
                        out.push(with(json!({"face": at(&id, i)}), x));
                    }
                }
            }
            if ty == "mirror" {
                if let Some(x) = o
                    .get_mut("surface")
                    .and_then(Value::as_object_mut)
                    .and_then(take)
                {
                    out.push(with(json!({"face": at(&id, 0)}), x));
                }
                if o.get("surface").is_some_and(|s| s == &json!({})) {
                    o.remove("surface");
                }
            }
            if ty == "stop" {
                if let Some(x) = take(o) {
                    out.push(with(json!({"face": at(&id, 0)}), x));
                }
            }
            if let Some(x) = o
                .remove("edge")
                .and_then(|mut e| e.as_object_mut().and_then(take))
            {
                out.push(with(json!({"edge": at(&id, 0)}), x));
            }
            if let Some(Value::Array(es)) = o.get_mut("surface_edits") {
                es.retain_mut(|e| {
                    let i = e.get("surface").and_then(Value::as_u64);
                    let Some(set) = e.get_mut("set").and_then(Value::as_object_mut) else {
                        return true;
                    };
                    if let (Some(i), Some(x)) = (i, take(set)) {
                        out.push(with(json!({"face": at(&id, i as usize)}), x));
                    }
                    !set.is_empty()
                });
                if es.is_empty() {
                    o.remove("surface_edits");
                }
            }
        }
        _ => {}
    }
}

fn face_of(b: &Value) -> Result<(String, usize), String> {
    let id = b
        .get("block")
        .and_then(Value::as_str)
        .ok_or("finishes: face without block")?;
    if b.get("coordbrk").and_then(Value::as_bool) == Some(true) {
        return Err(format!("finishes: block {id} is a coordinate break"));
    }
    let i = b.get("surface").and_then(Value::as_u64).unwrap_or(0) as usize;
    Ok((id.to_string(), i))
}

/// 機構部品 k の名前（名前・品の名前・mech1, mech2, … の順。展開の名前の付け方と同じ）
fn mech_name(x: &Value, k: usize) -> String {
    for key in ["name", "item"] {
        if let Some(s) = x.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return s.to_string();
        }
    }
    format!("mech{}", k + 1)
}

/// 名前 m の機構部品
fn mech_named<'a>(ms: &'a mut [Value], m: &str) -> Option<&'a mut Map<String, Value>> {
    let k = ms
        .iter()
        .enumerate()
        .position(|(k, x)| mech_name(x, k) == m)?;
    ms[k].as_object_mut()
}

/// 木（群・BS の腕の中も）から id のブロック
fn find<'a>(v: Option<&'a mut Value>, id: &str) -> Option<&'a mut Map<String, Value>> {
    match v? {
        Value::Array(a) => a.iter_mut().find_map(|x| find(Some(x), id)),
        Value::Object(o) => {
            if o.get("type").is_some() && o.get("id").and_then(Value::as_str) == Some(id) {
                return Some(o);
            }
            o.iter_mut()
                .filter(|(k, _)| matches!(k.as_str(), "blocks" | "ports" | "b" | "c" | "d"))
                .find_map(|(_, x)| find(Some(x), id))
        }
        _ => None,
    }
}

fn entry<'a>(o: &'a mut Map<String, Value>, k: &str) -> &'a mut Map<String, Value> {
    let e = o.entry(k).or_insert_with(|| json!({}));
    if !e.is_object() {
        *e = json!({});
    }
    match e {
        Value::Object(m) => m,
        _ => unreachable!("the entry was made an object above"),
    }
}

fn merge(o: &mut Map<String, Value>, vals: Map<String, Value>) {
    o.extend(vals);
}

/// ブロックの面 i に仕上げを書く: 面を直接書いたブロックはその面の行、鏡は面、絞りはブロック、ほかは面の上書き
fn put_face(
    blk: &mut Map<String, Value>,
    i: usize,
    vals: Map<String, Value>,
) -> Result<(), String> {
    let ty = blk
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let rev = blk.get("reversed").and_then(Value::as_bool) == Some(true);
    let rows = match ty.as_str() {
        "lens" => blk.get_mut("source").and_then(|s| s.get_mut("surfaces")),
        "surfaces" => blk.get_mut("surfaces"),
        "mirror" if i == 0 => {
            merge(entry(blk, "surface"), vals);
            return Ok(());
        }
        "stop" if i == 0 => {
            merge(blk, vals);
            return Ok(());
        }
        _ => None,
    };
    if let Some(Value::Array(rows)) = rows {
        let mut faces: Vec<&mut Value> = rows
            .iter_mut()
            .filter(|q| q.get("coordinate_break").is_none())
            .collect();
        let n = faces.len();
        if i >= n {
            return Err(format!("finishes: surface {i} ({n} surfaces)"));
        }
        let k = if rev { n - 1 - i } else { i };
        let q = faces[k]
            .as_object_mut()
            .ok_or("finishes: a surface is not an object")?;
        merge(q, vals);
        return Ok(());
    }
    let es = blk.entry("surface_edits").or_insert_with(|| json!([]));
    let es = es.as_array_mut().ok_or("surface_edits is not a list")?;
    let at = es.iter().position(|e| {
        e.get("surface").and_then(Value::as_u64) == Some(i as u64)
            && e.get("coordinate_break").is_none()
    });
    let k = at.unwrap_or_else(|| {
        es.push(json!({"surface": i, "set": {}}));
        es.len() - 1
    });
    let e = &mut es[k];
    let e = e.as_object_mut().ok_or("a surface edit is not an object")?;
    merge(entry(e, "set"), vals);
    Ok(())
}
