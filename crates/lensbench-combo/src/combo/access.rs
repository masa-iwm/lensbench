//! 組合せの要素を読み書きする口。
//!
//! GUI は Combo・Pick の欄を直に触らず、ここのメソッドを使う。段 2b〜3c で欄が Block の木・状態に移っても、
//! 呼ぶ側は変えずに中身だけを入れ替える。`Pick` の欄は crate の中だけで見える

use std::collections::BTreeMap;

use super::{Branch, Combo, ElemKind, McPick, Pick, SurfEdit};
use lensbench_project::edit_ops::SurfaceOp;
use serde_json::Value;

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
    }

    ref_field! {
        vendor, vendor_mut, vendor: String;
        part, part_mut, part: String;
        id, id_mut, id: String;
        group, group_mut, group: Vec<String>;
        edits_for, edits_for_mut, edits_for: String;
        ports, ports_mut, ports: Vec<Branch>;
        state_edits, state_edits_mut, state_edits: BTreeMap<String, Vec<SurfEdit>>;
        state_stop, state_stop_mut, state_stop: BTreeMap<String, usize>;
        mc_picks, mc_picks_mut, mc_picks: Vec<McPick>;
        mc_rank, mc_rank_mut, mc_rank: BTreeMap<String, u32>;
        typed_block, typed_block_mut, block: lensbench_project::Block;
        data, data_mut, data: Option<Box<super::KindData>>;
    }

    /// 面の値の上書き（ブロックの `surface_edits` を GUI の欄の名前に開いたもの。読めない上書きは無いものに）
    pub fn edits(&self) -> Vec<SurfEdit> {
        let Some(f) = self.block.faces().filter(|f| !f.surface_edits.is_empty()) else {
            return Vec::new();
        };
        let v = serde_json::to_value(&f.surface_edits).unwrap_or_default();
        v.as_array()
            .into_iter()
            .flatten()
            .flat_map(|e| crate::combo_tree::edit_items(e).unwrap_or_default())
            .map(|(surface, field, value)| SurfEdit {
                surface,
                field,
                value,
            })
            .collect()
    }

    /// ブロックの面 surface（座標ブレークでない）の上書きの面の鍵 key の値（`surface_edits` の `set` のまま）
    pub fn face_set(&self, surface: usize, key: &str) -> Option<&Value> {
        self.block
            .faces()?
            .surface_edits
            .iter()
            .rev()
            .filter(|e| e.surface == surface && !e.coordbrk)
            .find_map(|e| e.set.get(key))
    }

    /// 面の値の上書きがあるか
    pub fn has_edits(&self) -> bool {
        self.block
            .faces()
            .is_some_and(|f| !f.surface_edits.is_empty())
    }

    /// 面の値の上書きを f で変える（変わったときだけブロックに書き戻す）
    pub fn with_edits<R>(&mut self, f: impl FnOnce(&mut Vec<SurfEdit>) -> R) -> R {
        let before = self.edits();
        let mut v = before.clone();
        let r = f(&mut v);
        if v != before {
            self.set_edits(&v);
        }
        r
    }

    /// 面の値の上書きを es に（ブロックの `surface_edits` に書く。持てない種類＝BS などは何もしない）
    pub fn set_edits(&mut self, es: &[SurfEdit]) {
        let list = serde_json::from_value(crate::combo_tree::edits_json(es)).unwrap_or_default();
        if let Some(f) = self.block.faces_mut() {
            f.surface_edits = list;
        }
    }

    /// 面の絞り・ソルブ・ピックアップ（ブロックの `surface_ops`）。この要素の面（surface・dst）は要素の面の番号
    /// （座標ブレークを除く、`BlockRef::Sys(Ref::Index(i))`）、ほかの要素の面（src・other）は {"block": id, "surface": i}。
    /// 面の上書きを持てない種類（BS など）は空
    pub fn ops(&self) -> &[SurfaceOp] {
        self.block.faces().map_or(&[], |f| &f.surface_ops)
    }

    /// [`Pick::ops`] を変える口（面の上書きを持てない種類は None）
    pub fn ops_mut(&mut self) -> Option<&mut Vec<SurfaceOp>> {
        self.block.faces_mut().map(|f| &mut f.surface_ops)
    }

    /// 絞りにするこの要素の面（ブロックの `stop`。座標ブレークを除く番号、玉の前面は 0、.zmx の取り込みで .zmx の
    /// 絞りを使うときはその面）
    pub fn stop(&self) -> Option<usize> {
        self.block.faces().and_then(|f| f.stop)
    }

    /// [`Pick::stop`] を書く（面の上書きを持てない種類は何もしない）
    pub fn set_stop(&mut self, v: Option<usize>) {
        if let Some(f) = self.block.faces_mut() {
            f.stop = v;
        }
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

    /// 口から最初の要素までの空気 [mm]
    pub fn air_mut(&mut self) -> &mut f64 {
        &mut crate::combo::air::first_mut(&mut self.lead).t
    }
}
