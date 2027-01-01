//! 最適化のパネルの表（変数・評価関数の項）。[`lensbench_gui_base::sheet`] の中身

use super::{int_list, keys, pair, type_hint, KeyKind, TermRow, VarRow, TERM_TYPES};
use crate::run_set::names as pp;
use crate::run_set::refs::At;
use crate::run_set::var_names::{face_no, light, point, rest, to_system};
use lensbench_core::projection::Projection;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::{Cell, Sheet};
use std::collections::BTreeMap;

/// 変数の候補（面の表の行・玉と群）
pub struct Cands<'a> {
    /// 組合せの系（面の値は t・r・k だけ組合せに当てられる）
    pub combo: bool,
    /// 名前の欄の補完の候補
    pub sys: std::rc::Rc<crate::run_set::names::Sys>,
    /// 面の表の行（変数の今の値を出す）
    pub rows: &'a [crate::lens_data::Row],
    /// 玉・群の面の範囲・形（公差のレンズと群の表に並べる）
    pub ld_units: &'a [crate::lens_data::Unit],
}

/// 変数の今の値（面の値 `<面>.<t|r|c|k>` だけ。玉・群・ほかは None）
pub fn var_value(rows: &[crate::lens_data::Row], name: &str) -> Option<f64> {
    let (j, f) = name.trim().split_once('.')?;
    let r = rows.get(j.parse::<usize>().ok()?)?;
    Some(match f {
        "t" => r.gap(),
        "r" => r.r,
        // 平面は r = ∞（0 で持つ行も平面）
        "c" if r.r == 0.0 => 0.0,
        "c" => 1.0 / r.r,
        "k" => r.k,
        _ => return None,
    })
    .filter(|x| x.is_finite() || f == "r")
}

/// 変数の表（名前・今の値・下限・上限・構成）
pub struct VarSheet<'a> {
    pub vars: &'a mut Vec<VarRow>,
    pub rows: &'a [crate::lens_data::Row],
    /// 名前の候補の系（ブロックの住所の名前を今の面の番号に直して今の値を出す）
    pub sys: &'a crate::run_set::names::Sys,
    pub names: Vec<(String, String)>,
    /// 並べる状態（並べた状態も文書の状態も無ければ、状態の列を出さない）
    pub states: StateList<'a>,
}

/// 状態の欄の字 `text`（並べた状態 `states` の中の番号の並び、1 始まり）を、状態の名前で。名前の分からない番号と、
/// カンマの入った名前の状態は番号のまま
fn states_shown(states: &[String], text: &str) -> String {
    let one = |t: &str| {
        let n = t.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        match n.and_then(|i| states.get(i)) {
            Some(s) if !s.contains(',') => s.clone(),
            _ => t.to_owned(),
        }
    };
    let list: Vec<String> = text.split(',').map(|t| one(t.trim())).collect();
    list.join(", ")
}

/// 実行の設定の「状態」（変数・項の状態の番号は、この並びの中の番号）
pub enum StateList<'a> {
    /// 設定の欄 `configs`（カンマ区切りの名前か `all`。[`OptSet::set`](super::OptSet)）
    Field(&'a mut BTreeMap<String, String>),
    /// 名前の並び（差し替え探索）
    Names(&'a mut Vec<String>),
}

impl StateList<'_> {
    /// 並べた状態の名前（並べていなければ空）
    fn names(&self, sys: &pp::Sys) -> Vec<String> {
        match self {
            StateList::Field(set) => sys.listed(set.get("configs").map_or("", String::as_str)),
            StateList::Names(v) => v.to_vec(),
        }
    }

    fn push(&mut self, name: &str) {
        match self {
            StateList::Field(set) => {
                let s = set.entry("configs".into()).or_default();
                *s = match s.trim() {
                    "" => name.to_owned(),
                    t => format!("{t}, {name}"),
                };
            }
            StateList::Names(v) => v.push(name.to_owned()),
        }
    }

    /// 打った状態の並び `text`（名前か番号）を、並べた状態の中の番号に。並べていない文書の状態は、設定の並びにも足す。
    /// 1 つも並べていなければ、見ている状態を先に足す（状態を書いていない項は、並びの 1 番目で評価するので、今までと
    /// 同じ状態のまま）
    fn typed(&mut self, sys: &pp::Sys, text: &str) -> Result<String, String> {
        let mut names = self.names(sys);
        let was = names.len();
        let mut out = Vec::new();
        for t in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            let at = |v: &[String]| v.iter().position(|s| s.trim() == t);
            let n = match at(&names) {
                Some(i) => i + 1,
                None if sys.states.iter().any(|s| s == t) => {
                    let first = sys.shown.as_ref().filter(|s| names.is_empty() && *s != t);
                    names.extend(first.filter(|s| !s.contains(',')).cloned());
                    names.push(t.to_owned());
                    names.len()
                }
                None => (t.parse()).map_err(|_| trf("{} is not one of the states", &[&t]))?,
            };
            out.push(n.to_string());
        }
        // 断る字が混ざれば、並びには何も足さない
        for s in &names[was..] {
            self.push(s);
        }
        Ok(out.join(", "))
    }
}

/// 状態の欄の候補: 並べた状態と、文書のほかの状態（選ぶと設定の並びに足す）。名前にカンマのある状態は、欄に書けないので出さない
fn state_choices(listed: &[String], sys: &pp::Sys) -> Vec<(String, String)> {
    let new = sys.states.iter().filter(|s| !listed.contains(s));
    let new = new.map(|s| (s, tr("Also adds it to the states of the run")));
    let old = listed.iter().map(|s| (s, ""));
    old.chain(new)
        .filter(|(s, _)| !s.contains(','))
        .map(|(s, d)| (s.clone(), d.to_owned()))
        .collect()
}

/// 変数 row と同じ値を同じ状態で動かすほかの変数の行（`2.r` と `L1:0.r` のように、名前が違うことがある。回すと断られる）
fn same_as(sys: &crate::run_set::names::Sys, vars: &[VarRow], row: usize) -> Option<usize> {
    let of = |v: &VarRow| {
        let n = v.name.trim();
        let n = crate::run_set::var_names::to_system(sys, n).unwrap_or_else(|| n.to_string());
        // 半径と曲率は同じ値の書き方の違い
        match n.strip_suffix(".r") {
            Some(j) => format!("{j}.c"),
            None => n,
        }
    };
    let states = |v: &VarRow| int_list(&v.configs).unwrap_or_default();
    let (me, mine) = (of(&vars[row]), states(&vars[row]));
    if me.is_empty() {
        return None;
    }
    vars.iter().enumerate().position(|(k, v)| {
        let s = states(v);
        let meet = s.is_empty() || mine.is_empty() || s.iter().any(|x| mine.contains(x));
        k != row && meet && of(v) == me
    })
}

impl VarSheet<'_> {
    /// 変数 name の今の値。要素の物（ブロックの住所の名前）は、範囲と同じ、光の進む向きで書いたその物だけの値
    fn now(&self, name: &str) -> Option<f64> {
        let Some(n) = to_system(self.sys, name) else {
            return var_value(self.rows, name);
        };
        var_value(self.rows, &n).map(|x| light(self.sys, &n) * x - rest(self.sys, name))
    }

    /// 空欄のままなら 0 で止まる欄の列（プロジェクトの間隔・厚さで、今の値が負でないもの。計算の側の既定と同じ）。
    /// ミラーの後ろの面の番号の名前は、面の表の値が負なので上限
    fn zero_end(&self, name: &str) -> Option<usize> {
        let j = name.trim().strip_suffix(".t")?;
        if to_system(self.sys, name).is_some() {
            return (self.now(name)? >= 0.0).then_some(2);
        }
        let j: usize = j.parse().ok()?;
        let has = |v: Option<bool>| v.unwrap_or(false);
        let own = has(self.sys.airs.get(j).map(Option::is_some))
            || has(self.sys.faces.get(j).map(Option::is_some));
        let sign = light(self.sys, name.trim());
        (own && sign * self.now(name)? >= 0.0).then_some(if sign > 0.0 { 2 } else { 3 })
    }
}

/// 今の値 x が、変数の行 v に書いた範囲の外か
fn outside(x: f64, v: &VarRow) -> bool {
    let end = |t: &str| t.trim().parse::<f64>().ok();
    end(&v.lo).is_some_and(|lo| x < lo) || end(&v.hi).is_some_and(|hi| x > hi)
}

impl Sheet for VarSheet<'_> {
    /// 変数の名前で行を合わせる（表計算から貼り戻すとき）
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn rows(&self) -> usize {
        self.vars.len()
    }
    fn cols(&self) -> usize {
        if self.sys.states.is_empty() && self.states.names(self.sys).is_empty() {
            4
        } else {
            5
        }
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Name"), tr("Current"), tr("Min"), tr("Max"), tr("State")][col].into()
    }
    fn width(&self, col: usize) -> f32 {
        [110.0, 80.0, 64.0, 64.0, 56.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let v = &self.vars[row];
        match col {
            0 => {
                let c = Cell::list(v.name.clone(), self.names.clone(), true)
                    .hint("7.t")
                    .tip(pp::param_desc(&v.name));
                let c = pp::flagged(c, self.sys, At::Param, &v.name);
                match same_as(self.sys, self.vars, row) {
                    Some(k) => c.warn(trf(
                        "Variable {} moves the same value ({}). Remove one of the two",
                        &[&(k + 1), &self.vars[k].name.trim()],
                    )),
                    None => c,
                }
            }
            1 => {
                let now = self.now(&v.name);
                let c = now
                    .map_or_else(|| Cell::num(""), Cell::value)
                    .hint("—")
                    .ro(Some(String::new()));
                if now.is_some_and(|x| outside(x, v)) {
                    c.warn(tr("The current value is outside its range. The search will start from the end of the range, and the result can be worse than the current system"))
                } else {
                    c
                }
            }
            2 | 3 => {
                let (t, open) = if col == 2 {
                    (&v.lo, "−∞")
                } else {
                    (&v.hi, "∞")
                };
                let zero = self.zero_end(&v.name) == Some(col);
                Cell::num(t.clone()).hint(if zero { "0" } else { open })
            }
            _ => {
                let listed = self.states.names(self.sys);
                let text = states_shown(&listed, &v.configs);
                Cell::list(text, state_choices(&listed, self.sys), true)
                .hint(tr("All"))
                .tip(tr("States it applies to (names or numbers from 1 in the list of states, comma separated; empty = all). A value that differs between the states becomes a variable of its own in each of them"))
            }
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let v = &mut self.vars[row];
        let t = text.trim();
        match col {
            0 => v.name = t.into(),
            2 | 3 => {
                lensbench_gui_base::num::parse_num(t, &v.name)?;
                if col == 2 {
                    v.lo = t.into();
                } else {
                    v.hi = t.into();
                }
            }
            4 => {
                v.configs = self.states.typed(self.sys, t)?;
            }
            _ => return Err(String::new()),
        }
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full { self.names.clone() } else { Vec::new() },
            true,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        self.vars.insert(at, VarRow::default());
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.vars.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.vars.swap(a, a + 1);
        true
    }
}

/// 評価関数の項の表の P の列の数（種類の鍵のいちばん多い数）
pub fn par_cols() -> usize {
    TERM_TYPES.iter().map(|t| keys(t).len()).max().unwrap_or(0)
}

/// 評価関数の項の表（OpticStudio の評価関数エディタのように 行＝項、列＝種類・P1..Pn・重み・構成）。
/// P の列の見出しは今の行の種類の鍵の名前。fold なら P の列を畳んで要約の 1 列にする
pub struct TermSheet<'a> {
    pub terms: &'a mut Vec<TermRow>,
    /// 今の系（面のキーの候補と、今の番号）
    pub sys: &'a pp::Sys,
    /// 並べる状態
    pub states: StateList<'a>,
    /// 足す行の種類
    pub new_ty: &'a str,
    pub npar: usize,
    /// 項ごとの値と評価関数への寄与 [%]（最適化のパネルだけ。None は列を出さない、行の None は値が無い）
    pub vals: Option<&'a [Option<(f64, f64)>]>,
    pub fold: bool,
}

/// 表の列の役
#[derive(Clone, Copy, PartialEq, Debug)]
enum Col {
    Type,
    /// P1..Pn（0 始まり）
    Par(usize),
    /// 畳んだ P の列の要約（target を除く）
    Summary,
    /// 畳んだときの target（畳まずに出す）
    Target,
    Weight,
    Config,
    Value,
    Contrib,
}

impl TermSheet<'_> {
    fn col(&self, col: usize) -> Col {
        let np = if self.fold { 2 } else { self.npar };
        match col {
            0 => Col::Type,
            1 if self.fold => Col::Summary,
            2 if self.fold => Col::Target,
            c if c <= np => Col::Par(c - 1),
            // たたんだ表では、値を目標の隣に（幅の狭い区画で右へ隠れない）
            c if self.fold && self.vals.is_some() => {
                [Col::Value, Col::Weight, Col::Config, Col::Contrib][(c - np - 1).min(3)]
            }
            c => [Col::Weight, Col::Config, Col::Value, Col::Contrib][(c - np - 1).min(3)],
        }
    }
    fn key(&self, row: usize, i: usize) -> Option<(&'static str, KeyKind)> {
        keys(&self.terms.get(row)?.ty).get(i).copied()
    }
}

/// 行の P の値の要約（「field 1 · wave 2」。target は別の列なので除く。コメントの行は文）
pub fn summary(t: &TermRow) -> String {
    if t.ty == "comment" {
        return t.get("text").to_string();
    }
    keys(&t.ty)
        .iter()
        .filter(|(k, _)| *k != "target")
        .filter_map(|(k, _)| {
            let v = t.get(k).trim();
            (!v.is_empty()).then(|| format!("{k} {v}"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 面のキー k の値 v のセル: 候補は面の名前（名前の無い面は番号）、説明は今の番号
fn face_cell(sys: &pp::Sys, k: &str, v: String) -> Cell {
    let items = (sys.surfs.iter().enumerate())
        .map(|(j, s)| {
            let d = match s.1.trim() {
                "" => trf("Surface {}", &[&j]),
                c => format!("{} · {c}", trf("Surface {}", &[&j])),
            };
            (point(sys, j).unwrap_or_else(|| j.to_string()), d)
        })
        .collect();
    let tip = match face_no(sys, &v) {
        Some(j) => format!("{k} · {}", trf("Surface {}", &[&j])),
        None => k.to_string(),
    };
    let c = Cell::list(v.clone(), items, true).tip(tip);
    pp::flagged(c, sys, At::Face, &v)
}

/// 鍵の値が書けるか（空は既定の値）
fn check_key(k: &str, kind: KeyKind, v: &str) -> Result<(), String> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(());
    }
    let ok = match kind {
        KeyKind::Num => v.parse::<f64>().is_ok(),
        KeyKind::Int => v.parse::<u64>().is_ok(),
        KeyKind::Field => v.parse::<u64>().is_ok() || pair(v).is_some(),
        KeyKind::Pair => pair(v).is_some(),
        KeyKind::Choice(o) => o.contains(&v),
        KeyKind::ChoiceOrJson(o) => {
            o.contains(&v)
                || serde_json::from_str::<serde_json::Value>(v).is_ok_and(|x| x.is_object())
        }
        KeyKind::Bool => v == "true" || v == "false",
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(trf("Value of {}: {}", &[&k, &v]))
    }
}

impl Sheet for TermSheet<'_> {
    fn rows(&self) -> usize {
        self.terms.len()
    }
    fn cols(&self) -> usize {
        (if self.fold { 2 } else { self.npar }) + if self.vals.is_some() { 5 } else { 3 }
    }
    fn header(&self, col: usize, cur: Option<usize>) -> String {
        match self.col(col) {
            Col::Type => tr("Type").into(),
            Col::Weight => tr("Weight").into(),
            Col::Config => tr("State").into(),
            Col::Value => tr("Value").into(),
            Col::Contrib => tr("% Contrib").into(),
            Col::Summary => tr("Parameters").into(),
            Col::Target => "target".into(),
            Col::Par(i) => match cur.and_then(|r| self.key(r, i)) {
                Some((k, _)) => k.into(),
                None => format!("P{}", i + 1),
            },
        }
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        match self.col(col) {
            Col::Par(i) => trf("Parameter {} of the current row's term type", &[&(i + 1)]),
            Col::Summary => tr("The parameters of each term (show the parameter columns to edit them)").into(),
            Col::Value => tr("Value of the term at the last Evaluate or Optimize (after optimizing). With a target it is the quantity itself, otherwise √Σr²").into(),
            Col::Contrib => tr("Share of the merit function: weight × Σ residual² of the term over the sum of all terms").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        match self.col(col) {
            Col::Type => 90.0,
            Col::Summary => 180.0,
            Col::Value => 66.0,
            _ => 54.0,
        }
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let t = &self.terms[row];
        let comment = t.ty == "comment";
        match self.col(col) {
            Col::Type => {
                let items = TERM_TYPES
                    .iter()
                    .map(|x| (x.to_string(), type_hint(x).to_string()))
                    .collect();
                Cell::list(t.ty.clone(), items, false).tip(type_hint(&t.ty))
            }
            Col::Summary if comment => Cell::text(t.get("text")).tip(tr("Comment")),
            Col::Summary => {
                let s = summary(t);
                Cell::text(s.clone()).tip(s).ro(Some(
                    tr("Show the parameter columns to edit the parameters").into(),
                ))
            }
            _ if comment && col > 1 => Cell::empty(),
            Col::Target => match keys(&t.ty).iter().find(|(k, _)| *k == "target") {
                Some(_) => Cell::num(t.get("target").to_string()).tip("target"),
                None => Cell::empty(),
            },
            Col::Weight => Cell::num(t.weight.clone()).hint("1"),
            c @ (Col::Value | Col::Contrib) => {
                let v = self.vals.and_then(|v| v.get(row).copied().flatten());
                let text = match v {
                    Some((x, _)) if c == Col::Value => fmt_g(x),
                    Some((_, c)) => format!("{c:.3}"),
                    None => String::new(),
                };
                Cell::num(text).hint("—").ro(Some(String::new()))
            }
            Col::Config => {
                let listed = self.states.names(self.sys);
                let text = states_shown(&listed, &t.config);
                // 空なら 1 番目の状態
                let first = listed.first().map_or("—", String::as_str);
                Cell::list(text, state_choices(&listed, self.sys), true)
                    .hint(first)
                    .tip(tr("State it is evaluated in: a name, or a number from 1 in the list of states (empty = the first one)"))
            }
            Col::Par(i) => {
                let Some((k, kind)) = self.key(row, i) else {
                    return Cell::empty();
                };
                let v = t.get(k).to_string();
                if comment {
                    return Cell::text(v).overflow().tip(tr("Comment"));
                }
                let c = match kind {
                    KeyKind::Num => Cell::num(v),
                    KeyKind::Int => Cell::int(v),
                    KeyKind::Face => return face_cell(self.sys, k, v),
                    KeyKind::Bool => Cell::boolean(v == "true"),
                    KeyKind::Choice(o) => Cell::list(
                        v,
                        o.iter().map(|x| (x.to_string(), String::new())).collect(),
                        false,
                    ),
                    KeyKind::ChoiceOrJson(o) => Cell::list(
                        v,
                        o.iter()
                            .map(|x| {
                                let what = Projection::formula_of(x).unwrap_or_default();
                                (x.to_string(), what.to_string())
                            })
                            .collect(),
                        true,
                    ),
                    _ => Cell::text(v),
                };
                c.tip(k)
            }
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let c = self.col(col);
        let t = &mut self.terms[row];
        let v = text.trim();
        match c {
            Col::Type => {
                if !TERM_TYPES.contains(&v) {
                    return Err(trf("Unknown term type {}", &[&v]));
                }
                // 種類を変えると鍵を作り直す（ウェイト・構成と、新しい種類にもある target は残す）
                if t.ty != v {
                    let mut n = TermRow::new(v);
                    n.weight = std::mem::take(&mut t.weight);
                    n.config = std::mem::take(&mut t.config);
                    let target = t.get("target").to_string();
                    if !target.is_empty() && keys(v).iter().any(|(k, _)| *k == "target") {
                        n.set("target", &target);
                    }
                    *t = n;
                }
            }
            Col::Summary if t.ty == "comment" => t.set("text", text),
            Col::Summary | Col::Value | Col::Contrib => return Err(String::new()),
            Col::Weight | Col::Config | Col::Target if t.ty == "comment" => {
                return Err(String::new())
            }
            Col::Target => {
                let Some((k, kind)) = keys(&t.ty).iter().copied().find(|(k, _)| *k == "target")
                else {
                    return Err(String::new());
                };
                check_key(k, kind, v)?;
                t.set(k, v);
            }
            Col::Weight => {
                lensbench_gui_base::num::parse_num(v, tr("Weight"))?;
                t.weight = v.into();
            }
            Col::Config => {
                if v.contains(',') {
                    return Err(trf("{} is not one of the states", &[&v]));
                }
                t.config = self.states.typed(self.sys, v)?;
            }
            Col::Par(i) => {
                let Some((k, kind)) = keys(&t.ty).get(i).copied() else {
                    return Err(String::new());
                };
                // コメントの文は前後の空白も残す
                if kind == KeyKind::Text && t.ty == "comment" {
                    t.set(k, text);
                    return Ok(());
                }
                check_key(k, kind, v)?;
                t.set(k, v);
            }
        }
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            TERM_TYPES
                .iter()
                .filter(|_| full)
                .map(|x| (x.to_string(), type_hint(x).to_string()))
                .collect(),
            false,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        let ty = if self.new_ty.is_empty() {
            "paraxial"
        } else {
            self.new_ty
        };
        self.terms.insert(at, TermRow::new(ty));
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) -> Result<(), String> {
        self.terms.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.terms.swap(a, a + 1);
        true
    }
}

/// 評価関数の値・寄与の字（仮数 6 桁の指数）
pub fn fmt_g(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    format!("{x:.6e}")
}
