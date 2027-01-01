//! 設計の設定（プロジェクトの `design`）

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 設計の設定（[`crate::Project::design`]）。中身の形はそれぞれの設定（CLI の `optimize`・`tolerance`・`swap`、GUI のズームの
/// パネル、系のまとめの並び）と同じで、使うときに読む
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Design {
    /// 最適化の変数と評価関数（[最適化](optimize.md) の設定）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimize: Option<Value>,
    /// 公差の設定（`tolerance.schema.json`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Value>,
    /// 差し替え探索の設定（`swap.schema.json`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<Value>,
    /// ズームの軌跡の設定
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<Value>,
    /// フォーカスカーブの設定
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_curve: Option<Value>,
    /// 熱の構成の設定（`temps`: 足す構成の温度 [°C]、`pressures`: 足す構成の気圧 [atm]、省くと今の気圧、`housing_tce`: 鏡筒の線膨張係数 [1e-6/°C]、省くと伸びない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<Value>,
    /// 実行のパネルで回す解析の設定（解析の名前 `nsc`・`pst`・`ghost` → `--params-file` と同じ形の引数）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyses: Option<Value>,
    /// 系のまとめ（レポート・Excel のブック）の並び（[`crate::report_layout::ReportLayout`]）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
}

impl Design {
    pub fn is_empty(&self) -> bool {
        *self == Design::default()
    }

    /// .zmx に書かない設定の注意（[`zmx_notes`]）
    pub fn zmx_notes(&self) -> Vec<&'static str> {
        zmx_notes(self.optimize.is_some(), self.tolerance.is_some())
    }
}

/// .zmx に書くと残らない設計の設定の注意（最適化の変数・評価関数と、公差の設定があるとき）
pub fn zmx_notes(optimize: bool, tolerance: bool) -> Vec<&'static str> {
    let all = [
        (optimize, "the optimization variables and merit function were not written to the .zmx (save the project to keep them)"),
        (tolerance, "the tolerance settings were not written to the .zmx (save the project to keep them)"),
    ];
    all.into_iter().filter(|a| a.0).map(|a| a.1).collect()
}

/// ズームの軌跡の設定の状態の行（`design.zoom.states` の値。名前で覚える）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZoomStateRow {
    /// 解く状態に入れる
    pub on: bool,
    /// 目標（焦点距離か近軸倍率。空は目標なし）
    pub target: String,
}

impl Default for ZoomStateRow {
    fn default() -> Self {
        ZoomStateRow {
            on: true,
            target: String::new(),
        }
    }
}

/// ズームの軌跡の設定の解くパラメータの行（範囲は空なら無し）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZoomVarRow {
    pub name: String,
    pub lo: String,
    pub hi: String,
}

/// プロジェクトの `design.zoom` の形（GUI のズームのパネルが保存する）。状態の行は状態の名前（.zmx は構成の番号）で引き、
/// 目標・範囲は書いたままの文字で持つ。CLI・serve の設定（`ZoomParams`）にするのは [`ZoomSaved::params`]。
/// 省いた欄は既定（[`ZoomSaved::default`]。`ZoomParams` の既定と同じ値）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZoomSaved {
    pub states: BTreeMap<String, ZoomStateRow>,
    pub vars: Vec<ZoomVarRow>,
    /// 目標を近軸倍率にする（false は焦点距離）
    pub pmag: bool,
    pub steps: usize,
    /// 解く量で変わる要素の間隔の下限 [mm]
    pub min_gap: f64,
    pub merit: String,
    pub reference: String,
    pub rings: usize,
    pub iters: usize,
    pub tol: f64,
}

impl Default for ZoomSaved {
    /// 状態・変数の行は無し、目標は焦点距離。数の欄は CLI・serve の `ZoomParams` の既定と同じ（lensbench-design の
    /// 試験で確かめる。このクレートは lensbench-design より下にあり、型を引けない）
    fn default() -> Self {
        ZoomSaved {
            states: BTreeMap::new(),
            vars: Vec::new(),
            pmag: false,
            steps: 0,
            min_gap: 0.0,
            merit: "spot".into(),
            reference: "centroid".into(),
            rings: 3,
            iters: 50,
            tol: 1e-8,
        }
    }
}

/// [`ZoomSaved::params`]・[`FocusSaved::params`] の誤り: 欄の文字が数でない
#[derive(Clone, Debug, PartialEq)]
pub struct NotNumber {
    /// 状態か変数の名前。フォーカスカーブの設定の欄は、その鍵（`near` など）
    pub what: String,
    pub text: String,
}

/// 空なら None、有限の数でなければ誤り
fn num(s: &str, what: &str) -> Result<Option<f64>, NotNumber> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(Some)
        .ok_or_else(|| NotNumber {
            what: what.to_string(),
            text: t.to_string(),
        })
}

impl ZoomSaved {
    /// CLI・serve のズームの設定（`ZoomParams` の JSON）にする。cands は選べる状態 (.zmx の構成の番号か, 名前) で、
    /// この並びの順に、行が on の状態を解く（行の無い状態は on）。名前の空な変数の行は飛ばす。選んだ状態・変数が
    /// 無くても誤りにしない（呼ぶ側が確かめる）
    pub fn params(&self, cands: &[(bool, String)]) -> Result<Value, NotNumber> {
        let mut configs = Vec::new();
        let mut targets = Vec::new();
        for (is_cfg, name) in cands {
            let row = self.states.get(name).cloned().unwrap_or_default();
            if !row.on {
                continue;
            }
            configs.push(if *is_cfg {
                json!(name.parse::<u64>().unwrap_or(1))
            } else {
                json!(name)
            });
            targets.push(num(&row.target, name)?);
        }
        let mut vars = Vec::new();
        for v in &self.vars {
            let n = v.name.trim();
            if n.is_empty() {
                continue;
            }
            let mut o = json!({ "name": n });
            if let Some(x) = num(&v.lo, n)? {
                o["lo"] = json!(x);
            }
            if let Some(x) = num(&v.hi, n)? {
                o["hi"] = json!(x);
            }
            vars.push(o);
        }
        let mut p = json!({
            "configs": configs,
            "vars": vars,
            "steps": self.steps,
            "min_gap": self.min_gap,
            "merit": self.merit,
            "reference": self.reference,
            "rings": self.rings,
            "iters": self.iters,
            "tol": self.tol,
        });
        if targets.iter().any(Option::is_some) {
            p[if self.pmag { "pmag" } else { "efl" }] = json!(targets);
        }
        Ok(p)
    }
}

/// フォーカスカーブの設定の動かす量の行（範囲は空なら無し）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FocusVarRow {
    pub name: String,
    pub lo: String,
    pub hi: String,
    /// 比で一緒に動かす量の、比を書かない最初の行の動きに対する比（空なら別に解く）
    pub ratio: String,
}

impl FocusVarRow {
    /// 別に解く量か（名前があり、比を書かない行。最初のものが比のもと）
    pub fn is_solved(&self) -> bool {
        !self.name.trim().is_empty() && self.ratio.trim().is_empty()
    }
}

/// プロジェクトの `design.focus_curve` の形（GUI のフォーカスカーブのパネルが保存する）。数は書いたままの文字で持つ。
/// CLI・serve の設定（`FocusParams`）にするのは [`FocusSaved::params`]。省いた欄は既定（`FocusParams` の既定と同じ値）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FocusSaved {
    pub vars: Vec<FocusVarRow>,
    /// 一番近い物体距離 [mm]
    pub near: String,
    /// 一番遠い物体距離 [mm]（空か `inf` は無限遠）
    pub far: String,
    /// 物体距離の数
    pub points: usize,
    /// 物体距離 [mm] のカンマ区切りの並び（`inf` は無限遠）。書けば `near`・`far`・`points` は使わない
    pub distances: String,
    /// 解くズームの位置のカンマ区切りの並び（空はズームの表の点の全部）
    pub zoom: String,
    /// もとにする状態（空は基本）
    pub state: String,
    /// 動きの名前（空は、文書にあるフォーカスの動きの名前か `focus`）
    pub name: String,
    /// 別々に解く量が 2 つ以上のとき、動く要素の間隔の下限 [mm]
    pub min_gap: f64,
    pub focus: String,
    pub merit: String,
    pub reference: String,
    pub rings: usize,
}

impl Default for FocusSaved {
    /// 数の欄は CLI・serve の `FocusParams` の既定と同じ（lensbench-engine の試験で確かめる）
    fn default() -> Self {
        FocusSaved {
            vars: Vec::new(),
            near: String::new(),
            far: String::new(),
            points: 11,
            distances: String::new(),
            zoom: String::new(),
            state: String::new(),
            name: String::new(),
            min_gap: 0.0,
            focus: "image".into(),
            merit: "spot".into(),
            reference: "centroid".into(),
            rings: 3,
        }
    }
}

/// カンマ区切りの数の並び
fn nums(s: &str, what: &str) -> Result<Vec<f64>, NotNumber> {
    let some = s.split(',').filter(|x| !x.trim().is_empty());
    some.filter_map(|x| num(x, what).transpose()).collect()
}

/// 物体距離（空と `inf` は無限遠の None）
fn distance(s: &str, what: &str) -> Result<Option<f64>, NotNumber> {
    match s.trim().to_ascii_lowercase().as_str() {
        "inf" | "infinity" => Ok(None),
        t => num(t, what),
    }
}

impl FocusSaved {
    /// CLI・serve のフォーカスカーブの設定（`FocusParams` の JSON）にする。名前の空な行は飛ばす。動かす量・近い方の距離が
    /// 無くても誤りにしない（呼ぶ側が確かめる）
    pub fn params(&self) -> Result<Value, NotNumber> {
        let (mut vars, mut linked) = (Vec::new(), Vec::new());
        for v in &self.vars {
            let n = v.name.trim();
            if n.is_empty() {
                continue;
            }
            if let Some(r) = num(&v.ratio, n)? {
                linked.push(json!({ "name": n, "ratio": r }));
                continue;
            }
            let mut o = json!({ "name": n });
            for (k, x) in [("lo", &v.lo), ("hi", &v.hi)] {
                if let Some(x) = num(x, n)? {
                    o[k] = json!(x);
                }
            }
            vars.push(o);
        }
        let mut p = json!({
            "vars": vars,
            "linked": linked,
            "points": self.points,
            "zoom": nums(&self.zoom, "zoom")?,
            "min_gap": self.min_gap,
            "focus": self.focus,
            "merit": self.merit,
            "reference": self.reference,
            "rings": self.rings,
        });
        let own = (self.distances.split(',')).filter(|x| !x.trim().is_empty());
        let own = own
            .map(|x| distance(x, "distances"))
            .collect::<Result<Vec<_>, _>>()?;
        if own.is_empty() {
            p["near"] = json!(num(&self.near, "near")?);
            p["far"] = json!(distance(&self.far, "far")?);
        } else {
            p["distances"] = json!(own);
        }
        for (k, s) in [("state", &self.state), ("name", &self.name)] {
            if !s.trim().is_empty() {
                p[k] = json!(s.trim());
            }
        }
        Ok(p)
    }
}

/// 差し替え探索の間隔の変数（`dK.t`）の名前を空気に付ける。最上位の並びで、前の絞り（先頭の id の無い絞りと空気）の
/// 後の空気を `d0`、k 番目の要素の後の空気を `dk` と呼ぶ（GUI の組合せの並び: 要素と後の空気が交互）。id のある空気は
/// その id のまま、名前がほかのブロックと重なる空気には付けない。付けた（か元の）名前と k の組を返す
pub fn swap_gaps(p: &mut Value) -> Vec<(usize, String)> {
    let used = p.to_string();
    let Some(bs) = p["blocks"].as_array_mut() else {
        return Vec::new();
    };
    let no_id = |b: &Value| b["id"].as_str().unwrap_or_default().is_empty();
    let lead = bs.first().is_some_and(|b| b["type"] == "stop" && no_id(b))
        && bs.get(1).is_some_and(|b| b["type"] == "air");
    let off = if lead { 2 } else { 0 };
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    if lead {
        gaps.push((1, 0));
    }
    gaps.extend(
        (1..)
            .map(|k| (off + 2 * k - 1, k))
            .take_while(|(at, _)| *at < bs.len()),
    );
    let mut out = Vec::new();
    for (at, k) in gaps {
        let b = &mut bs[at];
        if b["type"] != "air" {
            continue;
        }
        if !no_id(b) {
            out.push((k, b["id"].as_str().unwrap_or_default().to_string()));
            continue;
        }
        let id = format!("d{k}");
        // 文書のどこかに同じ名前の文字があれば付けない（id・参照と重ねない）
        if !used.contains(&format!("\"{id}\"")) {
            b["id"] = Value::from(id.as_str());
            out.push((k, id));
        }
    }
    out
}
