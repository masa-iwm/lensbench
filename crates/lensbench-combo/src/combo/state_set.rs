//! 状態のブロックの値（プロジェクトの `states[].set`）: ブロックの id → 項目 → 値を、プロジェクトの形のまま持つ

#[cfg(feature = "combination")]
use super::Combo;
#[cfg(feature = "combination")]
use crate::sys_parts::SysParts;
#[cfg(feature = "combination")]
use serde_json::{Map, Value};

#[cfg(feature = "combination")]
impl Combo {
    /// 状態 n のブロック id の項目 k の値
    pub fn state_item(&self, n: &str, id: &str, k: &str) -> Option<&Value> {
        self.state_ref(n)?.set.get(id)?.get(k)
    }

    /// 状態 n のブロック id の項目 k を v に（None は項目を外す。空になったブロックの表も外す）
    pub fn set_state_item(&mut self, n: &str, id: &str, k: &str, v: Option<Value>) {
        let Some(st) = self.state_mut(n) else {
            return;
        };
        match v {
            Some(v) => {
                st.set
                    .entry(id.to_string())
                    .or_default()
                    .insert(k.to_string(), v);
            }
            None => {
                if let Some(m) = st.set.get_mut(id) {
                    m.remove(k);
                    if m.is_empty() {
                        st.set.remove(id);
                    }
                }
            }
        }
    }

    /// ブロック id の項目 k を値に持つ状態の数
    pub fn state_item_count(&self, id: &str, k: &str) -> usize {
        self.states
            .iter()
            .filter(|s| s.set.get(id).is_some_and(|m| m.contains_key(k)))
            .count()
    }

    /// 状態 n のブロック id の項目の表
    pub fn state_block(&self, n: &str, id: &str) -> Option<&Map<String, Value>> {
        self.state_ref(n)?.set.get(id)
    }

    /// ブロック id の状態の値を全部消す（ブロックを消したとき）
    pub fn forget_id(&mut self, id: &str) {
        for s in &mut self.states {
            s.set.remove(id);
        }
    }

    /// ブロック id の状態の値の鍵を from から to に（ブロックの名前を変えたとき）
    pub fn rename_id(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        for s in &mut self.states {
            if let Some(m) = s.set.remove(from) {
                s.set.insert(to.to_string(), m);
            }
        }
    }
}

#[cfg(feature = "combination")]
impl Combo {
    /// 群 g（[`Combo::groups`] の番号）の状態 n の移動
    pub fn group_state_shift(&self, g: usize, n: &str) -> Option<f64> {
        let d = *self.groups().get(g)?;
        self.state_item(n, &d.name, "shift")?.as_f64()
    }

    /// 群 g の状態 n の移動を x に（None は基本の移動に従う）
    pub fn set_group_state_shift(&mut self, g: usize, n: &str, x: Option<f64>) {
        if let Some(name) = self.groups().get(g).map(|d| d.name.clone()) {
            self.set_state_item(n, &name, "shift", x.map(Value::from));
        }
    }

    /// 群 g の移動を変える状態があるか
    pub fn group_has_state_shift(&self, g: usize) -> bool {
        self.groups()
            .get(g)
            .is_some_and(|d| self.state_item_count(&d.name, "shift") > 0)
    }

    /// 場所 l の要素の .zmx の中の群 g の、状態の値の id（無ければ None）
    fn zgroup_key(&self, l: &crate::combo_tree::Loc, g: usize) -> Option<String> {
        let z = self.get(l)?.zgroups().get(g)?.clone();
        (!z.key().is_empty()).then(|| z.key().to_string())
    }

    /// 場所 l の要素の .zmx の中の群 g の、状態 n の移動
    pub fn zgroup_state_shift(&self, l: &crate::combo_tree::Loc, g: usize, n: &str) -> Option<f64> {
        let k = self.zgroup_key(l, g)?;
        self.state_item(n, &k, "shift")?.as_f64()
    }

    /// 場所 l の要素の .zmx の中の群 g の、状態 n の移動を x に（書くときは群の名前を id に固める）
    pub fn set_zgroup_state_shift(
        &mut self,
        l: &crate::combo_tree::Loc,
        g: usize,
        n: &str,
        x: Option<f64>,
    ) {
        if x.is_some() {
            if let Some(p) = self.get_mut(l) {
                p.with_zgroups(|gs| {
                    if let Some(z) = gs.get_mut(g).filter(|z| z.id.is_empty()) {
                        z.id = z.name.trim().to_string();
                    }
                });
            }
        }
        if let Some(k) = self.zgroup_key(l, g) {
            self.set_state_item(n, &k, "shift", x.map(Value::from));
        }
    }

    /// 場所 l の要素の .zmx の中の群 g の移動を変える状態があるか
    pub fn zgroup_has_state_shift(&self, l: &crate::combo_tree::Loc, g: usize) -> bool {
        self.zgroup_key(l, g)
            .is_some_and(|k| self.state_item_count(&k, "shift") > 0)
    }
}
