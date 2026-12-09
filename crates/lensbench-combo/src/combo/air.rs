//! 要素の後の空気を組合せから読み書きする口。
//!
//! 空気は要素の後ろ（と BS の口の先）の空気のブロックの並び（[`Air`]、0 個以上。プロジェクトの `blocks` と同じく、
//! 空気が続く・空気が無い形もそのまま持つ）で、要素の場所（[`Loc`]）で指す。口が読み書きするのは最初の空気で、
//! 無ければ 0（書くときに作る）。要素そのもの（Pick）には読み書きの口を出さない

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Combo, Pick};
use crate::combo_tree::{Branch, Loc};

/// 新しい要素の後の空気の初めの値 [mm]
pub const NEW_AIR: f64 = 5.0;

/// 空気のブロック 1 つ
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Air {
    /// 厚さ [mm]
    pub(crate) t: f64,
    /// id（パラメータ `id.t`・状態の値で指す。空なら名前なし）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) id: String,
    /// 満たす媒質（空なら空気）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) medium: String,
    /// 状態ごとの厚さ（状態の名前 → mm）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) state: BTreeMap<String, f64>,
}

impl Air {
    pub(crate) fn new(t: f64) -> Air {
        Air {
            t,
            ..Default::default()
        }
    }

    /// 状態 st の厚さ（状態に値が無ければ基本の値）
    pub(crate) fn at(&self, st: Option<&str>) -> f64 {
        st.and_then(|n| self.state.get(n).copied())
            .unwrap_or(self.t)
    }

    /// 状態 st で変える厚さ（状態なら状態の値を作る）
    pub(crate) fn at_mut(&mut self, st: Option<&str>) -> &mut f64 {
        match st {
            Some(n) => self.state.entry(n.to_string()).or_insert(self.t),
            None => &mut self.t,
        }
    }
}

/// 空気の並びの最初の空気を変える口（無ければ厚さ 0 で作る）
pub(crate) fn first_mut(v: &mut Vec<Air>) -> &mut Air {
    if v.is_empty() {
        v.push(Air::default());
    }
    &mut v[0]
}

impl Pick {
    /// 状態 st の後の最初の空気（無ければ 0）
    pub(crate) fn air_in(&self, st: Option<&str>) -> f64 {
        self.after.first().map_or(0.0, |a| a.at(st))
    }

    /// 状態 st で変える後の最初の空気（状態なら状態の値を作る）
    pub(crate) fn air_mut(&mut self, st: Option<&str>) -> &mut f64 {
        first_mut(&mut self.after).at_mut(st)
    }

    /// 後の空気の厚さの和（状態 st）
    pub(crate) fn air_sum(&self, st: Option<&str>) -> f64 {
        self.after.iter().map(|a| a.at(st)).sum()
    }

    /// 後の最初の空気の基本の値を t に（空気が 1 つも無く t が 0 なら作らない）
    pub(crate) fn set_air(&mut self, t: f64) {
        if t != 0.0 || !self.after.is_empty() {
            first_mut(&mut self.after).t = t;
        }
    }
}

impl Branch {
    /// 口の最初の空気（無ければ 0）
    pub(crate) fn lead_t(&self) -> f64 {
        self.lead.first().map_or(0.0, |a| a.t)
    }
}

impl Combo {
    /// 場所 loc の要素の後の空気（状態 st の値。状態に値が無ければ基本の値）
    pub fn air_at(&self, loc: &[usize], st: Option<&str>) -> f64 {
        self.get(loc).map_or(0.0, |p| p.air_in(st))
    }

    /// 場所 loc の要素の後の空気を変える口（状態 st なら状態の値を作る）
    pub fn air_at_mut(&mut self, loc: &[usize], st: Option<&str>) -> Option<&mut f64> {
        self.get_mut(loc).map(|p| p.air_mut(st))
    }

    /// 基本の値を変える
    pub fn set_air_at(&mut self, loc: &[usize], t: f64) {
        if let Some(p) = self.get_mut(loc) {
            p.set_air(t);
        }
    }

    /// 場所 loc の要素の後に空気のブロックがあるか（無ければ空気の口は 0 を返し、書くときに作る）
    pub fn has_air_at(&self, loc: &[usize]) -> bool {
        self.get(loc).is_some_and(|p| !p.after.is_empty())
    }

    /// 場所 loc の要素の後の空気のブロックの数
    pub fn n_airs_at(&self, loc: &[usize]) -> usize {
        self.get(loc).map_or(0, |p| p.after.len())
    }

    /// 最上位の i 番目の要素の後の空気（基本の値）
    pub fn air_after(&self, i: usize) -> f64 {
        self.air_at(&[i], None)
    }

    pub fn set_air_after(&mut self, i: usize, t: f64) {
        self.set_air_at(&[i], t);
    }

    /// 最上位の i 番目の要素の後の空気（基本の値）を変える口
    pub fn air_after_mut(&mut self, i: usize) -> &mut f64 {
        self.picks[i].air_mut(None)
    }

    /// 空気の id（パラメータ `id.t`・状態の値で指す。空なら名前なし）
    pub fn air_id_at(&self, loc: &[usize]) -> &str {
        self.get(loc)
            .and_then(|p| p.after.first())
            .map_or("", |a| a.id.as_str())
    }

    pub fn set_air_id_at(&mut self, loc: &[usize], id: &str) {
        if let Some(p) = self.get_mut(loc) {
            first_mut(&mut p.after).id = id.to_string();
        }
    }

    /// 空気を満たす媒質（空なら空気）
    pub fn air_medium_at(&self, loc: &[usize]) -> &str {
        self.get(loc)
            .and_then(|p| p.after.first())
            .map_or("", |a| a.medium.as_str())
    }

    pub fn air_medium_at_mut(&mut self, loc: &[usize]) -> Option<&mut String> {
        self.get_mut(loc)
            .map(|p| &mut first_mut(&mut p.after).medium)
    }

    /// 状態ごとの空気（状態の名前 → mm）
    pub fn state_air_at(&self, loc: &[usize]) -> Option<&BTreeMap<String, f64>> {
        self.get(loc)
            .and_then(|p| p.after.first())
            .map(|a| &a.state)
    }

    pub fn state_air_at_mut(&mut self, loc: &[usize]) -> Option<&mut BTreeMap<String, f64>> {
        self.get_mut(loc)
            .map(|p| &mut first_mut(&mut p.after).state)
    }

    /// BS（場所 loc）の口 k の先の最初の空気
    pub fn lead_air_mut(&mut self, loc: &[usize], k: usize) -> Option<&mut f64> {
        self.get_mut(loc)?
            .ports
            .get_mut(k)
            .map(|b| &mut first_mut(&mut b.lead).t)
    }

    pub fn lead_air(&self, loc: &[usize], k: usize) -> Option<f64> {
        self.get(loc)?.ports.get(k).map(Branch::lead_t)
    }

    /// BS（場所 loc）の口 k の先の最初の空気の id・媒質・状態ごとの値
    pub fn lead_air_id(&self, loc: &[usize], k: usize) -> &str {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .and_then(|b| b.lead.first())
            .map_or("", |a| a.id.as_str())
    }

    pub fn lead_air_medium(&self, loc: &[usize], k: usize) -> &str {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .and_then(|b| b.lead.first())
            .map_or("", |a| a.medium.as_str())
    }

    pub fn lead_state_air(&self, loc: &[usize], k: usize) -> Option<&BTreeMap<String, f64>> {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .and_then(|b| b.lead.first())
            .map(|a| &a.state)
    }

    /// 最後に要素を足し、その後の空気を t にする。足した番号を返す
    pub fn push_elem_air(&mut self, p: Pick, t: f64) -> usize {
        let i = self.push_elem(p);
        self.set_air_after(i, t);
        i
    }

    /// 最上位の i 番目に要素を差し込み、その後の空気を t にする
    pub fn insert_elem_air(&mut self, i: usize, p: Pick, t: f64) {
        self.insert_elem(i, p);
        self.set_air_after(i, t);
    }

    /// 要素と、その後の空気の並びにする
    pub fn set_elems_air(&mut self, v: Vec<(Pick, f64)>) {
        let airs: Vec<f64> = v.iter().map(|x| x.1).collect();
        self.set_elems(v.into_iter().map(|x| x.0).collect());
        for (i, t) in airs.into_iter().enumerate() {
            self.set_air_after(i, t);
        }
    }

    /// 要素と、その後の空気の並びだけを決めた組合せ（ほかは既定）
    pub fn with_elems_air(v: Vec<(Pick, f64)>) -> Combo {
        let mut c = Combo::default();
        c.set_elems_air(v);
        c
    }

    /// 空気の場所の一覧（場所と、空気の id）
    pub fn air_ids(&self) -> Vec<(Loc, String)> {
        self.all()
            .into_iter()
            .filter_map(|l| {
                let id = self.air_id_at(&l).to_string();
                (!id.is_empty()).then_some((l, id))
            })
            .collect()
    }
}
