//! 基本の面の上書きの変更を状態へ写す: 状態の `set` の `surface_edits` はブロックの欄を丸ごと置き換えるので、
//! 基本の値と同じ（受け継いだ）項目は基本の新しい値に合わせ、状態で変えた項目はそのまま残す

use crate::model::{block_id, Block};
use serde_json::{json, Map, Value};

/// 面の上書きの 1 項目の鍵（面か座標ブレークの番号と、面の鍵）
pub(super) type Key = (Option<u64>, Option<u64>, String);

/// 面の媒質がモデルガラスのとき、その数だけを変える鍵
pub(super) const MODEL_NUMS: [&str; 3] = ["nd", "vd", "dpgf"];

/// 面の上書きの並びを項目に開く（書いた順。後の媒質の上書きが打ち消した、前のモデルガラスの数は除く）
pub(super) fn items(list: &Value) -> Vec<(Key, Value)> {
    let mut out = Vec::new();
    for e in list.as_array().into_iter().flatten() {
        let at = (e["surface"].as_u64(), e["coordinate_break"].as_u64());
        if e["set"].get("medium").is_some() {
            out.retain(|((s, c, k), _): &(Key, Value)| {
                !((*s, *c) == at && MODEL_NUMS.contains(&k.as_str()))
            });
        }
        for (k, x) in e["set"].as_object().into_iter().flatten() {
            out.push(((at.0, at.1, k.clone()), x.clone()));
        }
    }
    out
}

/// 項目を面の上書きの並びに戻す（同じ面の項目は最初に出た所にまとめる）
pub(super) fn build(items: &[(Key, Value)]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    let mut at: Vec<(Option<u64>, Option<u64>)> = Vec::new();
    for ((s, c, k), x) in items {
        let i = match at.iter().position(|a| *a == (*s, *c)) {
            Some(i) => i,
            None => {
                at.push((*s, *c));
                let mut e = Map::new();
                if let Some(s) = s {
                    e.insert("surface".into(), json!(s));
                }
                if let Some(c) = c {
                    e.insert("coordinate_break".into(), json!(c));
                }
                e.insert("set".into(), json!({}));
                out.push(Value::Object(e));
                out.len() - 1
            }
        };
        out[i]["set"][k] = x.clone();
    }
    Value::Array(out)
}

/// 値が同じか（数は 1 と 1.0 を同じに。並び・表の中の数も）
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => same_value(x, y),
        _ => a == b,
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_value(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

/// 基本の面の誤差が old から new に変わったときの、状態の値 own（[`follow_base_edits`]）: 項目ごとに、基本の前の値と同じなら新しい値。
/// 基本で誤差を外せば、中身（項・格子）を自分で変えていない状態からも外す。基本で大きさと倍率を入れ替えれば、状態も新しい方に
fn followed_figure(old: &Value, new: &Value, own: &Value) -> Value {
    if !old.is_object() || !own.is_object() {
        return own.clone();
    }
    // 無い項目と null は同じ
    let eq = |a: &Value, b: &Value, k: &str| same_value(&a[k], &b[k]);
    if !new.is_object() {
        let kept = ["zernike", "grid", "added"].iter().all(|k| eq(own, old, k));
        return if kept { new.clone() } else { own.clone() };
    }
    let sized = |v: &Value| v["size"].is_object();
    let swapped = sized(old) != sized(new) && sized(own) == sized(old);
    let turned = sized(old) != sized(own);
    let mut out = own.clone();
    let put = |out: &mut Value, new: &Value, k: &str| match new.get(k) {
        Some(x) => out[k] = x.clone(),
        None => {
            out.as_object_mut().map(|o| o.remove(k));
        }
    };
    for k in ["zernike", "grid", "added", "size", "scale", "angle", "on"] {
        let sizes = matches!(k, "size" | "scale");
        if sizes && turned {
            // 状態が自分で選んだ決め方のまま
            continue;
        }
        if (sizes && swapped) || eq(own, old, k) {
            put(&mut out, new, k);
        } else if let (true, [Some(_), Some(n), Some(_)]) = (
            k != "grid",
            [&old[k], &new[k], &own[k]].map(Value::as_object),
        ) {
            let keys: Vec<String> = n
                .keys()
                .chain(own[k].as_object().into_iter().flat_map(Map::keys))
                .cloned()
                .collect();
            for i in &keys {
                if eq(&own[k], &old[k], i) {
                    put(&mut out[k], &new[k], i);
                }
            }
        }
    }
    out
}

fn find<'a>(m: &'a [(Key, Value)], k: &Key) -> Option<&'a Value> {
    m.iter().find(|(x, _)| x == k).map(|(_, v)| v)
}

/// プロジェクトの JSON v で、ブロック id の基本の `surface_edits` が old から new に変わった: 状態の `surface_edits` の受け継いだ項目を合わせる。
/// 合わせた並びが基本と同じになった状態は、状態の `surface_edits` を消す。
/// 比べるのは面と鍵ごとの値なので、並びの値（`asph` の係数など）は丸ごと同じときだけ受け継いだとみなす
pub fn follow_base_edits(v: &mut Value, id: &str, old: &Value, new: &Value) {
    let (om, nm) = (items(old), items(new));
    let mut keys: Vec<Key> = om.iter().map(|(k, _)| k.clone()).collect();
    for (k, _) in &nm {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    let same_base = |s: &[(Key, Value)]| {
        s.len() == nm.len() && s.iter().all(|(k, x)| same(find(&nm, k), Some(x)))
    };
    // `st["set"][id]` の IndexMut は無い鍵に null を足すので、get_mut で読む（ブロックに触れない状態は変えない）
    for st in v
        .get_mut("states")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let Some(sets) = st.get_mut("set").and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(set) = sets.get_mut(id).and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(list) = set.get("surface_edits") else {
            continue;
        };
        let mut s = items(list);
        // 状態が自分の媒質を持つ面（項目を合わせる前の並びで見る）
        let own: Vec<(Option<u64>, Option<u64>)> = (s.iter())
            .filter(|(k, x)| k.2 == "medium" && !same(Some(x), find(&om, k)))
            .map(|(k, _)| (k.0, k.1))
            .collect();
        for k in &keys {
            let (ov, nv) = (find(&om, k), find(&nm, k));
            if same(ov, nv) {
                continue;
            }
            // 状態が自分の媒質を持つ面に、基本のモデルガラスの数は当てない
            if MODEL_NUMS.contains(&k.2.as_str()) && own.contains(&(k.0, k.1)) {
                continue;
            }
            let pos = s.iter().position(|(x, _)| x == k);
            // 受け継いだ項目: 基本の前の値と同じか、基本にも状態にも無かった
            let inherited = match pos {
                Some(i) => same(Some(&s[i].1), ov),
                None => ov.is_none(),
            };
            if !inherited {
                // 面の誤差は、状態で変えた項目だけを残す
                if let (Some(i), Some(o), Some(n), "figure_error") = (pos, ov, nv, k.2.as_str()) {
                    s[i].1 = followed_figure(o, n, &s[i].1);
                }
                continue;
            }
            match (pos, nv) {
                (Some(i), Some(x)) => s[i].1 = x.clone(),
                (Some(i), None) => {
                    s.remove(i);
                }
                (None, Some(x)) => s.push((k.clone(), x.clone())),
                (None, None) => {}
            }
        }
        if !same_base(&s) {
            set.insert("surface_edits".into(), build(&s));
            continue;
        }
        // 基本と同じになった: 状態の surface_edits を消し、中身の無くなった項目と set も消す
        set.remove("surface_edits");
        if set.is_empty() {
            sets.remove(id);
        }
        if sets.is_empty() {
            if let Some(o) = st.as_object_mut() {
                o.remove("set");
            }
        }
    }
}

/// id のブロック（[`crate::find_block_mut`] の読む形。群・BS の枝の中も、[`crate::block_pointers`] と同じ順で最初のもの）
pub fn find_block<'x>(blocks: &'x [Block], id: &str) -> Option<&'x Block> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if block_id(b) == id {
            return Some(b);
        }
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        if let Some(x) = kids.into_iter().find_map(|k| find_block(k, id)) {
            return Some(x);
        }
    }
    None
}
