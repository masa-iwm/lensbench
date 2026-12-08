//! 組合せの要素を読み書きする口。
//!
//! GUI は Combo・Pick の欄を直に触らず、ここのメソッドを使う。段 2b〜3c で欄が Block の木・状態に移っても、
//! 呼ぶ側は変えずに中身だけを入れ替える。`Pick` の欄は crate の中だけで見える

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Branch, Combo, ElemKind, McPick, Pick, StatePlace, SurfEdit};
use lensbench_project::edit_ops::SurfaceOp;

/// 値を返す読み口と、&mut の口
macro_rules! copy_field {
    ($($get:ident, $set:ident, $mut_:ident, $f:ident: $t:ty;)*) => {
        $(
            pub fn $get(&self) -> $t {
                self.$f.clone()
            }
            pub fn $set(&mut self, v: $t) {
                self.$f = v;
            }
            pub fn $mut_(&mut self) -> &mut $t {
                &mut self.$f
            }
        )*
    };
}

/// 参照を返す読み口と、&mut の口
macro_rules! ref_field {
    ($($get:ident, $mut_:ident, $f:ident: $t:ty;)*) => {
        $(
            pub fn $get(&self) -> &$t {
                &self.$f
            }
            pub fn $mut_(&mut self) -> &mut $t {
                &mut self.$f
            }
        )*
    };
}

impl Pick {
    copy_field! {
        kind, set_kind, kind_mut, kind: ElemKind;
        locked, set_locked, locked_mut, locked: bool;
        lock_place, set_lock_place, lock_place_mut, lock_place: bool;
        air, set_air, air_base_mut, air: f64;
        branched, set_branched_flag, branched_mut, branched: bool;
        stop, set_stop, stop_mut, stop: Option<usize>;
    }

    ref_field! {
        vendor, vendor_mut, vendor: String;
        part, part_mut, part: String;
        id, id_mut, id: String;
        air_id, air_id_mut, air_id: String;
        air_medium, air_medium_mut, air_medium: String;
        group, group_mut, group: Vec<String>;
        edits, edits_mut, edits: Vec<SurfEdit>;
        ops, ops_mut, ops: Vec<SurfaceOp>;
        edits_for, edits_for_mut, edits_for: String;
        ports, ports_mut, ports: [Branch; 3];
        state_on, state_on_mut, state_on: BTreeMap<String, bool>;
        state_air, state_air_mut, state_air: BTreeMap<String, f64>;
        state_place, state_place_mut, state_place: BTreeMap<String, StatePlace>;
        state_edits, state_edits_mut, state_edits: BTreeMap<String, Vec<SurfEdit>>;
        state_stop, state_stop_mut, state_stop: BTreeMap<String, usize>;
        state_raw, state_raw_mut, state_raw: BTreeMap<String, serde_json::Map<String, Value>>;
        mc_picks, mc_picks_mut, mc_picks: Vec<McPick>;
        mc_rank, mc_rank_mut, mc_rank: BTreeMap<String, u32>;
        typed_block, typed_block_mut, block: lensbench_project::Block;
        data, data_mut, data: Option<Box<super::KindData>>;
    }

    /// 後の空気を変えた要素（作ってから並びに入れる前に使う）
    pub fn with_air(mut self, air: f64) -> Self {
        self.air = air;
        self
    }

    /// 品名（カタログの鏡・平板など、ブロックに品名を持たない要素の）
    pub fn set_vendor_part(&mut self, vendor: &str, part: &str) {
        self.vendor = vendor.to_string();
        self.part = part.to_string();
    }

    /// 品名を付けた要素（作ってから並びに入れる前に使う）
    pub fn with_part(mut self, vendor: &str, part: &str) -> Self {
        self.vendor = vendor.to_string();
        self.part = part.to_string();
        self
    }
}

impl Combo {
    /// 要素の並びだけを決めた組合せ（ほかは既定）
    pub fn with_elems(picks: Vec<Pick>) -> Combo {
        Combo {
            picks,
            ..Default::default()
        }
    }

    /// 最上位の要素の並び（BS の口の先は [`Pick::ports`]）
    pub fn elems(&self) -> &[Pick] {
        &self.picks
    }

    pub fn elems_mut(&mut self) -> std::slice::IterMut<'_, Pick> {
        self.picks.iter_mut()
    }

    pub fn elem_mut(&mut self, i: usize) -> &mut Pick {
        &mut self.picks[i]
    }

    /// 最後に足して、その番号を返す
    pub fn push_elem(&mut self, p: Pick) -> usize {
        self.picks.push(p);
        self.picks.len() - 1
    }

    pub fn insert_elem(&mut self, i: usize, p: Pick) {
        self.picks.insert(i, p);
    }

    pub fn remove_elem(&mut self, i: usize) -> Pick {
        self.picks.remove(i)
    }

    pub fn set_elems(&mut self, v: Vec<Pick>) {
        self.picks = v;
    }

    pub fn take_elems(&mut self) -> Vec<Pick> {
        std::mem::take(&mut self.picks)
    }

    /// 最上位の並びそのもの（並びを受ける関数に渡すとき。段 2b で木の位置に替える）
    pub fn elem_list_mut(&mut self) -> &mut Vec<Pick> {
        &mut self.picks
    }
}

impl Branch {
    /// 口の先の要素の並び
    pub fn elems(&self) -> &[Pick] {
        &self.picks
    }

    pub fn elem_list_mut(&mut self) -> &mut Vec<Pick> {
        &mut self.picks
    }
}
