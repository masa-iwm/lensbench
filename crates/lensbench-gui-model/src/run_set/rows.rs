//! 設定・カードの引数の中で、視野・波長を番号で、状態（構成）を番号か名前で指す所。行を足す・消す・並べ替えたとき、面の名前と
//! 同じく同じ物に付いて行かせる（[`super::follow`]）。無くなった行を指す番号・名前には印 [`GONE`] を付けて残す（回すと
//! 断られ、戻すと外れる）

use std::collections::BTreeSet;

use lensbench_gui_base::argform::ArgSpec;
use lensbench_gui_base::i18n::tr;
use lensbench_project::row_refs::{state_map, Configs, Moved, RowList, RowMove, STATE_ARGS};
use lensbench_project::{FocusSaved, ZoomSaved};
use serde_json::{Map, Value};

use super::follow::GONE;
use super::opt::{OptSet, TermRow, VarRow};
use super::swap::SwapSet;

/// 行の指し方。視野・波長は、番号がどの状態の並びの行か（None はプロジェクトの並び）も
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAt<'a> {
    Row(RowList, Option<&'a str>),
    /// 全部の状態の並びの中の番号
    Config,
    /// 状態の名前
    State,
    /// 状態ごとに持つ設定の行の、状態の名前（ズームの目標）。その状態が無くなれば使わないだけで、回せない理由にしない
    StateRow,
}

/// 指す所の字を見て、替えるなら新しい字を返す
pub type RowVisit<'a> = dyn FnMut(RowAt<'_>, &str) -> Option<String> + 'a;

/// 指す所の字 s の、画面に出す名前（`視野 2?`）
pub fn label(at: RowAt<'_>, s: &str) -> String {
    let what = match at {
        RowAt::Row(RowList::Fields, _) => tr("Field"),
        RowAt::Row(RowList::Wavelengths, _) => tr("Wavelength"),
        RowAt::Config | RowAt::State | RowAt::StateRow => tr("State"),
    };
    format!("{what} {s}")
}

/// カンマ区切りの並び s を見て、替える
fn text(at: RowAt<'_>, s: &mut String, f: &mut RowVisit<'_>) {
    let mut hit = false;
    let one = |p: &str| {
        let t = p.trim();
        let new = (!t.is_empty()).then(|| f(at, t)).flatten();
        hit |= new.is_some();
        new.map_or_else(|| p.to_string(), |n| p.replacen(t, &n, 1))
    };
    let new: Vec<String> = s.split(',').map(one).collect();
    if hit {
        *s = new.join(",");
    }
}

/// 番号の値 v（JSON の数か、印の付いた字）
fn number(at: RowAt<'_>, v: &mut Value, f: &mut RowVisit<'_>) {
    let old = match &*v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return,
    };
    if let Some(n) = f(at, old.trim()) {
        *v = n.parse::<u64>().map_or(Value::String(n), Value::from);
    }
}

fn list_of(key: &str) -> Option<RowList> {
    (RowList::ALL.into_iter()).find(|l| l.keys().0.contains(&key))
}

/// 設定の構成の並び configs と、文書の状態の名前 states
#[derive(Clone, Copy)]
struct Scope<'a> {
    configs: &'a Configs<'a>,
    states: &'a [String],
}

impl Scope<'_> {
    /// 構成の欄の字 c の項の、並び list の行
    fn at(&self, list: RowList, c: &str) -> RowAt<'_> {
        let n = match c.trim() {
            "" => Some(None),
            c => c.parse().ok().map(Some),
        };
        RowAt::Row(list, n.and_then(|n| self.configs.state(n, self.states)))
    }

    /// 項の JSON（`spread` の `term`・`calc` の `args` の中の項も）
    fn json(&self, v: &mut Value, config: &str, f: &mut RowVisit<'_>) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(|x| self.json(x, config, f)),
            Value::Object(o) => {
                let own = match o.get("config") {
                    Some(Value::Number(n)) => n.to_string(),
                    Some(Value::String(s)) => s.clone(),
                    _ => config.to_string(),
                };
                let plugin = o.get("type").is_some_and(|t| t == "plugin");
                for (k, x) in o.iter_mut() {
                    if let Some(l) = list_of(k) {
                        number(self.at(l, &own), x, f);
                    } else if k == "config" {
                        if *self.configs == Configs::All {
                            number(RowAt::Config, x, f);
                        }
                    } else if !plugin {
                        self.json(x, &own, f);
                    }
                }
            }
            _ => {}
        }
    }

    fn term(&self, t: &mut TermRow, f: &mut RowVisit<'_>) {
        let config = t.config.clone();
        for (k, s) in &mut t.vals {
            if let Some(l) = list_of(k) {
                text(self.at(l, &config), s, f);
                continue;
            }
            if t.ty == "plugin" || !s.contains('{') {
                continue;
            }
            // 1 つの項か、項の並び（かっこを書かない）
            let Ok(old) = serde_json::from_str::<Value>(&format!("[{s}]")) else {
                continue;
            };
            let mut new = old.clone();
            self.json(&mut new, &config, f);
            if new != old {
                let t = new.to_string();
                *s = t[1..t.len() - 1].to_string();
            }
        }
        self.config(&mut t.config, f);
    }

    /// 構成の番号の欄
    fn config(&self, s: &mut String, f: &mut RowVisit<'_>) {
        if *self.configs == Configs::All {
            text(RowAt::Config, s, f);
        }
    }
}

/// 変数・項の「状態」（並べた状態の中の番号）だけを見て、替える。項の欄は空（1 番目のこと）でも見る
pub(super) fn ranks(
    vars: &mut [VarRow],
    terms: &mut [TermRow],
    f: &mut dyn FnMut(&str) -> Option<String>,
) {
    let scope = Scope {
        configs: &Configs::All,
        states: &[],
    };
    let mut visit = |at: RowAt<'_>, s: &str| match at {
        RowAt::Config => f(s),
        _ => None,
    };
    for v in vars {
        scope.config(&mut v.configs, &mut visit);
    }
    for t in terms {
        let own = std::mem::take(&mut t.config);
        scope.term(t, &mut visit);
        t.config = visit(RowAt::Config, own.trim()).unwrap_or(own);
    }
}

/// 構成の並びの欄 s（`all` か、名前の並び）
fn names(s: &mut String, f: &mut RowVisit<'_>) {
    if matches!(Configs::text(s), Configs::Named(_)) {
        text(RowAt::State, s, f);
    }
}

/// 最適化の設定（公差の補償子と評価関数も）
pub(super) fn opt(o: &mut OptSet, states: &[String], f: &mut RowVisit<'_>) {
    let list = o.set.get("configs").cloned().unwrap_or_default();
    let scope = Scope {
        configs: &Configs::text(&list),
        states,
    };
    for v in &mut o.vars {
        scope.config(&mut v.configs, f);
    }
    for t in &mut o.terms {
        scope.term(t, f);
    }
    if let Some(s) = o.set.get_mut("configs") {
        names(s, f);
    }
}

pub(super) fn swap(s: &mut SwapSet, states: &[String], f: &mut RowVisit<'_>) {
    let list = s.states.join(",");
    let scope = Scope {
        configs: &Configs::text(&list),
        states,
    };
    for t in &mut s.terms {
        scope.term(t, f);
    }
    for n in &mut s.states {
        names(n, f);
    }
}

pub(super) fn zoom(z: &mut ZoomSaved, f: &mut RowVisit<'_>) {
    z.states = std::mem::take(&mut z.states)
        .into_iter()
        .map(|(n, r)| (f(RowAt::StateRow, &n).unwrap_or(n), r))
        .collect();
}

pub(super) fn focus(s: &mut FocusSaved, f: &mut RowVisit<'_>) {
    text(RowAt::State, &mut s.state, f);
}

/// 解析の引数の、行の指し方
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Row(RowList),
    State,
    /// メリットファンクションの項の JSON（中の `field`・`wave`）
    Term,
}

/// 解析の引数 a（1 つ）が行を指すか
pub(super) fn arg_kind(a: &ArgSpec) -> Option<Kind> {
    let n = a.name.as_str();
    let of = |l: &RowList| match a.ty.as_str() {
        "count" => l.keys().0.contains(&n),
        "nums" => l.keys().1.contains(&n),
        _ => false,
    };
    if let Some(l) = RowList::ALL.iter().find(|l| of(l)) {
        return Some(Kind::Row(*l));
    }
    (a.ty == "str" && STATE_ARGS.contains(&n)).then_some(Kind::State)
}

impl Kind {
    pub(super) fn text(self, s: &mut String, f: &mut RowVisit<'_>) {
        match self {
            Kind::Row(l) => text(RowAt::Row(l, None), s, f),
            Kind::State => text(RowAt::State, s, f),
            Kind::Term => {
                let Ok(old) = serde_json::from_str::<Value>(s) else {
                    return;
                };
                let mut new = old.clone();
                self.value(&mut new, f);
                if new != old {
                    *s = new.to_string();
                }
            }
        }
    }

    pub(super) fn value(self, v: &mut Value, f: &mut RowVisit<'_>) {
        match (self, v) {
            (Kind::State | Kind::Term, Value::String(s)) => self.text(s, f),
            (Kind::Term, v) => {
                let scope = Scope {
                    configs: &Configs::One,
                    states: &[],
                };
                scope.json(v, "", f);
            }
            (Kind::Row(l), Value::Array(a)) => {
                a.iter_mut().for_each(|x| number(RowAt::Row(l, None), x, f));
            }
            (Kind::Row(l), v) => number(RowAt::Row(l, None), v, f),
            _ => {}
        }
    }
}

/// カードに留めた条件 c。無くなった行は全部（0）に戻す（番号に印を付けられない）
pub fn pin(c: &mut lensbench_docedit::conditions::Conds, f: &mut RowVisit<'_>) {
    for (l, n) in [
        (RowList::Fields, &mut c.field),
        (RowList::Wavelengths, &mut c.wave),
    ] {
        if *n > 0 {
            if let Some(s) = f(RowAt::Row(l, None), &n.to_string()) {
                *n = s.parse().unwrap_or(0);
            }
        }
    }
}

/// 引数 m のうち、無くなった行を指すものの名前
pub(super) fn gone(of: &[(String, Kind)], m: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    for (k, kind) in of {
        if let Some(v) = m.get(k) {
            kind.value(&mut v.clone(), &mut |at, s| {
                if s.contains(GONE) {
                    out.push(label(at, s));
                }
                None
            });
        }
    }
    out
}

/// 行の変更
#[derive(Debug, Clone, PartialEq)]
pub enum RowEvent {
    /// 視野・波長の行が動いた（states はそのときの状態の名前の並び）
    Rows { moved: Moved, states: Vec<String> },
    /// 状態の並びが before から after になった（renamed は名前の変わった状態の前と後）
    States {
        before: Vec<String>,
        after: Vec<String>,
        renamed: Option<(String, String)>,
    },
}

/// 印を除いた字と印の数
fn marks(s: &str) -> (&str, usize) {
    let t = s.trim_end_matches(GONE);
    (t, s.len() - t.len())
}

fn marked(s: &str, n: usize) -> String {
    let m: String = std::iter::repeat_n(GONE, n).collect();
    format!("{s}{m}")
}

/// 番号の字 s を、行の動き map（前の番号 → 後の番号）で付け替える。undo なら逆に
fn step(s: &str, map: &[Option<usize>], undo: bool) -> Option<String> {
    let (t, k) = marks(s);
    let i = t.parse::<usize>().ok()?.checked_sub(1)?;
    // 印の付いた番号は、無くなったときの並びの番号
    let lost = map.get(i) == Some(&None);
    match (undo, k) {
        (false, 0) => match map.get(i)? {
            Some(j) => Some((j + 1).to_string()),
            None => Some(marked(t, 1)),
        },
        (false, k) => lost.then(|| marked(t, k + 1)),
        (true, 0) => match map.iter().position(|x| *x == Some(i)) {
            Some(j) => Some((j + 1).to_string()),
            // 足した行を戻すと、その行は無くなる
            None => Some(marked(t, 1)),
        },
        (true, k) => lost.then(|| marked(t, k - 1)),
    }
}

impl RowEvent {
    /// 見る状態の名前の並び（[`super::refs::Refs::rows`] に渡す。undo なら変更の後の並び）
    pub(super) fn states(&self, undo: bool) -> &[String] {
        match self {
            RowEvent::Rows { states, .. } => states,
            RowEvent::States { before, after, .. } => [before, after][usize::from(undo)],
        }
    }

    pub(super) fn apply(&self, at: RowAt<'_>, s: &str, undo: bool) -> Option<String> {
        match (self, at) {
            (RowEvent::Rows { moved, .. }, RowAt::Row(l, state)) => {
                step(s, &moved.of(l, state)?.map, undo)
            }
            (
                RowEvent::States {
                    before,
                    after,
                    renamed,
                },
                RowAt::Config,
            ) => {
                let r = renamed.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
                let map = state_map(before, after, r);
                let still = map.iter().enumerate().all(|(i, x)| *x == Some(i));
                (!still).then(|| step(s, &map, undo)).flatten()
            }
            (
                RowEvent::States {
                    before,
                    after,
                    renamed,
                },
                RowAt::State | RowAt::StateRow,
            ) => {
                let (t, k) = marks(s);
                if let Some((a, b)) = renamed {
                    let (from, to) = if undo { (b, a) } else { (a, b) };
                    return (s == from).then(|| to.clone());
                }
                let set = |v: &[String]| v.iter().cloned().collect::<BTreeSet<String>>();
                let (old, new) = (set(before), set(after));
                let gone = old.contains(t) && !new.contains(t);
                let added = new.contains(t) && !old.contains(t);
                match (undo, k) {
                    (false, k) if gone => Some(marked(t, k + 1)),
                    (true, 0) if added => Some(marked(t, 1)),
                    (true, 1..) if gone => Some(marked(t, k - 1)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// 視野・波長の行の動きの変更（動いていなければ None）
pub(super) fn rows_event(
    before: &lensbench_project::Project,
    rows: &[RowMove],
    states: &[String],
) -> Option<RowEvent> {
    let moved = Moved::new(before, rows);
    (!moved.is_empty()).then(|| RowEvent::Rows {
        moved,
        states: states.to_vec(),
    })
}
