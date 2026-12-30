//! モンテカルロ公差の設定: 欄の値・レンズや群ごとの上書き・個別の公差・補償子と評価関数と、serve の `tolerance` の JSON
//! との行き来

pub mod catalog;
mod fields;
mod listed;
pub mod sheets;
pub mod surfaces;

use serde_json::{json, Map, Value};

use super::opt::{text_of, OptSet};
use lensbench_design::tol_spec::TolSpec;
use lensbench_gui_base::i18n::{n_, tr};

pub use fields::{DESC, FIELDS};
pub use listed::{lenses, GroupSheet, LensRow, LensSheet};

/// 公差の組の選択肢（"" は既定 = 全体の組）
pub const PRESETS: [(&str, &str); 5] = [
    ("commercial", n_("Commercial")),
    ("precision", n_("Precision")),
    ("high", n_("High")),
    ("none", n_("Off")),
    ("", n_("Default")),
];

pub const DISTS: [(&str, &str); 3] = [
    ("normal", n_("Normal (±2σ)")),
    ("uniform", n_("Uniform")),
    ("end", n_("End (± limits)")),
];

fn preset_label(k: &str) -> &'static str {
    PRESETS.iter().find(|x| x.0 == k).map_or("?", |x| tr(x.1))
}

fn dist_label(k: &str) -> &'static str {
    DISTS.iter().find(|x| x.0 == k).map_or("?", |x| tr(x.1))
}

/// 群・ブロックの公差（空は作らない）
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GroupRow {
    pub name: String,
    pub decenter: String,
    pub tilt: String,
    pub shift: String,
}

/// 個別の公差
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TolRow {
    /// パラメータ（カンマ区切りで複数: 同じずれを与える）
    pub param: String,
    /// 1 つでも params（並び）で書く
    pub multi: bool,
    pub pm: String,
    /// ± の代わりの範囲
    pub lo: String,
    pub hi: String,
    /// "" は既定の分布
    pub dist: String,
    pub relative: bool,
    /// パラメータごとにずれに掛ける数（カンマ区切り）
    pub scale: String,
    /// 結果での名前（空はパラメータの名前）
    pub label: String,
    /// 面の不規則性の形（Zernike の項）。欄は無く、読んだまま残す
    pub zernike: Option<Value>,
}

/// 公差の設定（Web 版の別の窓との写しは serde で）
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TolSet {
    /// 設定の欄の値（[`FIELDS`]。空の欄は持たない＝設定の型の既定）
    pub set: std::collections::BTreeMap<String, String>,
    /// メーカーごとのカタログの玉の公差（catalog_tols）
    pub catalog_tols: Vec<catalog::VendorTol>,
    pub lenses: Vec<LensRow>,
    pub groups: Vec<GroupRow>,
    pub tols: Vec<TolRow>,
    /// 補償子（vars）・評価関数の項（terms）・構成（configs）。ほかの欄は使わない（既定の評価関数は最適化と既定が違うので、
    /// 公差の欄 `set` で持つ）
    pub opt: OptSet,
    /// 設定の JSON にあってパネルに欄のない項目（読んだまま保存・実行に使う）
    pub extra: Map<String, Value>,
}

impl Default for TolSet {
    fn default() -> TolSet {
        TolSet {
            set: Default::default(),
            catalog_tols: Vec::new(),
            lenses: Vec::new(),
            groups: Vec::new(),
            tols: Vec::new(),
            opt: OptSet::new(),
            extra: Map::new(),
        }
    }
}

impl TolSet {
    /// serve の tolerance の params（保存するファイルと同じ。configs も入る）
    pub fn spec(&self) -> Result<Value, String> {
        let op = self.opt.params()?;
        let mut m = self.extra.clone();
        let set = DESC.to_params(&self.set)?;
        if let Some(i) = set.get("inverse") {
            if i.get("limit").is_some() == i.get("increment").is_some() {
                return Err(tr("Inverse sensitivity: give either a limit or an increment").into());
            }
        }
        m.extend(set);
        // 空なら extra の分（欄で表せない読んだ値）があればそれを使う
        if let Some(v) = catalog::to_json(&self.catalog_tols)? {
            m.insert("catalog_tols".into(), v);
        }
        // 欄のない上書き（読んだファイルの項目ごとの上書き）に欄の分を足す
        let mut lenses = self
            .extra
            .get("lenses")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for l in &self.lenses {
            let n = l.name.trim();
            if let Some(v) = l.to_json()?.filter(|_| !n.is_empty()) {
                lenses.insert(n.into(), v);
            }
        }
        if !lenses.is_empty() {
            m.insert("lenses".into(), Value::Object(lenses));
        }
        let mut groups = Map::new();
        for g in &self.groups {
            let n = g.name.trim();
            if n.is_empty() {
                continue;
            }
            let mut o = Map::new();
            for (k, v) in [
                ("decenter", &g.decenter),
                ("tilt", &g.tilt),
                ("shift", &g.shift),
            ] {
                if let Some(x) = lensbench_gui_base::num::parse_num(v, &format!("{n} {k}"))? {
                    o.insert(k.into(), json!(x));
                }
            }
            if !o.is_empty() {
                groups.insert(n.into(), Value::Object(o));
            }
        }
        if !groups.is_empty() {
            m.insert("groups".into(), Value::Object(groups));
        }
        let mut tols = self
            .extra
            .get("tols")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for t in &self.tols {
            tols.extend(t.to_json()?);
        }
        if !tols.is_empty() {
            m.insert("tols".into(), json!(tols));
            // 表に出している既定の組は、個別の公差を足しても変わらない（組を省いて tols を書くと、組なしになる）
            m.entry("preset").or_insert(json!("commercial"));
        }
        // 最適化のパネルの欄から
        let comps: Vec<Value> = op["vars"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                let mut o = json!({ "param": v["name"] });
                for k in ["lo", "hi"] {
                    if let Some(x) = v.get(k) {
                        o[k] = x.clone();
                    }
                }
                o
            })
            .collect();
        if !comps.is_empty() {
            m.insert("compensators".into(), json!(comps));
        }
        // 動きに沿って評価するときは、状態でなく位置を並べる
        for k in ["terms", "configs"] {
            if let Some(v) = op
                .get(k)
                .filter(|v| !v.is_null() && !(k == "configs" && self.along()))
            {
                m.insert(k.into(), v.clone());
            }
        }
        Ok(Value::Object(m))
    }

    /// 保存したファイル（spec と同じ形）から
    pub fn set_spec(&mut self, v: &Value) -> Result<(), String> {
        let m = v.as_object().ok_or(tr("Settings are not an object"))?;
        let mut n = TolSet {
            set: DESC.vals_of(v),
            ..Default::default()
        };
        // 最適化のパネルの欄（vars・terms・configs）
        let mut op = json!({});
        let vars: Vec<Value> = match m.get("compensators") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(x) => vec![x.clone()],
        }
        .into_iter()
        .map(|c| match c {
            Value::String(s) => match s.split_once('=') {
                Some((a, r)) => {
                    let (lo, hi) = r.split_once(':').unwrap_or((r, ""));
                    let f = |x: &str| {
                        x.trim()
                            .parse::<f64>()
                            .ok()
                            .map_or(Value::Null, |x| json!(x))
                    };
                    json!({ "name": a.trim(), "lo": f(lo), "hi": f(hi) })
                }
                None => json!(s),
            },
            Value::Object(o) => {
                let mut x = json!({ "name": o.get("param").cloned().unwrap_or(Value::Null) });
                for k in ["lo", "hi"] {
                    if let Some(y) = o.get(k) {
                        x[k] = y.clone();
                    }
                }
                x
            }
            x => x,
        })
        .collect();
        op["vars"] = json!(vars);
        for k in ["terms", "configs"] {
            if let Some(x) = m.get(k) {
                op[k] = x.clone();
            }
        }
        n.opt.set_params(&op)?;
        for (k, x) in m {
            match k.as_str() {
                // 欄で表せない書き方（範囲の式など）はそのまま残す
                "catalog_tols" => match catalog::from_json(x) {
                    Ok(v) => n.catalog_tols = v,
                    Err(_) => {
                        n.extra.insert(k.clone(), x.clone());
                    }
                },
                "lenses" => {
                    for (name, p) in x.as_object().into_iter().flatten() {
                        match LensRow::from_json(name, p) {
                            // 全部のレンズの組は、設定の組（preset）と同じ
                            Some(mut r) if name == lensbench_design::tolerance::ALL => {
                                if !r.preset.is_empty() {
                                    n.set.insert("preset".into(), std::mem::take(&mut r.preset));
                                }
                                n.lenses.push(r);
                            }
                            Some(r) => n.lenses.push(r),
                            // 欄で書けない形はそのまま残す
                            None => {
                                if let Some(o) = n
                                    .extra
                                    .entry("lenses")
                                    .or_insert_with(|| json!({}))
                                    .as_object_mut()
                                {
                                    o.insert(name.clone(), p.clone());
                                }
                            }
                        }
                    }
                }
                "groups" => {
                    for (name, g) in x.as_object().into_iter().flatten() {
                        let f = |k: &str| g.get(k).map(text_of).unwrap_or_default();
                        n.groups.push(GroupRow {
                            name: name.clone(),
                            decenter: f("decenter"),
                            tilt: f("tilt"),
                            shift: f("shift"),
                        });
                    }
                }
                "tols" => {
                    for t in x.as_array().into_iter().flatten() {
                        // 欄で表せない書き方はそのまま残す
                        match TolRow::from_json(t) {
                            Some(r) => n.tols.push(r),
                            _ => {
                                if let Some(a) = n
                                    .extra
                                    .entry("tols")
                                    .or_insert_with(|| json!([]))
                                    .as_array_mut()
                                {
                                    a.push(t.clone());
                                }
                            }
                        }
                    }
                }
                // 動きに沿った評価で補償子を空に書くと、合わせない（省くと像面の前の間隔で合わせる）。表では区別できない
                "compensators" if n.along() && x.as_array().is_some_and(Vec::is_empty) => {
                    n.extra.insert(k.clone(), x.clone());
                }
                // $schema はエディタの検査用（保存するときに付け直す）
                "compensators" | "terms" | "configs" | "$schema" => {}
                // 設定の欄（上の vals_of で読んだ）
                k if DESC
                    .specs()
                    .iter()
                    .any(|s| s.name.split('.').next() == Some(k)) => {}
                _ => {
                    n.extra.insert(k.clone(), x.clone());
                }
            }
        }
        // 個別の公差だけの設定（玉の既定の公差なし）は、組なしと書いた形で表に出す
        if let Ok(t) = lensbench_design::dls_spec::read::<TolSpec>(v) {
            if t.preset.is_none() && t.lens_set() == "none" {
                n.set.entry("preset".into()).or_insert("none".into());
            }
            if t.catalog.is_none() && !t.catalog_lenses() {
                n.set.insert("catalog".into(), "false".into());
            }
        }
        super::unread::nothing_dropped::<TolSpec>(v, n.spec())?;
        // 欄に出ていない lenses・tols の項目は extra に残し、spec で欄の分と合わせて送る
        *self = n;
        Ok(())
    }
}
