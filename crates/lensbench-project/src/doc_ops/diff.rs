//! 2 つのプロジェクトの差を文書の操作の列にする（GUI の編集・元に戻すを serve の `doc_edit` と同じ操作にする）。
//! 当てると必ず後のプロジェクトになる: ブロックの項目・id の無い空気の値の変更は細かい操作に訳し、訳せない変更は
//! ブロックの並びをまるごと置き換える

use super::{apply_value, read_checked, DocOp};
use crate::Project;
use serde_json::{Map, Value};

/// ブロックの中の並びと id（項目の比べから外す。id の違いは名前の変更）
const NESTED: [&str; 3] = ["blocks", "ports", "id"];

/// a から b への操作の列（同じなら空）。`apply(a, &diff(a, b)?)` は b と同じプロジェクトになる
pub fn diff(a: &Project, b: &Project) -> Result<Vec<DocOp>, String> {
    diff_applied(a, b).map(|(ops, _)| ops)
}

/// 変わった所を見るための差（元に戻すの段の名前など）。[`diff`] と同じ操作だが、当てて b になるかを確かめない
/// （細かく訳せない変更はブロックの並びの置き換え）。当てる操作には [`diff`] を使う
pub fn changes(a: &Project, b: &Project) -> Result<Vec<DocOp>, String> {
    let va = serde_json::to_value(a).map_err(|e| e.to_string())?;
    let vb = serde_json::to_value(b).map_err(|e| e.to_string())?;
    if va == vb {
        return Ok(Vec::new());
    }
    let mut ops = Vec::new();
    if let Some(fields) = top(&va, &vb) {
        ops.push(DocOp::SetProject { fields });
    }
    let n = ops.len();
    let ids = (crate::refs::ids(&va), crate::refs::ids(&vb));
    if top_blocks(&va["blocks"], &vb["blocks"], &ids, &mut ops).is_none() {
        ops.truncate(n);
        ops.push(DocOp::ReplaceBlocks {
            blocks: b.blocks.clone(),
        });
    }
    Ok(ops)
}

/// [`diff`] と、その操作を a に当てたプロジェクト（b と同じ内容。当て直さずに文書の正にできる）
pub fn diff_applied(a: &Project, b: &Project) -> Result<(Vec<DocOp>, Project), String> {
    let va = serde_json::to_value(a).map_err(|e| e.to_string())?;
    let vb = serde_json::to_value(b).map_err(|e| e.to_string())?;
    if va == vb {
        return Ok((Vec::new(), a.clone()));
    }
    let mut head = Vec::new();
    if let Some(fields) = top(&va, &vb) {
        head.push(DocOp::SetProject { fields });
    }
    let mut fine = head.clone();
    let ids = (crate::refs::ids(&va), crate::refs::ids(&vb));
    if top_blocks(&va["blocks"], &vb["blocks"], &ids, &mut fine).is_some() {
        if let Some(p) = applied(&va, &fine, &vb) {
            return Ok((fine, p));
        }
    }
    head.push(DocOp::ReplaceBlocks {
        blocks: b.blocks.clone(),
    });
    match applied(&va, &head, &vb) {
        Some(p) => Ok((head, p)),
        None => Err("the change can't be written as document operations".into()),
    }
}

/// ops を va（前のプロジェクトの JSON）に当てて want と同じになれば、当てたプロジェクト（want は型から書いた JSON
/// なので、同じなら型で読み直しても同じ）
fn applied(va: &Value, ops: &[DocOp], want: &Value) -> Option<Project> {
    let v = apply_value(va.clone(), ops).ok()?;
    if v != *want {
        return None;
    }
    read_checked(v).ok()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// 並びの先頭が id の無い絞り（前の絞り。後の空気は `set_air` の after 無しで指す）
fn lead_stop(v: &[Value]) -> bool {
    v.first()
        .is_some_and(|b| b["type"] == "stop" && id(b).is_empty())
}

/// 最上位の並びの差。前の絞りが出入りするときは `set_lead` で置く・外す（置くのは先に、外すのは後の空気の値を
/// 変えた後に。どちらも後の空気は after 無しの `set_air` で指す）
fn top_blocks(a: &Value, b: &Value, ids: &Ids, ops: &mut Vec<DocOp>) -> Option<()> {
    let (a, b) = (list(a), list(b));
    match (lead_stop(a), lead_stop(b)) {
        (true, false) => {
            blocks(&a[1..], b, Some(0), ids, ops)?;
            ops.push(DocOp::SetLead { stop: None });
            Some(())
        }
        (false, true) => {
            ops.push(DocOp::SetLead {
                stop: Some(Box::new(serde_json::from_value(b[0].clone()).ok()?)),
            });
            let head_air = a
                .first()
                .is_some_and(|x| x["type"] == "air" && id(x).is_empty());
            let mut a = a.to_vec();
            if !head_air {
                a.insert(0, serde_json::json!({ "type": "air", "t": 0.0 }));
            }
            blocks(&a, &b[1..], Some(0), ids, ops)
        }
        (lead, _) => blocks(a, b, lead.then_some(1), ids, ops),
    }
}

fn id(b: &Value) -> &str {
    b["id"].as_str().unwrap_or_default()
}

/// 最上位の項目の差（ブロックの並びを除く。消えた項目は null）
fn top(a: &Value, b: &Value) -> Option<Map<String, Value>> {
    let f = fields(a, b, &["blocks"])?;
    (!f.is_empty()).then_some(f)
}

/// a・b（JSON の物）の項目の差（skip の鍵を除く。消えた項目は null）。物でなければ None
fn fields(a: &Value, b: &Value, skip: &[&str]) -> Option<Map<String, Value>> {
    let (x, y) = (a.as_object()?, b.as_object()?);
    let mut f = Map::new();
    for (k, vb) in y {
        if !skip.contains(&k.as_str()) && x.get(k) != Some(vb) {
            f.insert(k.clone(), vb.clone());
        }
    }
    for k in x.keys() {
        if !skip.contains(&k.as_str()) && !y.contains_key(k) {
            f.insert(k.clone(), Value::Null);
        }
    }
    Some(f)
}

/// 前と後の文書の id
type Ids = (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
);

/// 同じ形（同じ並び・同じ種類）のブロックの並びの、項目の差を操作にする。同じ場所で id だけが違い、前の id が後に
/// 無く後の id が前に無ければ id の変更（参照も付け替わる）。形が違えば None
/// lead_air は after 無しの `set_air` で指す空気（前の絞りの後の空気）の番号
fn blocks(
    a: &[Value],
    b: &[Value],
    lead_air: Option<usize>,
    ids: &Ids,
    ops: &mut Vec<DocOp>,
) -> Option<()> {
    if a.len() != b.len() {
        return None;
    }
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x["type"] != y["type"] {
            return None;
        }
        if id(x) != id(y) {
            let renamed = !id(x).is_empty()
                && !id(y).is_empty()
                && !ids.1.contains(id(x))
                && !ids.0.contains(id(y));
            if !renamed {
                return None;
            }
            ops.push(DocOp::RenameBlock {
                block: id(x).to_string(),
                to: id(y).to_string(),
            });
        }
        // 中の並び（群の blocks、BS の口の先）
        match (x.get("blocks"), y.get("blocks")) {
            (None, None) => {}
            (Some(p), Some(q)) => blocks(list(p), list(q), None, ids, ops)?,
            _ => return None,
        }
        match (x.get("ports"), y.get("ports")) {
            (None, None) => {}
            (Some(p), Some(q)) => {
                let f = fields(p, q, &["b", "c", "d"])?;
                if !f.is_empty() {
                    return None;
                }
                for k in ["b", "c", "d"] {
                    match (p.get(k), q.get(k)) {
                        (None, None) => {}
                        (Some(s), Some(t)) => blocks(list(s), list(t), None, ids, ops)?,
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
        let f = fields(x, y, &NESTED)?;
        if f.is_empty() {
            continue;
        }
        if !id(y).is_empty() {
            ops.push(DocOp::SetBlock {
                block: id(y).to_string(),
                fields: f,
            });
        } else if x["type"] == "air" {
            // id の無い空気は前のブロックの id で指す（前の絞りの後なら after 無し）
            let after = match i.checked_sub(1).map(|j| &b[j]) {
                _ if lead_air == Some(i) => None,
                Some(p) if !id(p).is_empty() => Some(id(p).to_string()),
                _ => return None,
            };
            ops.push(DocOp::SetAir { after, fields: f });
        } else if x["type"] == "stop" && i == 0 && lead_air == Some(1) {
            // 前の絞りの値
            ops.push(DocOp::SetLead {
                stop: Some(Box::new(serde_json::from_value(y.clone()).ok()?)),
            });
        } else {
            return None;
        }
    }
    Some(())
}
