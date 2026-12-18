//! プラグインの設定（「.」つなぎの名前 → 値）と、serde の設定の型（入れ子の JSON）のあいだの変換。
//!
//! 設定の型（`JsonSchema + Serialize + DeserializeOwned + Default`）の JSON スキーマから、プラグインの設定の項目
//! （[`params_of`]）を作り、設定を入れ子の JSON に戻して型に読む（[`take`]・[`from_config`]）。
//! Python・JSON の辞書を読む入口（[`schema_keys`]・[`from_json_object`]・[`from_json_subset`]）も同じ型から作る。
//!
//! - 名前: 入れ子の名前を「.」でつなぐ（例: `sensor.qe`・`noise.seed`）。`#[serde(flatten)]` も同じ階層の項目として辿る
//! - 型: number → 実数、integer → 0 以上の整数（最小が負なら実数）、boolean → 0 か 1、文字列の列挙 → 選択肢、
//!   数の配列 → 数の並び（長さ 2 の配列は 1 個なら縦横に同じ値）。`null` を許す項目は文字列 `"none"`・空文字を `null` として受ける
//! - 説明: 項目の説明（doc コメント）の最初の段落。`[mm]` のような角かっこ（または `x-unit`）は単位にする

use lensbench_core::plugin::{Config, ParamSpec, ParamType, Value};
use lensbench_core::{invalid, Error, Result};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value as Json};

/// 型 T の JSON スキーマ（draft 2020-12、読むとき）
pub fn schema_for<T: JsonSchema>() -> Json {
    let g = schemars::generate::SchemaSettings::draft2020_12()
        .for_deserialize()
        .into_generator();
    g.into_root_schema_for::<T>().to_value()
}

/// `$ref` をたどる
fn resolve<'a>(root: &'a Json, s: &'a Json) -> &'a Json {
    match s.get("$ref").and_then(Json::as_str) {
        Some(r) => r
            .strip_prefix("#/$defs/")
            .and_then(|k| root.get("$defs")?.get(k))
            .map(|d| resolve(root, d))
            .unwrap_or(s),
        None => s,
    }
}

fn is_null_schema(s: &Json) -> bool {
    s.get("type").and_then(Json::as_str) == Some("null")
}

/// 項目のスキーマの型の名前（`null` を除く）と、`null` を許すか
fn ty(s: &Json) -> (Option<&str>, bool) {
    match s.get("type") {
        Some(Json::String(t)) => (Some(t.as_str()), false),
        Some(Json::Array(v)) => {
            let null = v.iter().any(is_null_schema) || v.iter().any(|t| t == "null");
            (
                v.iter().filter_map(Json::as_str).find(|t| *t != "null"),
                null,
            )
        }
        _ => (None, false),
    }
}

/// `Option<Enum>` のような `anyOf` / `oneOf` に `null` が混ざる形をほどき、本体と `null` 許容を返す
fn unwrap_nullable<'a>(root: &'a Json, s: &'a Json) -> (&'a Json, bool) {
    let s = resolve(root, s);
    let (_, has_null) = ty(s);
    if has_null {
        return (s, true);
    }
    for kw in ["anyOf", "oneOf"] {
        if let Some(v) = s.get(kw).and_then(Json::as_array) {
            let has_n = v.iter().any(|x| is_null_schema(resolve(root, x)));
            if has_n {
                if let Some(non_null) = v.iter().find(|x| !is_null_schema(resolve(root, x))) {
                    return (resolve(root, non_null), true);
                }
            }
        }
    }
    (s, false)
}

/// 文字列の列挙の値（`enum` か、`const`・`enum` が混ざる `oneOf`）
fn choices(s: &Json) -> Option<Vec<String>> {
    if let Some(v) = s.get("enum").and_then(Json::as_array) {
        return v.iter().map(|x| x.as_str().map(String::from)).collect();
    }
    let v = s.get("oneOf").and_then(Json::as_array)?;
    let mut out = Vec::new();
    for x in v {
        if let Some(c) = x.get("const").and_then(Json::as_str) {
            out.push(c.to_string());
        } else {
            let es = x.get("enum").and_then(Json::as_array)?;
            for e in es {
                out.push(e.as_str()?.to_string());
            }
        }
    }
    Some(out)
}

/// 説明の最初の段落と単位（`[...]`）
#[doc(hidden)]
pub fn doc_unit(desc: &str) -> (String, String) {
    let first = desc.split("\n\n").next().unwrap_or("").replace('\n', "");
    match (first.find('['), first.find(']')) {
        (Some(a), Some(b)) if a < b => {
            let unit = first[a + '['.len_utf8()..b].trim().to_string();
            let doc = format!("{}{}", first[..a].trim_end(), &first[b + 1..]);
            (doc.trim().to_string(), unit)
        }
        _ => (first.trim().to_string(), String::new()),
    }
}

/// 既定値の JSON を設定の値に
fn value_of(d: &Json) -> Option<Value> {
    match d {
        Json::Number(n) => n.as_f64().map(Value::Num),
        Json::Bool(b) => Some(Value::Bool(*b)),
        Json::String(s) => Some(Value::Str(s.clone())),
        Json::Array(v) => v
            .iter()
            .map(Json::as_f64)
            .collect::<Option<Vec<_>>>()
            .map(Value::Nums),
        _ => None,
    }
}

fn collect_props<'a>(root: &'a Json, s: &'a Json, out: &mut Vec<(&'a str, &'a Json)>) {
    let s = resolve(root, s);
    if let Some(props) = s.get("properties").and_then(Json::as_object) {
        for (k, v) in props {
            if !out.iter().any(|(ek, _)| *ek == k.as_str()) {
                out.push((k.as_str(), v));
            }
        }
    }
    if let Some(all) = s.get("allOf").and_then(Json::as_array) {
        for sub in all {
            collect_props(root, sub, out);
        }
    }
}

fn has_props(root: &Json, s: &Json) -> bool {
    let s = resolve(root, s);
    if s.get("properties").is_some() {
        return true;
    }
    s.get("allOf")
        .and_then(Json::as_array)
        .is_some_and(|all| all.iter().any(|sub| has_props(root, sub)))
}

/// 最上位のプロパティ名の一覧（`#[serde(flatten)]` の `allOf` を含む）。解析の登録簿・Python からも使う
pub(crate) fn object_keys_from_schema(root: &Json) -> Vec<String> {
    let mut props = Vec::new();
    collect_props(root, root, &mut props);
    props.into_iter().map(|(k, _)| k.to_string()).collect()
}

/// 型 `T` の最上位のプロパティ名の一覧（`#[serde(flatten)]` の項目も含む）
pub fn schema_keys<T: JsonSchema>() -> Vec<String> {
    object_keys_from_schema(&schema_for::<T>())
}

/// 葉の項目のスキーマ s を ParamSpec に（設定の型にない形なら None）
fn leaf(root: &Json, name: &str, field: &Json, s: &Json) -> Option<ParamSpec> {
    let desc = field
        .get("description")
        .or_else(|| s.get("description"))
        .and_then(Json::as_str)
        .unwrap_or("");
    let (mut doc, mut unit) = doc_unit(desc);
    if unit.is_empty() {
        if let Some(u) = field
            .get("x-unit")
            .or_else(|| s.get("x-unit"))
            .and_then(Json::as_str)
        {
            unit = u.to_string();
        }
    }
    let hint = field
        .get("x-param-type")
        .or_else(|| s.get("x-param-type"))
        .and_then(Json::as_str);
    let (s, outer_null) = unwrap_nullable(root, s);
    // 数か配列か、のような形（`anyOf`）は最初の形の欄にする（センサの画素・量子効率は数 1 つ）。
    // 入れ子の anyOf（量子効率は「数か表」か「色ごとの表」）は最初の形をたどる
    let mut s = s;
    while let (None, Some(v)) = (ty(s).0, s.get("anyOf").and_then(Json::as_array)) {
        let Some(first) = v.first() else { break };
        s = resolve(root, first);
    }
    let (t, inner_null) = ty(s);
    let null = outer_null || inner_null;
    let p = match hint {
        Some("str") => ParamType::Str,
        Some("count") => ParamType::Count,
        Some("num") => ParamType::Num,
        _ => match (t, choices(s)) {
            (_, Some(c)) => ParamType::Choice(c),
            (Some("number"), _) => ParamType::Num,
            (Some("integer"), _) => {
                if s.get("minimum")
                    .and_then(Json::as_f64)
                    .is_some_and(|m| m >= 0.0)
                {
                    ParamType::Count
                } else {
                    ParamType::Num
                }
            }
            (Some("boolean"), _) => ParamType::Flag,
            (Some("string"), _) => ParamType::Str,
            (Some("array"), _) => {
                let it = resolve(root, s.get("items")?);
                if !matches!(ty(it).0, Some("number" | "integer")) {
                    return None;
                }
                let len = s.get("maxItems").and_then(Json::as_u64).map(|n| n as usize);
                if len == Some(2) {
                    doc.push_str(" (one value is used for both x and y)");
                }
                ParamType::Nums { len }
            }
            _ => return None,
        },
    };
    let default = if null {
        None
    } else {
        field.get("default").and_then(value_of)
    };
    Some(ParamSpec {
        name: name.into(),
        ty: p,
        default,
        unit,
        doc,
    })
}

fn walk(root: &Json, s: &Json, prefix: &str, out: &mut Vec<ParamSpec>) {
    let mut props = Vec::new();
    collect_props(root, s, &mut props);
    for (k, field) in props {
        let name = if prefix.is_empty() {
            k.to_string()
        } else {
            format!("{prefix}.{k}")
        };
        let r = resolve(root, field);
        if has_props(root, r) {
            walk(root, r, &name, out);
        } else if let Some(p) = leaf(root, &name, field, r) {
            out.push(p);
        }
    }
}

/// 型 T の設定の項目（型・既定・単位・説明）。名前は入れ子を「.」でつないだもの。スキーマに既定の無い入れ子の葉
/// （入れ子の型の既定がまとめて書かれた項目）は、T の既定値の JSON から既定を取る
pub fn params_of<T: JsonSchema + Serialize + Default>() -> Vec<ParamSpec> {
    let root = schema_for::<T>();
    let mut out = Vec::new();
    walk(&root, &root, "", &mut out);
    let defaults = serde_json::to_value(T::default()).unwrap_or(Json::Null);
    for p in &mut out {
        if p.default.is_none() {
            let v = p.name.split('.').try_fold(&defaults, |v, k| v.get(k));
            p.default = v.and_then(value_of);
        }
    }
    out
}

/// 設定の値を、項目のスキーマ s に合わせた JSON に（1 個の数を長さ 2 の配列へ、0/1 を真偽へ、整数を整数へ）
fn to_json(root: &Json, name: &str, s: &Json, v: &Value) -> Result<Json> {
    let (s, null) = unwrap_nullable(root, s);
    if null {
        if let Value::Str(x) = v {
            let is_none_choice = choices(s).is_some_and(|c| c.iter().any(|k| k == "none"));
            if x.trim().is_empty() || (x == "none" && !is_none_choice) {
                return Ok(Json::Null);
            }
        }
    }
    let (t, _) = ty(s);
    let int = |x: f64| -> Result<Json> {
        if !(x >= 0.0) || x.fract() != 0.0 || x > 9.007_199_254_740_992e15 {
            invalid!("setting {name} must be an integer 0 or more ({x})");
        }
        Ok(Json::from(x as u64))
    };
    let signed_int = |x: f64| -> Result<Json> {
        if x.is_nan()
            || x.fract() != 0.0
            || !(-9.007_199_254_740_992e15..=9.007_199_254_740_992e15).contains(&x)
        {
            invalid!("setting {name} must be an integer ({x})");
        }
        Ok(Json::from(x as i64))
    };
    Ok(match (t, v) {
        (Some("boolean"), Value::Bool(b)) => Json::Bool(*b),
        (Some("boolean"), Value::Num(x)) if *x == 0.0 || *x == 1.0 => Json::Bool(*x == 1.0),
        (Some("boolean"), _) => invalid!("setting {name} must be true or false (or 0 or 1)"),
        (Some("integer"), Value::Num(x)) => {
            if s.get("minimum")
                .and_then(Json::as_f64)
                .is_some_and(|m| m >= 0.0)
            {
                int(*x)?
            } else {
                signed_int(*x)?
            }
        }
        (Some("array"), Value::Num(_) | Value::Nums(_)) => {
            let xs = match v {
                Value::Num(x) => vec![*x],
                Value::Nums(v) => v.clone(),
                Value::Str(_) | Value::Bool(_) => return Ok(Json::Null),
            };
            let len = s.get("maxItems").and_then(Json::as_u64);
            let xs = if len == Some(2) && xs.len() == 1 {
                vec![xs[0]; 2]
            } else {
                xs
            };
            let it = s.get("items").map(|i| resolve(root, i));
            let is_int = it.is_some_and(|i| ty(i).0 == Some("integer"));
            let v: Result<Vec<Json>> = xs
                .iter()
                .map(|&x| if is_int { int(x) } else { Ok(Json::from(x)) })
                .collect();
            if let Some(n) = len.filter(|&n| n as usize != xs.len()) {
                invalid!("setting {name} takes {} values ({} values)", n, xs.len());
            }
            Json::Array(v?)
        }
        (_, Value::Num(x)) => Json::from(*x),
        (_, Value::Bool(b)) => Json::Bool(*b),
        (_, Value::Str(x)) => Json::String(x.clone()),
        (_, Value::Nums(x)) => Json::from(x.clone()),
    })
}

/// 名前 path（「.」で分けたもの）の項目のスキーマ（なければ None）
fn field_schema<'a>(root: &'a Json, path: &[&str]) -> Option<&'a Json> {
    let mut s = root;
    let mut f = None;
    for k in path {
        let mut props = Vec::new();
        collect_props(root, s, &mut props);
        let (_, x) = props.into_iter().find(|(pk, _)| *pk == *k)?;
        f = Some(x);
        s = x;
    }
    f
}

/// 設定のうち型 T の項目（名前の最初の段が T の項目）を T に読み、残りの設定を返す。
/// T の項目の中の知らない名前・型の合わない値は誤り（名前を添える）。与えた項目は T の既定値の JSON に重ねるので、
/// 入れ子の型の一部の項目だけ（`sensor.qe` など）を与えてもよい
pub fn take<T: JsonSchema + DeserializeOwned + Serialize + Default>(
    cfg: &Config,
) -> Result<(T, Config)> {
    let root = schema_for::<T>();
    let top = object_keys_from_schema(&root);
    let mut obj = match serde_json::to_value(T::default()) {
        Ok(Json::Object(m)) => m,
        _ => Map::new(),
    };
    let mut rest = Config::new();
    for (name, v) in cfg {
        let path: Vec<&str> = name.split('.').collect();
        if !top.iter().any(|k| k == path[0]) {
            rest.insert(name.clone(), v.clone());
            continue;
        }
        let Some(s) = field_schema(&root, &path) else {
            invalid!("unknown setting {name}");
        };
        let j = to_json(&root, name, s, v)?;
        let mut o = &mut obj;
        for k in &path[..path.len() - 1] {
            let e = o
                .entry(k.to_string())
                .or_insert_with(|| Json::Object(Map::new()));
            // 既定値が null の入れ子（省けば自動の項目）は空の入れ子から
            if e.is_null() {
                *e = Json::Object(Map::new());
            }
            let Json::Object(m) = e else {
                invalid!("setting {name} is not nested");
            };
            o = m;
        }
        o.insert(path[path.len() - 1].to_string(), j);
    }
    let t = serde_json::from_value(Json::Object(obj))
        .map_err(|e| Error::Invalid(format!("settings: {e} (names join the nesting with '.')")))?;
    Ok((t, rest))
}

/// プラグインの設定 `cfg` をすべて型 `T` に読む（`T` に無い項目があれば `unknown setting` の誤り）
pub fn from_config<T: JsonSchema + DeserializeOwned + Serialize + Default>(
    cfg: &Config,
) -> Result<T> {
    let (v, rest) = take::<T>(cfg)?;
    if let Some((k, _)) = rest.iter().next() {
        invalid!("unknown setting {k}");
    }
    Ok(v)
}

/// JSON の辞書 `m`（Python のキーワード引数など）を型 `T` に読む。`T` の既定値に重ね、知らない鍵は誤り
pub fn from_json_object<T: JsonSchema + DeserializeOwned + Serialize + Default>(
    m: &Map<String, Json>,
) -> Result<T> {
    let keys = schema_keys::<T>();
    for k in m.keys() {
        if !keys.iter().any(|x| x == k) {
            invalid!("unknown setting {k}");
        }
    }
    from_json_subset(m)
}

/// JSON の辞書 `m` のうち、型 `T` の項目（[`schema_keys`] に載る鍵）だけを `T` の既定値に重ねて読む
pub fn from_json_subset<T: JsonSchema + DeserializeOwned + Serialize + Default>(
    m: &Map<String, Json>,
) -> Result<T> {
    let keys = schema_keys::<T>();
    let mut obj = match serde_json::to_value(T::default()) {
        Ok(Json::Object(b)) => b,
        _ => Map::new(),
    };
    for (k, v) in m {
        if keys.iter().any(|x| x == k) {
            obj.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(Json::Object(obj)).map_err(|e| Error::Invalid(format!("settings: {e}")))
}
