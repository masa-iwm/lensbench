//! 文書の見え方（保存の `gui.view`）: ロックした要素、今の状態、多重構成の表のコメント行と行の順、
//! 「状態だけの値を使う」の印。文書（ブロック）には出ず、GUI だけが持つ。文書の正と一緒に
//! [`crate::combo_doc::ComboDoc`] が持ち、元に戻すの段・別の窓へ送る形もこれを運ぶ

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::combo::{Combo, McComment};
use lensbench_combo::sys_parts::SysParts;

/// 見え方。JSON は保存の `gui.view` の形（空の項目は書かない）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct GuiView {
    /// ロックした要素（id、要素の順）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<String>,
    /// 位置もロックした要素（id、要素の順）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lock_place: Vec<String>,
    /// 今の状態（None は基本）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// 多重構成の表のコメント行
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_comments: Vec<McComment>,
    /// 多重構成の表の行の順（要素の id か None と、行の鍵）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mc_order: Vec<(Option<String>, String)>,
    /// 自分の系の値を使うと決めた状態（値がまだ無くても）
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub sys_own: BTreeSet<String>,
}

impl GuiView {
    /// 組合せの見え方
    pub(crate) fn of(c: &Combo) -> GuiView {
        let mut v = GuiView::default();
        for (loc, id) in c.ids_all() {
            let Some(p) = c.get(&loc) else { continue };
            if p.locked() {
                v.locked.push(id.clone());
            }
            if p.lock_place() {
                v.lock_place.push(id);
            }
        }
        // 組合せに無い状態の名前は持たない（読み手は今の状態として使う）
        v.state = c.active_state().map(str::to_string);
        v.mc_comments.clone_from(&c.mc_comments);
        v.mc_order = crate::state_table::order_json(c);
        v.sys_own.clone_from(c.sys_own());
        v
    }

    /// 保存の形（`gui.view` の JSON）から。読めない項目は既定
    pub(crate) fn from_map(m: &Map<String, Value>) -> GuiView {
        let get = |k: &str| m.get(k).cloned().unwrap_or(Value::Null);
        GuiView {
            locked: serde_json::from_value(get("locked")).unwrap_or_default(),
            lock_place: serde_json::from_value(get("lock_place")).unwrap_or_default(),
            state: get("state").as_str().map(str::to_string),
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

    /// 組合せの見え方をこれにする。無い項目は既定に戻す（元に戻すの段が見え方ごと戻す）。組合せに無い要素・状態は捨てる
    pub(crate) fn apply_to(&self, c: &mut Combo) {
        c.mc_comments.clone_from(&self.mc_comments);
        c.mc_rank.clear();
        for loc in c.all() {
            if let Some(p) = c.get_mut(&loc) {
                p.mc_rank_mut().clear();
            }
        }
        crate::state_table::order_from_json(c, &self.mc_order);
        for (loc, id) in c.ids_all() {
            let (l, pl) = (self.is_locked(&id), self.place_locked(&id));
            if let Some(p) = c.get_mut(&loc) {
                p.set_locked(l);
                p.set_lock_place(pl);
            }
        }
        c.state = self.state.clone().filter(|s| c.has_state(s));
        let own = self
            .sys_own
            .iter()
            .filter(|s| c.has_state(s))
            .cloned()
            .collect();
        c.set_sys_own(own);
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

    /// 組合せに無い状態を指していても、見え方の今の状態は基本（読み手は前の `active_state` と同じ値を読む）
    #[test]
    fn the_view_drops_a_state_the_combination_lacks() {
        let mut c = Combo::default();
        c.set_state_names(&["S"]);
        c.state = Some("S".into());
        assert_eq!(GuiView::of(&c).state.as_deref(), Some("S"));
        c.state = Some("gone".into());
        assert_eq!(GuiView::of(&c).state, None);
    }
}
