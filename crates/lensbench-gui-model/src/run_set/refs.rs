//! 実行の設定（最適化・公差・差し替え・ズーム）の中で、系の面・要素・空気を指す所を 1 つの道でたどる: 面の番号を名前に直す
//! （[`Refs::to_blocks`]）、id の変更・面の追加と削除を追う（[`super::follow`]）、無くなった物を指す所を探す（[`SetMuts::lost`]）

use lensbench_docedit::runs::RunKind;
use serde_json::Value;

use super::flip::Flip;
use super::follow::GONE;
use super::names::Sys;
use super::opt::{keys, KeyKind, OptSet, TermRow};
use super::rows::{self, RowAt, RowVisit};
use super::sets::{SetMuts, KINDS};
use super::var_names::{point, to_block};

/// 指し方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// パラメータの名前（`2.r`・`L1:0.r`・`A1.t`・`G1.shift`）
    Param,
    /// 面（`2`・`L1:0`・`image`）
    Face,
    /// 要素・群の id
    Block,
    /// 公差の玉（ブロックの id か、並びの順の `lens1` …）
    Lens,
}

/// 指す所の字を見て、替えるなら新しい字を返す
pub type Visit<'a> = dyn FnMut(At, &str) -> Option<String> + 'a;

/// 字 s を見て、替える。替えたか
pub(super) fn one(at: At, s: &mut String, f: &mut Visit<'_>) {
    if s.trim().is_empty() {
        return;
    }
    if let Some(n) = f(at, s.trim()) {
        *s = n;
    }
}

/// カンマ区切りの並び s
pub(super) fn list(at: At, s: &mut String, f: &mut Visit<'_>) {
    let mut hit = false;
    let parts: Vec<String> = (s.split(','))
        .map(|p| match f(at, p.trim()).filter(|_| !p.trim().is_empty()) {
            Some(n) => {
                hit = true;
                let lead = &p[..p.len() - p.trim_start().len()];
                format!("{lead}{n}")
            }
            None => p.to_string(),
        })
        .collect();
    if hit {
        *s = parts.join(",");
    }
}

/// 項の JSON（`spread` の `term`・`calc` の `args` の中の項も）
pub(super) fn json_term(v: &mut Value, f: &mut Visit<'_>) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| json_term(x, f)),
        Value::Object(o) => {
            let ty = o.get("type").and_then(Value::as_str).unwrap_or_default();
            let ty = ty.to_string();
            for (k, x) in o.iter_mut() {
                let Some(at) = key_at(&ty, k) else {
                    if ty != "plugin" && matches!(x, Value::Object(_) | Value::Array(_)) {
                        json_term(x, f);
                    }
                    continue;
                };
                let text = match &*x {
                    Value::String(s) => s.trim().to_string(),
                    Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                if let Some(n) = f(at, &text) {
                    *x = Value::String(n);
                }
            }
        }
        _ => {}
    }
}

/// 種類 ty の項のキー k の値が指す物
fn key_at(ty: &str, k: &str) -> Option<At> {
    if ty == "param" && k == "name" {
        return Some(At::Param);
    }
    let kind = keys(ty).iter().find(|x| x.0 == k)?.1;
    (kind == KeyKind::Face).then_some(At::Face)
}

pub(super) fn term(t: &mut TermRow, f: &mut Visit<'_>) {
    let ty = t.ty.clone();
    for (k, s) in &mut t.vals {
        if let Some(at) = key_at(&ty, k) {
            one(at, s, f);
            continue;
        }
        let kind = keys(&ty).iter().find(|x| x.0 == k).map(|x| x.1);
        // プラグインの引数・入力は、中の数が面かどうか分からない
        let args = kind == Some(KeyKind::JsonList);
        if ty == "plugin" || !(args || kind == Some(KeyKind::Json)) {
            continue;
        }
        let text = if args { format!("[{s}]") } else { s.clone() };
        let Ok(old) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let mut new = old.clone();
        json_term(&mut new, f);
        if new != old {
            let text = new.to_string();
            *s = match args {
                true => text[1..text.len() - 1].to_string(),
                false => text,
            };
        }
    }
}

/// 最適化の設定（公差の補償子と評価関数も）
fn opt(o: &mut OptSet, f: &mut Visit<'_>) {
    for v in &mut o.vars {
        one(At::Param, &mut v.name, f);
    }
    for t in &mut o.terms {
        term(t, f);
    }
    for k in ["glass.surfaces", "best_asphere.surfaces"] {
        if let Some(s) = o.set.get_mut(k) {
            list(At::Face, s, f);
        }
    }
}

/// 欄で表せずに JSON のまま持つ個別の公差
pub(super) fn extra_tol(t: &mut Value, f: &mut Visit<'_>) {
    if let Some(Value::String(s)) = t.get_mut("param") {
        list(At::Param, s, f);
    }
    let many = t.get_mut("params").and_then(Value::as_array_mut);
    for x in many.into_iter().flatten() {
        if let Value::String(s) = x {
            one(At::Param, s, f);
        }
    }
}

/// 系の面・要素・空気を指す所を持つ物（実行の設定・結果のカード）
pub trait Refs {
    /// 指す所を全部見る（同じ物なら、いつも同じ順）
    fn each(&mut self, f: &mut Visit<'_>);

    /// 視野・波長・状態の行を指す所を全部見る（同じ物なら、いつも同じ順）。states は文書の状態の名前の並び
    fn rows(&mut self, states: &[String], f: &mut RowVisit<'_>);

    /// 群の反転に付いて行かせる（名前と、一緒に符号の変わる値）。変わったか
    fn flip(&mut self, t: &Flip<'_>) -> bool;

    /// 面の番号（`2.r`・`2`）と並びの順の玉の名前（`lens1`）で指す所の字（系が組めたら [`Self::to_blocks`] で直す物）。
    /// 動かない物体面（0）は入らない
    fn numbered(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.each(&mut |at, s| {
            if is_numbered(at, s) {
                out.push(s.to_string());
            }
            None
        });
        out
    }

    /// 面の番号・並びの順の玉の名前で指す所を、今の系 sys の名前に直す（並びが変わっても同じ所を指す）。直したか
    fn to_blocks(&mut self, sys: &Sys) -> bool {
        let mut done = false;
        self.each(&mut |at, s| {
            let n = named(sys, at, s)?;
            done = true;
            Some(n)
        });
        done
    }
}

impl Refs for SetMuts<'_> {
    fn each(&mut self, f: &mut Visit<'_>) {
        for k in KINDS {
            self.refs(k, f);
        }
    }

    fn rows(&mut self, states: &[String], f: &mut RowVisit<'_>) {
        for k in KINDS {
            self.row_refs(k, states, f);
        }
    }

    fn flip(&mut self, t: &Flip<'_>) -> bool {
        super::flip::sets(self, t)
    }
}

impl SetMuts<'_> {
    /// 種類 k の設定の、系の面・要素・空気を指す所を全部見る
    pub fn refs(&mut self, k: RunKind, f: &mut Visit<'_>) {
        match k {
            RunKind::Optimize => opt(self.opt, f),
            RunKind::Zoom => {
                for v in &mut self.zoom.vars {
                    one(At::Param, &mut v.name, f);
                }
            }
            RunKind::FocusCurve => {
                for v in &mut self.focus.vars {
                    one(At::Param, &mut v.name, f);
                }
            }
            RunKind::Tolerance => {
                let t = &mut *self.tol;
                for r in &mut t.tols {
                    list(At::Param, &mut r.param, f);
                }
                for l in &mut t.lenses {
                    one(At::Lens, &mut l.name, f);
                }
                for g in &mut t.groups {
                    one(At::Block, &mut g.name, f);
                }
                if let Some(v) = t.extra.get_mut("tols") {
                    (v.as_array_mut().into_iter().flatten()).for_each(|t| extra_tol(t, f));
                }
                if let Some(Value::Object(m)) = t.extra.get_mut("lenses") {
                    *m = std::mem::take(m)
                        .into_iter()
                        .map(|(n, v)| (f(At::Lens, &n).unwrap_or(n), v))
                        .collect();
                }
                opt(&mut t.opt, f);
            }
            RunKind::Swap => {
                let s = &mut *self.swap;
                for r in &mut s.slots {
                    one(At::Block, &mut r.block, f);
                }
                for v in s.vars.iter_mut().chain(&mut s.state_vars) {
                    one(At::Param, &mut v.name, f);
                }
                for x in &mut s.starts {
                    *x = std::mem::take(x)
                        .into_iter()
                        .map(|(n, v)| (f(At::Param, &n).unwrap_or(n), v))
                        .collect();
                }
                for t in &mut s.terms {
                    term(t, f);
                }
            }
            RunKind::Thermal | RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {}
        }
    }

    /// 種類 k の設定の、視野・波長・状態の行を指す所を全部見る（[`Refs::rows`]）
    pub fn row_refs(&mut self, k: RunKind, states: &[String], f: &mut RowVisit<'_>) {
        match k {
            RunKind::Optimize => rows::opt(self.opt, states, f),
            RunKind::Zoom => rows::zoom(self.zoom, f),
            RunKind::FocusCurve => rows::focus(self.focus, f),
            RunKind::Tolerance => rows::opt(&mut self.tol.opt, states, f),
            RunKind::Swap => rows::swap(self.swap, states, f),
            RunKind::Thermal | RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {}
        }
    }

    /// 種類 k の設定のうち、今の文書に無い物を指す字（同じ字は 1 つ）
    pub fn lost(&mut self, k: RunKind, sys: &Sys) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        self.refs(k, &mut |at, s| {
            if sys.lost(at, s) && !out.iter().any(|x| x == s) {
                out.push(s.to_string());
            }
            None
        });
        self.row_refs(k, &[], &mut |at, s| {
            let l = rows::label(at, s);
            if at != RowAt::StateRow && s.contains(GONE) && !out.contains(&l) {
                out.push(l);
            }
            None
        });
        out
    }
}

/// 字 s の面の番号（パラメータの名前なら `.` の前）
fn number(at: At, s: &str) -> Option<usize> {
    match at {
        At::Param => s.rsplit_once('.')?.0.trim().parse().ok(),
        At::Face => s.trim().parse().ok(),
        At::Block | At::Lens => None,
    }
}

/// 並びの順の玉の名前（`lens1`、パラメータなら `lens1.tx`）を (名前, 残り) に
fn auto(at: At, s: &str) -> Option<(&str, &str)> {
    let i = match at {
        At::Param => s.find('.')?,
        At::Lens => s.len(),
        At::Face | At::Block => return None,
    };
    let (n, rest) = s.split_at(i);
    let k = n.strip_prefix("lens")?;
    (!k.is_empty() && k.bytes().all(|b| b.is_ascii_digit())).then_some((n, rest))
}

/// 並びの順の間隔の厚さ（`d1.t`。`d0` は前の絞りの後の間隔で、並べ替えても変わらない）の間隔の名前
fn gap(at: At, s: &str) -> Option<&str> {
    let n = s.strip_suffix(".t").filter(|_| at == At::Param)?;
    let k: usize = n.strip_prefix('d')?.parse().ok()?;
    (k > 0).then_some(n)
}

fn is_numbered(at: At, s: &str) -> bool {
    number(at, s).is_some_and(|j| j > 0) || auto(at, s).is_some() || gap(at, s).is_some()
}

/// 面の番号・並びの順の玉の名前で指す字 s を、系 sys の名前に（もう名前か、名前の無い面なら None）
pub fn named(sys: &Sys, at: At, s: &str) -> Option<String> {
    if let Some((n, rest)) = auto(at, s) {
        let l = sys.autos.iter().find(|l| l.auto == n)?;
        // 光束が 2 回以上通る玉の lens1.tx は 1 回分の面だけを動かすので、玉の全部を動かす名前には直さない
        return (at == At::Lens || l.once).then(|| format!("{}{rest}", l.block));
    }
    if let Some(g) = gap(at, s).and_then(|n| sys.gaps.iter().find(|g| g.0 == n)) {
        return Some(format!("{}.t", g.1));
    }
    match at {
        At::Param => to_block(sys, s),
        At::Face => point(sys, number(at, s)?),
        At::Block | At::Lens => None,
    }
}
