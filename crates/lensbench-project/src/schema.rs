//! JSON スキーマ: プロジェクト・系ファイル・ユーザーカタログ・系の編集の操作（serve の `edit`）の形を（差し替え探索の設定は lensbench-design）、
//! serde の型から schemars で作る。リポジトリの `docs/schema/<名前>.schema.json` はこれで作り、テスト
//! （`tests/schema.rs`）で型とずれていないかを確かめる（作り直すには `LENSBENCH_UPDATE_SCHEMA=1 cargo test
//! -p lensbench-project --test it schema::`）。
//!
//! - 説明は型・項目のドキュメントコメント。既定値は serde の default から。
//! - どの JSON にも先頭に `"$schema": "…"` を書ける（エディタの補完・検査用。読むときは無視する）。
//! - 検出器のブロック（[`crate::DetectorBlock`]）は、組み込みでない `"type"` の何でもよいブロックとして書き、登録した
//!   種類（[`crate::detectors`]）にスキーマがあればそれを足す（リポジトリのスキーマは登録なしで作る）。
//! - 系ファイルの数は JSON に書けない値（inf・NaN）を `{"$f": "inf"}` などで書くので、系の中の数はそれも許す。

use crate::{detectors, Project, UserCatalog, BUILTIN_BLOCKS};
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};
use serde_json::{json, Map, Value};

/// スキーマの名前（`docs/schema/<名前>.schema.json`）
pub const NAMES: [&str; 6] = [
    "project",
    "system",
    "user-catalog",
    "edit-ops",
    "doc-ops",
    "report-layout",
];

/// スキーマの置き場（ドキュメントのサイト）。版ごとに `v<版>/<名前>.schema.json`（[`url`]）
pub const BASE_URL: &str = "https://masa-iwm.github.io/lensbench/schema/";

/// スキーマの版（lensbench の版の小数第 1 位まで、例 `0.5`）。同じ版の直し（0.5.1 など）と、
/// 開発中・リリース候補（0.5.0-dev・0.5.0-rc.1）も同じ置き場（[`minor_of`]）
pub fn version() -> &'static str {
    minor_of(env!("CARGO_PKG_VERSION"))
}

/// 版の名前の小数第 1 位まで（`0.5.0-dev`・`0.5.0-rc.1`・`0.5.1` → `0.5`）。接尾辞（`-`・`+` から後）は落とす
pub fn minor_of(v: &str) -> &str {
    let v = v.split(['-', '+']).next().unwrap_or(v);
    let mut dots = v.match_indices('.').map(|(i, _)| i);
    match (dots.next(), dots.next()) {
        (Some(_), Some(j)) => &v[..j],
        _ => v,
    }
}

/// 系ファイル（[`crate::sysfile`]）の形。スキーマを作るためだけの型（読み書きは sysfile が Value で行う）
#[allow(dead_code)]
#[derive(JsonSchema)]
#[schemars(rename = "SystemFile")]
struct SystemFile {
    /// 系ファイルの印（"lensbench-system"）
    #[schemars(extend("const" = "lensbench-system"))]
    format: String,
    /// 形式の版（書くのは 2。読めるのはこの lensbench が書く版以下）
    format_version: u64,
    /// 書いた lensbench の版
    #[serde(default)]
    lensbench: String,
    /// `system` の部分（キーを名前の順にした空白なしの JSON）の SHA-256（"sha256:…"）。合わなければ読むときに注意を出す
    #[serde(default)]
    hash: String,
    /// 膜の実測表・モデルのファイル（相対パスは系ファイルのフォルダから）
    #[serde(default)]
    coatings: Vec<String>,
    /// 順次の面の列の系（処方。利用者が書いた値だけ）
    system: crate::sysfile_v2::Prescription,
}

/// 型のスキーマ（draft 2020-12、読む側の形）。仕上げは [`finish`]
pub fn gen<T: JsonSchema>() -> Value {
    let g = SchemaSettings::draft2020_12()
        .for_deserialize()
        .into_generator();
    let s: Schema = crate::defaults::writing_defaults(|| g.into_root_schema_for::<T>());
    s.to_value()
}

/// 名前のスキーマ（JSON の値）。登録した検出器の種類も入る。知らない名前なら None
pub fn schema(name: &str) -> Option<Value> {
    schema_with(name, &detectors::list())
}

/// 名前のスキーマ。検出器は `kinds` だけ（空なら組み込みのブロックと、何でもよい検出器のブロックだけ）
pub fn schema_with(name: &str, kinds: &[detectors::DetectorKind]) -> Option<Value> {
    let (mut v, title) = match name {
        "project" => (gen::<Project>(), "lensbench プロジェクトファイル"),
        "system" => {
            let mut v = gen::<SystemFile>();
            allow_nonfinite(&mut v);
            v["$defs"]["NonFinite"] = json!({
                "description": "JSON に書けない数（無限遠の inf、NaN）",
                "type": "object",
                "properties": {"$f": {"enum": ["inf", "-inf", "nan"]}},
                "required": ["$f"],
                "additionalProperties": false
            });
            (v, "lensbench 系ファイル")
        }
        "user-catalog" => (gen::<UserCatalog>(), "lensbench ユーザーカタログ"),
        "edit-ops" => (
            gen::<Vec<crate::edit_spec::EditOp>>(),
            "lensbench 系の編集の操作の列（serve の edit の ops）",
        ),
        "doc-ops" => (
            gen::<Vec<crate::doc_ops::DocOp>>(),
            "lensbench 文書の操作の列（serve の doc_edit の ops）",
        ),
        "report-layout" => (
            gen::<crate::report_layout::ReportLayout>(),
            "lensbench システムのまとめの並び（design.report、report の layout）",
        ),
        _ => return None,
    };
    add_detectors(&mut v, kinds);
    // 状態の値の型は検出器を足した後に（登録した種類の項目も状態で変えられる）
    if name == "project" {
        type_states(&mut v);
    }
    finish(&mut v, name, title);
    Some(v)
}

/// `$id`・`title`・どの JSON にも書ける `$schema` のキーを足す（他のクレートの設定のスキーマも同じ形にする）
pub fn finish(v: &mut Value, name: &str, title: &str) {
    let o = v.as_object_mut().expect("スキーマはオブジェクト");
    o.insert("$id".into(), Value::from(url(name)));
    o.insert("title".into(), Value::from(title));
    if let Some(Value::Object(p)) = o.get_mut("properties") {
        p.insert(
            "$schema".into(),
            json!({
                "description": "このファイルのスキーマ（エディタの補完・検査用。読むときは無視する）",
                "type": "string"
            }),
        );
    }
}

/// すべてのスキーマ（名前と値）。登録した検出器も入る
pub fn all() -> Vec<(&'static str, Value)> {
    all_with(&detectors::list())
}

/// すべてのスキーマで、検出器は `kinds` だけ。docs/schema は `all_with(&[])`（同じプロセスの試験・プラグインが
/// 登録した種類に左右されない）
pub fn all_with(kinds: &[detectors::DetectorKind]) -> Vec<(&'static str, Value)> {
    NAMES
        .iter()
        .map(|n| (*n, schema_with(n, kinds).expect("NAMES の名前")))
        .collect()
}

/// スキーマを書くときの文字列（キーを名前の順に並べて整形、末尾に改行）。serde_json の preserve_order が
/// 他のクレートで有効になっても同じ文字列になるよう、並びを決めて書く
pub fn to_text(v: &Value) -> String {
    serde_json::to_string_pretty(&sorted(v)).expect("JSON") + "\n"
}

fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), sorted(&o[k])))
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        x => x.clone(),
    }
}

/// 状態の `system`・`set` の値に型を付ける（Rust では自由な表で持ち、変えてよいかは読むときに型で確かめる。
/// [`crate::Project::with_state`]）。`system` はプロジェクトの最上位の項目（`blocks`・`states`・`beams` を除く）、
/// `set` の値は組み込みのブロック・登録した検出器の種類か取り込みの群の項目（`type`・`id`・`blocks`・`groups` を除く）の
/// どれかの種類の項目だけ。どれも省いてよい。登録していない検出器の種類の項目はスキーマには載らない（読むときは受ける）
fn type_states(v: &mut Value) {
    let partial = |props: &Map<String, Value>, skip: &[&str]| -> Value {
        let p: Map<String, Value> = props
            .iter()
            .filter(|(k, _)| !skip.contains(&k.as_str()))
            .map(|(k, x)| (k.clone(), x.clone()))
            .collect();
        json!({"type": "object", "properties": p, "additionalProperties": false})
    };
    let Some(Value::Object(top)) = v.get("properties") else {
        return;
    };
    let system = partial(top, &crate::state_picks::STATE_FIXED_SYSTEM);
    let mut kinds = Vec::new();
    if let Some(Value::Array(a)) = v.pointer("/$defs/Block/oneOf") {
        for b in a {
            let (Some(Value::Object(props)), Some(name)) = (
                b.get("properties"),
                b.pointer("/properties/type/const").and_then(Value::as_str),
            ) else {
                continue;
            };
            let mut k = partial(props, &["type", "id", "blocks", "groups"]);
            k["description"] = json!(format!("{name} のブロックの項目"));
            kinds.push(k);
        }
    }
    if let Some(Value::Object(props)) = v.pointer("/$defs/ZmxGroup/properties") {
        let mut k = partial(props, &["type", "id", "blocks", "groups"]);
        k["description"] = json!("取り込みの中の群の項目");
        kinds.push(k);
    }
    let Some(Value::Object(st)) = v.pointer_mut("/$defs/State/properties") else {
        return;
    };
    if let Some(Value::Object(o)) = st.get_mut("system") {
        let d = o.get("description").cloned();
        *o = system.as_object().cloned().unwrap_or_default();
        if let Some(d) = d {
            o.insert("description".into(), d);
        }
        o.insert("default".into(), json!({}));
    }
    if let Some(Value::Object(o)) = st.get_mut("set") {
        o.insert("additionalProperties".into(), json!({"anyOf": kinds}));
    }
}

/// ブロックの選択肢（`$defs/Block/oneOf`）に検出器のブロックを足す: 登録した種類ごとのもの（スキーマがあれば）と、
/// それ以外の名前の何でもよいブロック
fn add_detectors(v: &mut Value, kinds: &[detectors::DetectorKind]) {
    let Some(Value::Array(a)) = v.pointer_mut("/$defs/Block/oneOf") else {
        return;
    };
    let id = json!({"type": "string", "default": "", "description": "ブロックの id（状態の `set` などから指す名前、プロジェクトの中で重ならない）。省略は無名で、指せない"});
    let mut taken: Vec<&str> = BUILTIN_BLOCKS.to_vec();
    // 組み込みのカメラはいつも（docs/schema にも）。登録の表の同じ名前は重ねない
    let camera = crate::light::camera_kind();
    let all = std::iter::once(&camera).chain(kinds.iter().filter(|k| k.name != camera.name));
    let mut defs = Map::new();
    for k in all {
        let Some(f) = k.schema else { continue };
        let mut sc = f();
        if let Some(o) = sc.as_object_mut() {
            // 種類のスキーマの $defs は根の $defs へ移す（`#/$defs/…` の参照が根から引ける）
            if let Some(Value::Object(d)) = o.remove("$defs") {
                defs.extend(d);
            }
            o.remove("$schema");
            o.remove("title");
            o.insert("description".into(), json!(k.doc));
            let props = o
                .entry("properties")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .expect("properties はオブジェクト");
            props.insert("type".into(), json!({"type": "string", "const": k.name}));
            props.insert("id".into(), id.clone());
            let req = o.entry("required").or_insert_with(|| json!([]));
            if let Value::Array(r) = req {
                r.push(json!("type"));
            }
        }
        a.push(sc);
        taken.push(k.name);
    }
    if let Some(Value::Object(root)) = v.pointer_mut("/$defs") {
        for (k, d) in defs {
            root.entry(k).or_insert(d);
        }
    }
    let Some(Value::Array(a)) = v.pointer_mut("/$defs/Block/oneOf") else {
        return;
    };
    a.push(json!({
        "description": "検出器（登録した種類。最後のブロックか BS の口の先の並びの最後だけに置け、面は足さない）。項目は種類ごと",
        "type": "object",
        "properties": {
            "type": {"type": "string", "not": {"enum": taken}},
            "id": id,
        },
        "required": ["type"],
    }));
}

fn is_number_type(t: &Value) -> bool {
    match t {
        Value::String(s) => s == "number",
        Value::Array(a) => a.iter().any(|x| x == "number"),
        _ => false,
    }
}

/// 数の型（`"type": "number"`）を、数か NonFinite の `{"$f": …}` にする
fn allow_nonfinite(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for x in o.values_mut() {
                allow_nonfinite(x);
            }
            if o.get("type").is_some_and(is_number_type) {
                let mut outer = Map::new();
                for k in ["description", "default", "title"] {
                    if let Some(x) = o.remove(k) {
                        outer.insert(k.into(), x);
                    }
                }
                let inner = Value::Object(std::mem::take(o));
                outer.insert(
                    "anyOf".into(),
                    json!([inner, {"$ref": "#/$defs/NonFinite"}]),
                );
                *o = outer;
            }
        }
        Value::Array(a) => {
            for x in a {
                allow_nonfinite(x);
            }
        }
        _ => {}
    }
}

/// 名前のスキーマの URL（スキーマの `$id`、書く JSON の `$schema`）。この lensbench の版の置き場
/// （`…/schema/v0.5/project.schema.json`）。ドキュメントのサイトは、リリースした版の置き場を書き換えない
/// （古いファイルも当時のスキーマで検査できる）。まだリリースしていない版の置き場には main のスキーマを置く
pub fn url(name: &str) -> String {
    format!("{BASE_URL}v{}/{name}.schema.json", version())
}

/// 整形した JSON のオブジェクトの文字列 txt の先頭に `"$schema": "<名前のスキーマの URL>"` を入れる（書く JSON に付け、
/// エディタで開くだけで補完・検査が効くように）。先頭に `$schema` があれば置き換える。整形したオブジェクトでなければそのまま
pub fn stamp_text(txt: &str, name: &str) -> String {
    let Some(rest) = txt.strip_prefix("{\n") else {
        return txt.to_string();
    };
    let rest = match rest.strip_prefix("  \"$schema\":") {
        Some(r) => r.split_once('\n').map_or("", |(_, r)| r),
        None => rest,
    };
    let comma = if rest.trim_start().starts_with('}') {
        ""
    } else {
        ","
    };
    format!(
        "{{\n  \"$schema\": {}{comma}\n{rest}",
        Value::from(url(name))
    )
}

/// JSON の値 v を整形した文字列にし、先頭に名前のスキーマの `$schema` を入れる（v の中の `$schema` は外す）
pub fn pretty_with_schema(v: &Value, name: &str) -> String {
    let txt = match v {
        Value::Object(o) if o.contains_key("$schema") => {
            let mut o = o.clone();
            o.remove("$schema");
            serde_json::to_string_pretty(&o)
        }
        _ => serde_json::to_string_pretty(v),
    };
    stamp_text(&txt.expect("JSON of plain data"), name)
}

/// JSON の値から `$schema` を除く（deny_unknown_fields の型を読む前に）
pub fn strip_schema_key(txt: &str) -> Option<Value> {
    if !txt.contains("$schema") {
        return None;
    }
    match serde_json::from_str::<Value>(txt) {
        Ok(Value::Object(mut o)) => o.remove("$schema").map(|_| Value::Object(o)),
        _ => None,
    }
}
