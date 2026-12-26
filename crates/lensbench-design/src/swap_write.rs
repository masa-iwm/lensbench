//! 差し替え探索の変数の値を、プロジェクトのどこ（基本の値・状態の値）に書くか
//!
//! 共通の変数は、回したどの状態でも同じ値で解いている。値を変えている状態（`states[].set`・`states[].system`）には基本の値が
//! 届かないので、その状態の値にも書く。ほかの行から写している値（ピックアップ）には書かず、書いた後に [`holds`] で確かめる。

use crate::swap::SwapVar;
use lensbench_project::rows::front;
use lensbench_project::value_at::{SystemAt, ValueAt};
use lensbench_project::{Project, State};

/// 物体距離の項目の名前
const OBJECT: &str = "object_distance";

/// 1 つの変数の値を書く所
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    /// 基本の値に書くか
    pub base: bool,
    /// 値に書く状態の名前
    pub states: Vec<String>,
}

impl Written {
    /// プロジェクト p の行 at に、状態 used（光束の名前でもよい）で回した変数の値を書く所。state は状態ごとの変数の状態
    pub fn of(p: &Project, used: &[String], state: Option<&str>, at: &ValueAt) -> Written {
        if let Some(n) = state {
            let states = p.state_of(n).map(|s| s.name.clone()).into_iter().collect();
            return Written {
                base: false,
                states,
            };
        }
        let mut w = Written {
            base: used.is_empty(),
            states: Vec::new(),
        };
        for n in used {
            match p.state_of(n).filter(|s| changes(s, at)) {
                Some(s) if picks(s, at) => {}
                Some(s) if w.states.contains(&s.name) => {}
                Some(s) => w.states.push(s.name.clone()),
                None => w.base = true,
            }
        }
        // どの状態も値を写しているだけなら、写す元の基本に書く
        w.base |= w.states.is_empty();
        w
    }
}

/// 状態・光束 name の系が行 at の値を基本から読むか（状態が変えても写してもいない）
pub fn follows_base(p: &Project, name: &str, at: &ValueAt) -> bool {
    !p.state_of(name).is_some_and(|s| changes(s, at))
}

/// 状態 s が行 at をほかの行から写しているか
fn picks(s: &State, at: &ValueAt) -> bool {
    s.picks.iter().any(|k| k.to == *at)
}

/// 状態 s が行 at の値を基本から変えているか
fn changes(s: &State, at: &ValueAt) -> bool {
    let set = match at {
        ValueAt::Item(i) => (s.set.get(&i.block)).is_some_and(|m| m.contains_key(&i.item)),
        ValueAt::System(x) => s.system.contains_key(&x.system),
        ValueAt::Face(_) => false,
    };
    set || picks(s, at)
}

/// 変数の値を書いた後のプロジェクト p で、回したどの状態でも、読んだ値 read が変数 v の値になっているか
pub fn holds(
    p: &Project,
    used: &[String],
    v: &SwapVar,
    read: impl Fn(&Project) -> Option<f64>,
) -> bool {
    // 物体面の厚さは名前の空気だけの値を持たない
    let Some(want) = v.own() else {
        return false;
    };
    let same = |q: &Project| read(q).is_some_and(|x| (x - want).abs() <= 1e-9 * (1.0 + want.abs()));
    let state = |n: &str| p.with_state(n).is_ok_and(|q| same(&q));
    match &v.state {
        Some(n) => state(n),
        None if used.is_empty() => same(p),
        None => used.iter().all(|n| state(n)),
    }
}

/// 物体面から最初の面までの長さ（有限の物体で、展開しなくても決まるとき）
pub fn object_length(p: &Project) -> Option<f64> {
    Some(p.object_distance? + front(p)?)
}

/// 物体面から最初の面までを x にする物体距離: (基本の値, 状態ごとの値)。最初の面の前の長さは状態で違うことがあるので、
/// 基本の値では合わない状態には、その状態の値にする。前の長さが決まらなければ None
#[allow(clippy::type_complexity)]
pub fn object_writes(
    p: &Project,
    used: &[String],
    state: Option<&str>,
    x: f64,
) -> Option<(Option<f64>, Vec<(String, f64)>)> {
    let at = ValueAt::System(SystemAt {
        system: OBJECT.into(),
    });
    let w = Written::of(p, used, state, &at);
    let need = |n: &str| Some(x - front(&p.with_state(n).ok()?)?);
    let mut states = Vec::new();
    for n in &w.states {
        states.push((n.clone(), need(n)?));
    }
    if !w.base {
        return Some((None, states));
    }
    let mut base: Option<f64> = None;
    for n in used {
        let s = p.state_of(n);
        if s.is_some_and(|s| changes(s, &at)) {
            continue;
        }
        let d = need(n)?;
        match (base, s) {
            (Some(b), Some(s)) if (d - b).abs() > 1e-12 * (1.0 + b.abs()) => {
                states.push((s.name.clone(), d));
            }
            (Some(_), _) => {}
            (None, _) => base = Some(d),
        }
    }
    let base = match base {
        Some(b) => b,
        None => x - front(p)?,
    };
    Some((Some(base), states))
}
