//! 組合せの窓の上の並び（状態を足す・消す、群の役割・移動、BS の経路）の編集を、文書（[`Project`]）の操作にする。
//! 状態は名前、群は群のブロックの id で指す。状態を選ぶのは見え方（[`crate`] の外の `GuiView::state`）で、ここでは扱わない

use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde_json::{Map, Value};

#[cfg(feature = "combination")]
use crate::combo::Combo;
#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;

/// 上の並びの編集 1 つ
#[derive(Debug, Clone, PartialEq)]
pub enum BarEdit {
    /// 空の状態を最後に足す
    AddState(String),
    /// 状態を消す
    RemoveState(String),
    /// BS の経路を path に（state があればその状態の経路で、None は基本に従う。基本の空は各 BS の既定）
    Path {
        state: Option<String>,
        path: Option<String>,
    },
    /// 群 group の役割を role に（`zoom`・`focus`・`fixed`、空は無し）
    GroupRole { group: String, role: String },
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

/// 編集 e を文書 p の操作にする。状態の経路は基本と同じなら書かない（基本に従う。組合せの書き出しと同じ）
pub fn bar_ops(p: &Project, e: &BarEdit) -> Vec<DocOp> {
    match e {
        BarEdit::AddState(n) => vec![DocOp::AddState {
            state: n.clone(),
            from: None,
            after: None,
        }],
        BarEdit::RemoveState(n) => vec![DocOp::RemoveState { state: n.clone() }],
        BarEdit::Path { state: None, path } => {
            let path = path.clone().unwrap_or_default();
            let mut ops = vec![DocOp::SetProject {
                fields: one(
                    "path",
                    if path.is_empty() {
                        Value::Null
                    } else {
                        Value::from(path.as_str())
                    },
                ),
            }];
            // 新しい基本と同じ経路の状態は基本に従う形に
            ops.extend(
                p.states
                    .iter()
                    .filter(|s| state_path(s) == Some(path.as_str()))
                    .map(|s| DocOp::SetState {
                        state: s.name.clone(),
                        block: None,
                        fields: one("path", Value::Null),
                    }),
            );
            ops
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
        }],
    }
}

/// 文書 p の状態の名前（並びの順）
pub fn state_names(p: &Project) -> Vec<String> {
    p.states.iter().map(|s| s.name.clone()).collect()
}

/// 編集 e を組合せ c に当てる（前の当て方。照合の試験に）
#[cfg(feature = "combination")]
pub fn bar_on_combo(c: &mut Combo, e: &BarEdit) {
    match e {
        BarEdit::AddState(n) => c.push_state(n),
        BarEdit::RemoveState(n) => c.remove_state(n),
        BarEdit::Path { state: None, path } => c.set_path(path.as_deref().unwrap_or_default()),
        BarEdit::Path {
            state: Some(n),
            path,
        } => c.set_state_path(n, path.clone()),
        BarEdit::GroupRole { group, role } => {
            if let Some(g) = c.group_mut(group) {
                g.role = role.clone();
            }
        }
        BarEdit::GroupShift {
            group,
            state: None,
            x,
        } => {
            if let Some(g) = c.group_mut(group) {
                g.shift = *x;
            }
        }
        BarEdit::GroupShift {
            group,
            state: Some(n),
            x,
        } => {
            if let Some(gi) = c.groups().iter().position(|g| g.name == *group) {
                c.set_group_state_shift(gi, n, Some(*x));
            }
        }
    }
}
