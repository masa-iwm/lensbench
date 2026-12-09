//! 要素の後の空気を組合せから読み書きする口。
//!
//! 空気は要素の後ろの間隔で、要素の場所（[`Loc`]）で指す。要素そのもの（Pick）には読み書きの口を出さない。
//! 空気の持ち方を変えても、呼ぶ側はこの口のまま

use std::collections::BTreeMap;

use super::{Combo, Pick};
use crate::combo_tree::Loc;

/// 新しい要素の後の空気の初めの値 [mm]
pub const NEW_AIR: f64 = 5.0;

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
            p.air = t;
        }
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
        &mut self.picks[i].air
    }

    /// 空気の id（パラメータ `id.t`・状態の値で指す。空なら名前なし）
    pub fn air_id_at(&self, loc: &[usize]) -> &str {
        self.get(loc).map_or("", |p| p.air_id.as_str())
    }

    pub fn set_air_id_at(&mut self, loc: &[usize], id: &str) {
        if let Some(p) = self.get_mut(loc) {
            p.air_id = id.to_string();
        }
    }

    /// 空気を満たす媒質（空なら空気）
    pub fn air_medium_at(&self, loc: &[usize]) -> &str {
        self.get(loc).map_or("", |p| p.air_medium.as_str())
    }

    pub fn air_medium_at_mut(&mut self, loc: &[usize]) -> Option<&mut String> {
        self.get_mut(loc).map(|p| &mut p.air_medium)
    }

    /// 状態ごとの空気（状態の名前 → mm）
    pub fn state_air_at(&self, loc: &[usize]) -> Option<&BTreeMap<String, f64>> {
        self.get(loc).map(|p| &p.state_air)
    }

    pub fn state_air_at_mut(&mut self, loc: &[usize]) -> Option<&mut BTreeMap<String, f64>> {
        self.get_mut(loc).map(|p| &mut p.state_air)
    }

    /// BS（場所 loc）の口 k の先の最初の空気
    pub fn lead_air_mut(&mut self, loc: &[usize], k: usize) -> Option<&mut f64> {
        self.get_mut(loc)?.ports.get_mut(k).map(|b| &mut b.air)
    }

    pub fn lead_air(&self, loc: &[usize], k: usize) -> Option<f64> {
        self.get(loc)?.ports.get(k).map(|b| b.air)
    }

    /// BS（場所 loc）の口 k の先の最初の空気の id・媒質・状態ごとの値
    pub fn lead_air_id(&self, loc: &[usize], k: usize) -> &str {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .map_or("", |b| b.air_id.as_str())
    }

    pub fn lead_air_medium(&self, loc: &[usize], k: usize) -> &str {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .map_or("", |b| b.air_medium.as_str())
    }

    pub fn lead_state_air(&self, loc: &[usize], k: usize) -> Option<&BTreeMap<String, f64>> {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .map(|b| &b.state_air)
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
