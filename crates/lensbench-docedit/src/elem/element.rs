//! 要素の種類を変える・差し替える（[`Block::retyped`]・[`Block::replaced_by`]）

use super::*;
use crate::elem::prelude::*;
use crate::i18n::trf;
use lensbench_project::{Block, OffMode};

/// 要素の種類を変える・差し替える、置き方・ON/OFF・前面の絞り（要素のブロック [`lensbench_project::Block`] に）
pub trait RetypeEdit {
    /// 種類を変えた要素。置き方・ON/OFF・id は残し、種類ごとの欄は新しい種類の既定にする（前の種類のファイル・
    /// 面・上書きなどを持ち越さない）
    fn retyped(&self, kind: ElemKind) -> Block;
    /// 置き方・ON/OFF を from と同じに（持てる種類だけ）
    fn keep_place(&mut self, from: &Block);
    /// 玉（カタログの玉・自作の玉・.zmx の玉）か。カタログの玉に差し替えられる
    fn is_lens_like(&self) -> bool;
    /// カタログの玉 `new`（[`crate::catalog::pick_from`] で作ったもの）に差し替えた要素。中身は新しい品のもの、
    /// 置き方・ON/OFF・id・前の絞りは元の要素のまま（[`Block::retyped`] と同じものを持ち越す）。
    /// 反転は新しい品が反転できるときだけ残す。id が前の型番から作った id（[`crate::fig_edit::part_id`]）そのものなら、新しい型番から付け直す（空いていれば
    /// 新しい型番。文書では id の変更で、id を指す所も付いていく）
    fn replaced_by(&self, new: Block) -> Block;
    /// 反転できる（玉と、[`RetypeEdit::reverse_refusal`] の無いカタログの品）。自作の玉は反転できる面だけのとき。
    /// 反転したものは戻せる
    fn can_reverse(&self) -> bool;
    /// カタログの品を反転できない理由（中身が玉と空気だけでない品。反転できる品・読めない品・品でないものは None）
    fn reverse_refusal(&self) -> Option<String>;
    /// 玉を反転して置く（ブロックの reversed）
    fn reversed(&self) -> bool;
    /// 玉・品の反転を書く（反転を持つ種類だけ）
    fn set_reversed(&mut self, on: bool);
    /// 前面を絞りにする（玉は面 0、.zmx の取り込みは .zmx の絞りの面を [`Block::stop`] にする）
    fn stop_front(&self) -> bool;
    /// 前面を絞りにするかを書く（前面を絞りにできる種類だけ）
    fn set_stop_front(&mut self, on: bool);
    /// .zmx の取り込みの範囲にある .zmx の絞りの面（要素の面の番号。ファイルが読めない・範囲に無ければ None）
    fn zmx_stop_face(&self) -> Option<usize>;
    /// ON/OFF（ブロックの on。ON/OFF を持たない種類は常に ON）
    fn on(&self) -> bool;
    /// ON/OFF を書く（ON/OFF を持つ種類だけ）
    fn set_on(&mut self, v: bool);
    /// OFF のとき同じ長さの空気で残す（ブロックの off が "air"。既定は詰める）
    fn off_air(&self) -> bool;
    /// OFF の残し方を書く（選べる種類だけ）
    fn set_off_air(&mut self, on: bool);
    /// 偏心 x・y [mm]（ブロックの decenter。置き方を持たない種類は 0）
    fn decenter(&self) -> [f64; 2];
    /// 傾き x・y・z [deg]（ブロックの tilt。置き方を持たない種類は 0。鏡の傾きは [`Block::mirror_tilt`]）
    fn tilt(&self) -> [f64; 3];
    /// 偏心を書く（置き方を持つ種類だけ）
    fn set_decenter(&mut self, d: [f64; 2]);
    /// 傾きを書く（置き方を持つ種類だけ）
    fn set_tilt(&mut self, t: [f64; 3]);
}

impl RetypeEdit for Block {
    fn retyped(&self, kind: ElemKind) -> Block {
        let mut p = Block::new(kind);
        *p.id_mut() = self.id().to_string();
        p.keep_place(self);
        p
    }

    fn keep_place(&mut self, from: &Block) {
        self.set_decenter(from.decenter());
        self.set_tilt(from.tilt());
        self.set_on(from.on());
        self.set_off_air(from.off_air());
    }

    fn is_lens_like(&self) -> bool {
        matches!(
            self.kind(),
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        )
    }

    fn replaced_by(&self, new: Block) -> Block {
        let keep = self.retyped(new.kind());
        let id = if !keep.id().is_empty() && keep.id() == crate::fig_edit::part_id(&self.part_no())
        {
            String::new()
        } else {
            keep.id().to_string()
        };
        let mut p = new;
        *p.id_mut() = id;
        p.keep_place(self);
        p.set_stop_front(self.stop_front());
        let rev = self.reversed() && p.can_reverse();
        p.set_reversed(rev);
        p
    }

    fn can_reverse(&self) -> bool {
        let kind = matches!(
            self.kind(),
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        );
        let faces = self.kind() != ElemKind::Lens
            || self.lens_rows().iter().all(|r| {
                !r.special()
                    || serde_json::from_value::<lensbench_project::SurfSpec>(r.json())
                        .is_ok_and(|q| lensbench_project::spec_reversible(&q))
            });
        kind && ((faces && self.reverse_refusal().is_none()) || self.reversed())
    }

    fn reverse_refusal(&self) -> Option<String> {
        let why = crate::block_read::item_refusal(&self.item_source()?)?;
        Some(trf(
            "This item can't be reversed: {}",
            &[&lensbench_core::i18n::tr(&why)],
        ))
    }

    fn reversed(&self) -> bool {
        matches!(
            *self,
            Block::Lens { reversed: true, .. } | Block::Import { reversed: true, .. }
        )
    }

    fn set_reversed(&mut self, on: bool) {
        let lens = matches!(
            self.kind(),
            ElemKind::Catalog | ElemKind::Zmx | ElemKind::Lens | ElemKind::Plate
        );
        if let (true, Block::Lens { reversed, .. } | Block::Import { reversed, .. }) = (lens, self)
        {
            *reversed = on;
        }
    }

    fn stop_front(&self) -> bool {
        match self.kind() {
            ElemKind::ZmxRange => self.stop().is_some() && self.stop() == self.zmx_stop_face(),
            _ => self.stop() == Some(0),
        }
    }

    fn set_stop_front(&mut self, on: bool) {
        if !(self.kind() == ElemKind::ZmxRange || self.can_stop_front()) {
            return;
        }
        let at = match self.kind() {
            ElemKind::ZmxRange => self.zmx_stop_face(),
            _ => Some(0),
        };
        if on {
            if at.is_some() {
                self.set_stop(at);
            }
        } else if self.stop() == at {
            self.set_stop(None);
        }
    }

    fn zmx_stop_face(&self) -> Option<usize> {
        let path = self.source_file();
        if path.is_empty() {
            return None;
        }
        let range = self.range();
        let at = |x: usize| (x != 0).then_some(x);
        lensbench_project::import_source::zmx_stop_face(
            std::path::Path::new(path),
            at(range[0]),
            at(range[1]),
        )
        .ok()
        .flatten()
    }

    fn on(&self) -> bool {
        if !self.kind().has_on() {
            return true;
        }
        self.place().is_none_or(|p| p.on)
    }

    fn set_on(&mut self, v: bool) {
        if !self.kind().has_on() {
            return;
        }
        if let Some(p) = self.place_mut() {
            p.on = v;
        }
    }

    fn off_air(&self) -> bool {
        self.kind().has_on()
            && self.kind().has_off_mode()
            && self.place().is_some_and(|p| p.off == OffMode::Air)
    }

    fn set_off_air(&mut self, on: bool) {
        if !(self.kind().has_on() && self.kind().has_off_mode()) {
            return;
        }
        if let Some(p) = self.place_mut() {
            p.off = if on { OffMode::Air } else { OffMode::Collapse };
        }
    }

    fn decenter(&self) -> [f64; 2] {
        match self.place() {
            Some(p) if place_fields(self.kind()) => p.decenter,
            _ => [0.0; 2],
        }
    }

    fn tilt(&self) -> [f64; 3] {
        match self.place() {
            Some(p) if place_fields(self.kind()) => p.tilt,
            _ => [0.0; 3],
        }
    }

    fn set_decenter(&mut self, d: [f64; 2]) {
        if !place_fields(self.kind()) {
            return;
        }
        if let Some(p) = self.place_mut() {
            p.decenter = d;
        }
    }

    fn set_tilt(&mut self, t: [f64; 3]) {
        if !place_fields(self.kind()) {
            return;
        }
        if let Some(p) = self.place_mut() {
            p.tilt = t;
        }
    }
}
