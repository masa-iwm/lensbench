//! プロジェクトの JSON の中でブロックの id を指す所（参照）を、id を変える・ブロックを消すときに一緒に直す。
//! 切れた参照（無い id を指す所）も探す。参照は次の所:
//!
//! - 状態の `set` の鍵、状態のピックアップ（`states[].picks` の `to`・`src`）
//! - 合流（`join`）の入る BS（`splitter`）
//! - 面の参照 `{"block": id, "surface": i}`: 光束の `turn`、視野の条件（`fields.solve`）、`glrs`、ブロックの
//!   `surface_ops`（状態の `system`・`set` の中も）
//! - 機構部品の `on.block`・`holds`・`gap`（置く基準のブロックを消すと、その部品も消す。[`forget`]）
//! - GUI の見え方（`gui.view` の `locked`・`lock_place`・`mc_order` の要素）
//! - 動き（`motions`）の量の住所（ブロックを消すとその量を外し、動かす量の無くなった動きは外す）
//! - ボタンで合わせた印（`fitted`）のカメラのマウント（ブロックを消すとその印は外す）
//! - 設計の設定（`design`）の変数の名前と id（[`crate::var_refs`]。ブロックを消すとそのブロックを指す変数は外す）
//! - 解析の引数（系のまとめ・実行のパネル・結果のカード）の面・要素の名前（無くなれば印 [`GONE`] を付ける）
//!
//! 視野・波長・状態の行を指す所は [`crate::row_refs`]

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::mech_source::called_json;
use crate::row_refs::GONE;

/// 文書の中の id（ブロック・群・BS の口の先のブロック・取り込みの中の群）。id の無いブロックは入れない
pub fn ids(v: &Value) -> BTreeSet<String> {
    fn walk(bs: &Value, out: &mut BTreeSet<String>) {
        for b in bs.as_array().into_iter().flatten() {
            if let Some(id) = b["id"].as_str().filter(|s| !s.is_empty()) {
                out.insert(id.to_string());
            }
            for g in b["groups"].as_array().into_iter().flatten() {
                if let Some(id) = g["id"].as_str().filter(|s| !s.is_empty()) {
                    out.insert(id.to_string());
                }
            }
            for k in crate::BLOCK_LISTS {
                if let Some(sub) = b.pointer(k) {
                    walk(sub, out);
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&v["blocks"], &mut out);
    out
}

/// 面の参照（`"block"` に id の文字を持つオブジェクト）を x の中から全部探し、id の文字に f を当てる
fn faces(x: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    match x {
        Value::Object(o) => {
            if let Some(b) = o.get_mut("block").filter(|b| b.is_string()) {
                f(b);
            }
            for (k, y) in o.iter_mut() {
                if k != "block" {
                    faces(y, f);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|y| faces(y, f)),
        _ => {}
    }
}

/// ブロックの並び（入れ子も）の中の参照: `surface_ops` の面と、合流（`join`）の入る BS、もう 1 度通る（`pass`）プリズム
fn block_ops(bs: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    for b in bs.as_array_mut().into_iter().flatten() {
        if b["type"] == "join" {
            if let Some(x) = b.get_mut("splitter").filter(|x| x.is_string()) {
                f(x);
            }
        }
        if b["type"] == "pass" {
            if let Some(x) = b.get_mut("prism").filter(|x| x.is_string()) {
                f(x);
            }
        }
        if let Some(o) = b.get_mut("surface_ops") {
            faces(o, f);
        }
        for g in b
            .get_mut("groups")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(o) = g.get_mut("surface_ops") {
                faces(o, f);
            }
        }
        for k in crate::BLOCK_LISTS {
            if let Some(sub) = b.pointer_mut(k) {
                block_ops(sub, f);
            }
        }
    }
}

pub(crate) fn arr_mut<'v>(v: &'v mut Value, k: &str) -> impl Iterator<Item = &'v mut Value> {
    v.get_mut(k)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// 文字で id を持つ所（面の参照と、id の並び）の全部に f を当てる。鍵で id を持つ所（状態の `set`）は別
fn strings(v: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    block_ops(&mut v["blocks"], f);
    for k in ["fields", "glrs"] {
        if let Some(x) = v.get_mut(k) {
            faces(x, f);
        }
    }
    for b in arr_mut(v, "beams") {
        if let Some(x) = b.get_mut("turn") {
            faces(x, f);
        }
    }
    for st in arr_mut(v, "states") {
        if let Some(x) = st.get_mut("picks") {
            faces(x, f);
        }
        for k in ["fields", "glrs"] {
            if let Some(x) = st.get_mut("system").and_then(|s| s.get_mut(k)) {
                faces(x, f);
            }
        }
        for part in st
            .get_mut("set")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            if let Some(x) = part.get_mut("surface_ops") {
                faces(x, f);
            }
        }
    }
    for m in arr_mut(v, "mechanics") {
        if let Some(x) = m.get_mut("on") {
            faces(x, f);
        }
        for h in arr_mut(m, "holds") {
            f(h);
        }
    }
    for m in arr_mut(v, "fitted") {
        if let Some(x) = m.get_mut("mount").filter(|x| x.is_string()) {
            f(x);
        }
    }
    if let Some(view) = v.pointer_mut("/gui/view") {
        for k in ["locked", "lock_place"] {
            for x in arr_mut(view, k) {
                f(x);
            }
        }
        for x in arr_mut(view, "mc_order") {
            if let Some(id) = x.get_mut(0).filter(|i| i.is_string()) {
                f(id);
            }
        }
    }
}

/// 鍵で id を持つ表（状態の `set`）
fn keyed(v: &mut Value, f: &mut dyn FnMut(&mut Map<String, Value>)) {
    for st in arr_mut(v, "states") {
        if let Some(m) = st.get_mut("set").and_then(Value::as_object_mut) {
            f(m);
        }
    }
}

/// 取り込みの中への道 `T/L2` の頭の段 `T`（道でなければ全体）
fn path_head(k: &str) -> &str {
    k.split_once('/').map_or(k, |(h, _)| h)
}

/// 動かす量の範囲（`ranges`）の住所 `ブロック.項目` のブロックと項目（系の値は None。[`crate::ValueAt`] と同じく最後の
/// `.` で分ける）
fn range_of(s: &str) -> Option<(&str, &str)> {
    s.trim().rsplit_once('.')
}

/// 動きの量の住所 s のブロック（取り込みの中への道 `T/L2` も。システムの値は None）
fn moved_block(s: &str) -> Option<String> {
    let at: crate::value_at::ValueAt = s.parse().ok()?;
    at.block().map(str::to_string)
}

/// 部品表の利用者の欄（`parts`）の `at` の、ブロックを指す頭の段（`外/中` の `外`）。機構部品の名前・id の無いブロックの位置
/// （`#3` など、`#` の段を含むもの）・空は None
fn part_at_head(at: &str) -> Option<&str> {
    if at.is_empty() || at.split('/').any(|x| x.starts_with('#')) {
        return None;
    }
    at.split('/').next()
}

/// 機構部品の名前（書いていない部品は品の名前か番号の名前。[`called_json`]）
fn mech_names(v: &Value) -> BTreeSet<String> {
    let ms = v["mechanics"].as_array().into_iter().flatten();
    ms.enumerate().map(|(k, m)| called_json(m, k)).collect()
}

/// id `from` を指す参照を全部 `to` にする（ブロックの id そのものは変えない）
pub fn rename(v: &mut Value, from: &str, to: &str) {
    let mechs = mech_names(v);
    for p in arr_mut(v, "parts") {
        let Some(at) = p["at"].as_str() else { continue };
        if part_at_head(at) == Some(from) && !mechs.contains(at) {
            p["at"] = Value::from(format!("{to}{}", &at[from.len()..]));
        }
    }
    strings(v, &mut |x| {
        if x == from {
            *x = Value::from(to);
        }
    });
    for m in arr_mut(v, "mechanics") {
        if m["gap"] == from {
            m["gap"] = Value::from(to);
        }
    }
    for r in arr_mut(v, "ranges") {
        let new = r["value"]
            .as_str()
            .and_then(range_of)
            .and_then(|(b, item)| {
                (path_head(b) == from).then(|| format!("{to}{}.{item}", &b[from.len()..]))
            });
        if let Some(new) = new {
            r["value"] = Value::from(new);
        }
    }
    crate::motions::map_moved(v, &|s| {
        let b = moved_block(s)?;
        (path_head(&b) == from).then(|| Some(format!("{to}{}", &s.trim()[from.len()..])))
    });
    // 状態の `set` の鍵: id と、取り込みの中への道 `from/L2` の頭
    keyed(v, &mut |m| {
        let keys: Vec<String> = m.keys().filter(|k| path_head(k) == from).cloned().collect();
        for k in keys {
            if let Some(x) = m.remove(&k) {
                m.insert(format!("{to}{}", &k[from.len()..]), x);
            }
        }
    });
}

/// 並び bs（群・口の先も）のブロック to のすぐ後ろの空気の、前の要素の名前 from から付けた id（`L1_air`・`L1_air#2`…）。
/// 人が付けた名前・id の無い空気は None
fn own_air(bs: &Value, from: &str, to: &str) -> Option<String> {
    let bs = bs.as_array()?;
    if let Some(i) = bs.iter().position(|b| b["id"] == to) {
        let id = (bs.get(i + 1).filter(|a| a["type"] == "air"))?["id"].as_str()?;
        let rest = id.strip_prefix(from)?.strip_prefix("_air")?;
        let n = rest.strip_prefix('#').map(str::parse::<u32>);
        return (rest.is_empty() || matches!(n, Some(Ok(_)))).then(|| id.to_string());
    }
    let inner =
        |b: &Value| (crate::BLOCK_LISTS.iter()).find_map(|k| own_air(b.pointer(k)?, from, to));
    bs.iter().find_map(inner)
}

/// id `from` のブロック（群・取り込みの中の群も）の id を `to` にし、参照も直す。`to` がもう使われていれば誤り
pub fn rename_block(v: &mut Value, from: &str, to: &str) -> Result<(), String> {
    if to.is_empty() {
        return Err("a block id can't be empty".into());
    }
    let all = ids(v);
    if !all.contains(from) {
        return Err(format!("no block {from}"));
    }
    if from != to && all.contains(to) {
        return Err(format!("block id {to} is already used"));
    }
    fn walk(bs: &mut Value, from: &str, to: &str) {
        for b in bs.as_array_mut().into_iter().flatten() {
            if b["id"] == from {
                b["id"] = Value::from(to);
            }
            for g in arr_mut(b, "groups") {
                if g["id"] == from {
                    g["id"] = Value::from(to);
                }
            }
            for k in crate::BLOCK_LISTS {
                if let Some(sub) = b.pointer_mut(k) {
                    walk(sub, from, to);
                }
            }
        }
    }
    walk(&mut v["blocks"], from, to);
    // 後ろの空気の名前（`L1_air`。状態の値を持つために、その名前を id に書いた空気も）も、要素の id に付いて行く
    let mut now = all.clone();
    now.remove(from);
    now.insert(to.to_string());
    let own = own_air(&v["blocks"], from, to);
    if let Some(a) = &own {
        now.remove(a);
    }
    let air = (
        own.clone().unwrap_or_else(|| crate::air_name(&all, from)),
        crate::air_name(&now, to),
    );
    if let Some(a) = &own {
        walk(&mut v["blocks"], a, &air.1);
    }
    for (from, to) in [(from, to), (air.0.as_str(), air.1.as_str())] {
        rename(v, from, to);
        for d in crate::row_refs::var_sections(v) {
            crate::var_refs::rename_vars(d, from, to);
        }
        let name = |s: &str| crate::var_refs::rename_name(s, from, to).map(Some);
        crate::row_refs::each_face_name(v, &name, &str::to_string);
    }
    Ok(())
}

/// 消えた id（gone）を指す参照を消す。消せない参照（視野の条件の面・合流の入る BS）が残れば、その所を返す。
/// 状態のピックアップ・光束の折り返し・`surface_ops` の操作・機構部品の `holds`・動かす量の範囲（`ranges`）・動きの量（`motions`）は、消えた id を指すものを並びから外し、
/// `glrs` は項目を消す（既定に戻る）。消えた id に置いた機構部品は、置く所が無くなるので部品ごと消す（[`placed_on`]）
pub fn forget(v: &mut Value, gone: &BTreeSet<String>) -> Vec<String> {
    let hits = |x: &Value| faces_in(x).iter().any(|b| gone.contains(b));
    let drop_from = |a: &mut Value| {
        if let Some(l) = a.as_array_mut() {
            l.retain(|x| !hits(x));
        } else if hits(a) {
            *a = Value::Array(Vec::new());
        }
    };
    fn ops_in(bs: &mut Value, drop_from: &dyn Fn(&mut Value)) {
        for b in bs.as_array_mut().into_iter().flatten() {
            if let Some(o) = b.get_mut("surface_ops") {
                drop_from(o);
            }
            for g in arr_mut(b, "groups") {
                if let Some(o) = g.get_mut("surface_ops") {
                    drop_from(o);
                }
            }
            for k in crate::BLOCK_LISTS {
                if let Some(sub) = b.pointer_mut(k) {
                    ops_in(sub, drop_from);
                }
            }
        }
    }
    ops_in(&mut v["blocks"], &drop_from);
    let clear = |o: &mut Map<String, Value>, k: &str| {
        if o.get(k).is_some_and(hits) {
            o.remove(k);
        }
    };
    if let Some(o) = v.as_object_mut() {
        clear(o, "glrs");
    }
    for b in arr_mut(v, "beams") {
        if let Some(t) = b.get_mut("turn") {
            drop_from(t);
            if t.as_array().is_some_and(Vec::is_empty) {
                b.as_object_mut().map(|o| o.remove("turn"));
            }
        }
    }
    for st in arr_mut(v, "states") {
        if let Some(p) = st.get_mut("picks") {
            drop_from(p);
        }
        if let Some(o) = st.get_mut("system").and_then(Value::as_object_mut) {
            clear(o, "glrs");
        }
        for part in st
            .get_mut("set")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            if let Some(o) = part.get_mut("surface_ops") {
                drop_from(o);
            }
        }
    }
    drop_mechs(v, gone);
    for m in arr_mut(v, "mechanics") {
        if let Some(Value::Array(h)) = m.get_mut("holds") {
            h.retain(|x| !x.as_str().is_some_and(|s| gone.contains(s)));
        }
    }
    if let Some(Value::Array(a)) = v.get_mut("fitted") {
        a.retain(|m| !m["mount"].as_str().is_some_and(|s| gone.contains(s)));
    }
    if let Some(view) = v.pointer_mut("/gui/view") {
        for k in ["locked", "lock_place"] {
            if let Some(Value::Array(a)) = view.get_mut(k) {
                a.retain(|x| !x.as_str().is_some_and(|s| gone.contains(s)));
            }
        }
        if let Some(Value::Array(a)) = view.get_mut("mc_order") {
            a.retain(|x| !x[0].as_str().is_some_and(|s| gone.contains(s)));
        }
    }
    keyed(v, &mut |m| m.retain(|k, _| !gone.contains(path_head(k))));
    for d in crate::row_refs::var_sections(v) {
        crate::var_refs::map_names(d, &|s| {
            gone.iter()
                .any(|id| crate::var_refs::rename_name(s, id, id).is_some())
                .then_some(None)
        });
    }
    // 解析の引数は並びから外せないので、名前に印を付ける
    let lost = |s: &str| {
        gone.iter()
            .find_map(|id| crate::var_refs::rename_name(s, id, &format!("{id}{GONE}")))
            .map(Some)
    };
    crate::row_refs::each_face_name(v, &lost, &str::to_string);
    // 動かす量の範囲: 消えたブロックの量の範囲を外す
    if let Some(Value::Array(a)) = v.get_mut("ranges") {
        a.retain(|r| {
            let b = r["value"].as_str().and_then(range_of);
            !b.is_some_and(|(b, _)| gone.contains(path_head(b)))
        });
    }
    // 動きの表: 消えたブロックの量を外す
    crate::motions::map_moved(v, &|s| {
        gone.contains(path_head(&moved_block(s)?)).then_some(None)
    });
    // 部品表の利用者の欄: 消えたブロックを置いた所で指す項目を外す
    let mechs = mech_names(v);
    if let Some(Value::Array(a)) = v.get_mut("parts") {
        a.retain(|p| {
            let at = p["at"].as_str().unwrap_or_default();
            mechs.contains(at) || !part_at_head(at).is_some_and(|h| gone.contains(h))
        });
    }
    dangling(v)
}

/// 機構部品 m を置く所が、消えた id（gone）のブロックか: 基準の面（`on`）、座を当てる最初の素子（`seat` と `holds`）、
/// 厚さを決める空気（`gap`）
fn placed_on(m: &Value, gone: &BTreeSet<String>) -> bool {
    let hit = |x: &Value| x.as_str().is_some_and(|s| gone.contains(s));
    hit(&m["on"]["block"]) || hit(&m["gap"]) || m["seat"] == true && hit(&m["holds"][0])
}

/// 消えた id（gone）に置いた機構部品と、その後ろにつないだ（`after`）部品を消す。部品表の欄（`parts`）の、消した部品を
/// 名前で指す項目も外す
fn drop_mechs(v: &mut Value, gone: &BTreeSet<String>) {
    let before = mech_names(v);
    let named = |k: &str, at: &str| -> Vec<String> {
        let a = v[k].as_array().into_iter().flatten();
        a.filter_map(|x| x[at].as_str().map(str::to_string))
            .collect()
    };
    let used: Vec<String> = [named("mechanics", "after"), named("parts", "at")].concat();
    let Some(Value::Array(a)) = v.get_mut("mechanics") else {
        return;
    };
    // 名前 → その名前の一番後ろの部品を消したか（`after` は前に書いた同じ名前の部品の最後のものを指す）
    let mut dropped: BTreeMap<String, bool> = BTreeMap::new();
    let mut old = Vec::new();
    let mut k = 0;
    a.retain(|m| {
        let after = m["after"].as_str().and_then(|n| dropped.get(n));
        let gone = placed_on(m, gone) || after == Some(&true);
        let name = called_json(m, k);
        k += 1;
        dropped.insert(name.clone(), gone);
        old.extend((!gone).then_some(name));
        !gone
    });
    // 番号の名前（mech2 など）は、前の部品が消えると変わる。その名前で指す所があれば、前の名前を書いて残す
    let shifted: Vec<usize> = (0..a.len())
        .filter(|&k| called_json(&a[k], k) != old[k])
        .collect();
    let auto = |n: &String| {
        let k = n.strip_prefix("mech").and_then(|k| k.parse::<usize>().ok());
        k.is_some() && before.contains(n)
    };
    if used.iter().any(auto) {
        for k in shifted {
            a[k]["name"] = Value::from(old[k].as_str());
        }
    }
    if a.is_empty() {
        v.as_object_mut().map(|o| o.remove("mechanics"));
    }
    let left = mech_names(v);
    if let Some(Value::Array(a)) = v.get_mut("parts") {
        a.retain(|p| {
            let at = p["at"].as_str().unwrap_or_default();
            !before.contains(at) || left.contains(at)
        });
    }
}

/// 群 id を解く前に、群の面に置いた機構部品（`on`）を、同じ面を持つ中のブロックに置き直す。中のブロックの面の数が文書から
/// 分からず、同じ面を決められない部品はそのまま（[`forget`] が消す）
pub(crate) fn unwrap_mechs(v: &mut Value, id: &str, inner: &[Value]) {
    for m in arr_mut(v, "mechanics") {
        if m["on"]["block"] != id {
            continue;
        }
        let k = m["on"]["surface"].as_u64().unwrap_or(0) as usize;
        if let Some((block, surface)) = inner_face(inner, k) {
            m["on"] = serde_json::json!({ "block": block, "surface": surface });
        }
    }
}

/// 並び bs の k 番目の面（座標ブレークを除いて 0 から）の (ブロックの id, そのブロックの面の番号)。k 番より前のブロックの面の数が
/// 文書に書いていなければ None
pub(crate) fn inner_face(bs: &[Value], mut k: usize) -> Option<(String, usize)> {
    for b in bs {
        // 外してある要素は、状態で戻すと面が増える
        if b["type"] != "air" && b["on"] == false {
            return None;
        }
        // 中身がカタログ・ファイルにあれば、数は分からないが 1 つ以上ある
        let n = face_count(b);
        if k < n.unwrap_or(1) {
            let id = b["id"].as_str().filter(|s| !s.is_empty())?;
            return Some((id.to_string(), k));
        }
        k -= n?;
    }
    None
}

/// ブロック b の面の数（座標ブレークを除く）。文書に書いていなければ None（カタログの品・取り込み・BS・プリズム、外してある要素）
fn face_count(b: &Value) -> Option<usize> {
    let count = |list: &Value| {
        let faces = list.as_array()?.iter();
        Some(faces.filter(|s| s["coordinate_break"].is_null()).count())
    };
    match b["type"].as_str()? {
        "air" => Some(0),
        _ if b["on"] == false => None,
        "stop" => Some(1),
        "lens" => count(&b["source"]["surfaces"]),
        "surfaces" => count(&b["surfaces"]),
        "mirror" if b["source"].is_null() => Some(1),
        "group" => b["blocks"].as_array()?.iter().map(face_count).sum(),
        _ => None,
    }
}

/// x の中の面の参照の id
fn faces_in(x: &Value) -> Vec<String> {
    let mut out = Vec::new();
    faces(&mut x.clone(), &mut |b| {
        out.extend(b.as_str().map(str::to_string));
    });
    out
}

/// 切れた参照（文書に無い id を指す所）の一覧（`<所>: no block <id>` の形）
pub fn dangling(v: &Value) -> Vec<String> {
    let all = ids(v);
    let mut w = v.clone();
    let mut out = BTreeSet::new();
    strings(&mut w, &mut |x| {
        if let Some(id) = x.as_str().filter(|s| !all.contains(*s)) {
            out.insert(format!("reference: no block {id}"));
        }
    });
    let mut keys = Vec::new();
    keyed(&mut w, &mut |m| keys.extend(m.keys().cloned()));
    for k in keys.into_iter().filter(|k| !all.contains(path_head(k))) {
        out.insert(format!("state: no block {k}"));
    }
    let mechs = mech_names(v);
    // 機構部品の厚さを決める空気、動かす量の範囲、動きの量の住所
    let gaps = v["mechanics"].as_array().into_iter().flatten();
    let gaps: Vec<&str> = gaps
        .filter_map(|m| m["gap"].as_str().filter(|g| !all.contains(*g)))
        .collect();
    if !gaps.is_empty() {
        // id の無い空気は、自動の名前（`L1_air`）でも指せる
        let blocks: Vec<crate::Block> =
            serde_json::from_value(v["blocks"].clone()).unwrap_or_default();
        let auto = crate::auto_air::names(&blocks);
        for g in gaps.iter().filter(|g| !auto.values().any(|n| n == *g)) {
            out.insert(format!("mechanics: no block {g}"));
        }
    }
    let ranges = v["ranges"].as_array().into_iter().flatten();
    for b in ranges.filter_map(|r| r["value"].as_str().and_then(moved_block)) {
        if !all.contains(path_head(&b)) {
            out.insert(format!("ranges: no block {}", path_head(&b)));
        }
    }
    let moved = std::cell::RefCell::new(BTreeSet::new());
    crate::motions::map_moved(&mut w, &|s| {
        let b = moved_block(s)?;
        if !all.contains(path_head(&b)) {
            moved
                .borrow_mut()
                .insert(format!("motions: no block {}", path_head(&b)));
        }
        None
    });
    out.extend(moved.into_inner());
    for p in v["parts"].as_array().into_iter().flatten() {
        let at = p["at"].as_str().unwrap_or_default();
        if let Some(h) = part_at_head(at).filter(|h| !all.contains(*h) && !mechs.contains(at)) {
            out.insert(format!("parts: no block {h}"));
        }
    }
    out.into_iter().collect()
}

/// ブロックの JSON b と、その中のブロック・取り込みの群の id
pub fn ids_in(b: &Value) -> BTreeSet<String> {
    ids(&serde_json::json!({ "blocks": [b] }))
}

/// ブロック `id` の面（座標ブレークを除く番号）を map で付け替えたときに、その面を指す所を合わせる: 面の参照
/// `{"block": id, "surface": i}`（座標ブレークの参照は除く。ほかのブロックと `id` 自身の `surface_ops`、`glrs`、
/// 視野の条件、光束の `turn`、機構部品の `on`、状態のピックアップと `system`・`set` の中）、状態の `set[id]` の
/// `surface_edits`、`gui.view.mc_order` の面の行（`face:i:欄`）、設計の変数の名前（`id:i.種類`）。無くなった面を指す
/// `surface_ops`・ピックアップ・`turn`・設計の変数の項目と状態の上書きは外し、`glrs` は既定に戻す。視野の条件・機構部品が無くなった面を指していれば誤り。
/// ブロック `id` の中身（面の行・自分の `surface_edits`・`stop`・`surface_ops` の自分の面の番号）は変えない。
/// cb なら座標ブレーク（座標ブレークだけを数えた番号）を指す所（`coordbrk` の参照・状態の座標ブレークの上書き・
/// `mc_order` の座標ブレークの行）を同じように付け替える
pub fn renumber_faces(
    v: &mut Value,
    id: &str,
    cb: bool,
    map: &dyn Fn(usize) -> Option<usize>,
) -> Result<(), String> {
    renumber_with(v, id, cb, map, &|_| false, map)
}

/// 自作のレンズの中の面（座標ブレークを除く）の数と、基本で反転しているか。面を直接持たないブロックは None
fn lens_faces(v: &Value, id: &str) -> Option<(usize, bool)> {
    fn find<'v>(bs: &'v Value, id: &str) -> Option<&'v Value> {
        bs.as_array()?.iter().find_map(|b| {
            if b["id"] == id {
                return Some(b);
            }
            (crate::BLOCK_LISTS.iter()).find_map(|k| find(b.pointer(k)?, id))
        })
    }
    let b = find(&v["blocks"], id)?;
    let rows = b.pointer("/source/surfaces")?.as_array()?;
    let n = (rows.iter())
        .filter(|r| r.get("coordinate_break").is_none_or(Value::is_null))
        .count();
    Some((n, b["reversed"] == true))
}

/// ブロック `id` の面 at の前に面を足した（remove なら面 at を消した）ように、面を指す所の番号を付け替える
/// （[`renumber_faces`]）。面の番号は光が当たる順なので、レンズの向きを基本と変える状態（`set` の `reversed`）の中の
/// 番号は、同じ面を指すように反対の端から数える（`surface_edits` とピックアップ `picks` はどの状態でも基本の向きの番号なので、そのまま）。面を足す・
/// 消す前の文書に当てる
pub(crate) fn count_faces(
    v: &mut Value,
    id: &str,
    cb: bool,
    at: usize,
    remove: bool,
) -> Result<(), String> {
    let map = crate::doc_ops::surface_map(at, remove);
    let Some((n, rev)) = lens_faces(v, id).filter(|_| !cb) else {
        return renumber_faces(v, id, cb, &map);
    };
    let turned: std::collections::HashSet<String> = arr_mut(v, "states")
        .filter(|s| (s["set"][id]["reversed"].as_bool()).is_some_and(|r| r != rev))
        .filter_map(|s| s["name"].as_str().map(str::to_string))
        .collect();
    let new = if remove { n.saturating_sub(1) } else { n + 1 };
    let other = |i: usize| match (n.checked_sub(i + 1)).map(&map) {
        Some(j) => j.map(|j| new.saturating_sub(j + 1)),
        None => map(i),
    };
    renumber_with(v, id, cb, &map, &|s| turned.contains(s), &other)
}

/// [`renumber_faces`] の中身。turned の状態（とその状態で計算する光束）の中の番号は other で付け替える
fn renumber_with(
    v: &mut Value,
    id: &str,
    cb: bool,
    map: &dyn Fn(usize) -> Option<usize>,
    turned: &dyn Fn(&str) -> bool,
    other: &dyn Fn(usize) -> Option<usize>,
) -> Result<(), String> {
    let of = |state: &Value| match state.as_str() {
        Some(s) if turned(s) => other,
        _ => map,
    };
    // 面の上書きとピックアップの番号は、どの状態でも基本の向きのもの
    let base = map;
    /// x の中の面の参照を付け替える。無くなった面を指すものがあれば true
    fn renum(x: &mut Value, id: &str, cb: bool, map: &dyn Fn(usize) -> Option<usize>) -> bool {
        let mut dead = false;
        match x {
            Value::Object(o) => {
                let me = o.get("block").and_then(Value::as_str) == Some(id)
                    && (o.get("coordbrk").and_then(Value::as_bool) == Some(true)) == cb;
                if me {
                    if let Some(i) = o.get("surface").and_then(Value::as_u64) {
                        match map(i as usize) {
                            Some(j) => {
                                o.insert("surface".into(), Value::from(j));
                            }
                            None => dead = true,
                        }
                    }
                }
                for (k, y) in o.iter_mut() {
                    if !(me && (k == "block" || k == "surface")) {
                        dead |= renum(y, id, cb, map);
                    }
                }
            }
            Value::Array(a) => {
                for y in a.iter_mut() {
                    dead |= renum(y, id, cb, map);
                }
            }
            _ => {}
        }
        dead
    }
    /// 並びの項目ごとに付け替え、無くなった面を指す項目を外す
    fn list(x: &mut Value, id: &str, cb: bool, map: &dyn Fn(usize) -> Option<usize>) {
        if let Value::Array(a) = x {
            a.retain_mut(|y| !renum(y, id, cb, map));
        }
    }
    fn ops(bs: &mut Value, id: &str, cb: bool, map: &dyn Fn(usize) -> Option<usize>) {
        for b in bs.as_array_mut().into_iter().flatten() {
            if let Some(o) = b.get_mut("surface_ops") {
                list(o, id, cb, map);
            }
            for g in b
                .get_mut("groups")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(o) = g.get_mut("surface_ops") {
                    list(o, id, cb, map);
                }
            }
            for k in crate::BLOCK_LISTS {
                if let Some(sub) = b.pointer_mut(k) {
                    ops(sub, id, cb, map);
                }
            }
        }
    }
    ops(&mut v["blocks"], id, cb, map);
    if let Some(g) = v.get_mut("glrs") {
        if renum(g, id, cb, map) {
            if let Some(o) = v.as_object_mut() {
                o.remove("glrs");
            }
        }
    }
    if let Some(f) = v.get_mut("fields") {
        if renum(f, id, cb, map) {
            return Err(format!(
                "the removed surface of {} is named by the field condition",
                id
            ));
        }
    }
    for b in arr_mut(v, "beams") {
        let map = of(&b["state"]);
        if let Some(t) = b.get_mut("turn") {
            list(t, id, cb, map);
        }
    }
    for m in arr_mut(v, "mechanics") {
        if let Some(on) = m.get_mut("on") {
            if renum(on, id, cb, map) {
                return Err(format!(
                    "the removed surface of {} is named by a mechanical part",
                    id
                ));
            }
        }
    }
    for st in arr_mut(v, "states") {
        let map = of(&st["name"]);
        if let Some(p) = st.get_mut("picks") {
            list(p, id, cb, base);
        }
        if let Some(s) = st.get_mut("system") {
            for k in ["fields", "glrs"] {
                if let Some(x) = s.get_mut(k) {
                    if renum(x, id, cb, map) {
                        return Err(format!("the removed surface of {} is named by a state", id));
                    }
                }
            }
        }
        for (k, part) in st
            .get_mut("set")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|m| m.iter_mut())
        {
            if let Some(o) = part.get_mut("surface_ops") {
                list(o, id, cb, map);
            }
            if k != id {
                continue;
            }
            let mut emptied = false;
            if let Some(Value::Array(es)) = part.get_mut("surface_edits") {
                let had = !es.is_empty();
                // 座標ブレークの上書きは `coordinate_break` の鍵、ほかの面は `surface` の鍵に番号を持つ
                let key = if cb { "coordinate_break" } else { "surface" };
                es.retain_mut(|e| {
                    match e.get(key).and_then(Value::as_u64).map(|i| base(i as usize)) {
                        Some(Some(j)) => {
                            e[key] = Value::from(j);
                            true
                        }
                        Some(None) => false,
                        None => true,
                    }
                });
                emptied = had && es.is_empty();
            }
            // 対象の面がすべて消えたら、空の一覧を残さない
            if emptied {
                if let Some(o) = part.as_object_mut() {
                    o.remove("surface_edits");
                }
            }
        }
    }
    // 設計の変数の面の番号（座標ブレークを数えない）。無くなった面の変数は外す
    if !cb {
        for d in crate::row_refs::var_sections(v) {
            crate::var_refs::renumber_vars(d, id, map);
        }
        let mark = |s: &str| {
            let (at, rest) = s.split_at(s.rfind(':').map_or(0, |i| i + 1));
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            format!("{at}{}{GONE}{}", &rest[..n], &rest[n..])
        };
        let name = |s: &str| crate::var_refs::renumber_name(s, id, map);
        crate::row_refs::each_face_name(v, &name, &mark);
        crate::motions::map_moved(v, &name);
    }
    if let Some(Value::Array(a)) = v.pointer_mut("/gui/view/mc_order") {
        a.retain_mut(|x| {
            if x[0].as_str() != Some(id) {
                return true;
            }
            let Some(key) = x[1].as_str().and_then(|k| k.strip_prefix("face:")) else {
                return true;
            };
            let Some((i, field)) = key.split_once(':') else {
                return true;
            };
            if field.starts_with("cb:") != cb {
                return true;
            }
            match i.parse::<usize>().ok().map(map) {
                Some(Some(j)) => {
                    x[1] = Value::from(format!("face:{j}:{field}"));
                    true
                }
                Some(None) => false,
                None => true,
            }
        });
    }
    Ok(())
}

/// 群の項目の名前 item（`groups/i/…`）の番号を map（前の番号 → 後の番号、None は消した群）で付け替えた名前。
/// Some(None) は消した群を指す。群の項目でない・map の外の番号なら None
pub(crate) fn regroup_item(item: &str, map: &[Option<usize>]) -> Option<Option<String>> {
    let (i, rest) = item.strip_prefix("groups/")?.split_once('/')?;
    let j = *map.get(i.parse::<usize>().ok()?)?;
    Some(j.map(|j| format!("groups/{j}/{rest}")))
}

/// 取り込み `id` の群（`groups`）の番号を map（前の番号 → 後の番号、None は消した群）で付け替えたときに、群を番号で
/// 指す所を合わせる: 状態のピックアップのブロックの項目（`to`・`src` の `{"block": id, "item": "groups/i/…"}`）、
/// 設計の変数の名前（`id.groups/i/…`）、`gui.view.mc_order` の群の移動の行（`zshift:i`）。消した群を指す
/// ピックアップ・変数・行は外す。群の id で指す状態の値は変えない
pub fn renumber_groups(v: &mut Value, id: &str, map: &[Option<usize>]) {
    for st in arr_mut(v, "states") {
        if let Some(Value::Array(picks)) = st.get_mut("picks") {
            picks.retain_mut(|p| {
                for k in ["to", "src"] {
                    let Some(at) = p.get_mut(k).filter(|a| a["block"] == id) else {
                        continue;
                    };
                    let Some(new) = at["item"].as_str().and_then(|s| regroup_item(s, map)) else {
                        continue;
                    };
                    match new {
                        Some(s) => at["item"] = Value::from(s),
                        None => return false,
                    }
                }
                true
            });
        }
    }
    for d in crate::row_refs::var_sections(v) {
        crate::var_refs::renumber_group_vars(d, id, map);
    }
    if let Some(Value::Array(a)) = v.pointer_mut("/gui/view/mc_order") {
        a.retain_mut(|x| {
            if x[0].as_str() != Some(id) {
                return true;
            }
            let Some(g) = x[1].as_str().and_then(|k| k.strip_prefix("zshift:")) else {
                return true;
            };
            match g.parse::<usize>().ok().and_then(|g| map.get(g).copied()) {
                Some(Some(j)) => {
                    x[1] = Value::from(format!("zshift:{j}"));
                    true
                }
                Some(None) => false,
                None => true,
            }
        });
    }
}
