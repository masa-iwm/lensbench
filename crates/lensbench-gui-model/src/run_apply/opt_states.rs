//! 状態を並べた最適化の、変数の値を文書のどこ（基本の値・状態の値）に書くか
//!
//! 群の移動と間隔は、値の違う状態ごとの変数に分かれて解かれる。それぞれの値を、効いたどの状態でもその値になる所に書く。ほかの値
//! （面の形・偏心など）は基本の値にだけ書けるので、一部の状態にだけ効く変数・状態が変えている値は断る（回す前に [`refusal`] で）

use std::collections::BTreeMap;

use lensbench_design::swap_write::{follows_base, Written};
use lensbench_design::views::OptimizeView;
use lensbench_docedit::elem::state_changes_shape;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::{self, find_block, DocOp};
use lensbench_project::rows::is_on;
use lensbench_project::turn_edits::turned_ids;
use lensbench_project::value_at::{ItemAt, ValueAt};
use lensbench_project::{face_var, Block, Project};
use serde_json::{json, Map, Value};

use super::opt::{problem_states, result_resets};
use crate::run_set::var_names::motion;

/// 変数の値の書き方
#[derive(Debug, Default, PartialEq)]
pub struct StateValues {
    /// 群の移動・間隔を、基本の値と状態の値に書く操作
    pub ops: Vec<DocOp>,
    /// 今の系を通して書く (名前, 要素の値)
    pub rest: Vec<(String, f64)>,
}

impl StateValues {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty() && self.rest.is_empty()
    }
}

/// 名前 name の指す、状態ごとの値を持てる項目（群の移動・id のある空気の厚さ）
fn item_of(t: &Project, name: &str) -> Option<ItemAt> {
    let (id, k) = name.trim().rsplit_once('.')?;
    let item = match (k, find_block(&t.blocks, id)?) {
        ("shift", Block::Group { .. }) => "shift",
        ("t", Block::Air { .. }) => "t",
        _ => return None,
    };
    Some(ItemAt {
        block: id.into(),
        item: item.into(),
    })
}

/// 状態を当てた文書の並び bs に、要素・空気 id があるか（外した要素の中は無い）
fn there(bs: &[Block], id: &str) -> bool {
    bs.iter().any(|b| {
        is_on(b)
            && (b.id() == id
                || match b {
                    Block::Group { blocks, .. } => there(blocks, id),
                    Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                        .iter()
                        .any(|l| there(l, id)),
                    _ => false,
                })
    })
}

/// 変数の名前 name の指す物が、状態 state の系にあるか（ブロックの名前でなければある）
fn in_state(t: &Project, name: &str, state: &str) -> bool {
    let id = match (motion(name), face_var(name)) {
        (Some((id, _)), _) => id.to_string(),
        (None, Some(f)) => f.block,
        (None, None) => match item_of(t, name) {
            Some(i) => i.block,
            None => return true,
        },
    };
    // 取り込みの中（`T/L`）は、取り込みのブロックで見る
    let id = id.split('/').next().unwrap_or_default();
    t.with_state(state).is_ok_and(|q| there(&q.blocks, id))
}

fn picked(name: &str) -> String {
    trf(
        "Variable {} cannot be put into the system (a state picks this value up from another state)",
        &[&name],
    )
}

/// 状態 on に効き、並べたほかの状態 off に効かない変数 name の結果を、文書 t（見ている状態 shown）に入れられない理由
fn cannot(
    (t, shown): (&Project, Option<&str>),
    name: &str,
    (on, off): (&[&str], &[&str]),
) -> Option<String> {
    if let Some(i) = item_of(t, name) {
        let at = ValueAt::Item(i);
        let picks = |n: &&str| (t.state_of(n)).is_some_and(|s| s.picks.iter().any(|p| p.to == at));
        return on.iter().any(picks).then(|| picked(name));
    }
    if let Some((id, _)) = motion(name) {
        let place = |s: &lensbench_project::State| {
            (s.set.get(id)).is_some_and(|m| m.contains_key("decenter") || m.contains_key("tilt"))
        };
        if t.states.iter().any(place) {
            return Some(trf(
                "{}: the motion can't be applied ({})",
                &[&id, &tr("states change its decenter or tilt")],
            ));
        }
    }
    if let Some(f) = face_var(name) {
        // 面の番号は光が当たる順なので、見ている系と向きの違う状態では別の面
        let turned = |n: &str| turned_ids(t, Some(n)).contains(&f.block);
        let here = shown.is_some_and(turned);
        if on.iter().any(|n| turned(n) != here) {
            return Some(trf(
                "{}: a state reverses this element, so this is another surface than in the system shown (show that state and optimize it alone)",
                &[&name],
            ));
        }
        let changes = |n: &&str| {
            (t.state_of(n))
                .is_some_and(|s| state_changes_shape(t, &s.name, &f.block, f.surface, &f.field))
        };
        if on.len() + off.len() > 1 && on.iter().any(changes) {
            return Some(trf(
                "{}: the states change this value, so the result can't be put into them together (only group shifts and gaps can have a value per state; optimize one state at a time)",
                &[&name],
            ));
        }
    }
    (off.iter().any(|n| in_state(t, name, n))).then(|| {
        trf(
            "{}: only group shifts and gaps can be varied in some of the states (leave its State cell empty)",
            &[&name],
        )
    })
}

/// 最適化の設定 params を文書 t（見ている状態 shown）で回しても、結果を入れられないと分かっている変数の理由（回す前に見る）
pub fn refusal(t: &Project, shown: Option<&str>, params: &Value) -> Option<String> {
    let states = problem_states(params);
    if !of_doc(t, &states) {
        return None;
    }
    (params["vars"].as_array().into_iter().flatten()).find_map(|v| {
        let name = v.as_str().or_else(|| v["name"].as_str())?;
        let name = name.split('=').next().unwrap_or_default().trim();
        let list = v["configs"].as_array();
        let on = |i: usize| list.is_none_or(|c| c.iter().any(|k| k.as_u64() == Some(i as u64 + 1)));
        let (on, off) = split(&states, on);
        // 面の番号の名前は、回し始めるときにブロックの名前に直る
        (!lensbench_docedit::runs::by_number(name))
            .then(|| cannot((t, shown), name, (&on, &off)))?
    })
}

/// 並べた状態 states が、どれも文書 t の状態・光束か（.zmx のコンフィグの番号でない）
fn of_doc(t: &Project, states: &[String]) -> bool {
    let known = |n: &str| t.beam(n).is_some() || t.state_of(n).is_some();
    states.iter().all(|n| known(n))
}

fn split(states: &[String], on: impl Fn(usize) -> bool) -> (Vec<&str>, Vec<&str>) {
    let (a, b): (Vec<_>, Vec<_>) = (states.iter().enumerate()).partition(|(i, _)| on(*i));
    (names(a), names(b))
}

fn names(v: Vec<(usize, &String)>) -> Vec<&str> {
    v.into_iter().map(|x| x.1.as_str()).collect()
}

/// 項目 i を x にする操作: 効いた状態 on のうち、自分の値を持つ状態はその値を、基本に従う状態があれば基本の値を書く。基本に従う
/// 状態が off（並べたのに効かない状態）にもあれば、基本は変えずに on の状態の値にする
fn writes(t: &Project, i: &ItemAt, x: f64, on: &[&str], off: &[&str]) -> Vec<DocOp> {
    let at = ValueAt::Item(i.clone());
    let used: Vec<String> = on.iter().map(|n| n.to_string()).collect();
    let mut to = Written::of(t, &used, None, &at);
    let keep =
        |n: &&str| follows_base(t, n, &at) && in_state(t, &format!("{}.{}", i.block, i.item), n);
    if off.iter().any(keep) {
        to.base = false;
        for n in on.iter().filter(|n| follows_base(t, n, &at)) {
            let s = t.state_of(n).map(|s| s.name.clone());
            to.states.extend(s.filter(|s| !to.states.contains(s)));
        }
    }
    let fields = Map::from_iter([(i.item.clone(), json!(x))]);
    let base = to.base.then(|| DocOp::SetBlock {
        block: i.block.clone(),
        fields: fields.clone(),
    });
    let states = to.states.into_iter().map(|state| DocOp::SetState {
        state,
        block: Some(i.block.clone()),
        fields: fields.clone(),
        rows: None,
    });
    base.into_iter().chain(states).collect()
}

/// 文書 t の項目 i の値
fn read(t: &Project, i: &ItemAt) -> Option<f64> {
    match find_block(&t.blocks, &i.block)? {
        Block::Group { shift, .. } => Some(*shift),
        Block::Air { t, .. } => Some(*t),
        _ => None,
    }
}

/// 最適化の結果 r の変数の値を、文書 t に書く所。states は並べた状態（空は開いている系だけで、shown はその状態）。入れられない
/// 変数があれば理由（一部だけは入れない）
pub fn state_values(
    t: &Project,
    r: &OptimizeView,
    states: &[String],
    shown: Option<&str>,
) -> Result<StateValues, String> {
    let mut out = StateValues::default();
    let listed = !states.is_empty() && of_doc(t, states);
    let mut put: Vec<(&str, ItemAt, f64, Vec<&str>)> = Vec::new();
    for (k, name) in r.names.iter().enumerate() {
        let Some(x) = r.own.get(k).copied().filter(|x| x.is_finite()) else {
            continue;
        };
        let applicable = r.applicable.get(k) != Some(&false);
        let acts = |i: usize| match r.configs.get(k) {
            Some(Some(c)) => c.contains(&(i + 1)),
            _ => true,
        };
        let (on, off) = match listed {
            true => split(states, acts),
            false => (shown.into_iter().collect(), Vec::new()),
        };
        // 開いている系だけの間隔は、面の表と同じ決まりで書く
        let item = item_of(t, name).filter(|i| listed || applicable && i.item == "shift");
        let Some(i) = item else {
            if let Some(why) = listed
                .then(|| cannot((t, shown), name, (&on, &off)))
                .flatten()
            {
                return Err(why);
            }
            if applicable {
                out.rest.push((name.clone(), x));
            }
            continue;
        };
        out.ops.extend(writes(t, &i, x, &on, &off));
        put.push((name, i, x, on));
    }
    // ほかの状態から写している値には届かない
    let now = doc_ops::apply(t, &out.ops)?;
    let mut seen: BTreeMap<&str, Option<Project>> = BTreeMap::new();
    for (name, i, x, on) in put {
        let same = |q: &Project| read(q, &i) == Some(x);
        let holds = match on.is_empty() {
            true => same(&now),
            false => (on.into_iter()).all(|n| {
                let q = seen.entry(n).or_insert_with(|| now.with_state(n).ok());
                q.as_ref().is_some_and(&same)
            }),
        };
        if !holds {
            return Err(picked(name));
        }
    }
    out.rest.extend(result_resets(r));
    Ok(out)
}
