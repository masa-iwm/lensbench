//! 群の役割・移動と BS の経路の編集を、文書（[`Project`]）の操作にする。
//! 状態は名前、群は群のブロックの id で指す。状態を選ぶのは見え方（[`crate`] の外の `GuiView::state`）で、ここでは扱わない

use lensbench_project::doc_ops::DocOp;
use lensbench_project::{BeamRole, Project};
use serde_json::{json, Map, Value};

/// 編集 1 つ
#[derive(Debug, Clone, PartialEq)]
pub enum BarEdit {
    /// BS の経路を path に（state があればその状態の経路で、None は基本に従う。基本の空は各 BS の既定）。基本を変えても、
    /// 自分の経路を持つ状態・光束のある文書では、状態・光束の実際の経路は変えない
    Path {
        state: Option<String>,
        path: Option<String>,
    },
    /// 光束 beam だけの経路を path に（空は各 BS の既定、None は光束の状態か基本に従う）
    BeamPath { beam: String, path: Option<String> },
    /// 群 group の役割を role に（`zoom`・`focus`・`fixed`、空は無し）
    GroupRole { group: String, role: String },
    /// 群を系に入れるか（state の値、None は基本）
    GroupOn {
        group: String,
        state: Option<String>,
        on: bool,
    },
    /// 群を外したときの残し方（基本。air なら同じ長さの空気で残す）
    GroupOff { group: String, air: bool },
    /// 群 group の移動を x mm に（state があればその状態の値）
    GroupShift {
        group: String,
        state: Option<String>,
        x: f64,
    },
}

fn one(k: &str, v: Value) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(k.into(), v);
    m
}

/// 状態 s の経路（無ければ None）
fn state_path(s: &lensbench_project::State) -> Option<&str> {
    s.system.get("path").and_then(Value::as_str)
}

/// 基本の経路を `to` にする操作。
///
/// 自分の経路を持つ状態・光束（迷光を除く）のある文書は、干渉計の腕のように経路の違いに意味がある。基本に従っていた状態・
/// 光束も一緒に動くと、2 本の腕が黙って同じ経路になるので、それまでの経路を書いて止める。
/// 新しい基本と同じ経路になる状態は、値を消して基本に従う形にする
fn base_path_ops(p: &Project, to: &str) -> Vec<DocOp> {
    let was = p.path.as_deref().unwrap_or_default();
    let owned = p.states.iter().any(|s| state_path(s).is_some())
        || (p.beams.iter()).any(|b| b.path.is_some() && b.role != Some(BeamRole::Stray));
    let mut fields = one(
        "path",
        if to.is_empty() {
            Value::Null
        } else {
            Value::from(to)
        },
    );
    if owned && was != to {
        let mut v = p.beams.clone();
        // 状態のある光束は、下で止める状態の経路に従う
        for b in (v.iter_mut()).filter(|b| b.path.is_none() && b.state.is_none()) {
            b.path = Some(was.to_string());
        }
        if v != p.beams {
            fields.insert("beams".into(), json!(v));
        }
    }
    let mut ops = vec![DocOp::SetProject { fields, rows: None }];
    for s in &p.states {
        let own = state_path(s);
        let keep = own.or(owned.then_some(was)).filter(|x| *x != to);
        if keep != own {
            ops.push(DocOp::SetState {
                state: s.name.clone(),
                block: None,
                fields: one("path", keep.map_or(Value::Null, Value::from)),
                rows: None,
            });
        }
    }
    ops
}

/// 編集 e を文書 p の操作にする。状態の経路は基本と同じなら書かない（基本に従う。組合せの書き出しと同じ）
pub fn bar_ops(p: &Project, e: &BarEdit) -> Vec<DocOp> {
    match e {
        BarEdit::Path { state: None, path } => {
            base_path_ops(p, path.as_deref().unwrap_or_default())
        }
        BarEdit::BeamPath { beam, path } => {
            let mut v = p.beams.clone();
            for b in v.iter_mut().filter(|b| b.name == *beam) {
                b.path.clone_from(path);
            }
            vec![DocOp::SetProject {
                fields: one("beams", json!(v)),
                rows: None,
            }]
        }
        BarEdit::Path {
            state: Some(n),
            path,
        } => {
            let base = p.path.clone().unwrap_or_default();
            let v = path
                .clone()
                .filter(|x| *x != base)
                .map_or(Value::Null, Value::from);
            vec![DocOp::SetState {
                state: n.clone(),
                block: None,
                fields: one("path", v),
                rows: None,
            }]
        }
        BarEdit::GroupRole { group, role } => vec![DocOp::SetBlock {
            block: group.clone(),
            fields: one(
                "role",
                if role.is_empty() {
                    Value::Null
                } else {
                    Value::from(role.as_str())
                },
            ),
        }],
        BarEdit::GroupOn { group, state, on } => {
            crate::doc_edit::on_ops(p, group, state.as_deref(), Some(*on)).unwrap_or_default()
        }
        BarEdit::GroupOff { group, air } => vec![DocOp::SetBlock {
            block: group.clone(),
            fields: one(
                "off",
                if *air {
                    Value::from("air")
                } else {
                    Value::Null
                },
            ),
        }],
        BarEdit::GroupShift {
            group,
            state: None,
            x,
        } => vec![DocOp::SetBlock {
            block: group.clone(),
            fields: one("shift", Value::from(*x)),
        }],
        BarEdit::GroupShift {
            group,
            state: Some(n),
            x,
        } => vec![DocOp::SetState {
            state: n.clone(),
            block: Some(group.clone()),
            fields: one("shift", Value::from(*x)),
            rows: None,
        }],
    }
}

/// 文書 p の状態の名前（並びの順）
pub fn state_names(p: &Project) -> Vec<String> {
    p.states.iter().map(|s| s.name.clone()).collect()
}
