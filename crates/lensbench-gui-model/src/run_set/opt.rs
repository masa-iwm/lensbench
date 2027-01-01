//! 最適化の設定: 変数・評価関数の項・設定の欄を書いたままの字で持ち、serve の `optimize` の params と同じ JSON と行き来する
//! （そのままファイルに保存・読込できる）。項の種類とキーは `lensbench_design::merit`（CLI の `--term`）と同じ。
//! 公差の補償子と評価関数も同じ型で持つ

use lensbench_design::dls_spec::OptimizeParams;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{json, Map, Value};

mod fields;
mod keys;
mod kinds;
pub mod sheets;
pub use fields::{DESC, FIELDS, SECTIONS};
pub use keys::{keys, TERM_TYPES};
use kinds::defaults;
pub use kinds::{image_unit, image_unit_of, merit_unit, spot_scale, swap_unit, type_hint};

/// 変数を足す欄に薄く出す例。combo は文書のブロックの名前で指す表（候補の一覧と同じ書き方にする）
pub fn var_example(combo: bool) -> &'static str {
    match combo {
        true => tr("L1:0.r, L1_air.t, …"),
        false => tr("7.t, lens2.tx, …"),
    }
}

/// 変数を足す欄に打った字 text の名前（例のとおりコンマで並べれば、その全部）。要素の名前にはコンマが入ることが
/// あるので、known（今の系にある名前か）に当たる長いほうを先に取り、当たらなければコンマで分ける
pub fn typed_vars(text: &str, known: impl Fn(&str) -> bool) -> Vec<String> {
    const COMMAS: [char; 3] = [',', '、', '，'];
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let cuts = || rest.match_indices(COMMAS).map(|(i, _)| i);
        let whole = std::iter::once(rest.len()).chain(cuts().rev());
        let hit = whole.into_iter().find(|&i| known(rest[..i].trim()));
        let end = hit.or_else(|| cuts().next()).unwrap_or(rest.len());
        let name = rest[..end].trim();
        if !name.is_empty() {
            out.push(name.to_string());
        }
        rest = rest[end..].trim_start_matches(COMMAS).trim();
    }
    out
}

/// コンペンセータの表が空のときの説明（公差は、足すまで補正なしで評価する）
pub fn no_compensators() -> &'static str {
    tr("None yet: each trial is evaluated without compensation (along a motion, the gap before the image is adjusted). Add what is adjusted at assembly (e.g. the gap before the image)")
}

/// 項のキーの値の書き方
#[derive(Clone, Copy, PartialEq)]
pub enum KeyKind {
    Num,
    Int,
    /// 面: 番号か名前（`L1:0`・`image`）
    Face,
    /// 視野: 番号か「hx, hy」
    Field,
    /// 「x, y」
    Pair,
    Choice(&'static [&'static str]),
    /// 名前を選ぶか、JSON のオブジェクトを書く（係数・表の射影方式）
    ChoiceOrJson(&'static [&'static str]),
    /// true・false
    Bool,
    /// JSON の値の並び（`[` `]` を除いて、カンマで区切る。calc の引数）
    JsonList,
    /// ZPL マクロ: 番号（ZPLnn.ZPL）か名前
    Macro,
    /// 文字列（ファイルのパス）
    Text,
    /// フォルダの並び（`;` で区切る）
    Dirs,
    /// JSON のオブジェクト（プラグインの設定・入力）
    Json,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct VarRow {
    pub name: String,
    pub lo: String,
    pub hi: String,
    /// 効く構成（「1, 2」。空はすべて）
    pub configs: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TermRow {
    pub ty: String,
    /// キーの値（空は省く）
    pub vals: Vec<(String, String)>,
    pub weight: String,
    pub config: String,
}

impl TermRow {
    pub fn new(ty: &str) -> TermRow {
        let mut t = TermRow {
            ty: ty.into(),
            ..Default::default()
        };
        for (k, v) in defaults(ty) {
            t.set(k, v);
        }
        t
    }
    pub fn get(&self, k: &str) -> &str {
        self.vals
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }
    pub fn set(&mut self, k: &str, v: &str) {
        match self.vals.iter_mut().find(|(a, _)| a == k) {
            Some(x) => x.1 = v.into(),
            None => self.vals.push((k.into(), v.into())),
        }
    }
}

/// 回し方の欄
pub const RUN_FIELDS: &[&str] = &[
    "iters",
    "jac",
    "qr",
    "active_set",
    "stopped_as_vignetted",
    "gtol",
    "configs",
];

/// 欄の名前の並び
type Names = &'static [&'static str];

/// 入切のある探索と、入れたときの欄
const SEARCHES: [(Names, Names); 3] = [
    (
        &["hammer"],
        &["hammer.rounds", "hammer.seconds", "hammer.batch"],
    ),
    (
        &["best_asphere"],
        &[
            "best_asphere.surfaces",
            "best_asphere.terms",
            "best_asphere.conic",
        ],
    ),
    (
        &["glass"],
        &[
            "glass.surfaces",
            "glass.catalogs",
            "glass.candidates",
            "glass.passes",
            "glass.max_cost",
            "glass.max_cr",
            "glass.max_fr",
            "glass.max_sr",
            "glass.max_ar",
            "glass.max_pr",
            "glass.exclude_incomplete",
            "glass.status",
            "glass.exclude",
            "glass.nd_step",
            "glass.vd_step",
            "glass.dpgf_step",
        ],
    ),
];

/// 最適化の設定。serde で往復する（Web 版の別の窓との写し）。走りと結果は実行の履歴（[`lensbench_docedit::runs`]）が持つ
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OptSet {
    pub vars: Vec<VarRow>,
    pub terms: Vec<TermRow>,
    /// 設定の欄の値（[`fields::FIELDS`]。空の欄は持たない＝設定の型の既定）
    pub set: std::collections::BTreeMap<String, String>,
    /// ガラスの置き換えを反映するとき、状態だけに書くか
    pub glass_states_only: bool,
    pub new_var: String,
    pub new_term: String,
    /// 並べる状態を書き換えている間の、変数・項の番号の元
    #[serde(skip)]
    pub ranks: super::ranks::Ranks,
}

impl OptSet {
    /// 値 names を変数の表に足す（空の行があればそこに）。今の系 sys での住所の名前でも、もうある物は足さない
    pub fn add_vars(&mut self, sys: &super::names::Sys, names: &[String]) {
        for n in names {
            let block = super::var_names::to_block(sys, n);
            let same = |v: &VarRow| v.name.trim() == n || block.as_deref() == Some(v.name.trim());
            if self.vars.iter().any(same) {
                continue;
            }
            match self.vars.iter_mut().find(|v| v.name.trim().is_empty()) {
                Some(v) => v.name = n.clone(),
                None => self.vars.push(VarRow {
                    name: n.clone(),
                    ..Default::default()
                }),
            }
        }
    }

    /// 足す前の名前を書く欄（設定そのものではない）を from の値にする
    pub fn keep_drafts(&mut self, from: &OptSet) {
        self.new_var.clone_from(&from.new_var);
        self.new_term.clone_from(&from.new_term);
    }

    /// 大域の探索・Hammer・非球面の探索・ガラスの置き換えの欄: (中の欄か, 欄の名前)。中の欄は、入れた組の分だけ
    pub fn search_fields(&self) -> Vec<(bool, Names)> {
        let mut v: Vec<(bool, Names)> = vec![(false, &["starts"])];
        if self.starts() >= 2 || self.on("hammer") {
            v.push((false, &["seed", "keep", "spread"]));
        }
        for (name, rest) in SEARCHES {
            v.push((false, name));
            v.extend(self.on(name[0]).then_some((true, rest)));
        }
        v
    }

    /// 変数があるか（無ければ回せない）
    pub fn has_vars(&self) -> bool {
        self.vars.iter().any(|v| !v.name.trim().is_empty())
    }

    pub fn new() -> OptSet {
        OptSet {
            new_term: "paraxial".into(),
            ..Default::default()
        }
    }

    /// 設定の欄の値（空なら設定の型の既定）
    pub fn val(&self, name: &str) -> Value {
        DESC.val(&self.set, name)
    }

    /// 状態の欄の字（名前の並びか `all`）
    pub fn states(&self) -> &str {
        self.set.get("configs").map_or("", String::as_str)
    }

    /// 入切の組（Hammer・非球面の探索・ガラスの置き換え）が入っているか
    pub fn on(&self, name: &str) -> bool {
        DESC.on(&self.set, name)
    }

    /// 既定の評価関数の名前（spot・wavefront・none）
    pub fn merit(&self) -> String {
        self.val("merit").as_str().unwrap_or("spot").to_string()
    }

    /// 既定の評価関数を足すか（足さなければ項だけ）
    pub fn has_merit(&self) -> bool {
        self.merit() != "none"
    }

    /// 大域の探索の始点の数
    pub fn starts(&self) -> u64 {
        self.val("starts").as_u64().unwrap_or(0)
    }

    /// 既定の評価関数の欄
    pub fn merit_fields(&self) -> Vec<&'static str> {
        match self.merit().as_str() {
            "none" => vec!["merit"],
            _ => vec!["merit", "rings", "reference"],
        }
    }

    /// serve の optimize の params（保存するファイルと同じ）
    pub fn params(&self) -> Result<Value, String> {
        let num = |s: &str, what: &str| -> Result<Option<f64>, String> {
            let t = s.trim();
            if t.is_empty() {
                return Ok(None);
            }
            t.parse::<f64>()
                .map(Some)
                .map_err(|_| trf("Value of {} is not a number: {}", &[&what, &t]))
        };
        let mut vars = Vec::new();
        for v in &self.vars {
            let name = v.name.trim();
            if name.is_empty() {
                continue;
            }
            let mut o = Map::new();
            o.insert("name".into(), json!(name));
            if let Some(x) = num(&v.lo, name)? {
                o.insert("lo".into(), json!(x));
            }
            if let Some(x) = num(&v.hi, name)? {
                o.insert("hi".into(), json!(x));
            }
            let cs = row_list(&v.configs).map_err(|e| format!("{name}: {e}"))?;
            if !cs.is_empty() {
                o.insert("configs".into(), json!(cs));
            }
            vars.push(Value::Object(o));
        }
        let mut terms = Vec::new();
        for (i, t) in self.terms.iter().enumerate() {
            terms.push(term_json(t).map_err(|e| trf("Term {}: {}", &[&(i + 1), &e]))?);
        }
        let mut p = Value::Object(DESC.to_params(&self.set)?);
        if self.on("glass") && p["glass"]["surfaces"].as_array().is_none_or(Vec::is_empty) {
            return Err(tr("List the surfaces for glass substitution (e.g. 1, 3, 6)").to_string());
        }
        p["vars"] = json!(vars);
        p["terms"] = json!(terms);
        Ok(p)
    }

    /// 保存したファイル（params と同じ形）から
    pub fn set_params(&mut self, p: &Value) -> Result<(), String> {
        let mut n = OptSet::new();
        n.set = DESC.vals_of(p);
        // null の評価関数はなし
        if p.get("merit").is_some_and(Value::is_null) {
            n.set.insert("merit".into(), "none".into());
        }
        let vars = match &p["vars"] {
            Value::Null => &[],
            Value::Array(a) => a.as_slice(),
            one => std::slice::from_ref(one),
        };
        for v in vars {
            let known = |k: &str| ["name", "lo", "hi", "configs"].contains(&k);
            if let Some(k) = (v.as_object()).and_then(|o| o.keys().find(|k| !known(k))) {
                return Err(trf("Unknown key in a variable: {}", &[&k]));
            }
            n.vars.push(match v {
                Value::String(s) => VarRow {
                    name: s.clone(),
                    ..Default::default()
                },
                _ => VarRow {
                    name: v["name"].as_str().unwrap_or_default().into(),
                    lo: v.get("lo").map(text_of).unwrap_or_default(),
                    hi: v.get("hi").map(text_of).unwrap_or_default(),
                    configs: v["configs"]
                        .as_array()
                        .map(|a| a.iter().map(text_of).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default(),
                },
            });
        }
        n.terms = term_rows(&p["terms"])?;
        super::unread::nothing_dropped::<OptimizeParams>(p, n.params())?;
        n.new_var = std::mem::take(&mut self.new_var);
        *self = n;
        Ok(())
    }
}

/// 項の JSON の並びから欄の行へ
pub fn term_rows(v: &Value) -> Result<Vec<TermRow>, String> {
    let mut out = Vec::new();
    {
        for (i, t) in v.as_array().into_iter().flatten().enumerate() {
            let o = t
                .as_object()
                .ok_or_else(|| trf("Term {} is not an object", &[&(i + 1)]))?;
            let ty = o.get("type").and_then(Value::as_str).unwrap_or_default();
            if !TERM_TYPES.contains(&ty) {
                return Err(trf("Term {} has type {}", &[&(i + 1), &ty]));
            }
            let mut r = TermRow {
                ty: ty.into(),
                ..Default::default()
            };
            for (k, v) in o {
                match k.as_str() {
                    "type" => {}
                    "weight" => r.weight = text_of(v),
                    "config" => r.config = text_of(v),
                    // フォルダの並びは ; で区切る（パスに , がありうる）
                    "macro_dirs" => r.vals.push((
                        k.clone(),
                        v.as_array()
                            .map(|a| a.iter().map(text_of).collect::<Vec<_>>().join("; "))
                            .unwrap_or_else(|| text_of(v)),
                    )),
                    // 欄の無い鍵は、保存で読んだ形に戻る文字に（数に見える文字列は引用符つき）
                    _ if !keys(ty).iter().any(|(a, _)| a == k) => {
                        r.vals.push((k.clone(), loose_text(v)))
                    }
                    _ => r.vals.push((k.clone(), text_of(v))),
                }
            }
            out.push(r);
        }
    }
    Ok(out)
}

/// 欄の行から項の JSON の並びへ
pub fn terms_json(terms: &[TermRow]) -> Result<Vec<Value>, String> {
    terms
        .iter()
        .enumerate()
        .map(|(i, t)| term_json(t).map_err(|e| trf("Term {}: {}", &[&(i + 1), &e])))
        .collect()
}

/// JSON の値を欄の文字列に
pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(x) => x.to_string(),
        Value::Array(a) => a.iter().map(text_of).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

/// 行の番号の字 s（無くなった行の印の付いた番号は、保存で消えないよう字のまま。回すときは断る）
fn row_no(s: &str) -> Option<Value> {
    let t = s.trim_end_matches(super::follow::GONE);
    let n = t.parse::<u64>().ok()?;
    Some(if t == s { json!(n) } else { json!(s) })
}

/// 状態の番号の並び
fn row_list(s: &str) -> Result<Vec<Value>, String> {
    let one = |x: &str| row_no(x).ok_or_else(|| trf("State number {} is not an integer", &[&x]));
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(one)
        .collect()
}

fn int_list(s: &str) -> Result<Vec<u64>, String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            x.parse::<u64>()
                .map_err(|_| trf("State number {} is not an integer", &[&x]))
        })
        .collect()
}

/// 面の字（番号か名前）の JSON
fn face_value(t: &str) -> Value {
    t.parse::<u64>().map_or_else(|_| json!(t), |j| json!(j))
}

fn pair(t: &str) -> Option<Value> {
    let v: Vec<f64> = t
        .split(',')
        .map(|x| x.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    (v.len() == 2).then(|| json!(v))
}

/// 欄の無い鍵の文字列を JSON の値に（[`loose_text`] の逆）。引用符で囲んだ文字は文字列
fn loose(v: &str) -> Value {
    if let Ok(x) = serde_json::from_str::<Value>(v) {
        return x;
    }
    match serde_json::from_str::<Value>(&format!("[{v}]")) {
        Ok(x) if x.as_array().is_some_and(|a| a.len() > 1) => x,
        _ => json!(v),
    }
}

/// 欄の無い鍵の JSON の値を欄の文字に（[`loose`] で同じ値に戻る）。数・true などに見える文字列は引用符で囲む
fn loose_text(v: &Value) -> String {
    match v {
        Value::String(s) if loose(s) != *v => Value::String(s.clone()).to_string(),
        _ => text_of(v),
    }
}

/// 項の行を JSON に（`lensbench_design::merit` の形）
pub fn term_json(t: &TermRow) -> Result<Value, String> {
    let mut o = Map::new();
    o.insert("type".into(), json!(t.ty));
    let ks = keys(&t.ty);
    for (k, v) in &t.vals {
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        let bad = || trf("Value of {}: {}", &[k, &v]);
        // 欄の無い鍵は、読んだときの JSON の形に戻す（数・true/false・並び・オブジェクト、ほかは文字列）
        let Some(kind) = ks.iter().find(|(a, _)| a == k).map(|x| x.1) else {
            o.insert(k.clone(), loose(v));
            continue;
        };
        let x = match kind {
            KeyKind::Num => json!(v.parse::<f64>().map_err(|_| bad())?),
            KeyKind::Int => row_no(v).ok_or_else(bad)?,
            KeyKind::Field => row_no(v).or_else(|| pair(v)).ok_or_else(bad)?,
            KeyKind::Face => face_value(v),
            KeyKind::Pair => pair(v).ok_or_else(bad)?,
            KeyKind::Choice(_) | KeyKind::Text => json!(v),
            KeyKind::ChoiceOrJson(_) if v.starts_with('{') => {
                serde_json::from_str::<Value>(v).map_err(|_| bad())?
            }
            KeyKind::ChoiceOrJson(_) => json!(v),
            KeyKind::Bool => json!(v == "true"),
            KeyKind::JsonList => {
                serde_json::from_str::<Value>(&format!("[{v}]")).map_err(|_| bad())?
            }
            KeyKind::Json => {
                let x: Value = serde_json::from_str(v).map_err(|_| bad())?;
                if !x.is_object() {
                    return Err(bad());
                }
                x
            }
            KeyKind::Macro => match v.parse::<u64>() {
                Ok(i) => json!(i),
                Err(_) => json!(v),
            },
            KeyKind::Dirs => json!(v
                .split(';')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()),
        };
        o.insert(k.clone(), x);
    }
    if !t.weight.trim().is_empty() {
        let w = t.weight.trim();
        o.insert(
            "weight".into(),
            json!(w
                .parse::<f64>()
                .map_err(|_| trf("Weight {} is not a number", &[&w]))?),
        );
    }
    if !t.config.trim().is_empty() {
        let c = t.config.trim();
        o.insert(
            "config".into(),
            row_no(c).ok_or_else(|| trf("State number {} is not an integer", &[&c]))?,
        );
    }
    Ok(Value::Object(o))
}

/// 組合せに当てる面の値: "7.t" → (7, "t", 値)。曲率 c は曲率半径 r に、厚さは面の表 rows の行の厚さ（変数の値の後ろの間隔に、
/// 傾けた範囲の戻りの分を足す）に。当てられない変数は Err（名前）
pub fn combo_edit(
    rows: &[crate::lens_data::Row],
    name: &str,
    x: f64,
) -> Result<(usize, &'static str, Value), String> {
    let bad = || name.to_string();
    let (s, k) = name.rsplit_once('.').ok_or_else(bad)?;
    let j: usize = s.trim().parse().map_err(|_| bad())?;
    match k.trim().to_ascii_lowercase().as_str() {
        "t" => Ok((j, "t", json!(x + rows.get(j).map_or(0.0, |r| r.t_return)))),
        "r" => Ok((j, "r", json!(x))),
        // 曲率 0 は平面（半径 0 の約束）
        "c" => Ok((j, "r", json!(if x == 0.0 { 0.0 } else { 1.0 / x }))),
        "k" => Ok((j, "k", json!(x))),
        _ => Err(bad()),
    }
}

/// 値 (系の面の番号の名前, 値) を、面の値として書くもの（[`combo_edit`]）と、計算の口に要素の面の上書きにさせるものに分ける。
/// 面の値にならない値（非球面係数・偏心など）が混ざれば、要素の値はどれも計算の口に任せる。物体面・像面の値は要素のものでなく、
/// 計算の口では書けないので、いつも面の値として書く
#[allow(clippy::type_complexity)]
pub fn combo_edits(
    rows: &[crate::lens_data::Row],
    vals: &[(String, f64)],
) -> (Vec<(usize, &'static str, Value)>, Vec<(String, f64)>) {
    let all = vals.iter().all(|(n, x)| combo_edit(rows, n, *x).is_ok());
    let (mut edits, mut rest) = (Vec::new(), Vec::new());
    for (n, x) in vals {
        match combo_edit(rows, n, *x) {
            Ok(e) if all || e.0 == 0 || e.0 + 1 == rows.len() => edits.push(e),
            _ => rest.push((n.clone(), *x)),
        }
    }
    (edits, rest)
}

/// 足す変数の名前の並びを短く（4 つまでは全部、多ければ最初と最後と数）
pub fn short_names(names: &[String]) -> String {
    match names {
        [first, .., last] if names.len() > 4 => format!("{first} … {last} ({})", names.len()),
        _ => names.join(", "),
    }
}

/// 右クリックで変数にする項目の文
pub fn make_vars(names: &[String]) -> String {
    let list = short_names(names);
    match names.len() {
        1 => trf("Make an optimization variable ({})", &[&list]),
        _ => trf("Make optimization variables ({})", &[&list]),
    }
}

/// 変数にした後の知らせ
pub fn made_vars(names: &[String]) -> String {
    let list = short_names(names);
    trf("Added {} to the optimization variables", &[&list])
}
