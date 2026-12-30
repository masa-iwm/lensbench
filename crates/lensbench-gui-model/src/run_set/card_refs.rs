//! 結果のカード（とゴースト探索の設定）の解析の引数の中で、系の面・要素・空気を指す所。実行の設定と同じく名前で持ち
//! （[`super::follow`]）、並べ替えても同じ面の結果を出す

use lensbench_core::system::{ImageAt, SurfSel};
use lensbench_docedit::conditions::{Conds, IMAGE_KEY};
use lensbench_gui_base::argform::{value_text, ArgSpec};
use lensbench_gui_base::i18n::trf;
use lensbench_project::report_layout::{ReportItem, ReportLayout};
use serde_json::{Map, Value};

use super::flip::Flip;
use super::follow::GONE;
use super::refs::{json_term, list, one, At, Visit};
use super::rows::{self, RowVisit};

/// 引数の値の形
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    /// 面 1 つ
    Face,
    /// 面の並び（カンマ区切り）
    Faces,
    /// パラメータの名前
    Param,
    /// メリットファンクションの項の JSON
    Term,
    /// 像面を置く所（`image_at`。面は `surface`）
    ImageAt,
}

/// 型では分からない、系を指す引数（解析、引数の名前、値の形）。面・面の並びは引数の型で分かる（拡張の解析も）
pub const UNTYPED: &[(&str, &str, Arg)] = &[
    ("universal-plot", "term", Arg::Term),
    ("universal-plot", "x", Arg::Param),
    ("universal-plot", "y", Arg::Param),
];

/// 解析 1 つの、系を指す引数（名前と値の形）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    at: Vec<(String, Arg)>,
    /// 視野・波長・状態の行を指す引数
    rows: Vec<(String, rows::Kind)>,
}

impl Args {
    /// 解析 cmd（引数の一覧 specs）の
    pub fn of(cmd: &str, specs: &[ArgSpec]) -> Args {
        let kind = |s: &ArgSpec| match s.ty.as_str() {
            "surface" => Some(Arg::Face),
            "surfaces" => Some(Arg::Faces),
            _ => (UNTYPED.iter())
                .find(|x| x.0 == cmd && x.1 == s.name)
                .map(|x| x.2),
        };
        let hit = |s: &ArgSpec| Some((s.name.clone(), kind(s)?));
        let term = |s: &ArgSpec| (kind(s) == Some(Arg::Term)).then_some(rows::Kind::Term);
        let row = |s: &ArgSpec| Some((s.name.clone(), rows::arg_kind(s).or_else(|| term(s))?));
        let image = (crate::ext::takes(cmd).image).then(|| (IMAGE_KEY.to_owned(), Arg::ImageAt));
        Args {
            at: specs.iter().filter_map(hit).chain(image).collect(),
            rows: specs.iter().filter_map(row).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty() && self.rows.is_empty()
    }

    /// 引数 key の値の形（系を指さなければ None）
    pub fn get(&self, key: &str) -> Option<Arg> {
        self.at.iter().find(|x| x.0 == key).map(|x| x.1)
    }

    /// 引数 key の欄の字 s の、系を指す所を見る
    pub fn text(&self, key: &str, s: &mut String, f: &mut Visit<'_>) {
        match self.get(key) {
            Some(Arg::Face) => one(At::Face, s, f),
            Some(Arg::Faces) => list(At::Face, s, f),
            Some(Arg::Param) => one(At::Param, s, f),
            Some(Arg::Term) => {
                let Ok(old) = serde_json::from_str::<Value>(s) else {
                    return;
                };
                let mut new = old.clone();
                json_term(&mut new, f);
                if new != old {
                    *s = new.to_string();
                }
            }
            Some(Arg::ImageAt) | None => {}
        }
    }

    /// 引数 m（JSON の値）の、系を指す所を見る
    pub fn values(&self, m: &mut Map<String, Value>, f: &mut Visit<'_>) {
        for (key, v) in m.iter_mut() {
            let Some(kind) = self.get(key) else {
                continue;
            };
            match v {
                Value::Object(_) if kind == Arg::Term => json_term(v, f),
                Value::Object(o) if kind == Arg::ImageAt => {
                    if let Some(x) = o.get_mut("surface") {
                        value(x, f);
                    }
                }
                Value::Array(a) if kind == Arg::Faces => a.iter_mut().for_each(|x| value(x, f)),
                Value::Number(_) if kind != Arg::Term => value(v, f),
                Value::String(s) => self.text(key, s, f),
                _ => {}
            }
        }
    }

    /// 引数 key の欄の字 s の、視野・波長・状態の行を指す所を見る
    pub fn row_text(&self, key: &str, s: &mut String, f: &mut RowVisit<'_>) {
        if let Some((_, k)) = self.rows.iter().find(|x| x.0 == key) {
            k.text(s, f);
        }
    }

    /// 引数 m（JSON の値）の、視野・波長・状態の行を指す所を見る
    pub fn row_values(&self, m: &mut Map<String, Value>, f: &mut RowVisit<'_>) {
        for (key, v) in m.iter_mut() {
            if let Some((_, k)) = self.rows.iter().find(|x| x.0 == *key) {
                k.value(v, f);
            }
        }
    }

    /// 引数 m を、群の反転に付いて行かせる。変わったか
    pub fn flip(&self, m: &mut Map<String, Value>, t: &Flip<'_>) -> bool {
        let mut done = false;
        for (key, v) in m.iter_mut() {
            let Some(kind) = self.get(key) else {
                continue;
            };
            match v {
                Value::Object(_) if kind == Arg::Term => done |= t.json(v),
                Value::Object(o) if kind == Arg::ImageAt => {
                    if let Some(Value::String(s)) = o.get_mut("surface") {
                        done |= t.surface(s);
                    }
                }
                Value::Array(a) if kind == Arg::Faces => {
                    for x in a {
                        if let Value::String(s) = x {
                            done |= t.surface(s);
                        }
                    }
                }
                Value::String(s) => done |= self.flip_text(key, s, t),
                _ => {}
            }
        }
        done
    }

    /// 引数 key の欄の字 s を、群の反転に付いて行かせる。変わったか
    pub fn flip_text(&self, key: &str, s: &mut String, t: &Flip<'_>) -> bool {
        match self.get(key) {
            Some(Arg::Face) => t.surface(s),
            Some(Arg::Faces) => t.surfaces(s),
            Some(Arg::Param) => t.param(s),
            Some(Arg::Term) => {
                let Ok(mut v) = serde_json::from_str::<Value>(s) else {
                    return false;
                };
                let done = t.json(&mut v);
                if done {
                    *s = v.to_string();
                }
                done
            }
            Some(Arg::ImageAt) | None => false,
        }
    }

    /// 引数 m が、文書から無くなった物（印 [`GONE`] の付いた名前）を指していれば、回さずに出す理由
    pub fn gone(&self, m: &Map<String, Value>) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut lost: Vec<String> = Vec::new();
        self.values(&mut m.clone(), &mut |_, s| {
            if s.contains(GONE) {
                lost.push(s.to_string());
            }
            None
        });
        lost.extend(rows::gone(&self.rows, m));
        let note = || {
            trf(
                "The settings point at what is no longer in the system: {}",
                &[&lost.join(", ")],
            )
        };
        (!lost.is_empty()).then(note)
    }
}

/// 条件 c（帯か、カードに留めた値）の、像面を置く面を見る
pub fn conds(c: &mut Conds, f: &mut Visit<'_>) {
    if let Some(a) = &mut c.image {
        if let Some(n) = f(At::Face, &a.surface.to_string()) {
            a.surface = SurfSel::from(n.as_str());
        }
    }
}

/// 条件 c の像面を置く面を、群の反転に付いて行かせる。変わったか
pub fn flip_conds(c: &mut Conds, t: &Flip<'_>) -> bool {
    let Some(ImageAt { surface, .. }) = &mut c.image else {
        return false;
    };
    let mut s = surface.to_string();
    let done = t.surface(&mut s);
    if done {
        *surface = SurfSel::from(s.as_str());
    }
    done
}

/// 面 1 つの値（番号か名前）
fn value(v: &mut Value, f: &mut Visit<'_>) {
    if let Some(n) = f(At::Face, value_text(v).trim()) {
        *v = Value::String(n);
    }
}

/// レポートの並び l の解析を、群の反転に付いて行かせる。変わったか
pub fn flip_report(l: &mut ReportLayout, args: &dyn Fn(&str) -> Args, t: &Flip<'_>) -> bool {
    let mut done = false;
    for x in &mut l.items {
        if let ReportItem::Analysis(a) = x {
            done |= args(&a.name).flip(&mut a.params, t);
        }
    }
    done
}

/// レポートの並び l の解析の、系を指す所を見る。args は解析の [`Args`]
pub fn report(l: &mut ReportLayout, args: &dyn Fn(&str) -> Args, f: &mut Visit<'_>) {
    for x in &mut l.items {
        if let ReportItem::Analysis(a) = x {
            args(&a.name).values(&mut a.params, f);
        }
    }
}

/// レポートの並び l の解析の、視野・波長・状態の行を指す所を見る
pub fn report_rows(l: &mut ReportLayout, args: &dyn Fn(&str) -> Args, f: &mut RowVisit<'_>) {
    for x in &mut l.items {
        if let ReportItem::Analysis(a) = x {
            args(&a.name).row_values(&mut a.params, f);
        }
    }
}
