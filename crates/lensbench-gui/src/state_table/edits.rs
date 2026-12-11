//! 多重構成の表の編集（[`McEdit`]）: 文書の操作にして当て、できなければ組合せに当てる

use super::{apply_picks, picks, Cx, FaceNow, Item, Val, View};
use crate::combo::Combo;
use crate::combo_tree::Loc;
use serde_json::Value;

/// 表の編集のうち文書を変えるもの。窓を描いた後に当てる側が文書の操作にして当て（[`McEdit::ops`]）、操作に
/// できなければ組合せに当てる（[`McEdit::apply_combo`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum McEdit {
    /// 行の、状態（None は基本）の値
    Set(Item, Option<String>, Val),
    /// 行の、状態の値をやめる
    Clear(Item, String),
    /// 状態を足す（from の値を写す・after のすぐ後に。省くと最後）
    AddState {
        name: String,
        from: Option<String>,
        after: Option<String>,
    },
    /// 状態を d だけ動かす（列の入れ替え）
    MoveState(String, isize),
    RemoveState(String),
    /// 状態の名前を変える（名前は確かめてある）
    RenameState(String, String),
}

impl McEdit {
    /// 組合せに当てる（前の当て方）。値を変えたらピックアップの先にも当てる
    pub(crate) fn apply_combo(&self, c: &mut Combo, view: &View, now: FaceNow) {
        let cx = Cx {
            now,
            cache: &view.base_cache,
        };
        match self {
            McEdit::Set(it, st, v) => it.set(c, st.as_deref(), v.clone(), &cx),
            McEdit::Clear(it, n) => it.clear_cx(c, n, &cx),
            McEdit::AddState { name, from, after } => {
                c.add_state(name, from.as_deref());
                if let Some(a) = after.as_deref().filter(|a| Some(*a) != from.as_deref()) {
                    c.place_state_after(name, a);
                }
            }
            McEdit::MoveState(n, d) => {
                c.move_state(n, *d);
            }
            McEdit::RemoveState(n) => c.remove_state(n),
            McEdit::RenameState(a, b) => {
                let _ = c.rename_state(a, b);
            }
        }
        apply_picks(c, &view.base_cache, now);
    }

    /// 文書 t の操作（組合せ c は行の場所を id に引くため）。操作にできなければ None
    pub(crate) fn ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
    ) -> Option<Result<Vec<lensbench_project::doc_ops::DocOp>, String>> {
        use lensbench_combo::doc_edit as de;
        use lensbench_project::doc_ops::DocOp;
        // 多重構成のピックアップは値を変えるたびに組合せの上で当てる
        if picks::any(c) || t.states.iter().any(|s| !s.picks.is_empty()) {
            return None;
        }
        let id = |l: &Loc| {
            c.get(l)
                .map(|p| p.id().to_string())
                .filter(|i| !i.is_empty())
        };
        let ops = match self {
            McEdit::Set(Item::On(l), st, Val::Bool(b)) => {
                de::on_ops(t, &id(l)?, st.as_deref(), Some(*b))?
            }
            McEdit::Clear(Item::On(l), n) => de::on_ops(t, &id(l)?, Some(n), None)?,
            McEdit::Set(Item::Air(l), st, Val::Num(x)) => {
                de::air_ops(t, &id(l)?, st.as_deref(), Some(x.max(0.0)))?
            }
            McEdit::Clear(Item::Air(l), n) => de::air_ops(t, &id(l)?, Some(n), None)?,
            McEdit::Set(Item::Shift(g), Some(n), Val::Num(x)) => shift_ops(t, c, *g, n, Some(*x))?,
            McEdit::Clear(Item::Shift(g), n) => shift_ops(t, c, *g, n, None)?,
            McEdit::AddState { name, from, after } => vec![DocOp::AddState {
                state: name.clone(),
                from: from.clone(),
                after: after.clone(),
            }],
            McEdit::MoveState(n, d) => {
                let mut names = c.state_list();
                let Some(i) = names.iter().position(|x| x == n) else {
                    return Some(Ok(Vec::new()));
                };
                let j = i as isize + d;
                if j < 0 || j as usize >= names.len() {
                    return Some(Ok(Vec::new()));
                }
                names.remove(i);
                let j = j as usize;
                vec![DocOp::MoveState {
                    state: n.clone(),
                    after: j.checked_sub(1).map(|k| names[k].clone()),
                }]
            }
            McEdit::RemoveState(n) => vec![DocOp::RemoveState { state: n.clone() }],
            McEdit::RenameState(a, b) => vec![DocOp::RenameState {
                state: a.clone(),
                to: b.clone(),
            }],
            _ => return None,
        };
        Some(Ok(ops))
    }
}

/// 群 g（組合せの群の番号）の状態 n の移動を x にする操作（None はやめる）。名前の無い群・文書に無い群は None
fn shift_ops(
    t: &lensbench_project::Project,
    c: &Combo,
    g: usize,
    n: &str,
    x: Option<f64>,
) -> Option<Vec<lensbench_project::doc_ops::DocOp>> {
    let d = c.groups().into_iter().nth(g)?;
    if d.anon || lensbench_project::doc_ops::find_block(&t.blocks, &d.name).is_none() {
        return None;
    }
    let mut f = serde_json::Map::new();
    f.insert("shift".into(), x.map_or(Value::Null, Value::from));
    Some(vec![lensbench_project::doc_ops::DocOp::SetState {
        state: n.to_string(),
        block: Some(d.name.clone()),
        fields: f,
    }])
}
