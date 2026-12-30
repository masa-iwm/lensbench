//! 設定の型の JSON スキーマ（schemars）から欄の一覧を作る（設計系のパネルの設定）。
//!
//! 型・既定・下限と上限・選択肢はスキーマ（設定の型、CLI・serve・Python と同じ）から取り、ここは欄の名前・説明・
//! 空の欄の薄い字だけを [`Field`] で持つ。値は [`lensbench_gui_base::argform`] の欄と同じ文字の表（空は省く＝型の既定）で持ち、
//! [`Desc::to_params`]・[`Desc::vals_of`] で設定の JSON と行き来する。入切の組（Hammer など、省けばしない
//! オブジェクト）は、組の名前の旗と「組.項目」の欄で持つ。

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use lensbench_gui_base::argform::{flatten, nest, to_map, value_text, ArgSpec};

/// パネルに出す 1 つの欄: スキーマの項目の名前（入れ子は「.」）と、GUI だけが持つ見せ方
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    /// 欄の名前（訳の鍵）
    pub label: &'static str,
    /// 説明（訳の鍵。空なら出さない）
    pub tip: &'static str,
    /// 空の欄の薄い字（訳の鍵）
    pub hint: Option<&'static str>,
    /// 薄い字は書き方の例（訳さない）
    pub example: bool,
    /// 型を替える（並びの文字を選択肢のチェックボックス set に、など）
    pub ty: Option<&'static str>,
    pub choices: &'static [&'static str],
    /// 選択肢の表示（訳の鍵）
    pub choice_labels: &'static [&'static str],
    pub required: bool,
}

impl Field {
    pub const fn new(name: &'static str, label: &'static str) -> Field {
        Field {
            name,
            label,
            tip: "",
            hint: None,
            example: false,
            ty: None,
            choices: &[],
            choice_labels: &[],
            required: false,
        }
    }
    pub const fn tip(mut self, t: &'static str) -> Field {
        self.tip = t;
        self
    }
    pub const fn hint(mut self, t: &'static str) -> Field {
        self.hint = Some(t);
        self
    }
    /// 空の欄に書き方の例（訳さない）
    pub const fn example(mut self, t: &'static str) -> Field {
        self.hint = Some(t);
        self.example = true;
        self
    }
    pub const fn ty(mut self, t: &'static str) -> Field {
        self.ty = Some(t);
        self
    }
    pub const fn choices(
        mut self,
        c: &'static [&'static str],
        labels: &'static [&'static str],
    ) -> Field {
        self.choices = c;
        self.choice_labels = labels;
        self
    }
    /// 選択肢の表示だけ（値はスキーマから）
    pub const fn labels(mut self, labels: &'static [&'static str]) -> Field {
        self.choice_labels = labels;
        self
    }
    pub const fn required(mut self) -> Field {
        self.required = true;
        self
    }
}

/// 訳の鍵（訳の表の試験が集める）
pub fn tr_keys(fields: &[Field]) -> Vec<&'static str> {
    let mut v = Vec::new();
    for f in fields {
        v.push(f.label);
        if !f.tip.is_empty() {
            v.push(f.tip);
        }
        if let (Some(h), false) = (f.hint, f.example) {
            v.push(h);
        }
        v.extend(f.choice_labels);
    }
    v
}

/// `#/$defs/名前` をたどり、省ける値（`anyOf` の片方が null）は中身に
fn resolve<'a>(root: &'a Value, mut v: &'a Value) -> &'a Value {
    loop {
        if let Some(r) = v["$ref"].as_str() {
            let name = r.trim_start_matches("#/$defs/");
            v = &root["$defs"][name];
            continue;
        }
        if let Some(a) = v["anyOf"].as_array() {
            if let Some(x) = a.iter().find(|x| x["type"] != "null") {
                v = x;
                continue;
            }
        }
        return v;
    }
}

/// 項目（入れ子は「.」）のスキーマ。項目そのもの（既定・説明がある）を返す
fn property<'a>(root: &'a Value, name: &str) -> Option<&'a Value> {
    let mut cur = root;
    for part in name.split('.') {
        cur = resolve(root, cur)["properties"].get(part)?;
    }
    Some(cur)
}

/// 型の名前（null を除く）
fn json_type(v: &Value) -> Option<&str> {
    match &v["type"] {
        Value::String(s) => Some(s),
        Value::Array(a) => a.iter().filter_map(Value::as_str).find(|t| *t != "null"),
        _ => None,
    }
}

/// 選べる名前（`enum` か `oneOf` の `const`）
fn enum_names(v: &Value) -> Vec<String> {
    if let Some(a) = v["enum"].as_array() {
        return a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
    }
    v["oneOf"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x["const"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// 数の制約（項目と中身のどちらに書いてあってもよい）
fn bound(prop: &Value, inner: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| prop[*k].as_f64().or_else(|| inner[*k].as_f64()))
}

/// 欄の一覧。スキーマに無い名前は panic（[`Field`] の表の書き誤り。試験 fields_from_schema で見つける）
#[allow(clippy::panic)]
fn specs(schema: &Value, fields: &[Field]) -> Vec<ArgSpec> {
    fields
        .iter()
        .map(|f| {
            let prop = property(schema, f.name)
                .unwrap_or_else(|| panic!("スキーマに無い項目: {}", f.name));
            let inner = resolve(schema, prop);
            let names = enum_names(inner);
            let items = resolve(schema, &inner["items"]);
            let ty = match (json_type(inner), f.ty) {
                (_, Some(t)) => t,
                _ if !names.is_empty() => "choice",
                (Some("boolean"), _) => "flag",
                (Some("integer"), _) if inner["minimum"].as_f64().is_some_and(|m| m >= 0.0) => {
                    "count"
                }
                (Some("integer"), _) => "int",
                (Some("number"), _) => "num",
                // 省けばしない組（Hammer など）は入切の旗
                (Some("object"), _) => "flag",
                (Some("array"), _) => match json_type(items) {
                    Some("integer") => "counts",
                    Some("number") => "nums",
                    Some("string") => "str",
                    _ => "keys",
                },
                _ => "str",
            };
            let default = match prop.get("default").or_else(|| inner.get("default")) {
                Some(Value::Null) | None if ty == "flag" => json!(false),
                Some(d) => d.clone(),
                None => Value::Null,
            };
            let excl = bound(prop, inner, &["exclusiveMinimum"]);
            ArgSpec {
                name: f.name.to_string(),
                ty: ty.to_string(),
                default,
                // 説明は描くときに訳す（GUI を動かしたまま言語を替えても新しい言語で出る）
                tip: (!f.tip.is_empty()).then_some(f.tip),
                choices: if f.choices.is_empty() {
                    names
                } else {
                    f.choices.iter().map(|c| c.to_string()).collect()
                },
                repeat: ty == "str" && json_type(inner) == Some("array"),
                required: f.required,
                label: Some(f.label),
                min: excl.or_else(|| bound(prop, inner, &["x-min", "minimum"])),
                min_excl: excl.is_some(),
                max: bound(prop, inner, &["x-max", "maximum"]),
                hint: f.hint,
                choice_labels: f.choice_labels.to_vec(),
                ..Default::default()
            }
        })
        .collect()
}

/// 名前の欄の値（空なら既定。読めなければ既定）
fn get(specs: &[ArgSpec], vals: &BTreeMap<String, String>, name: &str) -> Value {
    let Some(s) = specs.iter().find(|s| s.name == name) else {
        return Value::Null;
    };
    match vals.get(name).map(|t| s.value(t)) {
        Some(Ok(Some(v))) => v,
        _ => s.default.clone(),
    }
}

/// 入切の組が入っているか
fn on(specs: &[ArgSpec], vals: &BTreeMap<String, String>, name: &str) -> bool {
    get(specs, vals, name) == json!(true)
}

/// 名前の一覧の欄だけ（パネルの組ごとに描く側へ渡す）
fn pick<'a>(specs: &'a [ArgSpec], names: &[&str]) -> Vec<&'a ArgSpec> {
    names
        .iter()
        .filter_map(|n| specs.iter().find(|s| s.name == *n))
        .collect()
}

/// 欄の値から設定の JSON のオブジェクト（空の欄は省く＝型の既定）。`sections` は入切の組の名前
fn to_params(
    specs: &[ArgSpec],
    vals: &BTreeMap<String, String>,
    sections: &[&str],
) -> Result<Map<String, Value>, String> {
    // 切った組の項目は読まない（見えない欄の誤りで止めない）
    let off: Vec<String> = sections
        .iter()
        .filter(|s| !on(specs, vals, s))
        .map(|s| format!("{s}."))
        .collect();
    let live: BTreeMap<String, String> = vals
        .iter()
        .filter(|(k, _)| !off.iter().any(|p| k.starts_with(p)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut m = to_map(specs, &live)?;
    for s in sections {
        m.remove(*s);
        let prefix = format!("{s}.");
        if on(specs, vals, s) {
            // 項目がみな既定でも組は書く（書けばする）
            if !m.keys().any(|k| k.starts_with(&prefix)) {
                m.insert(s.to_string(), json!({}));
            }
        } else {
            m.retain(|k, _| !k.starts_with(&prefix));
        }
    }
    match nest(&m) {
        Value::Object(o) => Ok(o),
        _ => Ok(Map::new()),
    }
}

/// 設定の JSON から欄の値（一覧に無い項目と既定と同じ値は持たない。読めない値は欄に残して ⚠ を出し、走らせる前に止める）
fn from_params(specs: &[ArgSpec], p: &Value, sections: &[&str]) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (k, t) in flatten(p) {
        let Some(s) = specs.iter().find(|s| s.name == k) else {
            continue;
        };
        match s.value(&t) {
            // 欄に書く形にそろえる（状態の名前の綴りなど）
            Ok(Some(v)) if Some(&v) != s.value(&s.default_text()).ok().flatten().as_ref() => {
                out.insert(k, value_text(&v));
            }
            Ok(_) => {}
            Err(_) => {
                out.insert(k, t);
            }
        }
    }
    // JSON で書く欄のオブジェクト（上ではばらした名前になる）
    for s in specs.iter().filter(|s| s.ty == "json") {
        let at = format!("/{}", s.name.replace('.', "/"));
        if let Some(v) = p.pointer(&at).filter(|v| v.is_object()) {
            out.insert(s.name.clone(), v.to_string());
        }
    }
    for s in sections {
        if p.get(*s).is_some_and(Value::is_object) {
            out.insert(s.to_string(), "true".into());
        }
    }
    out
}

/// パネルの設定の記述: 欄の一覧・入切の組・スキーマ（`static` に置き、欄の一覧はプロセスの中で 1 度だけ作る）
pub struct Desc {
    /// 欄の id の頭（同時に出るパネルで分ける）
    id: &'static str,
    fields: &'static [Field],
    sections: &'static [&'static str],
    schema: fn() -> Value,
    specs: OnceLock<Vec<ArgSpec>>,
}

impl Desc {
    pub const fn new(
        id: &'static str,
        fields: &'static [Field],
        sections: &'static [&'static str],
        schema: fn() -> Value,
    ) -> Desc {
        Desc {
            id,
            fields,
            sections,
            schema,
            specs: OnceLock::new(),
        }
    }

    pub fn specs(&self) -> &[ArgSpec] {
        self.specs
            .get_or_init(|| specs(&(self.schema)(), self.fields))
    }

    /// 欄の id の頭（設定の種類ごとに違う）
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// 欄のうち names の分（names の順）
    pub fn pick(&self, names: &[&str]) -> Vec<&ArgSpec> {
        pick(self.specs(), names)
    }

    /// 欄の値（空なら既定）
    pub fn val(&self, vals: &BTreeMap<String, String>, name: &str) -> Value {
        get(self.specs(), vals, name)
    }

    /// 入切の組が入っているか
    pub fn on(&self, vals: &BTreeMap<String, String>, name: &str) -> bool {
        on(self.specs(), vals, name)
    }

    pub fn to_params(&self, vals: &BTreeMap<String, String>) -> Result<Map<String, Value>, String> {
        to_params(self.specs(), vals, self.sections)
    }

    pub fn vals_of(&self, p: &Value) -> BTreeMap<String, String> {
        from_params(self.specs(), p, self.sections)
    }

    /// 一緒に使えない組: 入れた組のほかを切る（`before` は描く前の値）
    pub fn exclusive(
        &self,
        before: &BTreeMap<String, String>,
        vals: &mut BTreeMap<String, String>,
        group: &[&str],
    ) {
        let turned = group
            .iter()
            .find(|g| self.on(vals, g) && !self.on(before, g));
        if let Some(t) = turned {
            for g in group.iter().filter(|g| *g != t) {
                vals.remove(*g);
            }
        }
    }
}
