//! 群の中の並びが変わったときに、群の面を番号で指す所を同じ面に付いて行かせる。群の面の番号は中の面を続けて数えたもの
//! なので、中のブロックを出し入れ・並べ替えると、同じ番号が黙って別の面を指すことになる

use std::collections::BTreeMap;

use serde_json::Value;

use crate::refs::inner_face;
use crate::{Block, Project};

/// 中の並びが変わった群・解いた群と、変わる前の中のブロック
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovedFaces(Vec<(String, Vec<Value>)>);

impl MovedFaces {
    /// 文書 a から b で、中の並びが変わった群と、中のブロックを残して無くなった群
    pub fn between(a: &Project, b: &Project) -> MovedFaces {
        let (was, now) = (orders(&a.blocks), orders(&b.blocks));
        let left = crate::refs::ids(&serde_json::json!({ "blocks": b.blocks }));
        let moved = (was.iter()).filter(|(g, ids)| match now.get(*g) {
            Some(x) => x != *ids,
            None => !ids.is_empty() && ids.iter().all(|x| left.contains(x)),
        });
        let moved: Vec<&String> = moved.map(|(g, _)| g).collect();
        if moved.is_empty() {
            return MovedFaces::default();
        }
        let all = serde_json::to_value(&a.blocks).unwrap_or_default();
        let inner = |g: &String| {
            let list = block(&all, g).and_then(|x| x["blocks"].as_array().cloned());
            (g.clone(), list.unwrap_or_default())
        };
        MovedFaces(moved.into_iter().map(inner).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 並びの変わった群の id
    pub fn groups(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|x| x.0.as_str())
    }

    /// 前に群 g の k 番目（座標ブレークを除いて 0 から）だった面を持つ、群でないブロックとその面の番号。文書から
    /// 決められなければ None
    pub fn to(&self, g: &str, k: usize) -> Option<(String, usize)> {
        let (_, inner) = self.0.iter().find(|x| x.0 == g)?;
        inner_leaf(inner, k)
    }
}

/// 文書 a のブロックを並べ替えた文書 b の、並びの変わった群の面を番号で指す所を、同じ面を持つ中のブロックを指すように
/// 直した文書。同じ面を文書から決められない所（面の数の分からない品の後ろの面、群そのものの面の上書き・操作・絞りの面）が
/// あれば、その群の id を返す
pub fn follow_moved(a: &Project, b: &Project) -> Result<Project, String> {
    let moved = MovedFaces::between(a, b);
    if moved.is_empty() {
        return Ok(b.clone());
    }
    let mut v = serde_json::to_value(b).map_err(|e| e.to_string())?;
    // 直した先はいつも群でないブロックの面なので、外の群と内の群のどちらから直してもよい
    for g in moved.groups() {
        if !follow(&mut v, g, &|k| moved.to(g, k)) {
            return Err(g.to_string());
        }
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// 解いた群 g（中のブロックは inner）の面を番号で指す所を、同じ面を持つ中のブロックに。決められない所はそのまま残して false
pub(crate) fn leave(v: &mut Value, g: &str, inner: &[Value]) -> bool {
    crate::refs::unwrap_mechs(v, g, inner);
    follow(v, g, &|k| inner_leaf(inner, k))
}

/// 群 g を解いても、群の面を番号で指す所が全部、同じ面に付いて行くか
pub fn can_leave(p: &Project, g: &str) -> bool {
    let mut v = serde_json::to_value(p).unwrap_or_default();
    let inner = block(&v["blocks"], g).and_then(|x| x["blocks"].as_array().cloned());
    inner.is_some_and(|inner| leave(&mut v, g, &inner))
}

/// 群の id → 中の群でないブロックの id の並び（空気を除く）
fn orders(blocks: &[Block]) -> BTreeMap<String, Vec<String>> {
    fn walk(bs: &[Block], open: &mut Vec<String>, out: &mut BTreeMap<String, Vec<String>>) {
        for b in bs {
            match b {
                Block::Air { .. } => {}
                Block::Group { id, blocks, .. } => {
                    out.entry(id.clone()).or_default();
                    open.push(id.clone());
                    walk(blocks, open, out);
                    open.pop();
                }
                _ => {
                    for g in open.iter() {
                        let ids = out.entry(g.clone()).or_default();
                        ids.push(b.id().to_string());
                    }
                }
            }
            if let Block::Splitter { spec, .. } = b {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    walk(l, &mut Vec::new(), out);
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(blocks, &mut Vec::new(), &mut out);
    out
}

fn block<'v>(bs: &'v Value, id: &str) -> Option<&'v Value> {
    bs.as_array()?.iter().find_map(|b| {
        if b["id"] == id {
            return Some(b);
        }
        (crate::BLOCK_LISTS.iter()).find_map(|k| block(b.pointer(k)?, id))
    })
}

/// 並びの k 番目の面を持つ、群でないブロックとその面の番号（[`inner_face`]。群なら中へ）
fn inner_leaf(bs: &[Value], k: usize) -> Option<(String, usize)> {
    let (id, k) = inner_face(bs, k)?;
    let at = bs.iter().find(|b| b["id"] == id.as_str())?;
    match at["type"] == "group" {
        true => inner_leaf(at["blocks"].as_array()?, k),
        false => Some((id, k)),
    }
}

/// 文書 v の、群 g の面を番号で指す所を to の面に。決められない所はそのままにして false
fn follow(v: &mut Value, g: &str, to: &dyn Fn(usize) -> Option<(String, usize)>) -> bool {
    let own = |x: &Value| {
        ["surface_edits", "surface_ops"]
            .iter()
            .any(|k| x[*k].as_array().is_some_and(|a| !a.is_empty()))
            || !x["stop"].is_null()
    };
    let states = v["states"].as_array().into_iter().flatten();
    let own =
        block(&v["blocks"], g).is_some_and(own) || states.into_iter().any(|s| own(&s["set"][g]));
    let lost = std::cell::Cell::new(!faces(v, g, to) || own);
    let name = |s: &str| {
        let x = crate::var_refs::move_name(s, g, to)?;
        lost.set(lost.get() || x.is_none());
        x.map(Some)
    };
    for d in crate::row_refs::var_sections(v) {
        crate::var_refs::map_names(d, &name);
    }
    crate::row_refs::each_face_name(v, &name, &str::to_string);
    for r in crate::refs::arr_mut(v, "ranges") {
        if let Some(Some(t)) = r["value"].as_str().and_then(name) {
            r["value"] = Value::from(t);
        }
    }
    // 決められない量は `lost` が立つ。住所はそのままにして、群と一緒に外れる
    crate::motions::map_moved(v, &|s| name(s).filter(Option::is_some));
    !lost.get()
}

/// x の中の面の参照 `{"block": g, "surface": k}` を直す。決められない所はそのままにして false
fn faces(x: &mut Value, g: &str, to: &dyn Fn(usize) -> Option<(String, usize)>) -> bool {
    match x {
        Value::Object(o) => {
            // 面を書いていない参照は、品そのもの（状態のピックアップの `item`）か最初の面
            let face = o.contains_key("surface") || !o.contains_key("item");
            let mut ok = true;
            if o.get("block").is_some_and(|b| b == g) && face {
                let k = o.get("surface").and_then(Value::as_u64).unwrap_or(0) as usize;
                let cb = o.get("coordbrk") == Some(&Value::Bool(true));
                if let Some((id, j)) = to(k).filter(|_| !cb) {
                    o.insert("block".into(), Value::from(id));
                    o.insert("surface".into(), Value::from(j));
                } else {
                    ok = false;
                }
            }
            // 設計の設定の名前の欄（`block`）は、面の番号を持たない
            let rest = o.iter_mut().filter(|(k, _)| *k != "design");
            rest.fold(ok, |ok, (_, y)| faces(y, g, to) && ok)
        }
        // 決められない所があっても、残りは直す
        Value::Array(a) => {
            let all = a.iter_mut().map(|y| faces(y, g, to));
            all.filter(|ok| !ok).count() == 0
        }
        _ => true,
    }
}
