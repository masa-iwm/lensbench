//! 版 1 のプロジェクト・ユーザーカタログと版 2 のシステムファイルを、今の版に書き直す（一度きりの変換、
//! `lensbench project upgrade`）。読むときは古い版を読まず、この変換を案内する

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::surface::CurvWord;
use crate::sysfile_v2::{self as sf, Row};
use crate::SurfSpec;

/// 古い版のファイルを読んだときの案内
pub const HINT: &str = "convert it once with `lensbench project upgrade <file>`";
/// 版を書いていないファイルが読めないときの案内
pub const HINT_MAYBE: &str =
    "if it is a file of format version 1, convert it once with `lensbench project upgrade <file>`";
/// 今の版のファイルが読めないときの案内（版 2 の綴りが決まる前に書いたファイルは前の綴りを持つことがある）
pub const HINT_EARLIER: &str = "if it was written by an earlier lensbench, convert it once with `lensbench project upgrade <file>`";

/// ファイルの JSON を今の版に。書き直したら true（もう今の版なら false）。.zmx の取り込みの絞りは探さない
/// （[`upgrade_at`]）
pub fn upgrade(v: &mut Value) -> Result<bool, String> {
    upgrade_at(v, None).map(|(done, _)| done)
}

/// ファイルの JSON を今の版に（base はファイルのフォルダ。.zmx の取り込みの絞りの面を .zmx から探す）。
/// 書き直したかと、確かめてほしいことの注意を返す
pub fn upgrade_at(v: &mut Value, base: Option<&Path>) -> Result<(bool, Vec<String>), String> {
    let mut notes = Vec::new();
    let ports = ports_v1(v) | beams_v1(v) | sources_v1(v);
    let done = upgrade_inner(v)?;
    let st = stops_v1(v, base, &mut notes)?;
    let im = imports_v1(v);
    let sv = sysvals_v1(v)? | mech_v1(v, base, &mut notes)?;
    let md = media_v1(v);
    let fi = crate::finish_json::finishes_v1(v, &mut notes)?;
    let de = design_v1(v);
    let changed = ports | done | st | im | sv | md | fi | de;
    // 書き直したプロジェクトが今の版で読めるかを確かめる（前の書き方が残れば「変換した」と言わずに誤りにする）
    if changed && v.get("format").and_then(Value::as_str) == Some(crate::model::PROJECT_FORMAT) {
        serde_json::from_value::<crate::Project>(v.clone())
            .map_err(|e| format!("the upgraded file still doesn't read: {e}"))?;
    }
    Ok((changed, notes))
}

/// GUI の欄に置いていた設計の設定（`gui.optimize`・`tolerance`・`swap`・`zoom`）を最上位の `design` に。移したら true
fn design_v1(v: &mut Value) -> bool {
    let Some(g) = v.get_mut("gui").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut moved = Map::new();
    for k in ["optimize", "tolerance", "swap", "zoom"] {
        if let Some(x) = g.remove(k) {
            moved.insert(k.into(), x);
        }
    }
    if moved.is_empty() {
        return false;
    }
    if g.is_empty() {
        if let Some(o) = v.as_object_mut() {
            o.remove("gui");
        }
    }
    match v.get_mut("design").and_then(Value::as_object_mut) {
        Some(d) => {
            for (k, x) in moved {
                d.entry(k).or_insert(x);
            }
        }
        None => v["design"] = Value::Object(moved),
    }
    true
}

/// 機構部品の置く面 `at` を `on` に（ブロックの面だけ。系の面 1 は省略、ほかの系の面の番号は誤り）、2 つの
/// `tilt` を 3 つに。書き直したら true
fn mech_v1(v: &mut Value, base: Option<&Path>, notes: &mut Vec<String>) -> Result<bool, String> {
    let mut changed = false;
    let Some(Value::Array(ms)) = v.get_mut("mechanics") else {
        return Ok(false);
    };
    for (k, m) in ms.iter_mut().enumerate() {
        let Some(o) = m.as_object_mut() else { continue };
        // 出どころ: `catalog`（ファイル）・`item` を `source.user` に。絶対パスはファイルのフォルダからの相対パスに
        // （できなければ絶対パスのまま注意）
        if let Some(Value::String(cat)) = o.remove("catalog") {
            let item = o.remove("item").unwrap_or(Value::Null);
            let path = match (std::path::Path::new(&cat).is_absolute(), base) {
                (true, Some(b)) => match relative_to(Path::new(&cat), b) {
                    Some(r) => r,
                    None => {
                        notes.push(format!(
                            "mechanics {}: {cat} can't be written relative to the file's folder; it stays absolute",
                            k + 1
                        ));
                        cat
                    }
                },
                _ => cat,
            };
            o.insert(
                "source".into(),
                json!({ "user": { "path": path, "item": item } }),
            );
            changed = true;
        }
        if let Some(at) = o.remove("at") {
            changed = true;
            let surface = at.get("surface").and_then(Value::as_u64).unwrap_or(0);
            match at.get("block") {
                Some(b) => {
                    let mut on = Map::new();
                    on.insert("block".into(), b.clone());
                    if surface > 0 {
                        on.insert("surface".into(), json!(surface));
                    }
                    o.insert("on".into(), Value::Object(on));
                }
                None if surface <= 1 => {}
                None => {
                    return Err(format!(
                        "mechanics {}: at surface {surface} of the system: write on {{\"block\": id, \"surface\": i}}",
                        k + 1
                    ))
                }
            }
        }
        if let Some(Value::Array(t)) = o.get_mut("tilt") {
            if t.len() == 2 {
                t.push(json!(0.0));
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// 媒質を数の文字列で書いたもの（`"medium": "1.5"`・`"1.5,60"`）を数・`{n, v}` に。書き直したら true
fn media_v1(v: &mut Value) -> bool {
    if v.get("format").and_then(Value::as_str) == Some(crate::sysfile::FORMAT) {
        return false;
    }
    let mut changed = false;
    match v {
        Value::Object(o) => {
            if let Some(Value::String(m)) = o.get("medium") {
                let x = crate::surface::MediumSpec::from_text(m);
                if !matches!(x, crate::surface::MediumSpec::Name(_)) {
                    o.insert("medium".into(), json!(x));
                    changed = true;
                }
            }
            for x in o.values_mut() {
                changed |= media_v1(x);
            }
        }
        Value::Array(a) => {
            for x in a {
                changed |= media_v1(x);
            }
        }
        _ => {}
    }
    changed
}

/// 系の値の前の書き方を: プロジェクト（と状態の `system`。前の `project` も `system` に）の `afocal: "mr"` を `afocal: true`・`afocal_unit`
/// に、システムファイルの `system` の `temperature_c`・`pressure_atm`・`adjust_index` を `environment` に、
/// `catalogs`・`coat_tables` を `glass_catalogs`・`coatings` に。
/// 書き直したら true
fn sysvals_v1(v: &mut Value) -> Result<bool, String> {
    let mut changed = false;
    if v.get("format").and_then(Value::as_str) == Some(crate::sysfile::FORMAT) {
        if let Some(Value::Object(sys)) = v.get_mut("system") {
            let mut env = Map::new();
            for k in ["temperature_c", "pressure_atm", "adjust_index"] {
                if let Some(x) = sys.remove(k) {
                    env.insert(k.into(), x);
                }
            }
            if !env.is_empty() {
                sys.insert("environment".into(), Value::Object(env));
                changed = true;
            }
            // ガラスカタログ・膜の表の名前はプロジェクトと同じ（glass_catalogs・coatings）
            if let Some(x) = sys.remove("catalogs") {
                sys.insert("glass_catalogs".into(), x);
                changed = true;
            }
            if let Some(Value::Object(t)) = sys.remove("coat_tables") {
                let mut out = Map::new();
                for (k, x) in t {
                    let table: lensbench_core::coating::Table =
                        serde_json::from_value(x).map_err(|e| format!("coat_tables {k}: {e}"))?;
                    out.insert(k, json!(crate::filter::CoatSpec::from_table(&table)));
                }
                sys.insert("coatings".into(), Value::Object(out));
                changed = true;
            }
        }
        if changed && v.get("hash").is_some() {
            v["hash"] = json!(crate::sysfile::hash_value(&v["system"]));
        }
        return Ok(changed);
    }
    let afocal = |o: &mut Map<String, Value>| -> Result<bool, String> {
        let Some(Value::String(u)) = o.get("afocal").cloned() else {
            return Ok(false);
        };
        let unit = lensbench_core::system::AfocalUnit::from_code(&u.to_ascii_uppercase())
            .ok_or_else(|| format!("afocal unit {u} (ur, mr, rr, as, am or dg)"))?;
        o.insert("afocal".into(), json!(true));
        if unit != lensbench_core::system::AfocalUnit::default() {
            o.insert("afocal_unit".into(), json!(unit));
        }
        Ok(true)
    };
    if let Some(o) = v.as_object_mut() {
        changed |= afocal(o)?;
    }
    if let Some(Value::Array(states)) = v.get_mut("states") {
        for st in states {
            // 状態の系の値は `system`（前は `project`）
            if let Some(o) = st.as_object_mut() {
                if let Some(x) = o.remove("project") {
                    if o.contains_key("system") {
                        return Err(format!(
                            "state {}: both project and system",
                            o.get("name").and_then(Value::as_str).unwrap_or("")
                        ));
                    }
                    o.insert("system".into(), x);
                    changed = true;
                }
            }
            if let Some(Value::Object(o)) = st.get_mut("system") {
                changed |= afocal(o)?;
            }
        }
    }
    Ok(changed)
}

/// 出どころの項目（.zmx の取り込み・ユーザーカタログの参照の前の書き方の、ブロックの直下の項目）
const FILE_KEYS: [&str; 6] = ["path", "from", "to", "config", "state", "beam_path"];

/// 前の取り込みのブロック `zmx`（`path`・`from`・`to`・`config`・`state`・`beam_path`）・`user`（`catalog`・`item`）を
/// `import` の `source.file`・`source.user`（`path`・`item`）に。状態の `set` のそれらの項目は、ブロックの出どころに
/// 重ねた `source` に（`set` は項目ごとに置き換えるので出どころをまるごと書く）。書き直したら true
fn imports_v1(v: &mut Value) -> bool {
    if v.get("format").and_then(Value::as_str) == Some(crate::sysfile::FORMAT) {
        return false;
    }
    let mut ids: Vec<(String, Value)> = Vec::new();
    let changed = imports_walk(v, &mut ids);
    let mut st_changed = false;
    if let Some(Value::Array(states)) = v.get_mut("states") {
        for st in states {
            let Some(Value::Object(set)) = st.get_mut("set") else {
                continue;
            };
            for (id, part) in set.iter_mut() {
                let Value::Object(o) = part else { continue };
                let Some((_, src)) = ids.iter().find(|(x, _)| x == id) else {
                    continue;
                };
                let mut src = src.clone();
                let (kind, keys): (&str, &[&str]) = if src.get("file").is_some() {
                    ("file", &FILE_KEYS)
                } else {
                    ("user", &["catalog", "item"])
                };
                let mut hit = false;
                for k in keys {
                    if let Some(x) = o.remove(*k) {
                        let k = if *k == "catalog" { "path" } else { k };
                        let f = src[kind].as_object_mut().expect("source is an object");
                        if x.is_null() {
                            f.remove(k);
                        } else {
                            f.insert(k.into(), x);
                        }
                        hit = true;
                    }
                }
                if hit {
                    o.insert("source".into(), src);
                    st_changed = true;
                }
            }
        }
    }
    changed | st_changed
}

fn imports_walk(v: &mut Value, ids: &mut Vec<(String, Value)>) -> bool {
    let mut changed = false;
    match v {
        Value::Object(o) => {
            let ty = o.get("type").and_then(Value::as_str).map(str::to_string);
            let src = match ty.as_deref() {
                Some("zmx") if o.contains_key("path") => {
                    let mut f = Map::new();
                    for k in FILE_KEYS {
                        if let Some(x) = o.remove(k) {
                            f.insert(k.into(), x);
                        }
                    }
                    Some(json!({ "file": f }))
                }
                Some("user") if o.contains_key("item") => {
                    let mut u = Map::new();
                    if let Some(x) = o.remove("catalog") {
                        u.insert("path".into(), x);
                    }
                    if let Some(x) = o.remove("item") {
                        u.insert("item".into(), x);
                    }
                    Some(json!({ "user": u }))
                }
                _ => None,
            };
            if let Some(src) = src {
                if let Some(id) = o.get("id").and_then(Value::as_str) {
                    ids.push((id.to_string(), src.clone()));
                }
                o.insert("type".into(), json!("import"));
                o.insert("source".into(), src);
                changed = true;
            }
            for (k, x) in o.iter_mut() {
                if k != "states" {
                    changed |= imports_walk(x, ids);
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                changed |= imports_walk(x, ids);
            }
        }
        _ => {}
    }
    changed
}

/// 玉の出どころの前の書き方（`{"surfaces"}` はそのまま、`{"zmx", "lens", "config"}`・`{"vendor", "part"}`）を
/// `{"file": {"path", "lens", "config"}}`・`{"catalog": {"vendor", "part"}}` に。書き直したら true
fn sources_v1(v: &mut Value) -> bool {
    let mut changed = false;
    match v {
        Value::Object(o) => {
            if let Some(Value::Object(src)) = o.get_mut("source") {
                let keys: Vec<&str> = src.keys().map(String::as_str).collect();
                let old_file = keys.contains(&"zmx")
                    && keys.iter().all(|k| matches!(*k, "zmx" | "lens" | "config"));
                let old_cat = keys.contains(&"vendor")
                    && keys.iter().all(|k| matches!(*k, "vendor" | "part"));
                if old_file {
                    let mut f = std::mem::take(src);
                    if let Some(p) = f.remove("zmx") {
                        f.insert("path".into(), p);
                    }
                    src.insert("file".into(), Value::Object(f));
                    changed = true;
                } else if old_cat {
                    let c = std::mem::take(src);
                    src.insert("catalog".into(), Value::Object(c));
                    changed = true;
                }
            }
            for x in o.values_mut() {
                changed |= sources_v1(x);
            }
        }
        Value::Array(a) => {
            for x in a {
                changed |= sources_v1(x);
            }
        }
        _ => {}
    }
    changed
}

/// 光束の `off`（解析の既定の組から外す）を `analyze: false` に。書き直したら true
fn beams_v1(v: &mut Value) -> bool {
    let mut changed = false;
    if let Some(Value::Array(bs)) = v.get_mut("beams") {
        for b in bs.iter_mut().filter_map(Value::as_object_mut) {
            if let Some(off) = b.remove("off") {
                if off == Value::Bool(true) {
                    b.insert("analyze".into(), Value::Bool(false));
                }
                changed = true;
            }
        }
    }
    changed
}

/// BS の口の先 `t`・`r`・`d` を `ports: {b, c, d}` に（口の名前は合流の `port` と同じ）。書き直したら true
fn ports_v1(v: &mut Value) -> bool {
    let mut changed = false;
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str) == Some("splitter") {
                let mut ports = Map::new();
                for (old, new) in [("t", "b"), ("r", "c"), ("d", "d")] {
                    if o.get(old).is_some_and(Value::is_array) {
                        if let Some(x) = o.remove(old) {
                            ports.insert(new.into(), x);
                        }
                    }
                }
                if !ports.is_empty() {
                    o.insert("ports".into(), Value::Object(ports));
                    changed = true;
                }
            }
            for x in o.values_mut() {
                changed |= ports_v1(x);
            }
        }
        Value::Array(a) => {
            for x in a {
                changed |= ports_v1(x);
            }
        }
        _ => {}
    }
    changed
}

fn upgrade_inner(v: &mut Value) -> Result<bool, String> {
    let format = v
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let ver = v.get("format_version").and_then(Value::as_u64);
    if format == crate::sysfile::FORMAT {
        let mut changed = false;
        if ver == Some(2) {
            let rows = v
                .pointer_mut("/system/surfaces")
                .and_then(Value::as_array_mut)
                .ok_or("system file: no system.surfaces")?;
            for r in rows.iter_mut() {
                *r = old_row(r)?;
            }
            v["format_version"] = json!(crate::sysfile::FORMAT_VERSION);
            changed = true;
        }
        // 機構部品の 2 つの傾きを 3 つに（今の版の番号で前の綴りを書いたファイルも）
        let ms = v
            .pointer_mut("/system/mechanics")
            .and_then(Value::as_array_mut);
        for t in ms.into_iter().flatten().filter_map(|m| m.get_mut("tilt")) {
            if let Some(t) = t.as_array_mut().filter(|t| t.len() == 2) {
                t.push(json!(0.0));
                changed = true;
            }
        }
        // hash は system の書き方から作るので、書き換えた中身で作り直す（残すと読むたびに合わない注意が出る）
        if changed && v.get("hash").is_some() {
            v["hash"] = json!(crate::sysfile::hash_value(&v["system"]));
        }
        return Ok(changed);
    }
    if !format.is_empty() && format != crate::model::PROJECT_FORMAT {
        return Err(format!("format {format} is not a project or system file"));
    }
    if ver.is_some_and(|n| n >= 2) {
        // 版 2 の途中の書き方（面の上書きの fields、鏡の radius・tilt など）を書いたファイルも直す
        let st = states_v1(v)?;
        return Ok(late(v)? | st);
    }
    walk(v)?;
    // 最上位の像面・物体面もシステムファイルの行の綴り
    for k in ["image", "object"] {
        if let Some(r) = v.get_mut(k).filter(|r| r.is_object()) {
            *r = old_row(r)?;
        }
    }
    states_v1(v)?;
    late(v)?;
    // ユーザーカタログ（items のある JSON）には形式の印を付けない
    if let Value::Object(o) = v {
        if !o.contains_key("items") {
            let mut out = Map::new();
            for (k, x) in std::mem::take(o) {
                if k == "$schema" {
                    out.insert(k, x);
                    out.insert("format".into(), json!(crate::model::PROJECT_FORMAT));
                    out.insert(
                        "format_version".into(),
                        json!(crate::model::PROJECT_FORMAT_VERSION),
                    );
                } else if k != "format" && k != "format_version" {
                    out.insert(k, x);
                }
            }
            if !out.contains_key("format") {
                out.insert("format".into(), json!(crate::model::PROJECT_FORMAT));
                out.insert(
                    "format_version".into(),
                    json!(crate::model::PROJECT_FORMAT_VERSION),
                );
            }
            *o = out;
        }
    }
    Ok(true)
}

/// 版 1 の面の上書き `{"surface", "coordbrk", "fields"}`（系の面の値の名前）を `{"surface" か "coordinate_break",
/// "set"}`（面の鍵）に。版 1 の値は系の符号なので、鏡の後のブロックの曲率・厚さ・非球面の上書きは符号が逆になる
/// （変換では展開しないので直さない。CHANGELOG に書く）
fn edit_v1(e: &Value) -> Result<Value, String> {
    let i = e["surface"].as_u64().ok_or("surface_edits: no surface")?;
    let cb = e["coordbrk"] == true;
    let fields = e["fields"].as_object().cloned().unwrap_or_default();
    let set = crate::surface_edit::fields_to_set(&fields, cb, 1.0, 1.0)
        .map_err(|x| format!("surface_edits: {x}"))?;
    Ok(if cb {
        json!({ "coordinate_break": i, "set": set })
    } else {
        json!({ "surface": i, "set": set })
    })
}

/// 木をたどって、面の並び（`surfaces`）の面と鏡の行を書き直す
fn walk(v: &mut Value) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            if let Some(Value::Array(ss)) = o.get_mut("surfaces") {
                for q in ss.iter_mut() {
                    surface_v1(q)?;
                }
            }
            if o.get("type").and_then(Value::as_str) == Some("mirror") {
                if let Some(r) = o.get_mut("row") {
                    *r = old_row(r)?;
                }
            }
            for (k, x) in o.iter_mut() {
                if k != "surfaces" && k != "row" && k != "surface_edits" {
                    walk(x)?;
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                walk(x)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// 版 2 の途中までの書き方を今の形に（版 1 は [`walk`] の後に）: 面の上書きの `fields`・`coordbrk`、鏡の
/// `radius`・`conic`・`semi`・`aperture`・`coat`・`row`（面 `surface` へ）と 2 つの `tilt`（折り曲げは `fold`、往路を戻る
/// 鏡は置き方の `tilt`）。書き直したら true
fn late(v: &mut Value) -> Result<bool, String> {
    let mut changed = false;
    match v {
        Value::Object(o) => {
            if let Some(Value::Array(es)) = o.get_mut("surface_edits") {
                for e in es.iter_mut() {
                    if e.get("fields").is_some() || e.get("coordbrk").is_some() {
                        *e = edit_v1(e)?;
                        changed = true;
                    }
                }
            }
            if o.get("type").and_then(Value::as_str) == Some("mirror") {
                changed |= mirror_v1(o)?;
            }
            for (k, x) in o.iter_mut() {
                if k != "surfaces" && k != "surface" {
                    changed |= late(x)?;
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                changed |= late(x)?;
            }
        }
        _ => {}
    }
    Ok(changed)
}

/// 状態の `set` の鏡（id で）の前の書き方: 2 つの `tilt` は `fold`（往路を戻る鏡は置き方の `tilt`）、面の値
/// （`radius` など）は鏡の面に重ねた `surface`（状態の `set` は鍵ごとに置き換えるので、面をまるごと書く）。
/// 鏡のブロックを書き直す前に呼ぶ。書き直したら true
fn states_v1(v: &mut Value) -> Result<bool, String> {
    let mut mirrors: Map<String, Value> = Map::new();
    collect_mirrors(v, &mut mirrors);
    let mut changed = false;
    let Some(Value::Array(states)) = v.get_mut("states") else {
        return Ok(false);
    };
    for st in states {
        let Some(Value::Object(set)) = st.get_mut("set") else {
            continue;
        };
        for (id, part) in set.iter_mut() {
            let (Some(Value::Object(m)), Value::Object(p)) = (mirrors.get(id), part) else {
                continue;
            };
            let mut probe = p.clone();
            probe.insert("type".into(), json!("mirror"));
            if let Some(b) = m.get("back") {
                probe.insert("back".into(), b.clone());
            }
            // 面の値は元の鏡の面（前の書き方）に重ねる
            let face = ["radius", "conic", "semi", "aperture", "coat"];
            if face.iter().any(|k| p.contains_key(*k)) {
                for k in face.iter().chain(["row"].iter()) {
                    if let (false, Some(x)) = (p.contains_key(*k), m.get(*k)) {
                        probe.insert((*k).into(), x.clone());
                    }
                }
            }
            if mirror_v1(&mut probe)? {
                probe.remove("type");
                if !p.contains_key("back") {
                    probe.remove("back");
                }
                *p = probe;
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// 鏡のブロック（前の書き方のまま）を id ごとに
fn collect_mirrors(v: &Value, out: &mut Map<String, Value>) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str) == Some("mirror") {
                if let Some(id) = o.get("id").and_then(Value::as_str) {
                    out.insert(id.into(), v.clone());
                }
            }
            for (k, x) in o {
                if k != "states" {
                    collect_mirrors(x, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_mirrors(x, out)),
        _ => {}
    }
}

/// 鏡のブロックの前の書き方を、面 `surface`・`fold`・置き方の `tilt` に。書き直したら true
fn mirror_v1(o: &mut Map<String, Value>) -> Result<bool, String> {
    const OLD: [&str; 6] = ["radius", "conic", "semi", "aperture", "coat", "row"];
    let tilt2 = o
        .get("tilt")
        .and_then(Value::as_array)
        .is_some_and(|a| a.len() == 2);
    if !tilt2 && !OLD.iter().any(|k| o.contains_key(*k)) {
        return Ok(false);
    }
    let mut f = match o.remove("row") {
        Some(Value::Object(r)) => r,
        Some(r) => return Err(format!("mirror row {r}: not an object")),
        None => Map::new(),
    };
    let nonzero = |x: &Value| x.as_f64().is_some_and(|x| x != 0.0);
    if let Some(r) = o.remove("radius").filter(nonzero) {
        f.insert("radius".into(), r);
    }
    if let Some(k) = o.remove("conic").filter(nonzero) {
        f.insert("conic".into(), k);
    }
    if let Some(x) = o.remove("semi").filter(nonzero) {
        f.insert("semi".into(), x);
    }
    if let Some(a) = o.remove("aperture").filter(|a| !a.is_null()) {
        f.insert("aperture".into(), a);
    }
    if let Some(c) = o
        .remove("coat")
        .filter(|c| c.as_str().is_some_and(|c| !c.is_empty()))
    {
        f.insert("coating".into(), c);
    }
    if !f.is_empty() {
        o.insert("surface".into(), Value::Object(f));
    }
    if tilt2 {
        let t = o.remove("tilt").unwrap_or_default();
        if t[0].as_f64() != Some(0.0) || t[1].as_f64() != Some(0.0) {
            if o.get("back") == Some(&Value::Bool(true)) {
                o.insert("tilt".into(), json!([t[0], t[1], 0]));
            } else {
                o.insert("fold".into(), t);
            }
        }
    }
    Ok(true)
}

/// 版 1 の面（SurfSpec）を今の面に
fn surface_v1(q: &mut Value) -> Result<(), String> {
    let Value::Object(o) = q else {
        return Err("a surface is not an object".into());
    };
    if let Some(r) = o.remove("row") {
        if !o.is_empty() {
            return Err("a surface written as row has other keys".into());
        }
        *q = old_row(&r)?;
        return Ok(());
    }
    if o.get("radius").is_some_and(Value::is_null) {
        o.remove("radius");
    }
    if let Some(g) = o.remove("glass") {
        let m = match g.as_str().map(str::trim) {
            Some(t) => match t.parse::<f64>() {
                Ok(n) => json!(n),
                Err(_) => json!(t),
            },
            None => g,
        };
        o.insert("medium".into(), m);
    }
    if let Some(c) = o.remove("coat") {
        o.insert("coating".into(), c);
    }
    // 版 1 は半直径を省くと 0（自動でない）。今は省くと自動
    if !o.contains_key("semi") {
        o.insert("semi".into(), json!(0.0));
    }
    let mut action: Option<Value> = None;
    match o.remove("shape").as_ref().and_then(Value::as_str) {
        None | Some("standard") => {}
        Some("odd_asph") => {
            o.insert("shape".into(), json!("odd_asphere"));
        }
        Some("toroidal") => {
            o.insert("shape".into(), json!("toroid"));
            if let Some(r) = o.remove("radius_x").filter(|r| !r.is_null()) {
                o.insert("toroid".into(), json!({ "radius_x": r }));
            }
        }
        Some("fresnel") => action = Some(json!({ "fresnel": {} })),
        Some(s) => return Err(format!("surface shape {s}")),
    }
    o.remove("radius_x");
    if let Some(j) = o.remove("jones") {
        action = Some(json!({ "jones": { "matrix": j } }));
    }
    for k in ["polarizer", "waveplate"] {
        if let Some(x) = o.remove(k) {
            action = Some(json!({ k: x }));
        }
    }
    if let Some(b) = o.remove("birefringent") {
        action = Some(match &b {
            Value::String(s) if s == "out" => json!("birefringent_out"),
            Value::Object(m) if m.contains_key("in") => json!({ "birefringent_in": m["in"] }),
            _ => return Err(format!("birefringent {b}")),
        });
    }
    if let Some(a) = action {
        o.insert("action".into(), a);
    }
    if let Some(t) = o.remove("tilt") {
        let t: [f64; 2] = serde_json::from_value(t).map_err(|e| format!("tilt: {e}"))?;
        o.insert("before".into(), json!({ "tilt": [t[0], t[1], 0.0] }));
        o.insert("after".into(), json!("reverse"));
    }
    let order = o.remove("order");
    if let Some(cb) = o.remove("coordbrk") {
        let d: [f64; 5] = serde_json::from_value(cb).map_err(|e| format!("coordbrk: {e}"))?;
        let mut b = json!({ "decenter": [d[0], d[1]], "tilt": [d[2], d[3], d[4]] });
        if let Some(n) = order.filter(|n| n.as_u64().is_some_and(|n| n != 0)) {
            b["order"] = n;
        }
        o.insert("coordinate_break".into(), b);
    }
    // 読み直して確かめ（知らない項目・合わない欄は誤り）、欄の順を型の順に
    let s: SurfSpec = serde_json::from_value(q.clone()).map_err(|e| format!("surface {q}: {e}"))?;
    s.to_row().map_err(|e| format!("surface {q}: {e}"))?;
    *q = serde_json::to_value(s).map_err(|e| e.to_string())?;
    Ok(())
}

/// 版 2 のシステムファイルの行（鏡の行・面の行もこの綴り）を今の面に
fn old_row(r: &Value) -> Result<Value, String> {
    // JSON に書けない数（`{"$f": "inf"}`）はシステムファイルを読むときと同じに数へ戻し、書くときに戻す
    let c = crate::sysfile::from_json(r.clone()).map_err(|e| format!("row {r}: {e}"))?;
    let o: OldRow = crate::lenient::decode(c, "row").map_err(|e| e.to_string())?;
    let s = SurfSpec::from_row(&Row::from(o), CurvWord::C);
    let c = ciborium::value::Value::serialized(&s).map_err(|e| e.to_string())?;
    crate::sysfile::to_json(c).map_err(|e| e.to_string())
}

/// 版 2 のシステムファイルの行の綴り
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OldRow {
    /// 物体面の印（最初の行。読むときは確かめるだけ）
    #[serde(default)]
    object: bool,
    /// 像面の印（最後の行）
    #[serde(default)]
    image: bool,
    #[serde(default)]
    comment: String,
    /// 座標ブレーク（面でなく座標系だけを変える行）
    #[serde(default)]
    coordinate_break: Option<sf::Tilt>,
    /// 面の形（省略は平面の標準面）
    #[serde(default)]
    shape: Option<sf::Shape>,
    /// 面の働き（省略は屈折）
    #[serde(default)]
    action: Option<sf::Action>,
    /// 面の開口（省略は開口なし）
    #[serde(default)]
    aperture: Option<sf::Aperture>,
    /// 膜の名前
    #[serde(default)]
    coating: String,
    /// 絞り
    #[serde(default)]
    stop: bool,
    /// 半直径 [mm]。"auto" は光線から求める
    #[serde(default)]
    semi: Option<sf::Semi>,
    /// 面の前の傾き・偏心
    #[serde(default)]
    before: Option<sf::Tilt>,
    /// 面の後の傾き・偏心（"reverse" は前の変換を戻す）
    #[serde(default)]
    after: Option<sf::After>,
    /// 無視する
    #[serde(default)]
    ignore: bool,
    /// 次の面までの厚さ [mm]
    #[serde(default)]
    t: f64,
    /// 面の後の媒質（省略は空気。鏡・座標ブレークでは前の媒質）
    #[serde(default)]
    medium: Option<sf::Medium>,
    /// 媒質の屈折率のずれ（全波長に足す）
    #[serde(default)]
    dn: f64,
    /// 媒質の分散の相対変化: n = n0(λ) + dn + disp·(n0(λ) − n0(主波長))
    #[serde(default)]
    disp: f64,
    /// ガラスの d 線の屈折率のずれ（OpticStudio の TIND）: モデルガラスの式で nd を変えた差を波長ごとに足す
    #[serde(default)]
    dnd: f64,
    /// ガラスのアッベ数のずれ（OpticStudio の TABB）: モデルガラスの式で vd を変えた差を波長ごとに足す
    #[serde(default)]
    dvd: f64,
    /// 面の熱膨張係数 [1e-6/°C]（OpticStudio のレンズデータの TCE の列。光線追跡には効かない）
    #[serde(default)]
    tce: f64,
    /// 固定した機械半径 [mm]（OpticStudio の Mech Semi-Dia。省略は自動: ガラスでつながる面の縁 + チップゾーンの最大。
    /// 自動より小さければ自動のまま）
    #[serde(default)]
    mech: Option<f64>,
    /// チップゾーン [mm]（OpticStudio の Chip Zone）: 面の形をクリア半径からこの幅だけ外へ延ばし、その外を平らにする
    #[serde(default)]
    chip: f64,
}

impl From<OldRow> for Row {
    fn from(o: OldRow) -> Row {
        Row {
            object: o.object,
            image: o.image,
            comment: o.comment,
            coordinate_break: o.coordinate_break,
            shape: o.shape,
            action: o.action,
            aperture: o.aperture,
            coating: o.coating,
            stop: o.stop,
            semi: o.semi,
            before: o.before,
            after: o.after,
            ignore: o.ignore,
            t: o.t,
            medium: o.medium,
            dn: o.dn,
            disp: o.disp,
            dnd: o.dnd,
            dvd: o.dvd,
            tce: o.tce,
            mech: o.mech,
            chip: o.chip,
        }
    }
}

/// 前の絞りの書き方を、ブロックの `stop: i`（ブロックの面の番号）に: 玉の `stop: true`、`surface_ops` の `set_stop`、
/// .zmx の取り込みの `stop`（既定は .zmx の絞りを使う）。状態の `set` の同じ項目も。系の絞り（絞りのブロック・`stop`）が
/// ほかに無ければ、最初の .zmx の取り込みの絞りの面を .zmx から探して `stop` に書く（base が無い・読めなければ注意）。
/// 書き直したら true
fn stops_v1(v: &mut Value, base: Option<&Path>, notes: &mut Vec<String>) -> Result<bool, String> {
    if v.get("format").and_then(Value::as_str) == Some(crate::sysfile::FORMAT) {
        return Ok(false);
    }
    let mut changed = false;
    let mut zmx: Vec<String> = Vec::new();
    let mut other = false;
    // 状態の set の .zmx の取り込みの stop: true は、その .zmx の絞りの面に（stops_walk の前の形で集める）
    let mut zmx_ids: Vec<(String, Map<String, Value>)> = Vec::new();
    zmx_blocks(v, &mut zmx_ids);
    stops_walk(v, "", &mut changed, &mut other, &mut zmx)?;
    if let Some(Value::Array(states)) = v.get_mut("states") {
        for st in states {
            if let Some(Value::Object(set)) = st.get_mut("set") {
                for (id, part) in set.iter_mut() {
                    let Value::Object(o) = part else { continue };
                    if o.get("stop") == Some(&Value::Bool(true)) {
                        if let Some((_, zb)) = zmx_ids.iter().find(|(x, _)| x == id) {
                            let mut zb = zb.clone();
                            for k in ["path", "from", "to"] {
                                if let Some(x) = o.get(k) {
                                    zb.insert(k.into(), x.clone());
                                }
                            }
                            let path = zb.get("path").and_then(Value::as_str).unwrap_or_default();
                            let face = base
                                .ok_or_else(|| "the folder of the file is not known".to_string())
                                .and_then(|b| zmx_stop_face(&b.join(path), &zb));
                            let face = match face {
                                Ok(Some(i)) => json!(i),
                                Ok(None) => Value::Null,
                                Err(e) => {
                                    notes.push(format!(
                                        "state set {id}: the stop of the .zmx was not found ({e}); write stop: i (the surface of the block) by hand"
                                    ));
                                    Value::Null
                                }
                            };
                            o.insert("stop".into(), face);
                            changed = true;
                        }
                    }
                    changed |= stop_keys(o, true)?;
                }
            }
        }
    }
    if !other {
        // ほかに絞りが無い: 最初の .zmx の取り込みで .zmx の絞りを使っていた（前の既定）
        for z in &zmx {
            let Some(Value::Object(o)) = v.pointer_mut(z) else {
                continue;
            };
            let path = o
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let face = base
                .ok_or_else(|| "the folder of the file is not known".to_string())
                .and_then(|b| zmx_stop_face(&b.join(&path), o));
            match face {
                Ok(Some(i)) => {
                    o.insert("stop".into(), json!(i));
                    changed = true;
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    notes.push(format!(
                        "zmx block {path}: the stop of the .zmx was not found ({e}); write stop: i (the surface of the block) by hand"
                    ));
                    break;
                }
            }
        }
    }
    Ok(changed)
}

/// 木の id のある .zmx の取り込みのブロック
fn zmx_blocks(v: &Value, out: &mut Vec<(String, Map<String, Value>)>) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str) == Some("zmx") {
                if let Some(id) = o.get("id").and_then(Value::as_str) {
                    out.push((id.to_string(), o.clone()));
                }
            }
            for (k, x) in o {
                if k != "states" {
                    zmx_blocks(x, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| zmx_blocks(x, out)),
        _ => {}
    }
}

/// 木をたどって絞りの書き方を直し、ほかの絞り（絞りのブロック・stop）があるかと、stop の無い .zmx の取り込みを集める
fn stops_walk(
    v: &mut Value,
    at: &str,
    changed: &mut bool,
    other: &mut bool,
    zmx: &mut Vec<String>,
) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            let ty = o
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if ty == "stop" {
                *other = true;
            }
            // .zmx の取り込みの前の stop は「.zmx の絞りを使うか」（既定は使う）
            let mut zmx_default = false;
            if ty == "zmx" {
                match o.get("stop") {
                    None => zmx_default = true,
                    Some(Value::Bool(b)) => {
                        zmx_default = *b;
                        o.remove("stop");
                        *changed = true;
                    }
                    _ => {}
                }
            }
            *changed |= stop_keys(o, false)?;
            if o.get("stop").is_some_and(Value::is_u64) {
                *other = true;
            }
            if zmx_default {
                zmx.push(at.to_string());
            }
            for (k, x) in o.iter_mut() {
                if k != "states" {
                    let key = k.replace('~', "~0").replace('/', "~1");
                    stops_walk(x, &format!("{at}/{key}"), changed, other, zmx)?;
                }
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter_mut().enumerate() {
                stops_walk(x, &format!("{at}/{i}"), changed, other, zmx)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// ブロック（か状態の set の部分）の `stop: true/false` と `surface_ops` の `set_stop` を `stop: i` に。
/// 状態の部分では false を null（基本の絞りをやめる）に
fn stop_keys(o: &mut Map<String, Value>, state: bool) -> Result<bool, String> {
    let mut changed = false;
    match o.get("stop") {
        Some(Value::Bool(true)) => {
            o.insert("stop".into(), json!(0));
            changed = true;
        }
        Some(Value::Bool(false)) => {
            if state {
                o.insert("stop".into(), Value::Null);
            } else {
                o.remove("stop");
            }
            changed = true;
        }
        _ => {}
    }
    if let Some(Value::Array(ops)) = o.get_mut("surface_ops") {
        let mut stop = None;
        let before = ops.len();
        ops.retain(|op| {
            if op["op"] == "set_stop" {
                stop = op["surface"].as_u64();
                false
            } else {
                true
            }
        });
        if ops.len() != before {
            changed = true;
            if ops.is_empty() && !state {
                o.remove("surface_ops");
            }
            match stop {
                Some(i) => {
                    o.insert("stop".into(), json!(i));
                }
                None => return Err("set_stop to a surface of another block can't be converted (write stop: i on that block)".into()),
            }
        }
    }
    Ok(changed)
}

/// .zmx の取り込み（`path`・`from`・`to`）の .zmx の絞りの面の、ブロックの面の番号（座標ブレークを除いて 0 から）。
/// 範囲に絞りが無ければ None
pub fn zmx_stop_face(file: &Path, block: &Map<String, Value>) -> Result<Option<usize>, String> {
    if !file
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zmx"))
    {
        return Err(format!("{} is not a .zmx", file.display()));
    }
    let txt =
        lensbench_core::glass::read_text(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let raw = lensbench_formats::zmx::parse_text(&txt).map_err(|e| e.to_string())?;
    let image = raw.surfs.len().saturating_sub(1);
    let a = block
        .get("from")
        .and_then(Value::as_u64)
        .map_or(1, |x| x as usize);
    let z = block
        .get("to")
        .and_then(Value::as_u64)
        .map_or(image.saturating_sub(1), |x| x as usize);
    let Some(stop) = raw.surfs.iter().position(|x| x.stop) else {
        return Ok(None);
    };
    if stop < a || stop > z {
        return Ok(None);
    }
    let cb = |j: usize| raw.surfs[j].typ.as_deref() == Some("COORDBRK");
    Ok(Some((a..stop).filter(|&j| !cb(j)).count()))
}

/// p をフォルダ base からの相対パスに（`/` で区切る）。根（ドライブ・UNC）が違えば None
fn relative_to(p: &Path, base: &Path) -> Option<String> {
    use std::path::Component;
    let (p, base) = (full(p), full(base));
    let (a, b): (Vec<Component>, Vec<Component>) =
        (p.components().collect(), base.components().collect());
    let root = |v: &[Component]| {
        v.iter()
            .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .count()
    };
    let (ra, rb) = (root(&a), root(&b));
    if ra == 0 || a[..ra] != b[..rb] {
        return None;
    }
    let n = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out: Vec<String> = b[n..].iter().map(|_| "..".to_string()).collect();
    out.extend(
        a[n..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(out.join("/"))
}

/// 比べられる形の絶対パス: 空は今のフォルダ。あるところまでを実のパスにし（無いファイルは親で）、Windows の
/// `\\?\` の接頭辞を外す（ファイルの `C:\` と揃える）
fn full(p: &Path) -> PathBuf {
    let p = if p.as_os_str().is_empty() {
        Path::new(".")
    } else {
        p
    };
    let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut rest = Vec::new();
    let mut cur = p.as_path();
    let real = loop {
        if let Ok(c) = lensbench_core::vfs::canonicalize(cur) {
            break c;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name.to_os_string());
                cur = up;
            }
            _ => break p.clone(),
        }
    };
    let s = real.to_string_lossy();
    let mut out = match (s.strip_prefix(r"\\?\UNC\"), s.strip_prefix(r"\\?\")) {
        (Some(unc), _) => PathBuf::from(format!(r"\\{unc}")),
        (None, Some(local)) => PathBuf::from(local),
        _ => real.clone(),
    };
    out.extend(rest.iter().rev());
    out
}
