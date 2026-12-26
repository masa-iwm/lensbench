//! マルチコンフィグの表の編集（[`McEdit`]）: 文書の操作にして当てる（操作にできない形は断る）

use super::{picks, FaceNow, Item, McRead, Val, View};
use crate::lens_data::{glass_name, GlassChoice, Row as LdRow};
use lensbench_docedit::gui_view::GuiView;

/// 編集の文書の操作と、変わった見え方
pub type EditOps = (Vec<lensbench_project::doc_ops::DocOp>, Option<GuiView>);

/// 表の編集のうち文書を変えるもの。窓を描いた後に当てる側が文書の操作にして当てる（[`McEdit::ops`]）
#[derive(Debug, Clone, PartialEq)]
pub enum McEdit {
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
    /// 行の、状態の値を元（[`picks::Src`]）× 倍率 ＋ オフセットにする（None はピックアップを外す）
    Pick(Item, String, Option<(picks::Src, f64, f64)>),
    /// 行を足す: どの状態も今の値を持つ（面の行。ほかの行は見え方の足した行だけ）
    AddRow(Item),
    /// 行を消す: どの状態の値も基本の値に戻し、行のピックアップも外す（コメント行は含まない）
    RemoveRows(Vec<Item>),
    /// 今の状態（None は基本）にする（見え方）
    Current(Option<String>),
    /// コメント行を足す（見え方。状態が無ければ構成を 2 つ足す）
    AddComment,
    /// コメント行（番号）を消す（見え方。後ろの行の番号が詰まる）
    RemoveComments(Vec<usize>),
    /// 表の行の並びをこの順にする（見え方）
    Order(Vec<Item>),
    /// 状態を写し、行 rows をどれもその状態のピックアップにした状態をその右に足す
    WithPicks(String, Vec<Item>),
}

impl McEdit {
    /// 待っている間に文書の名前が `steps` で付け替わった: 同じ要素の行を指す
    pub fn rename(&mut self, steps: &[(String, String)]) {
        let rename = |it: &mut Item| it.rename(steps);
        match self {
            McEdit::Set(it, ..)
            | McEdit::Clear(it, _)
            | McEdit::Pick(it, ..)
            | McEdit::AddRow(it) => rename(it),
            McEdit::RemoveRows(l) | McEdit::Order(l) | McEdit::WithPicks(_, l) => {
                l.iter_mut().for_each(rename);
            }
            _ => {}
        }
    }

    /// 面の材料を書く編集なら、値を文書に入れる名前（[`glass_name`]。文書のガラスカタログに無いガラスは
    /// `名前@カタログ`）にする。カタログに無いガラスは断る理由。材料を書く編集なら true
    pub fn name_glass(&mut self, glasses: &[GlassChoice], rows: &[LdRow]) -> Result<bool, String> {
        match self {
            McEdit::Set(Item::Face(f), _, Val::Text(t)) if f.field == "material" => {
                *t = glass_name(t, glasses, rows)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// 状態の列を足す・消す・名前を変える編集の後の見え方（足した状態を今の状態にし、写した状態のコメントと「状態だけの値を使う」の印を写す）。見え方が変わら
    /// ない編集は None
    pub fn view_after(&self, v: &GuiView, c: &dyn McRead) -> Option<GuiView> {
        let mut v = v.clone();
        let add = |v: &mut GuiView, name: &str, from: Option<&str>| {
            if let Some(f) = from.filter(|f| c.states().iter().any(|x| x == f)) {
                for m in &mut v.mc_comments {
                    if let Some(t) = m.values.get(f).cloned() {
                        m.values.insert(name.to_string(), t);
                    }
                }
                if v.sys_own.contains(f) {
                    v.sys_own.insert(name.to_string());
                }
            }
            v.set_state(Some(name.to_string()));
        };
        match self {
            McEdit::AddState { name, from, .. } => add(&mut v, name, from.as_deref()),
            McEdit::WithPicks(n, _) => add(&mut v, &super::free_state_name(c, n), Some(n)),
            McEdit::RemoveState(n) => {
                for m in &mut v.mc_comments {
                    m.values.remove(n);
                }
                v.sys_own.remove(n);
                if v.state.as_deref() == Some(n) {
                    v.state = None;
                }
            }
            McEdit::RenameState(a, b) => {
                for m in &mut v.mc_comments {
                    if let Some(t) = m.values.remove(a) {
                        m.values.insert(b.clone(), t);
                    }
                }
                if v.sys_own.remove(a) {
                    v.sys_own.insert(b.clone());
                }
                if v.state.as_deref() == Some(a) {
                    v.state = Some(b.clone());
                }
            }
            _ => return None,
        }
        Some(v)
    }

    /// 見え方の編集（今の状態・コメント行・行の並び）: 文書の操作（コメント行を足すときに足す状態）と、編集した
    /// 見え方 v。見え方の編集でなければ None
    pub fn view_edit(
        &self,
        v: &GuiView,
        c: &dyn McRead,
    ) -> Option<(Vec<lensbench_project::doc_ops::DocOp>, GuiView)> {
        use lensbench_project::doc_ops::DocOp;
        let mut v = v.clone();
        let mut ops = Vec::new();
        match self {
            McEdit::Current(s) => v.set_state(s.clone()),
            McEdit::AddComment => {
                // 状態が無ければ構成を 2 つ足す（組合せの add_comment と同じ）
                if c.states().is_empty() {
                    ops.push(DocOp::AddState {
                        state: "State 1".into(),
                        from: None,
                        after: None,
                    });
                    ops.push(DocOp::AddState {
                        state: "State 2".into(),
                        from: Some("State 1".into()),
                        after: None,
                    });
                    v.set_state(Some("State 2".into()));
                }
                v.mc_comments.push(Default::default());
            }
            McEdit::RemoveComments(ks) => {
                // 番号の大きい順に消す（消すと後ろの番号が詰まる）
                let mut ks = ks.clone();
                ks.sort_unstable_by(|a, b| b.cmp(a));
                ks.dedup();
                for k in ks {
                    if k >= v.mc_comments.len() {
                        continue;
                    }
                    v.mc_comments.remove(k);
                    v.mc_order = picks::comment_removed(&v.mc_order, k);
                }
            }
            McEdit::Order(rows) => v.mc_order = picks::order_of(c, rows),
            McEdit::Set(Item::Comment(k), st, Val::Text(t)) => {
                let m = v.mc_comments.get_mut(*k)?;
                match st {
                    // 基本と同じ文は状態の値にしない
                    Some(n) if *t == m.base => {
                        m.values.remove(n);
                    }
                    Some(n) => {
                        m.values.insert(n.clone(), t.clone());
                    }
                    None => m.base.clone_from(t),
                }
            }
            McEdit::Clear(Item::Comment(k), n) => {
                v.mc_comments.get_mut(*k)?.values.remove(n);
            }
            _ => return None,
        }
        Some((ops, v))
    }

    /// 文書 t の操作（組合せ c は群の番号と行の持ち主を引くため、gv は今の見え方）。操作にできなければ None
    /// （文書に無い id の行など。呼ぶ側は断る）
    pub fn ops(
        &self,
        t: &lensbench_project::Project,
        c: &dyn McRead,
        gv: &GuiView,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<EditOps, String>> {
        use lensbench_docedit::doc_edit as de;
        use lensbench_project::doc_ops::{find_block, DocOp};
        if let Some(r) = self.cell_ops(t, c, gv, view, now) {
            return Some(r);
        }
        if let Some(r) = self.row_ops(t, c, gv, view, now) {
            return Some(r);
        }
        // ON/OFF と空気は状態の値（ピックアップの先の値は、文書が状態を当てるときに元から求める）
        let id = |l: &str| find_block(&t.blocks, l).map(|_| l.to_string());
        let ops = match self {
            McEdit::Set(Item::On(l), st, Val::Bool(b)) => {
                de::on_ops(t, &id(l)?, st.as_deref(), Some(*b))?
            }
            McEdit::Clear(Item::On(l), n) => de::on_ops(t, &id(l)?, Some(n), None)?,
            McEdit::Set(Item::Air(l), st, Val::Num(x)) => {
                de::air_ops(t, &id(l)?, st.as_deref(), Some(x.max(0.0)))?
            }
            McEdit::Clear(Item::Air(l), n) => de::air_ops(t, &id(l)?, Some(n), None)?,
            McEdit::AddState { name, from, after } => vec![DocOp::AddState {
                state: name.clone(),
                from: from.clone(),
                after: after.clone(),
            }],
            McEdit::MoveState(n, d) => {
                let mut names: Vec<String> = t.states.iter().map(|s| s.name.clone()).collect();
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
            _ => return None,
        };
        Some(Ok((ops, None)))
    }
}
