//! 引数・設定の欄（名前・型・既定・説明）の値の決まり。画面に並べるのはツールキットの側。
//!
//! 欄の一覧は serve の `analysis_args`（CLI の解析の引数）か、プラグインの設定の項目（`plugins` の `params`、
//! [`lensbench_core::plugin::ParamSpec`]）と同じ形の JSON から作る。欄の値は文字列で持ち（並びの保存に入る）、
//! 空なら省く（解析・プラグインの既定）。計算のときに型に合わせて JSON の値にする（[`to_map`]）。

use std::collections::BTreeMap;

use lensbench_core::projection::Projection;
use serde_json::{json, Map, Value};

use crate::i18n::{tr, trf};

mod labels;
#[cfg(test)]
mod tests;

/// 視野・波長の行を番号で指す引数（1 つ、並び）
pub const ROW_ARGS: [&str; 6] = ["field", "wave", "wave2", "fields", "waves", "rgb_waves"];

/// 無くなった行の番号（`2?`）か。欄と保存した設定に残り、計算する前に断る
fn lost_row(t: &str) -> bool {
    let n = t.trim().trim_end_matches('?');
    n.len() < t.trim().len() && n.parse::<u64>().is_ok()
}

/// 1 つの引数・設定の項目
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArgSpec {
    pub name: String,
    /// num・count・int・flag・str・choice・nums・path・json・surface
    pub ty: String,
    pub default: Value,
    pub unit: String,
    pub doc: String,
    pub choices: Vec<String>,
    /// nums の個数の上限（2 なら 1 個で x・y 共通）
    pub len: Option<usize>,
    /// 旗を繰り返して複数渡す（値はカンマ区切り）
    pub repeat: bool,
    /// 省けない引数
    pub required: bool,
    /// 一緒に使えない引数の名前
    pub conflicts: Vec<String>,
    /// 欄の短い名前（日本語の鍵、表示は tr で）。無ければ説明の頭か名前
    pub label: Option<&'static str>,
    /// 数の下限（リング数 0 などを欄で止める）
    pub min: Option<f64>,
    /// 下限そのものは入らない（刻みなど 0 より大きい数）
    pub min_excl: bool,
    /// 数の上限
    pub max: Option<f64>,
    /// 空の欄に薄く出す字（訳の鍵。無ければ既定値か「自動」）
    pub hint: Option<&'static str>,
    /// 選択肢の表示（訳の鍵、choices と同じ順。無ければ値のまま）
    pub choice_labels: Vec<&'static str>,
    /// 説明の訳の鍵（設計系のパネル。描くときに訳す。あれば doc より先）
    pub tip: Option<&'static str>,
}

impl ArgSpec {
    /// 項目 1 つ（名前が無ければ None）
    pub fn parse(v: &Value) -> Option<ArgSpec> {
        let doc = v["doc"].as_str().unwrap_or_default();
        Some(ArgSpec {
            name: v["name"].as_str()?.to_string(),
            ty: v["type"].as_str().unwrap_or("str").to_string(),
            default: v["default"].clone(),
            unit: v["unit"].as_str().unwrap_or_default().to_string(),
            // 解析の設定の説明は英語が元。表示の言語に訳す
            doc: lensbench_core::i18n::tr_doc(doc),
            choices: v["choices"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            len: v["len"].as_u64().map(|n| n as usize),
            repeat: v["repeat"].as_bool().unwrap_or(false),
            required: v["required"].as_bool().unwrap_or(false),
            conflicts: v["conflicts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            min: v["min"].as_f64(),
            max: v["max"].as_f64(),
            label: labels::camera_label(v["name"].as_str()?),
            ..Default::default()
        })
    }

    /// 欄に出す名前: 決めた短い名前、日本語なら説明の頭（短いとき）、ほかは引数の名前
    pub fn title(&self) -> String {
        if let Some(l) = self.label {
            return tr(l).to_string();
        }
        if crate::i18n::is_ja() {
            if let Some(h) = doc_head(&self.doc) {
                return h;
            }
        }
        // 設定のオブジェクトの項目は組の中で最後の部分だけ
        self.name
            .rsplit('.')
            .next()
            .unwrap_or(&self.name)
            .to_string()
    }

    /// 単位: 項目の単位か、説明の最初の [ ] の中（「、」の前）。英語で日本語の単位は出さない
    pub fn unit_text(&self) -> String {
        let u = if !self.unit.is_empty() {
            self.unit.clone()
        } else {
            doc_unit(&self.doc).unwrap_or_default()
        };
        match u.as_str() {
            "レンズ単位" => tr("lens units").to_string(),
            _ if !u.is_ascii() && !u.contains('µ') && !crate::i18n::is_ja() => String::new(),
            _ => u,
        }
    }

    /// 欄に出す名前が、決めた短い名前でも説明の短い頭でもなく、引数の名前そのものになるか
    pub fn untitled(&self) -> bool {
        self.label.is_none() && doc_head(&self.doc).is_none()
    }

    /// 項目の一覧（JSON の並びから。読めない項目は除く）
    pub fn parse_list(v: &Value) -> Vec<ArgSpec> {
        v.as_array()
            .map(|a| a.iter().filter_map(ArgSpec::parse).collect())
            .unwrap_or_default()
    }

    /// 説明（訳の鍵があれば今の言語に訳す）
    pub fn doc_text(&self) -> &str {
        match self.tip {
            Some(k) => tr(k),
            None => &self.doc,
        }
    }

    /// 選択肢の表示（choice_labels の訳、無ければ値のまま）
    pub fn choice_text(&self, v: &str) -> String {
        self.choices
            .iter()
            .position(|c| c == v)
            .and_then(|i| self.choice_labels.get(i))
            .map_or_else(|| v.to_string(), |l| tr(l).to_string())
    }

    /// 既定値を欄に書く形で（無ければ空）
    pub fn default_text(&self) -> String {
        value_text(&self.default)
    }

    /// 空の文字の欄に薄く出す既定か書き方
    pub fn hint_text(&self) -> String {
        match (self.default_text(), self.ty.as_str()) {
            _ if self.hint.is_some() => tr(self.hint.unwrap_or_default()).to_string(),
            (d, _) if !d.is_empty() => d,
            (_, "nums") if self.required => tr("a, b, … (required)").to_string(),
            (_, "nums") => tr("Auto (a, b, …)").to_string(),
            _ if self.required => tr("required").to_string(),
            _ => tr("Auto").to_string(),
        }
    }

    /// 欄の文字列を JSON の値に（空なら None）
    pub fn value(&self, t: &str) -> Result<Option<Value>, String> {
        let t = t.trim();
        if t.is_empty() {
            return Ok(None);
        }
        let bad = || trf("{}: cannot read the value {}", &[&self.name, &t]);
        let num = |s: &str| -> Result<f64, String> {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(bad)
        };
        let v = self.value_raw(t, bad, num)?;
        if v.is_null() {
            return Ok(None);
        }
        // 並び（面の番号など）は要素ごとに
        let xs: Vec<f64> = match &v {
            Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
            x => x.as_f64().into_iter().collect(),
        };
        for x in xs {
            if let Some(m) = self.min {
                if self.min_excl && x <= m {
                    return Err(trf("{} must be greater than {}", &[&self.name, &m]));
                }
                if x < m {
                    return Err(trf("{} must be at least {}", &[&self.name, &m]));
                }
            }
            if let Some(m) = self.max.filter(|&m| x > m) {
                return Err(trf("{} must be at most {}", &[&self.name, &m]));
            }
        }
        Ok(Some(v))
    }

    fn value_raw(
        &self,
        t: &str,
        bad: impl Fn() -> String,
        num: impl Fn(&str) -> Result<f64, String>,
    ) -> Result<Value, String> {
        let rows = ROW_ARGS.contains(&self.name.as_str());
        Ok(match self.ty.as_str() {
            "flag" => match t {
                "true" => json!(true),
                "false" => json!(false),
                // プラグインの設定の旗は 0 か 1
                _ => match t.parse::<f64>() {
                    Ok(1.0) => json!(true),
                    Ok(0.0) => json!(false),
                    _ => return Err(bad()),
                },
            },
            "num" => json!(num(t)?),
            "count" if rows && lost_row(t) => json!(t),
            // 整数のまま読む（大きな乱数の種が f64 で丸まらない）
            "count" if t.parse::<u64>().is_ok() => json!(t.parse::<u64>().unwrap_or_default()),
            "count" => {
                let x = num(t)?;
                if x < 0.0 || x.fract() != 0.0 {
                    return Err(trf("{} must be a non-negative integer", &[&self.name]));
                }
                json!(x as u64)
            }
            "int" => {
                let x = num(t)?;
                if x.fract() != 0.0 {
                    return Err(trf("{} must be an integer", &[&self.name]));
                }
                json!(x as i64)
            }
            "nums" => {
                let one = |x: &str| match rows && lost_row(x) {
                    true => Ok(json!(x.trim())),
                    false => num(x).map(num_json),
                };
                let v: Vec<Value> = split(t).map(one).collect::<Result<_, _>>()?;
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                match self.len {
                    Some(n) if v.len() > n => {
                        return Err(trf("{} takes at most {} values", &[&self.name, &n]))
                    }
                    // x・y 共通（設定の JSON は 2 個が要る）
                    Some(2) if v.len() == 1 => Value::Array(vec![v[0].clone(); 2]),
                    _ => Value::Array(v),
                }
            }
            // 0 以上の整数の並び（面の番号など）
            "counts" => {
                let mut v = Vec::new();
                for x in split(t) {
                    let n = num(x)?;
                    if n < 0.0 || n.fract() != 0.0 {
                        return Err(trf("{} must be a non-negative integer", &[&self.name]));
                    }
                    v.push(json!(n as u64));
                }
                Value::Array(v)
            }
            // 名前の並び（公差の名前など、名前に空白があるのでカンマだけで区切る）
            "names" => {
                let v: Vec<Value> = t
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| json!(x))
                    .collect();
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                Value::Array(v)
            }
            // 番号か名前の並び（構成の番号か状態の名前。名前に空白があるのでカンマだけで区切る）
            "keys" => Value::Array(
                t.split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| match x.parse::<u64>() {
                        Ok(n) => json!(n),
                        Err(_) => json!(x),
                    })
                    .collect(),
            ),
            // 選択肢のいくつか（チェックボックス）。知らない名前は誤り
            "set" => {
                let mut v = Vec::new();
                for x in split(t) {
                    // 大文字小文字は問わず、選択肢の綴りに
                    let Some(c) = self.choices.iter().find(|c| c.eq_ignore_ascii_case(x)) else {
                        return Err(bad());
                    };
                    v.push(json!(c));
                }
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                Value::Array(v)
            }
            // 面: 数字だけなら番号、ほかは名前（ブロックの面 `L1:0` など）
            "surface" => match t.parse::<u64>() {
                Ok(j) => json!(j),
                Err(_) => json!(t),
            },
            // JSON の設定（センサなど）は値にして渡す（serve は文字列の JSON を読み替えない）
            "json" => serde_json::from_str(t).map_err(|_| bad())?,
            _ if self.repeat => json!(split(t).map(str::to_string).collect::<Vec<_>>()),
            _ => json!(t),
        })
    }
}

/// 説明の頭（最初の「（」「[」「。」「、」「:」の前）。短い（16 文字以下）ときだけ
fn doc_head(doc: &str) -> Option<String> {
    let end = doc
        .find(['（', '[', '。', '、', ':', '：', '('])
        .unwrap_or(doc.len());
    let h = doc[..end].trim();
    (!h.is_empty() && h.chars().count() <= 16).then(|| h.to_string())
}

/// 説明の最初の [ ] の中（「、」の前）
fn doc_unit(doc: &str) -> Option<String> {
    let a = doc.find('[')?;
    let rest = &doc[a + 1..];
    let b = rest.find(']')?;
    let u = rest[..b].split('、').next()?.trim();
    (!u.is_empty() && u.chars().count() <= 12).then(|| u.to_string())
}

/// 解析 `cmd` の引数 `name` の欄の名前（決めた短い名前が無ければ None）
pub fn analysis_label(cmd: &str, name: &str) -> Option<&'static str> {
    labels::analysis_label(cmd, name).map(tr)
}

/// 解析 `cmd` の欄の一覧。`args` は計算の側が返す引数の一覧（serve の `analysis_args`）
pub fn analysis_specs(cmd: &str, args: Vec<Value>) -> Vec<ArgSpec> {
    let mut v = ArgSpec::parse_list(&Value::Array(args));
    // 膜の境界の table_rows は系の設定の「系の表の膜を写す」が使う（膜の境界の欄には出さない）
    v.retain(|s| !(cmd == "coatings" && s.name == "table_rows"));
    for s in &mut v {
        s.label = labels::analysis_label(cmd, &s.name);
        s.choice_labels = labels::choice_labels(cmd, &s.name);
        // 射影方式の選択肢は式で見せる
        if matches!(&*s.name, "projection" | "correct_projection") {
            let l = s.choices.iter().map(|c| Projection::formula_of(c));
            s.choice_labels = l.collect::<Option<_>>().unwrap_or_default();
        }
    }
    v
}

/// 一緒に使えない旗の組（2 つ以上。並びは一覧の順）。組は 1 つの選択で見せる
pub fn exclusive_groups(specs: &[&ArgSpec]) -> Vec<Vec<usize>> {
    let flag = |i: usize| specs[i].ty == "flag";
    let clash = |i: usize, j: usize| {
        specs[i].conflicts.contains(&specs[j].name) || specs[j].conflicts.contains(&specs[i].name)
    };
    let mut seen = vec![false; specs.len()];
    let mut out = Vec::new();
    for i in 0..specs.len() {
        if seen[i] || !flag(i) {
            continue;
        }
        // どの 2 つも一緒に使えない旗だけを集める
        let mut g = vec![i];
        let rest: Vec<usize> = (i + 1..specs.len())
            .filter(|&j| !seen[j] && flag(j))
            .collect();
        for j in rest {
            if g.iter().all(|&k| clash(k, j)) {
                g.push(j);
            }
        }
        if g.len() >= 2 {
            for &k in &g {
                seen[k] = true;
            }
            out.push(g);
        }
    }
    out
}

/// 数を JSON に。整数の値は整数で（設定の JSON の整数の項目、画素の数など、が読めるように）
fn num_json(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9.0e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// カンマ・空白で区切る
pub fn split(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
}

/// JSON の値を欄の文字列に
pub fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        // 入れ子の並び（量子効率の表など）は JSON のまま（"json" の欄が読み戻せる）
        Value::Array(a) if a.iter().any(|x| x.is_array() || x.is_object()) => v.to_string(),
        Value::Array(a) => a.iter().map(value_text).collect::<Vec<_>>().join(", "),
        Value::Bool(b) => b.to_string(),
        x => x.to_string(),
    }
}

/// 欄の値を名前 → JSON の値に（空の欄は省く）
pub fn to_map(
    specs: &[ArgSpec],
    vals: &BTreeMap<String, String>,
) -> Result<Map<String, Value>, String> {
    let mut m = Map::new();
    for (k, t) in vals {
        // 一覧に無い名前（解析の種類を変えた前の欄など）は渡さない
        let Some(s) = specs.iter().find(|s| &s.name == k) else {
            continue;
        };
        if let Some(v) = s.value(t)? {
            // 既定が false の旗の false は省くのと同じ（CLI の旗は false を受けない）
            let def_true = s.default == json!(true) || s.default.as_f64() == Some(1.0);
            if v != json!(false) || s.ty != "flag" || def_true {
                m.insert(k.clone(), v);
            }
        }
    }
    Ok(m)
}

/// 「.」でつないだ名前を入れ子のオブジェクトに（`grid.pitch` → {"grid": {"pitch": …}}）。`grid` と `grid.pitch` の両方に
/// 値があれば、細かい方（`grid.pitch`）を使う
pub fn nest(m: &Map<String, Value>) -> Value {
    let mut root = Map::new();
    for (k, v) in m {
        let parts: Vec<&str> = k.split('.').collect();
        let mut cur = &mut root;
        for p in &parts[..parts.len() - 1] {
            let slot = cur.entry(p.to_string()).or_insert(Value::Null);
            if !slot.is_object() {
                *slot = json!({});
            }
            cur = slot.as_object_mut().expect("直前にオブジェクトにした");
        }
        let last = parts[parts.len() - 1];
        if !cur.get(last).is_some_and(Value::is_object) {
            cur.insert(last.to_string(), v.clone());
        }
    }
    Value::Object(root)
}

/// 入れ子のオブジェクトを「.」でつないだ名前 → 欄の文字列に（[`nest`] の逆）
pub fn flatten(v: &Value) -> BTreeMap<String, String> {
    fn walk(prefix: &str, v: &Value, out: &mut BTreeMap<String, String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let name = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(&name, x, out);
                }
            }
            Value::Null => {}
            x => {
                out.insert(prefix.to_string(), value_text(x));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk("", v, &mut out);
    out
}

/// 数の欄を d だけ動かす（d はほかの数の欄と同じ刻みで渡す。整数は丸める）。空なら既定から。
/// 動かせなければ None
pub fn step_text(t: &str, default: &Value, ty: &str, d: f64) -> Option<String> {
    let base = if t.trim().is_empty() {
        value_text(default)
    } else {
        t.trim().to_string()
    };
    let x: f64 = base.parse().ok().filter(|x: &f64| x.is_finite())?;
    match ty {
        "count" | "int" | "surface" => {
            let y = (x + d).round();
            (ty == "int" || y >= 0.0).then(|| format!("{}", y as i64))
        }
        "num" => Some(format!("{}", crate::num::nudge(x, d, false))),
        _ => None,
    }
}
