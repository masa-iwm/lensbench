//! 要素の後の空気を組合せから読み書きする口。
//!
//! 空気は要素の後ろ（と BS の口の先）の空気のブロックの並び（[`Air`]、0 個以上。プロジェクトの `blocks` と同じく、
//! 空気が続く・空気が無い形もそのまま持つ）で、要素の場所（[`Loc`]）で指す。口が読み書きするのは最初の空気で、
//! 無ければ 0（書くときに作る）。要素そのもの（Pick）には読み書きの口を出さない

use lensbench_project::MediumSpec;
use serde::{Deserialize, Serialize};

#[cfg(feature = "combination")]
use super::Combo;
use super::Pick;
#[cfg(feature = "combination")]
use crate::combo_tree::Branch;
#[cfg(feature = "combination")]
use crate::combo_tree::Loc;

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
    /// 満たす媒質（無ければ空気）。プロジェクトの空気のブロックと同じ型で持つ（屈折率分布も落とさない）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) medium: Option<MediumSpec>,
}

impl Air {
    pub(crate) fn new(t: f64) -> Air {
        Air {
            t,
            ..Default::default()
        }
    }

    /// プロジェクトの空気のブロックから（空気でなければ None）
    pub fn of_block(b: &lensbench_project::Block) -> Option<Air> {
        match b {
            lensbench_project::Block::Air { id, t, medium } => Some(Air {
                t: *t,
                id: id.clone(),
                medium: medium.clone(),
            }),
            _ => None,
        }
    }

    /// プロジェクトの空気のブロック
    pub fn block(&self) -> lensbench_project::Block {
        lensbench_project::Block::Air {
            id: self.id.clone(),
            t: self.t,
            medium: self.medium.clone(),
        }
    }

    /// 媒質の欄の文字（空気なら空）
    pub(crate) fn medium_text(&self) -> String {
        self.medium
            .as_ref()
            .map_or_else(String::new, MediumSpec::text)
    }
}

/// 媒質の欄の文字を型に（空は空気）
pub(crate) fn medium_of_text(t: &str) -> Option<MediumSpec> {
    let t = t.trim();
    (!t.is_empty()).then(|| MediumSpec::from_text(t))
}

/// 空気の並びの最初の空気を変える口（無ければ厚さ 0 で作る）
pub(crate) fn first_mut(v: &mut Vec<Air>) -> &mut Air {
    if v.is_empty() {
        v.push(Air::default());
    }
    &mut v[0]
}

impl Pick {
    /// 後の最初の空気の基本の値を t に（空気が 1 つも無く t が 0 なら作らない）
    pub(crate) fn set_air(&mut self, t: f64) {
        if t != 0.0 || !self.after.is_empty() {
            first_mut(&mut self.after).t = t;
        }
    }
}

#[cfg(feature = "combination")]
impl Branch {
    /// 口の最初の空気（無ければ 0）
    pub(crate) fn lead_t(&self) -> f64 {
        self.lead.first().map_or(0.0, |a| a.t)
    }
}

#[cfg(feature = "combination")]
impl Combo {
    /// 場所 loc の要素の後の空気（状態 st の値。状態に値が無ければ基本の値）
    pub fn air_at(&self, loc: &[usize], st: Option<&str>) -> f64 {
        self.air_k_in(loc, 0, st)
    }

    /// 場所 loc の要素の後の空気を変える口（状態 st なら状態の値を作る）
    #[cfg(feature = "combination")]
    pub fn air_at_mut(&mut self, loc: &[usize], st: Option<&str>) -> Option<super::F64Mut<'_>> {
        self.air_mut_in(loc, st)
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
        &mut first_mut(&mut self.picks[i].after).t
    }

    /// 空気の id（パラメータ `id.t`・状態の値で指す。空なら名前なし）
    pub fn air_id_at(&self, loc: &[usize]) -> &str {
        self.get(loc)
            .and_then(|p| p.after.first())
            .map_or("", |a| a.id.as_str())
    }

    /// 空気の id を変える（状態の値の鍵も付け替える。空にすると状態の値は消える）
    pub fn set_air_id_at(&mut self, loc: &[usize], id: &str) {
        let old = self.air_id_at(loc).to_string();
        if let Some(p) = self.get_mut(loc) {
            first_mut(&mut p.after).id = id.to_string();
        }
        if !old.is_empty() && old != id {
            if id.is_empty() {
                self.forget_id(&old);
            } else {
                self.rename_id(&old, id);
            }
        }
    }

    /// 空気を満たす媒質の欄の文字（空なら空気）
    pub fn air_medium_at(&self, loc: &[usize]) -> String {
        self.get(loc)
            .and_then(|p| p.after.first())
            .map_or_else(String::new, Air::medium_text)
    }

    /// 空気を満たす媒質を欄の文字で変える（空は空気。文字が今の値の文字と同じなら変えない＝屈折率分布を保つ）
    pub fn set_air_medium_at(&mut self, loc: &[usize], text: &str) {
        if self.air_medium_at(loc) == text {
            return;
        }
        if let Some(p) = self.get_mut(loc) {
            first_mut(&mut p.after).medium = medium_of_text(text);
        }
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

    pub fn lead_air_medium(&self, loc: &[usize], k: usize) -> String {
        self.get(loc)
            .and_then(|p| p.ports.get(k))
            .and_then(|b| b.lead.first())
            .map_or_else(String::new, Air::medium_text)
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
    #[cfg(feature = "combination")]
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
