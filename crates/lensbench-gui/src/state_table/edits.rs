//! 多重構成の表の編集（[`McEdit`]）: 文書の操作にして当て、できなければ組合せに当てる

use super::{apply_picks, picks, Cx, FaceNow, Item, Val, View};
use crate::combo::Combo;
use crate::combo_tree::Loc;
use lensbench_combo::sys_parts::SysParts;
use serde_json::Value;

/// 編集の文書の操作と、窓が同じ編集を当てた組合せ（あれば当てる側が合わせる代わりに使う）
pub(crate) type EditOps = (Vec<lensbench_project::doc_ops::DocOp>, Option<Combo>);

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
    /// 編集する行
    fn item(&self) -> Option<&Item> {
        match self {
            McEdit::Set(it, ..) | McEdit::Clear(it, _) => Some(it),
            _ => None,
        }
    }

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
        view: &View,
        now: FaceNow,
    ) -> Option<Result<EditOps, String>> {
        use lensbench_combo::doc_edit as de;
        use lensbench_project::doc_ops::DocOp;
        // 多重構成のピックアップは値を変えるたびに組合せの上で当てる
        if picks::any(c) || t.states.iter().any(|s| !s.picks.is_empty()) {
            return None;
        }
        // 文書のブロックの id（要素が持つ id。組合せが付けた id は文書に無い）
        let id = |l: &str| {
            c.loc_of(l)
                .and_then(|x| c.get(&x))
                .filter(|p| p.id() == l)
                .map(|_| l.to_string())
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
                    return Some(Ok((Vec::new(), None)));
                };
                let j = i as isize + d;
                if j < 0 || j as usize >= names.len() {
                    return Some(Ok((Vec::new(), None)));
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
            McEdit::Set(_, Some(n), _) | McEdit::Clear(_, n) => {
                let (ops, a) = self.state_cell_ops(t, c, n, view, now)?;
                return Some(Ok((ops, Some(a))));
            }
            _ => return None,
        };
        Some(Ok((ops, None)))
    }

    /// 状態 n の列のほかの行: 組合せの写しに当て（当てた写しも返す）、状態 n の値（組合せは書いたまま持つ）の差を `set_state` にする。
    /// 要素・空気の id が付く（文書に無い id を指す）・ほかの状態が変わる・値の無い「状態の系の値を使う」の印だけが
    /// 変わる編集は None
    fn state_cell_ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        n: &str,
        view: &View,
        now: FaceNow,
    ) -> Option<(Vec<lensbench_project::doc_ops::DocOp>, Combo)> {
        use lensbench_project::doc_ops::DocOp;
        let cx = Cx {
            now,
            cache: &view.base_cache,
        };
        let mut a = c.clone();
        match self {
            McEdit::Set(it, _, v) => it.set(&mut a, Some(n), v.clone(), &cx),
            McEdit::Clear(it, _) => it.clear_cx(&mut a, n, &cx),
            _ => return None,
        }
        let names = c.state_list();
        if a.state_list() != names
            || names
                .iter()
                .filter(|x| *x != n)
                .any(|x| a.state_ref(x) != c.state_ref(x))
        {
            return None;
        }
        let (x, y) = (c.state_ref(n)?, a.state_ref(n)?);
        if a.sys_own() != c.sys_own() {
            // 印が付いても、状態が系の値を持てば文書から同じに読める
            let keys = crate::combo::state_sys::SNAP_KEYS;
            let gone = c.sys_own().difference(a.sys_own()).next().is_some();
            if gone || !keys.iter().any(|k| y.system.contains_key(*k)) {
                return None;
            }
        }
        let diff = |p: &serde_json::Map<String, Value>, q: &serde_json::Map<String, Value>| {
            let mut f = serde_json::Map::new();
            for (k, v) in q {
                if p.get(k) != Some(v) {
                    f.insert(k.clone(), v.clone());
                }
            }
            for k in p.keys().filter(|k| !q.contains_key(*k)) {
                f.insert(k.clone(), Value::Null);
            }
            f
        };
        let empty = serde_json::Map::new();
        let obj = |v: Option<&Value>| v.and_then(Value::as_object).cloned().unwrap_or_default();
        let mut ops = Vec::new();
        let mut push = |k: &String, f: serde_json::Map<String, Value>| -> Option<()> {
            if !f.is_empty() {
                lensbench_project::doc_ops::find_block(&t.blocks, k)?;
                ops.push(DocOp::SetState {
                    state: n.to_string(),
                    block: Some(k.clone()),
                    fields: f,
                });
            }
            Some(())
        };
        // 組合せが書いたまま持つ値のうち変わった id。要素とその空気の値は文書に書く形で比べる
        let mut raw: std::collections::BTreeSet<&String> = x
            .set
            .keys()
            .chain(y.set.keys())
            .filter(|k| x.set.get(*k) != y.set.get(*k))
            .collect();
        if !raw.is_empty() {
            let locs: Vec<Loc> = match self.item().and_then(Item::id) {
                Some(id) => c.loc_of(id).into_iter().collect(),
                None => c.all(),
            };
            let airs = c.air_ids();
            for l in locs {
                let (p, q) = (c.elem_state_doc(&l, n), a.elem_state_doc(&l, n));
                let keys: std::collections::BTreeSet<String> =
                    p.keys().chain(q.keys()).cloned().collect();
                for k in &keys {
                    push(k, diff(&obj(p.get(k)), &obj(q.get(k))))?;
                }
                if let Some(e) = c.get(&l) {
                    raw.retain(|k| {
                        !keys.contains(*k)
                            && *k != e.id()
                            && !airs.iter().any(|(m, x)| *m == l && x == *k)
                    });
                }
            }
            // 残り: 名前のある群の値（書いたまま）。ほかは操作にしない
            for k in raw {
                if !c.groups().iter().any(|g| &g.name == k) {
                    return None;
                }
                push(
                    k,
                    diff(
                        x.set.get(k).unwrap_or(&empty),
                        y.set.get(k).unwrap_or(&empty),
                    ),
                )?;
            }
        }
        let f = diff(&c.state_project(n), &a.state_project(n));
        if !f.is_empty() {
            ops.push(DocOp::SetState {
                state: n.to_string(),
                block: None,
                fields: f,
            });
        }
        Some((ops, a))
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
    lensbench_project::doc_ops::find_block(&t.blocks, &d.name)?;
    let mut f = serde_json::Map::new();
    f.insert("shift".into(), x.map_or(Value::Null, Value::from));
    Some(vec![lensbench_project::doc_ops::DocOp::SetState {
        state: n.to_string(),
        block: Some(d.name.clone()),
        fields: f,
    }])
}
