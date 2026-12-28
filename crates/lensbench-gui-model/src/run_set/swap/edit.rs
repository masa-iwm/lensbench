//! 差し替え探索の表に足す・消す操作と、表の下に出す注意（値の書き方は [`super::sheets`]）

use lensbench_gui_base::i18n::trf;

use super::super::follow::GONE;
use super::doc::Cands;
use super::sheets::columns;
use super::{SlotRow, Start, SwapSet, VarRow};

fn names(rows: &[VarRow]) -> impl Iterator<Item = &str> {
    rows.iter().map(|v| v.name.trim()).filter(|n| !n.is_empty())
}

/// 変数の表 `rows` のうち、系の名前の候補 `known` に無い名前（打ち間違いなど）の注意
pub fn unknown_note(rows: &[VarRow], known: &[(String, String)]) -> Option<String> {
    let bad: Vec<&str> = names(rows)
        .filter(|n| !known.iter().any(|c| c.0 == *n))
        .collect();
    (!known.is_empty() && !bad.is_empty())
        .then(|| trf("Not among the names of this system: {}", &[&bad.join(", ")]))
}

impl SwapSet {
    /// まだ表に無い玉（id と説明）
    pub fn free_slots<'a>(&self, c: &'a Cands) -> Vec<&'a (String, String)> {
        let have = |id: &str| self.slots.iter().any(|s| s.block == id);
        c.blocks.iter().filter(|b| !have(&b.0)).collect()
    }

    /// 玉 `block` を差し替える所に足す
    pub fn add_slot(&mut self, block: &str) {
        self.slots.push(SlotRow {
            block: block.into(),
            ..Default::default()
        });
    }

    /// 組ごとに最適化する変数に `name` があるか
    pub fn has_var(&self, name: &str) -> bool {
        names(&self.vars).any(|n| n == name)
    }

    /// 組ごとに最適化する変数を足す（間隔なので下限は 0）
    pub fn add_var(&mut self, name: &str) {
        self.vars.push(VarRow {
            name: name.into(),
            lo: "0".into(),
            hi: String::new(),
        });
    }

    /// 出発点に値があるのに変数でない名前（そのまま走らせると誤り）
    pub fn stray_starts(&self) -> Vec<String> {
        let all = columns(self).into_iter();
        all.filter(|c| !c.1).map(|c| c.0).collect()
    }

    pub fn stray_note(&self) -> Option<String> {
        let bad = self.stray_starts();
        (!bad.is_empty()).then(|| {
            trf(
                "Starting points have values for names that are not variables: {}",
                &[&bad.join(", ")],
            )
        })
    }

    /// 変数でない名前の列を消す
    pub fn clear_strays(&mut self) {
        let bad = self.stray_starts();
        for s in &mut self.starts {
            s.retain(|k, _| !bad.contains(k));
        }
    }

    /// 変数のプロジェクトの値で埋めた出発点を足す
    pub fn add_project_start(&mut self, c: &Cands) {
        let cols = columns(self).into_iter().filter(|x| x.1);
        let row: Start = cols
            .filter_map(|(n, _)| c.base.iter().find(|b| b.0 == n).cloned())
            .collect();
        self.starts.push(row);
    }

    /// 選べる状態: 系の状態と、選んだ後に無くなった状態（印 [`GONE`] の付いた名前。外せるように並べる）
    pub fn state_cands(&self, c: &Cands) -> Vec<String> {
        let gone = self.states.iter().filter(|s| s.contains(GONE));
        let gone = gone.filter(|s| !c.states.contains(s));
        c.states.iter().chain(gone).cloned().collect()
    }

    /// 状態 `name` を一緒に評価するか。並びは系の状態の順
    pub fn set_state(&mut self, c: &Cands, name: &str, on: bool) {
        let before = self.states.clone();
        self.states.retain(|x| x != name);
        if on {
            self.states.push(name.into());
            self.states
                .sort_by_key(|x| c.states.iter().position(|y| y == x).unwrap_or(usize::MAX));
        }
        self.follow_states(&before);
    }

    /// 共通の変数と状態ごとの変数の両方にある名前の注意
    pub fn both_note(&self) -> Option<String> {
        let both: Vec<&str> = names(&self.state_vars)
            .filter(|n| self.has_var(n))
            .collect();
        (!both.is_empty()).then(|| {
            trf(
                "Both a shared and a per-state variable: {}",
                &[&both.join(", ")],
            )
        })
    }

    /// 状態ごとの変数に選べる名前（共通の変数に選んでいない物）
    pub fn state_names(&self, all: &[(String, String)]) -> Vec<(String, String)> {
        let free = all.iter().filter(|n| !self.has_var(&n.0));
        free.cloned().collect()
    }
}
