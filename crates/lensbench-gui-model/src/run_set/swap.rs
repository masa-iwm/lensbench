//! 差し替え探索の設定: 差し替える所・組ごとに最適化する間隔・出発点・設定の欄を書いたままの字で持ち、
//! `lensbench swap --spec` と同じ JSON（[`SwapSet::spec`]）と行き来する。結果の行を文書に入れる操作（[`insert_row_ops`]）も

use lensbench_design::swap::SwapSpec;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{json, Value};
use std::collections::BTreeMap;

use super::opt::{term_rows, terms_json, text_of, TermRow};

pub mod doc;
pub mod edit;
mod fields;
mod insert;
pub mod sheets;
mod slots;
pub use fields::{DESC, FIELDS, METHODS, RUN_FIELDS, SECTION_FIELDS};
pub use insert::insert_row_ops;
use slots::parts_json;
pub use slots::{slot_rows, slots_json, SlotRow};

/// 1 つの出発点（変数の名前 → 初期値。書かない変数はプロジェクトの値）
pub type Start = BTreeMap<String, f64>;

/// 組ごとに最適化する変数の行
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct VarRow {
    pub name: String,
    pub lo: String,
    pub hi: String,
}

/// 設定は serde で往復する（Web 版の別の窓との写し）。走り・結果・入れた組は写さない
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SwapSet {
    pub slots: Vec<SlotRow>,
    pub vars: Vec<VarRow>,
    /// 設定の欄の値（[`fields::FIELDS`]。空の欄は持たない＝設定の型の既定）
    pub set: std::collections::BTreeMap<String, String>,
    /// 評価関数に足す項（optimize と同じ）
    pub terms: Vec<TermRow>,
    pub new_term: String,
    /// 出発点（変数の名前 → 初期値。書かない変数はプロジェクトの値）
    pub starts: Vec<Start>,
    /// 同時に評価する状態（空は今の状態だけ）と、状態ごとに解く変数
    pub states: Vec<String>,
    pub state_vars: Vec<VarRow>,
    pub new_state_var: String,
    /// 表に出す組の数
    pub top: usize,
    pub new_var: String,
    /// 状態を選び直している間の、項の番号の元
    #[serde(skip)]
    pub ranks: super::ranks::Ranks,
}

impl Default for SwapSet {
    fn default() -> SwapSet {
        SwapSet {
            slots: Vec::new(),
            vars: Vec::new(),
            set: Default::default(),
            terms: Vec::new(),
            new_term: "paraxial".into(),
            starts: Vec::new(),
            states: Vec::new(),
            state_vars: Vec::new(),
            new_state_var: String::new(),
            top: 50,
            new_var: String::new(),
            ranks: Default::default(),
        }
    }
}

impl SwapSet {
    /// 足す前の名前を書く欄（設定そのものではない）を from の値にする
    pub fn keep_drafts(&mut self, from: &SwapSet) {
        self.new_var.clone_from(&from.new_var);
        self.new_term.clone_from(&from.new_term);
        self.new_state_var.clone_from(&from.new_state_var);
    }
}

/// 数の欄の文字列（整数の値は小数点なし）
fn num_text(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 && x.abs() < 1e15 => format!("{}", x as i64),
        Some(x) => x.to_string(),
        None => text_of(v),
    }
}

impl SwapSet {
    /// 差し替える所があるか（無ければ回せない）
    pub fn has_slots(&self) -> bool {
        self.slots.iter().any(|s| !s.block.trim().is_empty())
    }

    /// `lensbench swap --spec` の JSON（保存するファイルと同じ）
    pub fn spec(&self) -> Result<Value, String> {
        let slots = slots_json(&self.slots)?;
        let mut p = Value::Object(DESC.to_params(&self.set)?);
        p["slots"] = json!(slots);
        p["vars"] = json!(vars_json(&self.vars)?);
        let terms = terms_json(&self.terms)?;
        if !terms.is_empty() {
            p["terms"] = json!(terms);
        }
        if !self.starts.is_empty() {
            p["starts"] = json!(self.starts);
        }
        if !self.states.is_empty() {
            p["states"] = json!(self.states);
            let sv = vars_json(&self.state_vars)?;
            if !sv.is_empty() {
                p["state_vars"] = json!(sv);
            }
        }
        Ok(p)
    }

    /// 保存したファイル（spec と同じ形）から
    pub fn set_spec(&mut self, p: &Value) -> Result<(), String> {
        let o = p
            .as_object()
            .ok_or_else(|| tr("Lens swap settings are not an object").to_string())?;
        let mut n = SwapSet {
            top: self.top,
            set: DESC.vals_of(p),
            ..Default::default()
        };
        for (k, v) in o {
            match k.as_str() {
                // エディタの検査用（保存するときに付け直す）
                "$schema" => {}
                "slots" => n.slots = slot_rows(v),
                "vars" => n.vars = var_rows(v),
                "terms" => n.terms = term_rows(v)?,
                "starts" => {
                    n.starts = serde_json::from_value(v.clone())
                        .map_err(|e| trf("Starting points: {}", &[&e]))?
                }
                "states" => {
                    n.states = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                }
                "state_vars" => n.state_vars = var_rows(v),
                // 設定の欄（上の vals_of で読んだ）
                k if DESC.specs().iter().any(|s| s.name == k) => {}
                // GUI では今の系の状態を使う
                "state" => {}
                k => return Err(trf("Unknown key in lens swap settings: {}", &[&k])),
            }
        }
        // 差し替える所がまだ無い設定も読む
        let mut whole = p.clone();
        if whole.get("slots").is_none() {
            whole["slots"] = json!([]);
        }
        super::unread::nothing_dropped::<SwapSpec>(&whole, n.spec())?;
        *self = n;
        Ok(())
    }
}

/// 変数の行を spec の形（「名前」か「名前=下限:上限」）に。名前の空の行は飛ばす
fn vars_json(rows: &[VarRow]) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for v in rows {
        let n = v.name.trim();
        if n.is_empty() {
            continue;
        }
        let lo = lensbench_gui_base::num::parse_num(&v.lo, n)?;
        let hi = lensbench_gui_base::num::parse_num(&v.hi, n)?;
        out.push(json!(if lo.is_none() && hi.is_none() {
            n.to_string()
        } else {
            let s = |x: Option<f64>| x.map(|x| x.to_string()).unwrap_or_default();
            format!("{n}={}:{}", s(lo), s(hi))
        }));
    }
    Ok(out)
}

/// spec の変数の並び（「名前=下限:上限」の文字か、オブジェクトの形 {name, min, max}）を行に
fn var_rows(v: &Value) -> Vec<VarRow> {
    let mut out = Vec::new();
    for x in v.as_array().into_iter().flatten() {
        if x.is_object() {
            out.push(VarRow {
                name: x["name"].as_str().unwrap_or_default().trim().into(),
                lo: num_text(&x["min"]),
                hi: num_text(&x["max"]),
            });
            continue;
        }
        let s = x.as_str().unwrap_or_default();
        let (name, r) = s.split_once('=').unwrap_or((s, ""));
        let (lo, hi) = r.split_once(':').unwrap_or(("", ""));
        out.push(VarRow {
            name: name.trim().into(),
            lo: lo.trim().into(),
            hi: hi.trim().into(),
        });
    }
    out
}
