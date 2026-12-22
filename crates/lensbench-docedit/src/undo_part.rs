//! 文書の途中の変更だけを戻す: 変更の前 before・後 after と今の文書 now から、その変更の分を戻して後の変更を残した
//! 文書を作る。同じ値を後から変えていれば（どちらを採るか決められないので）作らない
//!
//! プロジェクトの JSON を項目ごとに見る。並びはブロックを id で、状態などを名前で合わせる（後から足した・消した・
//! 動かした物があっても、触っていない物は番号でずれない）

use std::collections::BTreeMap;

use lensbench_project::Project;
use serde_json::{Map, Value};

/// after から before への変更を now に当てた文書。後の変更と重なれば None
pub(crate) fn undo_part(before: &Project, after: &Project, now: &Project) -> Option<Project> {
    if after == now {
        return Some(before.clone());
    }
    let v = |p: &Project| serde_json::to_value(p).ok();
    let (b, a, n) = (v(before)?, v(after)?, v(now)?);
    let out = item(Some(&b), Some(&a), Some(&n)).ok()??;
    Project::from_json(&out.to_string()).ok()
}

/// 後の変更と重なった
struct Clash;

/// 1 つの項目（無いことも値として見る）
fn item(b: Option<&Value>, a: Option<&Value>, n: Option<&Value>) -> Result<Option<Value>, Clash> {
    if b == a || b == n {
        return Ok(n.cloned());
    }
    if a == n {
        return Ok(b.cloned());
    }
    match (b, a, n) {
        // 種類の違うブロックなど、別の物になっていれば項目ごとに混ぜない
        (Some(Value::Object(b)), Some(Value::Object(a)), Some(Value::Object(n)))
            if b.get("type") == a.get("type") && a.get("type") == n.get("type") =>
        {
            let mut out = Map::new();
            let mut keys: Vec<&String> = n.keys().collect();
            keys.extend(b.keys().filter(|k| !n.contains_key(*k)));
            for k in keys {
                if let Some(x) = item(b.get(k), a.get(k), n.get(k))? {
                    out.insert(k.clone(), x);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        (Some(Value::Array(b)), Some(Value::Array(a)), Some(Value::Array(n))) => {
            list(b, a, n).map(|x| Some(Value::Array(x)))
        }
        _ => Err(Clash),
    }
}

/// 並び
fn list(b: &[Value], a: &[Value], n: &[Value]) -> Result<Vec<Value>, Clash> {
    let (Some(kb), Some(ka), Some(kn)) = (names(b), names(a), names(n)) else {
        // 名前で合わせられない並びは、長さが同じときだけ番号で
        if b.len() != a.len() || a.len() != n.len() {
            return Err(Clash);
        }
        let mut out = Vec::new();
        for ((b, a), n) in b.iter().zip(a).zip(n) {
            out.extend(item(Some(b), Some(a), Some(n))?);
        }
        return Ok(out);
    };
    // 並びの順を後から変えていれば今の順、変更が順を変えていれば前の順（両方なら決められない）
    let order = if kb == ka {
        &kn
    } else if ka == kn {
        &kb
    } else {
        return Err(Clash);
    };
    let by = |k: &[String], v: &[Value]| -> BTreeMap<String, Value> {
        k.iter().cloned().zip(v.iter().cloned()).collect()
    };
    let (b, a, n) = (by(&kb, b), by(&ka, a), by(&kn, n));
    let mut out = Vec::new();
    for k in order {
        out.extend(item(b.get(k), a.get(k), n.get(k))?);
    }
    // 順に無い物（変更が足した・後から消した）も、重なりが無いことを確かめる
    for k in ka.iter().filter(|k| !order.contains(k)) {
        if item(b.get(k), a.get(k), n.get(k))?.is_some() {
            return Err(Clash);
        }
    }
    Ok(out)
}

/// 並びの物の名前（ブロックの id、状態などの name）。空気は後から id が付くことがあるので、前の物の名前で呼ぶ。
/// 名前の無い物・同じ名前があれば None
fn names(v: &[Value]) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for x in v {
        let s = |k: &str| {
            x.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let k = if s("type").as_deref() == Some("air") {
            format!("{}\n", out.last().map_or("", String::as_str))
        } else {
            s("id").or_else(|| s("name"))?
        };
        if out.contains(&k) {
            return None;
        }
        out.push(k);
    }
    Some(out)
}
