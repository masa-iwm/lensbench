//! 群の反転（[`lensbench_project::ReversedNames`]）に、設定の行を付いて行かせる。行ごとに、名前と、符号の変わる範囲・目標を一緒に
//! 直す。直し方の決まっていない行は変えずに、名前に印 [`GONE`] を付けて回せなくする（黙って別の量を見ない）。戻すと印が外れる

use lensbench_project::ReversedNames;
use serde_json::{Map, Value};

use super::follow::GONE;
use super::opt::{keys, KeyKind, OptSet, TermRow};
use super::refs::{extra_tol, json_term, list, one, term, At, Visit};
use super::sets::SetMuts;
use super::tol::catalog::FIELDS;
use super::tol::TolRow;

type Res = Result<(), String>;

/// 反転 1 回
pub struct Flip<'a> {
    pub names: &'a ReversedNames,
    /// 元に戻す（names は戻すときの直し方）
    pub undo: bool,
}

/// 名前 s の、印の付く所（`L1:0`・`L1` の後）と、付いている印の数。中のブロックを指さなければ None
fn marks(names: &ReversedNames, s: &str) -> Option<(usize, usize)> {
    let count = |i: usize| s[i..].chars().take_while(|c| *c == GONE).count();
    // 印の付いた id（`L1?:0`）は、印を外した名前で探す
    let plain: String = s.chars().filter(|c| *c != GONE).collect();
    let id = names.inside(&plain)?.0.len();
    if count(id) > 0 {
        return Some((id, count(id)));
    }
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let at = match s[id..].strip_prefix(':') {
        Some(t) => id + 1 + digits(t),
        None => id,
    };
    Some((at, count(at)))
}

impl Flip<'_> {
    /// 行 row（中の名前は each で見る）を act で直す。変わったか
    pub fn row<T: Clone + PartialEq>(
        &self,
        row: &mut T,
        each: impl Fn(&mut T, &mut Visit<'_>),
        act: impl Fn(&mut T) -> Res,
    ) -> bool {
        let (mut any, mut marked) = (false, false);
        each(row, &mut |_, s| {
            if let Some((_, n)) = marks(self.names, s) {
                any = true;
                marked |= n > 0;
            }
            None
        });
        if !any {
            return false;
        }
        let old = row.clone();
        if !marked && act(row).is_ok() {
            return *row != old;
        }
        *row = old.clone();
        each(row, &mut |_, s| {
            let (at, n) = marks(self.names, s)?;
            let (head, tail) = s.split_at(at);
            match (self.undo, n) {
                (false, _) => Some(format!("{head}{GONE}{tail}")),
                (true, 0) => None,
                (true, _) => Some(format!("{head}{}", &tail[GONE.len_utf8()..])),
            }
        });
        *row != old
    }

    /// 変数の行（名前と範囲の字）
    fn var(&self, name: &mut String, lo: &mut String, hi: &mut String) -> bool {
        let mut row = [name.clone(), lo.clone(), hi.clone()];
        let done = self.row(
            &mut row,
            |r, f| one(At::Param, &mut r[0], f),
            |r| {
                let keys = ["name", "lo", "hi"];
                let mut v = Value::Object(texts(keys.iter().copied().zip(r.iter())));
                self.names.var(&mut v)?;
                for (k, s) in keys.iter().zip(r) {
                    *s = text(&v[*k]);
                }
                Ok(())
            },
        );
        [*name, *lo, *hi] = row;
        done
    }

    fn term(&self, t: &mut TermRow) -> bool {
        self.row(t, term, |t| {
            let kind = |ty: &str, k: &str| keys(ty).iter().find(|x| x.0 == k).map(|x| x.1);
            let mut m = Map::new();
            m.insert("type".into(), t.ty.clone().into());
            for (k, s) in &t.vals {
                let v = match kind(&t.ty, k) {
                    Some(KeyKind::JsonList) => serde_json::from_str(&format!("[{s}]")).ok(),
                    Some(KeyKind::Json) => serde_json::from_str(s).ok(),
                    _ => None,
                };
                m.insert(k.clone(), v.unwrap_or_else(|| s.clone().into()));
            }
            let old = m.clone();
            self.names.term(&mut m)?;
            for (k, v) in &m {
                if old.get(k) == Some(v) {
                    continue;
                }
                let s = match v {
                    Value::Array(_) => {
                        let s = v.to_string();
                        s[1..s.len() - 1].to_string()
                    }
                    Value::Object(_) => v.to_string(),
                    v => text(v),
                };
                t.set(k, &s);
            }
            for k in old.keys().filter(|k| !m.contains_key(*k)) {
                t.set(k, "");
            }
            Ok(())
        })
    }

    fn opt(&self, o: &mut OptSet) -> bool {
        let mut done = false;
        for v in &mut o.vars {
            done |= self.var(&mut v.name, &mut v.lo, &mut v.hi);
        }
        for t in &mut o.terms {
            done |= self.term(t);
        }
        for (k, glass) in [("glass.surfaces", true), ("best_asphere.surfaces", false)] {
            if let Some(s) = o.set.get_mut(k) {
                done |= self.faces(s, &|x| self.names.listed(x, glass));
            }
        }
        done
    }

    /// カンマ区切りの面の並び
    fn faces(&self, s: &mut String, to: &dyn Fn(&str) -> Result<String, String>) -> bool {
        let each = |s: &mut String, f: &mut Visit<'_>| list(At::Face, s, f);
        self.row(s, each, |s| {
            let new: Result<Vec<String>, String> = s.split(',').map(|x| to(x.trim())).collect();
            *s = new?.join(", ");
            Ok(())
        })
    }

    fn tol(&self, r: &mut TolRow) -> bool {
        self.row(
            r,
            |r, f| list(At::Param, &mut r.param, f),
            |r| {
                let keys = [("param", &r.param), ("lo", &r.lo), ("hi", &r.hi)];
                let mut m = texts(keys.into_iter().chain([("scale", &r.scale)]));
                m.insert("relative".into(), r.relative.into());
                self.names.tolerance(&mut m)?;
                let get = |k: &str| m.get(k).map(text).unwrap_or_default();
                (r.param, r.lo, r.hi, r.scale) = (get("param"), get("lo"), get("hi"), get("scale"));
                Ok(())
            },
        )
    }

    /// 面 1 つを指す字
    pub fn surface(&self, s: &mut String) -> bool {
        let to = |s: &str| (self.names.surface(s)).unwrap_or_else(|| Ok(s.to_string()));
        self.row(
            s,
            |s, f| one(At::Face, s, f),
            |s| {
                *s = to(s)?;
                Ok(())
            },
        )
    }

    /// カンマ区切りの、面を指す字
    pub fn surfaces(&self, s: &mut String) -> bool {
        self.faces(s, &|x| {
            self.names.surface(x).unwrap_or_else(|| Ok(x.to_string()))
        })
    }

    /// 値を見るだけのパラメータの名前
    pub fn param(&self, s: &mut String) -> bool {
        self.row(
            s,
            |s, f| one(At::Param, s, f),
            |s| {
                if let Some(x) = self.names.param(s) {
                    *s = x?.0;
                }
                Ok(())
            },
        )
    }

    /// 項の JSON
    pub fn json(&self, v: &mut Value) -> bool {
        self.row(v, json_term, |v| match v {
            Value::Object(o) => self.names.term(o),
            _ => Ok(()),
        })
    }
}

/// 欄の字の表（空の欄は書かない）
fn texts<'a>(rows: impl Iterator<Item = (&'a str, &'a String)>) -> Map<String, Value> {
    rows.filter(|x| !x.1.trim().is_empty())
        .map(|(k, s)| (k.to_string(), Value::String(s.clone())))
        .collect()
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// 実行の設定の全部
pub(super) fn sets(s: &mut SetMuts<'_>, t: &Flip<'_>) -> bool {
    let mut done = t.opt(s.opt);
    for v in &mut s.zoom.vars {
        done |= t.var(&mut v.name, &mut v.lo, &mut v.hi);
    }
    done |= t.names.ratios(&mut s.focus.vars);
    for v in &mut s.focus.vars {
        done |= t.var(&mut v.name, &mut v.lo, &mut v.hi);
    }
    for r in &mut s.tol.tols {
        done |= t.tol(r);
    }
    // 後の空気の間隔の公差は、反転の後は別の要素の後ろの間隔になる
    let space = FIELDS.iter().position(|x| x.0 == "space");
    for l in &mut s.tol.lenses {
        done |= t.row(
            l,
            |l, f| one(At::Lens, &mut l.name, f),
            |l| {
                let own = space.is_some_and(|i| !l.fields[i].trim().is_empty());
                own.then_some(()).map_or(Ok(()), |()| Err(l.name.clone()))
            },
        );
    }
    if let Some(Value::Array(a)) = s.tol.extra.get_mut("tols") {
        for x in a {
            done |= t.row(x, extra_tol, |x| match x {
                Value::Object(o) => t.names.tolerance(o),
                _ => Ok(()),
            });
        }
    }
    if let Some(Value::Object(m)) = s.tol.extra.get_mut("lenses") {
        done |= t.row(
            m,
            |m, f| {
                *m = std::mem::take(m)
                    .into_iter()
                    .map(|(n, v)| (f(At::Lens, &n).unwrap_or(n), v))
                    .collect();
            },
            |m| {
                let own =
                    |x: (&String, &Value)| t.names.inside(x.0).is_some() && !x.1["space"].is_null();
                m.iter()
                    .any(own)
                    .then_some(())
                    .map_or(Ok(()), |()| Err(String::new()))
            },
        );
    }
    done |= t.opt(&mut s.tol.opt);
    let swap = &mut *s.swap;
    for v in swap.vars.iter_mut().chain(&mut swap.state_vars) {
        done |= t.var(&mut v.name, &mut v.lo, &mut v.hi);
    }
    for x in &mut swap.starts {
        done |= t.row(
            x,
            |x, f| {
                *x = std::mem::take(x)
                    .into_iter()
                    .map(|(n, v)| (f(At::Param, &n).unwrap_or(n), v))
                    .collect();
            },
            |x| {
                let mut m = x.iter().map(|(k, v)| (k.clone(), (*v).into())).collect();
                t.names.start(&mut m)?;
                *x = m
                    .into_iter()
                    .filter_map(|(k, v)| Some((k, v.as_f64()?)))
                    .collect();
                Ok(())
            },
        );
    }
    for x in &mut swap.terms {
        done |= t.term(x);
    }
    done
}
