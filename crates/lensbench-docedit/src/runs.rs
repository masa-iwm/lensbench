//! 長い計算の「実行」（最適化・差し替え探索・ズーム軌跡・フォーカスカーブ・公差・熱の構成・非順次の追跡・迷光の PST・ゴースト・スクリプト）: どれも同じ 5 段（設定・実行・進み・結果・
//! 文書に反映か戻す。熱の構成は反映せず .zmx に書き出し、非順次・迷光・ゴーストは同じ設定のカードをボードに足す）で、文書ごとに履歴（[`Runs`]）を持つ。画面に依らない。
//!
//! - 1 回の実行（[`Run`]）は、回したときの設定（serve の params）、始めたときの文書（[`Base`]）、進みの状態、結果の要点
//!   （[`Summary`]）、文書に反映した印（[`Applied`]）を持つ。結果そのものは画面の側の型 `R` で持つ
//! - 反映は 1 回の操作で、前と後の文書を覚える。戻すのは反映で変わった所だけ（[`Runs::revert_ops`]）で、反映の後に
//!   変えたほかの所は残る。同じ所を変えていれば断る
//! - 履歴は文書を開いている間だけ持ち（保存しない）、古いものから捨てる（[`KEEP`] 回まで）

use std::collections::BTreeMap;
use std::sync::Arc;

use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::motions::{Motion, MotionRole};
use lensbench_project::{Block, Project};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::gui_view::GuiView;
use crate::i18n::{n_, tr, trf};
use crate::undo_part::undo_part;

/// 履歴に残す実行の数（反映したままの実行はこれを超えても残す）
pub const KEEP: usize = 30;

/// 実行の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    Optimize,
    Swap,
    Zoom,
    /// フォーカスカーブ: 物体距離ごとのフォーカス群の位置（文書に入れると `motions` の動きになる）
    FocusCurve,
    Tolerance,
    /// 熱の構成を作る（OpticStudio の Make Thermal）
    Thermal,
    /// 非順次の追跡（解析 `nsc`）
    Nsc,
    /// 迷光の PST（解析 `pst`）
    Pst,
    /// ゴースト（解析 `ghost`）
    Ghost,
    /// 利用者の Python のスクリプト（アプリ版だけ。serve の計算ではなく別のプロセスで、終わりは画面の側が知らせる）
    Script,
}

impl RunKind {
    /// 画面に並べる順
    pub const ALL: [RunKind; 10] = [
        RunKind::Optimize,
        RunKind::Swap,
        RunKind::Zoom,
        RunKind::FocusCurve,
        RunKind::Tolerance,
        RunKind::Thermal,
        RunKind::Nsc,
        RunKind::Pst,
        RunKind::Ghost,
        RunKind::Script,
    ];

    /// 解析の登録簿の解析 cmd の種類（実行で回さない解析は None）
    pub fn of_analysis(cmd: &str) -> Option<RunKind> {
        RunKind::ALL
            .into_iter()
            .find(|k| k.is_analysis() && k.name() == cmd)
    }

    /// 解析の登録簿の解析か（設定は解析の引数、結果は解析の結果の JSON）
    pub fn is_analysis(self) -> bool {
        matches!(self, RunKind::Nsc | RunKind::Pst | RunKind::Ghost)
    }

    /// serve の要求の名前（解析は解析の名前）。プロジェクトの `design`・設定のファイルの名前も同じ
    pub fn name(self) -> &'static str {
        match self {
            RunKind::Optimize => "optimize",
            RunKind::Swap => "swap",
            RunKind::Zoom => "zoom",
            RunKind::FocusCurve => "focus_curve",
            RunKind::Tolerance => "tolerance",
            RunKind::Thermal => "thermal",
            RunKind::Nsc => "nsc",
            RunKind::Pst => "pst",
            RunKind::Ghost => "ghost",
            RunKind::Script => "script",
        }
    }

    /// 画面の名前（訳の鍵）
    pub fn label(self) -> &'static str {
        match self {
            RunKind::Optimize => n_("Optimize"),
            RunKind::Swap => n_("Lens swap"),
            RunKind::Zoom => n_("Zoom curves"),
            RunKind::FocusCurve => n_("Focus curve"),
            RunKind::Tolerance => n_("Tolerance"),
            RunKind::Thermal => n_("Thermal states"),
            RunKind::Nsc => n_("Non-sequential trace"),
            RunKind::Pst => n_("Stray light PST"),
            RunKind::Ghost => n_("Ghosts"),
            RunKind::Script => n_("Script"),
        }
    }

    /// 途中で止めると、そこまでの結果が返るか（ほかの種類は結果なしで終わる）
    pub fn keeps_partial(self) -> bool {
        matches!(
            self,
            RunKind::Optimize | RunKind::Swap | RunKind::Tolerance | RunKind::Script
        )
    }

    /// この種類の表（主な表から）
    pub fn tables(self) -> &'static [RunTable] {
        use RunTable::{Merit, Tolerances, Variables};
        match self {
            RunKind::Optimize | RunKind::Swap => &[Variables, Merit],
            RunKind::Zoom | RunKind::FocusCurve => &[Variables],
            RunKind::Tolerance => &[Tolerances, Variables, Merit],
            RunKind::Thermal | RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {
                &[]
            }
        }
    }

    /// 結果を文書に反映できるか
    pub fn applicable(self) -> bool {
        matches!(
            self,
            RunKind::Optimize | RunKind::Swap | RunKind::Zoom | RunKind::FocusCurve
        )
    }
}

/// 実行の設定のうち、表の区画のタブで編集する表（ほかの設定は右の設定の欄）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunTable {
    /// 動かす値: 最適化の変数、差し替えるレンズと間隔、ズームの状態と解くパラメータ、フォーカスで動かす量、公差の補償子
    Variables,
    /// 評価関数の項
    Merit,
    /// 玉・群・面ごとの公差
    Tolerances,
}

impl RunTable {
    pub const ALL: [RunTable; 3] = [RunTable::Variables, RunTable::Merit, RunTable::Tolerances];

    /// 画面の名前（訳の鍵）
    pub fn label(self) -> &'static str {
        match self {
            RunTable::Variables => n_("Variables"),
            RunTable::Merit => n_("Merit function"),
            RunTable::Tolerances => n_("Tolerances"),
        }
    }

    /// この表を持つ実行の種類
    pub fn kinds(self) -> impl Iterator<Item = RunKind> {
        RunKind::ALL
            .into_iter()
            .filter(move |k| k.tables().contains(&self))
    }

    /// 今の種類が k のとき、この表に出す種類（k がこの表を持たなければ、持つ最初の種類）
    pub fn kind_for(self, k: RunKind) -> RunKind {
        self.kinds()
            .find(|x| *x == k)
            .or_else(|| self.kinds().next())
            .unwrap_or(k)
    }
}

/// 実行の状態
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    Done,
    /// 途中で止めた（そこまでの結果がある）
    Stopped,
    /// 誤り（結果は無い）
    Failed(String),
}

/// 進み具合
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    /// 全体の数（分からなければ None: 最適化の反復は収束で終わる）
    pub total: Option<usize>,
    /// 評価関数のこれまでの値（最適化だけ。始めの値を含む）
    pub history: Vec<f64>,
}

impl Progress {
    /// 計算の側の進み具合の値 v（最適化は評価関数の履歴、ほかは [終えた数, 全体の数]）を読む。params は回した設定。
    /// まだ知らせが無ければ None
    pub fn read(kind: RunKind, v: &Value, params: &Value) -> Option<Progress> {
        let a = v.as_array()?;
        if kind == RunKind::Optimize {
            let history: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect();
            // 大域の探索は始点が終わるたびに 1 つ増える（Hammer・反復は終わりの数が決まっていない）
            let starts = params["starts"].as_u64().filter(|n| *n >= 2);
            return Some(Progress {
                done: history.len().saturating_sub(1),
                total: starts
                    .filter(|_| !hammer(params))
                    .and_then(|n| usize::try_from(n).ok()),
                history,
            });
        }
        let n = |i: usize| Some(a.get(i)?.as_u64()? as usize);
        Some(Progress {
            done: n(0)?,
            total: n(1),
            history: Vec::new(),
        })
    }

    /// 全体に対する割合（全体が分からない・まだ数えていなければ None）
    pub fn fraction(&self) -> Option<f64> {
        let n = self.total.filter(|n| *n > 0)?;
        Some((self.done as f64 / n as f64).min(1.0))
    }

    /// 1 行の文
    pub fn text(&self, kind: RunKind, params: &Value) -> String {
        let done = &self.done;
        match (kind, self.total) {
            (RunKind::Optimize, total) => {
                let m = match self.history.last() {
                    Some(m) => format!("{m:.6e}"),
                    None => "—".into(),
                };
                match total {
                    Some(n) => trf("Start {} of {}: best merit {}", &[done, &n, &m]),
                    None if hammer(params) => trf("Hammer trial {}: best merit {}", &[done, &m]),
                    None => trf("Iteration {}: merit {}", &[done, &m]),
                }
            }
            (RunKind::Swap, Some(n)) => trf("Set {}/{}", &[done, &n]),
            (_, Some(n)) => format!("{done} / {n}"),
            (_, None) => done.to_string(),
        }
    }
}

fn hammer(params: &Value) -> bool {
    !matches!(params["hammer"], Value::Null | Value::Bool(false))
}

/// 設定 params で回す計算の量の見込みの 1 行（分からなければ空）
pub fn plan_text(kind: RunKind, params: &Value) -> String {
    let len = |k: &str| list(&params[k]).len();
    let n = |k: &str| params[k].as_u64();
    match kind {
        RunKind::Optimize => {
            let mut t = match n("iters") {
                Some(i) => trf("{} variables, up to {} iterations", &[&len("vars"), &i]),
                None => trf("{} variables", &[&len("vars")]),
            };
            if let Some(s) = n("starts").filter(|s| *s >= 2) {
                t = format!("{t} × {}", trf("{} start points", &[&s]));
            }
            t
        }
        RunKind::Swap => trf("{} lenses to swap", &[&len("slots")]),
        RunKind::Zoom => trf(
            "{} states, {} parameters to solve",
            &[&len("configs"), &len("vars")],
        ),
        RunKind::FocusCurve => {
            let at = match len("distances") {
                0 => n("points").unwrap_or_default(),
                k => k as u64,
            };
            let moved = len("vars") + len("linked");
            trf("{} object distances, {} moving values", &[&at, &moved])
        }
        RunKind::Tolerance => match n("trials") {
            Some(k) => trf("{} trials", &[&k]),
            None => String::new(),
        },
        RunKind::Thermal => trf("{} temperatures", &[&len("temps")]),
        // 欄を空にした引数の既定は計算の側にあるので、書いた分だけ
        RunKind::Pst if len("angles") > 0 => trf("{} source angles", &[&len("angles")]),
        RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => String::new(),
    }
}

/// 結果の要点（履歴の行と比べる表に出す）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// 要の数（訳の鍵の名前、値、単位）。先頭が一番大事な数
    pub metrics: Vec<(String, f64, String)>,
    /// 求めた値（パラメータの名前と、数か材料の名前）
    pub values: Vec<(String, Value)>,
}

/// 要の数の名前
const METRICS: &[&str] = &[
    n_("Merit"),
    n_("Merit before"),
    n_("Iterations"),
    n_("Best merit"),
    n_("Sets evaluated"),
    n_("Sets"),
    n_("Mean merit"),
    n_("Std. dev."),
    n_("Nominal merit"),
    n_("Trials"),
    n_("Failed"),
    n_("Worst image merit"),
    n_("Points"),
    n_("Largest breathing"),
    n_("Largest focus shift"),
    n_("Number of states"),
    n_("Housing expansion"),
    n_("Detected power"),
    n_("Absorbed power"),
    n_("Escaped power"),
    n_("Ray paths"),
    n_("Largest PST"),
    n_("Source angles"),
    n_("Strongest ghost"),
    n_("Ghosts"),
    n_("Results"),
    n_("Jobs"),
    n_("Failed jobs"),
];

/// 要の数の名前 key の今の言語の文字列（知らない名前はそのまま）
pub fn metric_label(key: &str) -> String {
    match METRICS.iter().find(|m| **m == key) {
        Some(m) => tr(m).to_string(),
        None => key.to_string(),
    }
}

impl Summary {
    /// 結果の JSON（serve の返事と同じ形）から作る。unit は評価関数の倍率と単位
    pub fn of(kind: RunKind, r: &Value, unit: (f64, &str)) -> Summary {
        let mut s = Summary::default();
        let merit = |v: &Value| v.as_f64().map(|x| x * unit.0);
        match kind {
            RunKind::Optimize => {
                s.put("Merit", merit(&r["merit"]), unit.1);
                let names = r["names"].as_array().map_or(&[][..], Vec::as_slice);
                // 評価だけ（変数なし）なら前の値は同じ
                if !names.is_empty() {
                    s.put("Merit before", merit(&r["merit0"]), unit.1);
                    s.put("Iterations", r["iterations"].as_f64(), "");
                }
                for (i, n) in names.iter().enumerate() {
                    // 要素の物は光の進む向きで書いた値（結果のカードと同じ）
                    let x = if by_number(&text(n)) { "x" } else { "own" };
                    s.values.push((text(n), r[x][i].clone()));
                }
                for m in list(&r["glass"]["materials"]) {
                    s.values
                        .push((trf("Surface {} material", &[&m[0]]), m[1].clone()));
                }
            }
            RunKind::Swap => {
                if let Some(best) = r["results"].get(0) {
                    s.put("Best merit", merit(&best["merit"]), unit.1);
                    let lenses: Vec<String> = list(&best["lenses"])
                        .iter()
                        .map(|l| {
                            let two = &l["second"];
                            let rev = if l["reversed"] == true { " ↔" } else { "" };
                            let sep = if two.is_object() { " + " } else { "" };
                            format!("{}{rev}{sep}{}", text(&l["part"]), text(&two["part"]))
                        })
                        .collect();
                    for (i, l) in lenses.into_iter().enumerate() {
                        s.values
                            .push((trf("Lens {}", &[&(i + 1)]), Value::String(l)));
                    }
                    for v in list(&best["vars"]) {
                        let name = match v["state"].as_str() {
                            Some(st) => format!("{} ({st})", text(&v["name"])),
                            None => text(&v["name"]),
                        };
                        s.values.push((name, v["x"].clone()));
                    }
                }
                s.put("Sets", r["count"].as_f64(), "");
                s.put("Sets evaluated", r["done"].as_f64(), "");
                s.put("Failed", r["failed"].as_f64(), "");
            }
            RunKind::Zoom => {
                let path = list(&r["path"]);
                let worst = path
                    .iter()
                    .filter_map(|p| p["merit"].as_f64())
                    .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))));
                s.put("Worst image merit", worst.map(|x| x * unit.0), unit.1);
                s.put("Points", Some(path.len() as f64), "");
                let bad = path.iter().filter(|p| p["error"].is_string()).count();
                s.put("Failed", Some(bad as f64), "");
                for p in path.iter().filter(|p| p["state"].is_string()) {
                    for (i, v) in list(&r["vars"]).iter().enumerate() {
                        let v = text(v);
                        let x = if by_number(&v) { &p[&v] } else { &p["own"][i] };
                        s.values
                            .push((format!("{v} ({})", text(&p["state"])), x.clone()));
                    }
                }
            }
            RunKind::FocusCurve => {
                let curves = list(&r["curves"]);
                let points: Vec<&Value> =
                    (curves.iter()).flat_map(|c| list(&c["points"])).collect();
                let most = |k: &str| {
                    let all = points.iter().filter_map(|p| p[k].as_f64());
                    all.map(f64::abs).reduce(f64::max)
                };
                let worst = most("merit");
                s.put("Worst image merit", worst.map(|x| x * unit.0), unit.1);
                let breathing = most("breathing");
                s.put("Largest breathing", breathing.map(|x| x * 100.0), "%");
                let table = points.iter().filter(|p| p["in_table"] == true).count();
                s.put("Points", Some(table as f64), "");
                // 一番近い物体距離での位置
                for c in curves {
                    let Some(p) = list(&c["points"]).last() else {
                        continue;
                    };
                    // 300.0 は 300 と書く（無限遠は null）
                    let short = |v: &Value| v.as_f64().map_or("∞".into(), |x| x.to_string());
                    let mut at = trf("object at {} mm", &[&short(&p["at"])]);
                    if c["zoom"].is_number() {
                        at = format!("{}, {at}", trf("zoom {}", &[&short(&c["zoom"])]));
                    }
                    for (v, x) in list(&r["moved"]).iter().zip(list(&p["values"])) {
                        s.values.push((format!("{} ({at})", text(v)), x.clone()));
                    }
                }
            }
            RunKind::Tolerance => {
                s.put("Mean merit", merit(&r["merit"]["mean"]), unit.1);
                s.put("Std. dev.", merit(&r["merit"]["std"]), unit.1);
                for p in list(&r["merit"]["percentiles"]) {
                    if let (Some(q), Some(x)) = (p[0].as_f64(), merit(&p[1])) {
                        s.metrics.push((format!("{q} %"), x, unit.1.into()));
                    }
                }
                s.put("Nominal merit", merit(&r["nominal"]["merit"]), unit.1);
                s.put("Trials", r["trials"].as_f64(), "");
                s.put("Failed", r["failed"].as_f64(), "");
                // 感度の悪い順（評価関数の変化の大きい方）
                for x in list(&r["sensitivity"]) {
                    let w = x["worst"].as_f64().map(|w| w * unit.0);
                    s.values
                        .push((text(&x["label"]), w.map_or(Value::Null, Value::from)));
                }
            }
            RunKind::Thermal => {
                let configs = list(&r["configs"]);
                let focus0 = configs.first().and_then(|c| c["focus"].as_f64());
                let shift = |c: &Value| Some(c["focus"].as_f64()? - focus0?);
                let worst = (configs.iter().skip(1).filter_map(shift)).reduce(|a, b| {
                    if b.abs() > a.abs() {
                        b
                    } else {
                        a
                    }
                });
                s.put("Largest focus shift", worst, "mm");
                s.put("Number of states", Some(configs.len() as f64), "");
                s.put("Housing expansion", r["housing_tce"].as_f64(), "1e-6/°C");
                for c in configs {
                    let at = format!(
                        "{} °C, {} atm",
                        text(&c["temperature"]),
                        text(&c["pressure"])
                    );
                    s.values
                        .push((trf("Focal length, {}", &[&at]), c["efl"].clone()));
                    let d = shift(c).map_or(Value::Null, Value::from);
                    s.values.push((trf("Focus shift, {}", &[&at]), d));
                }
            }
            RunKind::Nsc => {
                let b = &r["budget"];
                s.put("Detected power", b["detected_w"].as_f64(), "W");
                s.put("Absorbed power", b["absorbed_w"].as_f64(), "W");
                s.put("Escaped power", b["escaped_w"].as_f64(), "W");
                s.put("Ray paths", r["path_count"].as_f64(), "");
                for d in list(&r["detectors"]) {
                    let n = trf("Power on {}", &[&text(&d["label"])]);
                    s.values.push((n, d["power_w"].clone()));
                }
            }
            RunKind::Pst => {
                let angles = list(&r["angles"]);
                let pst = angles.iter().filter_map(|a| a["pst"].as_f64());
                s.put("Largest PST", pst.reduce(f64::max), "");
                s.put("Source angles", Some(angles.len() as f64), "");
                for a in angles {
                    let n = trf("PST at {}°", &[&text(&a["angle_deg"])]);
                    s.values.push((n, a["pst"].clone()));
                }
            }
            // ゴーストは面の数の 2 乗で増えるので、組ごとの値は並べない
            RunKind::Ghost => {
                let g = list(&r["ghosts"]);
                let i = g.iter().filter_map(|g| g["intensity"].as_f64());
                s.put("Strongest ghost", i.reduce(f64::max), "");
                s.put("Ghosts", Some(g.len() as f64), "");
            }
            // 画面の側が数えた数（表と図・ジョブ）
            RunKind::Script => {
                s.put("Results", r["results"].as_f64(), "");
                let jobs = r["jobs"].as_f64().filter(|n| *n > 0.0);
                s.put("Jobs", jobs, "");
                s.put("Failed jobs", jobs.and(r["jobs_failed"].as_f64()), "");
            }
        }
        s
    }

    fn put(&mut self, key: &'static str, v: Option<f64>, unit: &str) {
        debug_assert!(METRICS.contains(&key), "{key}");
        if let Some(x) = v {
            self.metrics.push((key.into(), x, unit.into()));
        }
    }
}

/// 変数の名前 name が、面の番号で書いたもの（`7.t`）か。ほかは要素・群・空気の物
pub fn by_number(name: &str) -> bool {
    name.split_once('.')
        .is_some_and(|(j, _)| j.trim().parse::<usize>().is_ok())
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// 実行を始めたときの文書（結果の変数は、この文書のこの状態・光束の系の値）
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    truth: Project,
    state: Option<String>,
    beam: Option<String>,
}

impl Base {
    pub fn of(truth: &Project, view: &GuiView) -> Base {
        Base {
            truth: truth.clone(),
            state: view.state.clone(),
            beam: view.beam.clone(),
        }
    }

    /// 始めたときに見ていた状態（光束を見ていれば、光束の状態）
    pub fn state(&self) -> Option<&str> {
        self.state.as_deref()
    }

    /// 今の文書と見え方が、始めたときと同じ系か
    pub fn is(&self, truth: &Project, view: &GuiView) -> bool {
        self.is_same(truth, &view.state, &view.beam)
    }

    fn is_same(&self, truth: &Project, state: &Option<String>, beam: &Option<String>) -> bool {
        self.state == *state && self.beam == *beam && self.same_system(truth)
    }

    /// 始めたとき（old）と同じ系か
    pub fn is_of(&self, old: &Base) -> bool {
        old.is_same(&self.truth, &self.state, &self.beam)
    }

    /// 今の文書が、種類 kind の計算で、始めたときと同じ系か。フォーカスカーブはズームの動きの位置ごとに解くので、
    /// その動きも比べる
    pub fn same_for(&self, kind: RunKind, truth: &Project) -> bool {
        (kind != RunKind::FocusCurve || self.same_zoom(truth)) && self.same_system(truth)
    }

    /// ズームの動きが、始めたときと同じか
    fn same_zoom(&self, truth: &Project) -> bool {
        let zoom = |p: &'_ Project| {
            let is = |m: &&Motion| m.role == MotionRole::Zoom;
            p.motions.iter().find(is).cloned()
        };
        zoom(&self.truth) == zoom(truth)
    }

    /// 今の文書が、始めたときと同じ系か（見ている状態・光束によらない結果に）。計算に使わない所（[`UNUSED`]・コメント）と、
    /// 空気に id を付けたことだけの違いは見ない（変数に選んだ空気には、回し始めた後のフレームで名前が付くことがある）
    pub fn same_system(&self, truth: &Project) -> bool {
        if self.truth == *truth {
            return true;
        }
        // 1 か所を変えただけの大きい系で、全体を書き出さずに済ませる
        let (a, b) = (&self.truth.blocks, &truth.blocks);
        let near = |(a, b): (&Block, &Block)| {
            a == b
                || match (serde_json::to_value(a), serde_json::to_value(b)) {
                    (Ok(a), Ok(b)) => same_calc(&a, &b),
                    _ => false,
                }
        };
        if a.len() != b.len() || !a.iter().zip(b).all(near) {
            return false;
        }
        let used = |p: &Project| match serde_json::to_value(p) {
            Ok(Value::Object(mut m)) => {
                m.retain(|k, _| !UNUSED.contains(&k.as_str()));
                Some(Value::Object(m))
            }
            _ => None,
        };
        match (used(&self.truth), used(truth)) {
            (Some(a), Some(b)) => same_calc(&a, &b),
            _ => false,
        }
    }
}

/// プロジェクトの項目のうち、実行の計算に使わない物（実行の設定は、始めたときの params にある）
const UNUSED: [&str; 7] = [
    "name",
    "parts",
    "fitted",
    "glass_stand_ins",
    "design",
    "gui",
    "motions",
];

/// 書き出した a と b が、計算に効く所で同じか。a の空気の id が空の所と、コメントは違ってよい
fn same_calc(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let air = x.get("type").is_some_and(|t| t == "air");
            let text = |v: Option<&Value>| v.is_none_or(Value::is_string);
            let free = |k: &str| match k {
                "id" => air && x.get(k).and_then(Value::as_str).is_none_or(str::is_empty),
                "comment" => text(x.get(k)) && text(y.get(k)),
                _ => false,
            };
            x.keys().all(|k| free(k) || y.contains_key(k))
                && (y.iter()).all(|(k, v)| free(k) || x.get(k).is_some_and(|w| same_calc(w, v)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_calc(a, b))
        }
        _ => a == b,
    }
}

/// 実行の結果が、今の文書で回したときのものと違う理由
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outdated {
    /// 回し始めた後に系が変わった
    System,
    /// 系は同じで、見ている状態か光束が違う
    View,
}

impl Outdated {
    /// カードに出す文
    pub fn text(self) -> &'static str {
        match self {
            Outdated::System => {
                tr("Results of the previous system: it changed after this run started (run again)")
            }
            Outdated::View => tr("Results of another state or beam than the one shown"),
        }
    }

    /// 履歴の行の短い印
    pub fn mark(self) -> &'static str {
        match self {
            Outdated::System => tr("Previous system"),
            Outdated::View => tr("Another state or beam"),
        }
    }
}

/// 結果を文書に反映した印
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    /// 入れた結果の行（差し替え探索の組。ほかは None）
    pub row: Option<usize>,
    /// 反映した順（大きいほど後）
    order: u64,
    /// 反映の前と後の文書（別の窓の写しには入れない）。後は、返事を待って当たる値が入るまで None
    #[serde(skip)]
    before: Option<Arc<Project>>,
    #[serde(skip)]
    after: Option<Arc<Project>>,
}

/// 1 回の実行。結果は画面の側の型 R で持つ（写しには入れない）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound = "R: Default")]
pub struct Run<R> {
    /// 履歴の番号（1 から。文書の中で重ならない）
    pub id: u64,
    pub kind: RunKind,
    /// 回した設定（serve の params。差し替え探索はプロジェクトを除く）
    pub params: Value,
    /// 確かめだけ（最適化の「評価」・差し替え探索の「組を数える」）。次の実行を始めると履歴から消える
    pub check: bool,
    pub state: RunState,
    /// かかった時間 [s]
    pub secs: Option<f64>,
    pub summary: Summary,
    pub applied: Option<Applied>,
    /// 始めたときに当てていた、計算に使わないスライダーの位置の知らせ
    #[serde(default)]
    pub left_out: Option<String>,
    /// 反映・戻すを断った理由（次にできたら消す）
    pub note: Option<String>,
    /// 今の文書のものでない結果（[`Runs::mark_outdated`]）
    #[serde(default)]
    pub outdated: Option<Outdated>,
    /// 始めた系の番号（同じ系・状態・光束から始めた実行は同じ。分からなければ 0）
    #[serde(default)]
    design: u64,
    #[serde(skip)]
    pub base: Option<Arc<Base>>,
    #[serde(skip)]
    pub result: R,
}

impl<R> Run<R> {
    /// 履歴・カードの題（番号つき。スクリプトは流した .py か、開いた束のフォルダの名前）
    pub fn title(&self) -> String {
        let of = |k: &str| self.params[k].as_str().filter(|s| !s.is_empty());
        let name = match self.kind {
            RunKind::Script => of("opened")
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .or_else(|| of("script").map(str::to_string)),
            _ => None,
        };
        format!(
            "#{} {}",
            self.id,
            name.unwrap_or_else(|| tr(self.kind.label()).to_string())
        )
    }

    pub fn running(&self) -> bool {
        self.state == RunState::Running
    }

    pub fn error(&self) -> Option<&str> {
        match &self.state {
            RunState::Failed(e) => Some(e),
            _ => None,
        }
    }
}

/// 比べる表の 1 行（名前、1 つ目の値、2 つ目の値。片方に無い行は None）
pub type Pair = (String, Option<Value>, Option<Value>);

/// 2 つの実行を比べた表
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comparison {
    pub metrics: Vec<Pair>,
    pub values: Vec<Pair>,
    /// 違う設定だけ（params の中の道と値）
    pub settings: Vec<Pair>,
    /// 始めた系（か、見ていた状態・光束）が違う
    pub systems: bool,
}

/// a の並びに b にだけある名前を続けた、名前ごとの組
fn pairs(a: Vec<(String, Value)>, b: Vec<(String, Value)>) -> Vec<Pair> {
    let mut b: Vec<(String, Option<Value>)> = b.into_iter().map(|(n, v)| (n, Some(v))).collect();
    let mut out: Vec<Pair> = a
        .into_iter()
        .map(|(n, v)| {
            let w = b
                .iter_mut()
                .find(|(m, w)| *m == n && w.is_some())
                .and_then(|(_, w)| w.take());
            (n, Some(v), w)
        })
        .collect();
    out.extend(
        b.into_iter()
            .filter(|(_, v)| v.is_some())
            .map(|(n, v)| (n, None, v)),
    );
    out
}

/// JSON の葉を道（`terms[0].weight`）と値に並べる
fn leaves(at: &str, v: &Value, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                let p = if at.is_empty() {
                    k.clone()
                } else {
                    format!("{at}.{k}")
                };
                leaves(&p, x, out);
            }
        }
        Value::Array(a) if a.iter().any(|x| x.is_object() || x.is_array()) => {
            for (i, x) in a.iter().enumerate() {
                leaves(&format!("{at}[{i}]"), x, out);
            }
        }
        x => out.push((at.to_string(), x.clone())),
    }
}

/// 2 つの実行の要点と設定を比べる
pub fn compare<R>(a: &Run<R>, b: &Run<R>) -> Comparison {
    let metrics = |r: &Run<R>| {
        r.summary
            .metrics
            .iter()
            .map(|(n, x, u)| {
                let n = metric_label(n);
                let n = if u.is_empty() {
                    n
                } else {
                    format!("{n} [{u}]")
                };
                (n, Value::from(*x))
            })
            .collect::<Vec<_>>()
    };
    let settings = |r: &Run<R>| {
        let mut v = Vec::new();
        leaves("", &r.params, &mut v);
        v
    };
    let mut c = Comparison {
        metrics: pairs(metrics(a), metrics(b)),
        values: pairs(a.summary.values.clone(), b.summary.values.clone()),
        settings: Vec::new(),
        systems: a.design != b.design && a.design * b.design != 0,
    };
    // 種類が違えば設定の項目も違うので並べない
    if a.kind == b.kind {
        c.settings = pairs(settings(a), settings(b));
        c.settings.retain(|(_, x, y)| x != y);
    }
    c
}

/// 文書 1 つの実行の履歴
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound = "R: Default")]
pub struct Runs<R> {
    /// 始めた順
    list: Vec<Run<R>>,
    /// 最後に使った番号
    last: u64,
    /// 種類ごとの、見ている実行（無ければその種類の最後の実行）
    shown: BTreeMap<RunKind, u64>,
    /// 見ている実行と比べる実行
    versus: Option<u64>,
    /// 反映の後の文書を待っている実行（返事を待って当たる値がある）
    #[serde(skip)]
    settling: Option<u64>,
    /// 反映・反映を戻すの前と後の文書と、そのときの反映の印（新しいものが後ろ）。元に戻す・やり直すで同じ文書に来たら
    /// この印に合わせる
    #[serde(skip)]
    marks: Vec<Marks>,
    /// 変わるたびに増える（別の窓へ送る写しが変わったか）
    rev: u64,
}

/// 文書 at での反映の印（実行の番号と印。無い実行は反映していない）
#[derive(Debug, Clone)]
struct Marks {
    at: Arc<Project>,
    on: Vec<(u64, Applied)>,
}

/// 覚えておく [`Marks`] の数
const MARKS_MAX: usize = 64;

impl<R> Default for Runs<R> {
    fn default() -> Self {
        Runs {
            list: Vec::new(),
            last: 0,
            shown: BTreeMap::new(),
            versus: None,
            settling: None,
            marks: Vec::new(),
            rev: 0,
        }
    }
}

impl<R: Default> Runs<R> {
    /// 始めた: 履歴の最後に足し、その種類で見ている実行にする
    pub fn begin(&mut self, kind: RunKind, params: Value, check: bool, base: Option<Base>) -> u64 {
        self.rev += 1;
        self.list
            .retain(|r| r.kind != kind || !r.check || r.running());
        self.last += 1;
        // 同じ系から回した実行は文書を 1 つで持つ
        let mut design = 0;
        let base = base.map(|b| {
            let with = |r: &Run<R>| Some((r.design, r.base.clone()?));
            let same = (self.list.iter().rev().filter_map(with)).find(|(_, s)| b.is_of(s));
            design = same.as_ref().map_or(self.last, |s| s.0);
            match same {
                Some((_, s)) if *s == b => s,
                _ => Arc::new(b),
            }
        });
        self.list.push(Run {
            id: self.last,
            kind,
            params,
            check,
            state: RunState::Running,
            secs: None,
            summary: Summary::default(),
            applied: None,
            left_out: None,
            note: None,
            outdated: None,
            design,
            base,
            result: R::default(),
        });
        self.shown.remove(&kind);
        let over = self.list.len().saturating_sub(KEEP);
        let mut n = 0;
        self.list.retain(|r| {
            let drop = n < over && !r.running() && r.applied.is_none();
            n += usize::from(drop);
            !drop
        });
        self.forget_gone();
        self.last
    }
}

impl<R> Runs<R> {
    /// 始めた順の履歴
    pub fn list(&self) -> &[Run<R>] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// 変わるたびに増える番号
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn get(&self, id: u64) -> Option<&Run<R>> {
        self.list.iter().find(|r| r.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Run<R>> {
        self.rev += 1;
        self.list.iter_mut().find(|r| r.id == id)
    }

    /// 結果だけを書き換える（写した窓が受けた結果を入れる。写しの番号は進めない）
    pub fn results_mut(&mut self) -> impl Iterator<Item = (u64, &mut R)> {
        self.list.iter_mut().map(|r| (r.id, &mut r.result))
    }

    /// 回っている実行（種類ごとに 1 つまで）
    pub fn running(&self, kind: RunKind) -> Option<&Run<R>> {
        self.list.iter().find(|r| r.kind == kind && r.running())
    }

    /// 計算中の実行の種類の名前（文書のタブの説明。無ければ None）
    pub fn running_text(&self) -> Option<String> {
        let names: Vec<&str> = (self.list.iter().filter(|r| r.running()))
            .map(|r| tr(r.kind.label()))
            .collect();
        (!names.is_empty()).then(|| trf("Computing: {}", &[&names.join(tr(", "))]))
    }

    /// 終わった: 回っている kind の実行に、状態・時間・要点・結果を入れる。回っていなければ None
    pub fn finish(
        &mut self,
        kind: RunKind,
        secs: f64,
        r: Result<(R, Summary, bool), String>,
    ) -> Option<u64> {
        let run = self
            .list
            .iter_mut()
            .find(|r| r.kind == kind && r.running())?;
        run.secs = Some(secs);
        match r {
            Ok((result, summary, stopped)) => {
                run.result = result;
                run.summary = summary;
                run.state = if stopped {
                    RunState::Stopped
                } else {
                    RunState::Done
                };
            }
            Err(e) => run.state = RunState::Failed(e),
        }
        self.rev += 1;
        Some(run.id)
    }

    /// 種類 kind で見ている実行（選んでいなければ最後の実行）
    pub fn shown(&self, kind: RunKind) -> Option<&Run<R>> {
        let id = self.shown.get(&kind);
        self.list
            .iter()
            .rev()
            .find(|r| r.kind == kind && id.is_none_or(|i| *i == r.id))
    }

    /// 実行 id を見る
    pub fn show(&mut self, id: u64) {
        let Some(kind) = self.get(id).map(|r| r.kind) else {
            return;
        };
        self.shown.insert(kind, id);
        if self.versus == Some(id) {
            self.versus = None;
        }
        self.rev += 1;
    }

    /// 見ている実行と比べる実行（None はやめる）
    pub fn compare_with(&mut self, id: Option<u64>) {
        self.versus = id.filter(|i| self.get(*i).is_some());
        self.rev += 1;
    }

    /// 種類 kind で見ている実行と比べる、同じ種類の実行（自分自身・回っている実行とは比べない）
    pub fn versus(&self, kind: RunKind) -> Option<&Run<R>> {
        let me = self.shown(kind)?.id;
        self.get(self.versus?)
            .filter(|r| r.kind == kind && r.id != me && !r.running())
    }

    /// 履歴から消す（回っている実行は消さない）
    pub fn remove(&mut self, id: u64) {
        self.list.retain(|r| r.id != id || r.running());
        self.forget_gone();
        self.rev += 1;
    }

    /// 終わった実行を全部消す（反映したままの実行は、戻せるように残す）
    pub fn clear(&mut self) {
        self.list.retain(|r| r.running() || r.applied.is_some());
        self.forget_gone();
        self.rev += 1;
    }

    /// 文書を替える: 終わった実行を取り出す（前の文書と一緒にしまう）。回っている実行は、結果が今の画面に届くので残す。
    /// 反映の残りの返事は替えた後の文書には当たらないので、待つのをやめる（入った一部は、戻れば元に戻せる）
    pub fn leave(&mut self) -> Runs<R> {
        let (on, done) = std::mem::take(&mut self.list)
            .into_iter()
            .partition(Run::running);
        self.list = on;
        self.rev += 1;
        let mut old = Runs {
            list: done,
            last: self.last,
            shown: self.shown.clone(),
            versus: self.versus,
            settling: None,
            marks: std::mem::take(&mut self.marks),
            rev: self.rev,
        };
        self.settling = None;
        self.forget_gone();
        old.forget_gone();
        old
    }

    /// 前の文書に戻る: しまっておいた履歴 old に替える（回っている実行は後ろに続ける）
    pub fn rejoin(&mut self, old: Runs<R>) {
        self.list.retain(Run::running);
        let on = std::mem::replace(&mut self.list, old.list);
        self.list.extend(on);
        self.last = self.last.max(old.last);
        self.shown = old.shown;
        self.versus = old.versus;
        self.settling = old.settling;
        self.marks = old.marks;
        self.rev = self.rev.max(old.rev) + 1;
        self.forget_gone();
    }

    fn forget_gone(&mut self) {
        let list = &self.list;
        let has = |i: &u64| list.iter().any(|r| r.id == *i);
        self.shown.retain(|_, i| has(i));
        self.versus = self.versus.filter(has);
        self.settling = self.settling.filter(has);
    }

    /// 実行 id の、反映・戻すを断った理由を消す（もう一度試す前に）
    pub fn clear_note(&mut self, id: u64) {
        if self.get(id).is_some_and(|r| r.note.is_some()) {
            if let Some(r) = self.get_mut(id) {
                r.note = None;
            }
        }
    }

    /// 実行 id の反映・戻す・書き出しを断った理由 why を、その実行に出す
    pub fn refuse(&mut self, id: u64, why: &str) {
        if let Some(r) = self.get_mut(id) {
            r.note = Some(why.to_string());
        }
    }

    /// 反映した: before は反映の前の文書、row は入れた結果の行。同じ実行を続けて反映した（差し替え探索の別の組）なら、
    /// 戻す先は、前の反映だけを戻した文書（間に変えた所は残す。分けられなければ before）。後の文書は
    /// [`Runs::settle`] で入れる
    pub fn applied(&mut self, id: u64, before: Project, row: Option<usize>) {
        let order = 1 + self
            .list
            .iter()
            .filter_map(|r| r.applied.as_ref())
            .map(|a| a.order)
            .max()
            .unwrap_or(0);
        if self.get(id).is_none() {
            return;
        }
        self.mark(Arc::new(before.clone()));
        let Some(run) = self.get_mut(id) else {
            return;
        };
        let before = run
            .applied
            .take()
            .and_then(|a| {
                let (b, a) = (a.before?, a.after?);
                if *a == before {
                    Some(b)
                } else {
                    undo_part(&b, &a, &before).map(Arc::new)
                }
            })
            .unwrap_or_else(|| Arc::new(before));
        run.note = None;
        run.applied = Some(Applied {
            row,
            order,
            before: Some(before),
            after: None,
        });
        self.settling = Some(id);
    }

    /// 反映した値の一部だけが文書 now に入り、残りの返事を待つ（[`Self::settle`] か [`Self::give_up`] で終わる）
    pub fn half_applied(&mut self, now: &Project) {
        let id = self.settling;
        if let Some(a) = id
            .and_then(|i| self.get_mut(i))
            .and_then(|r| r.applied.as_mut())
        {
            a.after = Some(Arc::new(now.clone()));
        }
    }

    /// 残りの値を文書に入れられなかった（理由 why）: 印を外して理由を出し、入っていた一部を今の文書 now から戻す操作を
    /// 返す（待っていなければ空）。待つ間に同じ所を変えていて戻せなければ、反映の印を残して、戻せないことも理由に書く
    pub fn give_up(&mut self, now: &Project, why: &str) -> Vec<DocOp> {
        let Some(id) = self.settling.take() else {
            return Vec::new();
        };
        let back = self.revert_ops(id, now);
        let Some(r) = self.get_mut(id) else {
            return Vec::new();
        };
        match back {
            Err(e) if r.applied.as_ref().is_some_and(|a| a.after.is_some()) => {
                r.note = Some(format!("{why}\n{e}"));
                Vec::new()
            }
            back => {
                r.applied = None;
                r.note = Some(why.to_string());
                back.unwrap_or_default()
            }
        }
    }

    /// 反映した値が文書 now に入り終わった（待っていなければ何もしない）
    pub fn settle(&mut self, now: &Project) {
        let Some(id) = self.settling.take() else {
            return;
        };
        let now = Arc::new(now.clone());
        let a = self.get_mut(id).and_then(|r| r.applied.as_mut());
        // 何も変えなかった反映は印を残さない（前の文書の印に合わせる）
        let same = a.is_some_and(|a| {
            a.after = Some(now.clone());
            a.before.as_ref() == Some(&now)
        });
        if !same {
            self.mark(now.clone());
        }
        self.follow(&now);
    }

    /// 反映したままの実行があるか
    pub fn any_applied(&self) -> bool {
        self.list.iter().any(|r| r.applied.is_some())
    }

    /// 今の文書 truth と見え方 view で回したときと違う結果に印を付ける（反映したままの結果は、その文書のもの）
    pub fn mark_outdated(&mut self, truth: &Project, view: &GuiView) {
        // 続けて回した実行は文書を 1 つで持つので、比べるのは 1 度だけ
        let mut last: Option<(Arc<Base>, bool)> = None;
        let settling = self.settling;
        for r in &mut self.list {
            let Some(b) = r.base.clone() else {
                continue;
            };
            let same = match &last {
                Some((x, same)) if Arc::ptr_eq(x, &b) => *same,
                _ => b.same_system(truth),
            };
            last = Some((b.clone(), same));
            let same = same && (r.kind != RunKind::FocusCurve || b.same_zoom(truth));
            // 当てた後の文書のままか。後から足した動きは、計算に使わないので見ない
            let kept = |a: &Project| {
                let only_motions = || {
                    let mut a = a.clone();
                    a.motions.clone_from(&truth.motions);
                    a == *truth
                };
                a == truth
                    || r.kind != RunKind::FocusCurve && a.motions != truth.motions && only_motions()
            };
            let applied = (r.applied.as_ref())
                .is_some_and(|a| settling == Some(r.id) || a.after.as_deref().is_some_and(kept));
            let seen = matches!(
                r.kind,
                RunKind::Zoom | RunKind::FocusCurve | RunKind::Thermal
            ) || (b.state == view.state && b.beam == view.beam);
            let now = match (same || applied, seen) {
                (false, _) => Some(Outdated::System),
                (true, false) => Some(Outdated::View),
                (true, true) => None,
            };
            if r.outdated != now {
                r.outdated = now;
                self.rev += 1;
            }
        }
    }

    /// 反映の印を文書に合わせる物があるか（無ければ [`Self::follow`] は何もしない）
    pub fn has_marks(&self) -> bool {
        !self.marks.is_empty()
    }

    /// 今の印を、文書 at のものとして覚える
    fn mark(&mut self, at: Arc<Project>) {
        let on = (self.list.iter())
            .filter_map(|r| Some((r.id, r.applied.clone()?)))
            .collect();
        self.marks.retain(|m| m.at != at);
        self.marks.push(Marks { at, on });
        let over = self.marks.len().saturating_sub(MARKS_MAX);
        self.marks.drain(..over);
    }

    /// 文書が now になった: 元に戻す・やり直すなどで反映の前か後の文書に来たら、反映の印をそのときのものに合わせる
    pub fn follow(&mut self, now: &Project) {
        let Some(m) = self.marks.iter().rfind(|m| *m.at == *now) else {
            return;
        };
        let settling = self.settling;
        for r in self.list.iter_mut().filter(|r| settling != Some(r.id)) {
            let on = m.on.iter().find(|x| x.0 == r.id).map(|x| &x.1);
            if r.applied.as_ref() != on {
                r.applied = on.cloned();
                self.rev += 1;
            }
        }
    }

    /// 今の文書 now が、実行 id を反映したときのままなら、その反映の前の文書（別の組に替えるときはこれに入れる。
    /// 反映した後の文書に重ねると、前の組が足した空気などが残る）
    pub fn before_of(&self, id: u64, now: &Project) -> Option<Arc<Project>> {
        let a = self.get(id)?.applied.as_ref()?;
        let same = self.settling != Some(id) && a.after.as_deref() == Some(now);
        a.before.clone().filter(|_| same)
    }

    /// 反映した実行 id の印の字。後の反映が丸ごと置き換えたフォーカスカーブ（フォーカスの動きは文書に 1 つ）は、
    /// 置き換えた実行の番号。(字, 今も文書に入っているか)
    pub fn applied_text(&self, id: u64) -> Option<(String, bool)> {
        let r = self.get(id)?;
        let mine = r.applied.as_ref()?.order;
        let next = (self.list.iter())
            .filter(|x| r.kind == RunKind::FocusCurve && x.kind == r.kind)
            .filter_map(|x| Some((x.applied.as_ref()?.order, x.id)))
            .filter(|x| x.0 > mine)
            .min();
        Some(match next {
            Some((_, n)) => (trf("Replaced by #{}", &[&n]), false),
            None => (tr("Applied").to_string(), true),
        })
    }

    /// 最後に反映した実行か（反映は後のものから戻す）
    pub fn last_applied(&self, id: u64) -> bool {
        self.list
            .iter()
            .filter_map(|r| Some((r.applied.as_ref()?.order, r.id)))
            .max()
            .is_some_and(|(_, i)| i == id)
    }

    /// 実行 id の反映を戻す、今の文書 now への操作。反映の後に変えたほかの所は残す。同じ所を変えている・後に反映した実行がある・まだ当たり終わっていないなら断る
    pub fn revert_ops(&self, id: u64, now: &Project) -> Result<Vec<DocOp>, String> {
        let a = self.get(id).and_then(|r| r.applied.as_ref());
        let Some(Applied {
            before: Some(before),
            after,
            ..
        }) = a
        else {
            return Err(tr("This result is not applied").to_string());
        };
        let (Some(after), false) = (after, self.settling == Some(id)) else {
            return Err(tr("The values are still being applied").to_string());
        };
        if !self.last_applied(id) {
            return Err(tr("Revert the result applied after this one first").to_string());
        }
        undo_part(before, after, now)
            .and_then(|p| doc_ops::diff(now, &p).ok())
            .ok_or_else(|| {
                tr("The document changed after the result was applied, so it cannot be reverted alone (use Undo)")
                    .to_string()
            })
    }

    /// 反映を戻した（文書は was から now に）
    pub fn reverted(&mut self, id: u64, was: &Project, now: &Project) {
        self.mark(Arc::new(was.clone()));
        if let Some(r) = self.get_mut(id) {
            r.applied = None;
            r.note = None;
        }
        self.mark(Arc::new(now.clone()));
    }
}
