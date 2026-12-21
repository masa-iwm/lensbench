//! 文書の見え方（保存の `gui.view`）: ロックした要素、今の状態・光束、マルチコンフィグの表のコメント行と行の順、
//! 「状態だけの値を使う」の印。文書（ブロック）には出ず、GUI だけが持つ。文書の正と一緒に
//! [`crate::combo_doc::ComboDoc`] が持ち、元に戻すの段・別の窓へ送る形もこれを運ぶ

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::combo::McComment;

/// 見え方。JSON は保存の `gui.view` の形（空の項目は書かない）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct GuiView {
    /// ロックした要素（id、要素の順）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<String>,
    /// 位置もロックした要素（id、要素の順）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lock_place: Vec<String>,
    /// 今の状態（None は基本）。光束を選んでいれば光束の状態（変えるのは [`GuiView::set_state`]・[`GuiView::set_beam`]）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// 今の光束（文書の `beams` の名前、None は選ばない）。図も解析も光束の経路・状態・折り返しで計算する
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam: Option<String>,
    /// マルチコンフィグの表のコメント行
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_comments: Vec<McComment>,
    /// マルチコンフィグの表の行の順（要素の id か None と、行の鍵）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_order: Vec<(Option<String>, String)>,
    /// 自分の系の値を使うと決めた状態（値がまだ無くても）
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub sys_own: BTreeSet<String>,
}

impl GuiView {
    /// 状態を選ぶ（None は基本）。光束の選びは外れる
    pub(crate) fn set_state(&mut self, st: Option<String>) {
        self.state = st;
        self.beam = None;
    }

    /// 文書 p の光束 name を選ぶ（今の状態は光束の状態になる。無い光束なら何もしない）
    pub(crate) fn set_beam(&mut self, p: &lensbench_project::Project, name: &str) {
        if let Some(b) = p.beam(name) {
            self.beam = Some(b.name.clone());
            self.state.clone_from(&b.state);
        }
    }

    /// 計算する系の名前（光束か状態。None は基本。読み込みの `state` に渡す）
    pub(crate) fn shown(&self) -> Option<&str> {
        self.beam.as_deref().or(self.state.as_deref())
    }

    /// 文書 p を今の経路で見た写し（[`lensbench_docedit::beam_doc::on_path`]）
    pub(crate) fn on_path<'a>(
        &self,
        p: &'a lensbench_project::Project,
    ) -> std::borrow::Cow<'a, lensbench_project::Project> {
        lensbench_docedit::beam_doc::on_path(p, self.state.as_deref(), self.beam.as_deref())
    }

    /// 文書の光束が old から q のものに変わった: 名前だけを変えた光束を追い、消えた光束の選びを外し、状態を光束の
    /// 状態に合わせる
    fn settle_beam(&mut self, old: &[String], q: &lensbench_project::Project) {
        let Some(n) = self.beam.take() else {
            return;
        };
        let new: Vec<String> = q.beams.iter().map(|b| b.name.clone()).collect();
        if let Some(n) = lensbench_docedit::beam_doc::follow_name(old, &new, &n) {
            self.set_beam(q, &n);
        }
    }

    /// ロックの並びを文書 q の要素の順にそろえる（ロックを付け外しした順で、同じ見え方が違って見えない）
    fn order_by(&mut self, q: &lensbench_project::Project) {
        fn walk(bs: &Value, out: &mut Vec<String>) {
            for b in bs.as_array().into_iter().flatten() {
                if let Some(id) = b["id"].as_str().filter(|s| !s.is_empty()) {
                    out.push(id.to_string());
                }
                for k in lensbench_project::BLOCK_LISTS {
                    if let Some(sub) = b.pointer(k) {
                        walk(sub, out);
                    }
                }
            }
        }
        let mut ids = Vec::new();
        if let Ok(v) = serde_json::to_value(&q.blocks) {
            walk(&v, &mut ids);
        }
        let at = |x: &String| ids.iter().position(|i| i == x).unwrap_or(usize::MAX);
        for v in [&mut self.locked, &mut self.lock_place] {
            v.sort_by_key(at);
            v.dedup();
        }
    }

    /// 文書 t（見え方を持たない正）に操作 ops を当てた文書と、この見え方をそれに合わせたもの。要素を指す所
    /// （ロック・表の行の順）は文書の操作が `gui.view` と一緒に直す（id を変える・消す・面の番号を付け替える）。
    /// states なら状態の操作（名前を変える・消す・足す）にも合わせる（足した状態を今の状態にし、写した元の状態の
    /// コメント行の値と「状態だけの値」の印を写す）。最後に文書に無い状態を落とす
    pub(crate) fn apply_with(
        &self,
        mut t: lensbench_project::Project,
        ops: &[lensbench_project::doc_ops::DocOp],
        states: bool,
    ) -> Result<(lensbench_project::Project, GuiView), String> {
        use lensbench_project::doc_ops::DocOp;
        let old: Vec<String> = match &self.beam {
            Some(_) => t.beams.iter().map(|b| b.name.clone()).collect(),
            None => Vec::new(),
        };
        let touches_gui = ops.iter().any(|op| {
            matches!(
                op,
                DocOp::RenameBlock { .. }
                    | DocOp::RemoveBlock { .. }
                    | DocOp::Ungroup { .. }
                    | DocOp::RenumberSurfaces { .. }
                    | DocOp::RenumberGroups { .. }
                    | DocOp::AddState { .. }
                    | DocOp::MoveState { .. }
                    | DocOp::RenameState { .. }
                    | DocOp::RemoveState { .. }
            ) || matches!(op, DocOp::SetProject { fields } if fields.contains_key("gui"))
        });
        let (q, mut v) = if touches_gui {
            t.gui = Some(serde_json::json!({ "view": self.to_map() }));
            let mut q = lensbench_project::doc_ops::apply(&t, ops)?;
            let v = q
                .gui
                .take()
                .and_then(|g| {
                    g.get("view")
                        .and_then(Value::as_object)
                        .map(GuiView::from_map)
                })
                .unwrap_or_default();
            (q, v)
        } else {
            (lensbench_project::doc_ops::apply(&t, ops)?, self.clone())
        };
        if states {
            for op in ops {
                match op {
                    DocOp::RenameState { state, to } => {
                        if v.state.as_deref() == Some(state.as_str()) {
                            v.state = Some(to.clone());
                        }
                        if v.sys_own.remove(state) {
                            v.sys_own.insert(to.clone());
                        }
                        for m in &mut v.mc_comments {
                            if let Some(x) = m.values.remove(state) {
                                m.values.insert(to.clone(), x);
                            }
                        }
                    }
                    DocOp::RemoveState { state } => {
                        if v.state.as_deref() == Some(state.as_str()) {
                            v.state = None;
                        }
                        v.sys_own.remove(state);
                        for m in &mut v.mc_comments {
                            m.values.remove(state);
                        }
                    }
                    DocOp::AddState { state, from, .. } => {
                        if let Some(f) = from
                            .as_deref()
                            .filter(|f| q.states.iter().any(|s| s.name == *f))
                        {
                            if v.sys_own.contains(f) {
                                v.sys_own.insert(state.clone());
                            }
                            for m in &mut v.mc_comments {
                                if let Some(x) = m.values.get(f).cloned() {
                                    m.values.insert(state.clone(), x);
                                }
                            }
                        }
                        v.set_state(Some(state.clone()));
                    }
                    _ => {}
                }
            }
        }
        v.settle_beam(&old, &q);
        let has = |s: &str| q.states.iter().any(|x| x.name == s);
        v.state = v.state.filter(|s| has(s));
        v.sys_own.retain(|s| has(s));
        if v.locked != self.locked || v.lock_place != self.lock_place {
            v.order_by(&q);
        }
        Ok((q, v))
    }

    /// 保存の形（`gui.view` の JSON）から。読めない項目は既定
    pub(crate) fn from_map(m: &Map<String, Value>) -> GuiView {
        let get = |k: &str| m.get(k).cloned().unwrap_or(Value::Null);
        GuiView {
            locked: serde_json::from_value(get("locked")).unwrap_or_default(),
            lock_place: serde_json::from_value(get("lock_place")).unwrap_or_default(),
            state: get("state").as_str().map(str::to_string),
            beam: get("beam").as_str().map(str::to_string),
            mc_comments: serde_json::from_value(get("mc_comments")).unwrap_or_default(),
            mc_order: serde_json::from_value(get("mc_order")).unwrap_or_default(),
            sys_own: serde_json::from_value(get("sys_own")).unwrap_or_default(),
        }
    }

    /// 保存の形（`gui.view` の JSON）
    pub(crate) fn to_map(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    }

    /// 要素 id のロックと位置のロックを変える（要素の順は保たず、足すのは最後）
    pub(crate) fn set_lock(&mut self, id: &str, locked: bool, place: bool) {
        for (v, on) in [(&mut self.locked, locked), (&mut self.lock_place, place)] {
            let has = v.iter().any(|x| x == id);
            if on && !has {
                v.push(id.to_string());
            } else if !on && has {
                v.retain(|x| x != id);
            }
        }
    }

    /// 要素 ids の中身もロックした見え方（位置のロックは今のまま）
    pub(crate) fn locking(&self, ids: &[String]) -> GuiView {
        let mut v = self.clone();
        for id in ids {
            let place = v.place_locked(id);
            v.set_lock(id, true, place);
        }
        v
    }

    /// 要素 id をロックしたか
    pub(crate) fn is_locked(&self, id: &str) -> bool {
        self.locked.iter().any(|x| x == id)
    }

    /// 要素 id の位置をロックしたか
    pub(crate) fn place_locked(&self, id: &str) -> bool {
        self.lock_place.iter().any(|x| x == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 保存の形を通しても同じ見え方。空の項目は書かない
    #[test]
    fn the_view_round_trips_through_the_saved_form() {
        let v = GuiView {
            locked: vec!["L1".to_string()],
            state: Some("S".into()),
            mc_order: vec![(None, "comment 0".into()), (Some("L1".into()), "on".into())],
            sys_own: ["S".to_string()].into(),
            ..Default::default()
        };
        let m = v.to_map();
        assert_eq!(
            m.keys().map(String::as_str).collect::<Vec<_>>(),
            ["locked", "state", "mc_order", "sys_own"]
        );
        assert_eq!(GuiView::from_map(&m), v);
        assert!(GuiView::default().to_map().is_empty());
    }

    /// 光束の選び: 状態は光束の状態になり、光束の状態・名前を変えると付いていく。状態を選ぶか光束を消すと外れる
    #[test]
    fn the_chosen_beam_brings_its_state() {
        use lensbench_docedit::beam_doc::{beam_ops, rename_beam_ops};
        let mut p: lensbench_project::Project = serde_json::from_value(serde_json::json!({
            "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0}, "blocks": [],
            "states": [{"name": "A"}, {"name": "B"}],
            "beams": [{"name": "x", "path": "TR", "state": "A"}, {"name": "y"}],
        }))
        .unwrap();
        let mut v = GuiView::default();
        v.set_beam(&p, "x");
        assert_eq!((v.shown(), v.state.as_deref()), (Some("x"), Some("A")));
        assert_eq!(GuiView::from_map(&v.to_map()), v);
        assert_eq!(v.on_path(&p).path.as_deref(), Some("TR"));
        let mut apply = |v: &GuiView, ops: Vec<_>| {
            let (q, v) = v.apply_with(p.clone(), &ops, true).unwrap();
            p = q;
            (p.clone(), v)
        };
        let mut b = apply(&v, Vec::new()).0.beams;
        b[0].state = Some("B".into());
        let ops = beam_ops(&apply(&v, Vec::new()).0, &b).unwrap();
        let (q, v) = apply(&v, ops);
        assert_eq!((v.shown(), v.state.as_deref()), (Some("x"), Some("B")));
        let (q, v) = apply(&v, rename_beam_ops(&q, 0, "z").unwrap());
        assert_eq!((v.shown(), v.state.as_deref()), (Some("z"), Some("B")));
        let mut w = v.clone();
        w.set_state(Some("A".into()));
        assert_eq!((w.shown(), w.beam.as_deref()), (Some("A"), None));
        let (_, v) = apply(&v, beam_ops(&q, &q.beams[1..]).unwrap());
        assert_eq!((v.beam.as_deref(), v.state.as_deref()), (None, Some("B")));
    }
}
