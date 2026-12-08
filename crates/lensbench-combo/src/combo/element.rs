//! 要素の種類を変える・差し替える（[`Pick::retyped`]・[`Pick::replaced_by`]）

use super::*;
use lensbench_project::{Block, OffMode};

impl Pick {
    /// 種類を変えた要素。置き方・後の空気・ON/OFF・状態ごとの値・群・id・ロックは残し、種類ごとの欄は新しい種類の
    /// 既定にする（前の種類のファイル・面・上書きなどを持ち越さない）
    pub fn retyped(&self, kind: ElemKind) -> Pick {
        let mut p = Pick {
            air: self.air,
            locked: self.locked,
            lock_place: self.lock_place,
            state_on: self.state_on.clone(),
            state_air: self.state_air.clone(),
            state_place: self.state_place.clone(),
            group: self.group.clone(),
            id: self.id.clone(),
            air_id: self.air_id.clone(),
            air_medium: self.air_medium.clone(),
            ..Pick::new(kind)
        };
        p.keep_place(self);
        p
    }

    /// 置き方・ON/OFF を from と同じに（持てる種類だけ）
    pub fn keep_place(&mut self, from: &Pick) {
        self.set_decenter(from.decenter());
        self.set_tilt(from.tilt());
        self.set_on(from.on());
        self.set_off_air(from.off_air());
    }

    /// 玉（カタログの玉・自作の玉・.zmx の玉）か。カタログの玉に差し替えられる
    pub fn is_lens_like(&self) -> bool {
        matches!(
            self.kind,
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        )
    }

    /// カタログの玉 `new`（[`crate::catalog::pick_from`] で作ったもの）に差し替えた要素。中身は新しい品のもの、
    /// 置き方・後の空気・ON/OFF・状態ごとの値・群・id・前の絞りは元の要素のまま（[`Pick::retyped`] と同じものを持ち越す）。
    /// 反転は新しい品が反転できるときだけ残す
    pub fn replaced_by(&self, new: Pick) -> Pick {
        let keep = self.retyped(new.kind);
        let mut p = Pick {
            air: keep.air,
            lock_place: keep.lock_place,
            state_on: keep.state_on,
            state_air: keep.state_air,
            state_place: keep.state_place,
            group: keep.group,
            id: keep.id,
            air_id: keep.air_id,
            air_medium: keep.air_medium,
            ..new
        };
        p.keep_place(self);
        p.set_stop_front(self.stop_front());
        let rev = self.reversed() && p.can_reverse();
        p.set_reversed(rev);
        p
    }

    /// 反転できる（玉。ユーザーカタログの項目は群として入るので反転は無い）。自作の玉は、係数の符号を変えるだけで
    /// 反転できる面だけのとき（Zernike・Grid Sag などの面があれば反転しない）。反転したものは戻せる
    pub fn can_reverse(&self) -> bool {
        let kind = matches!(
            self.kind,
            ElemKind::Catalog | ElemKind::Lens | ElemKind::Zmx
        ) && !self.is_user_item();
        let faces = self.kind != ElemKind::Lens
            || self.lens_rows().iter().all(|r| {
                !r.special()
                    || serde_json::from_value::<lensbench_project::SurfSpec>(r.json())
                        .is_ok_and(|q| lensbench_project::spec_reversible(&q))
            });
        kind && (faces || self.reversed())
    }

    /// 玉を反転して置く（ブロックの reversed）
    pub fn reversed(&self) -> bool {
        matches!(self.block, Block::Lens { reversed: true, .. })
    }

    /// 玉の反転を書く（反転を持つ種類だけ。ユーザーカタログの項目は群なので持たない）
    pub fn set_reversed(&mut self, on: bool) {
        let lens = matches!(
            self.kind,
            ElemKind::Catalog | ElemKind::Zmx | ElemKind::Lens | ElemKind::Plate
        ) && !self.is_user_item();
        if let (true, Block::Lens { reversed, .. }) = (lens, &mut self.block) {
            *reversed = on;
        }
    }

    /// 前面を絞りにする（玉は面 0、.zmx の取り込みは .zmx の絞りの面を [`Pick::stop`] にする）
    pub fn stop_front(&self) -> bool {
        match self.kind {
            ElemKind::ZmxRange => self.stop.is_some() && self.stop == self.zmx_stop_face(),
            _ => self.stop == Some(0),
        }
    }

    /// 前面を絞りにするかを書く（前面を絞りにできる種類だけ）
    pub fn set_stop_front(&mut self, on: bool) {
        if !(self.kind == ElemKind::ZmxRange || self.can_stop_front()) {
            return;
        }
        let at = match self.kind {
            ElemKind::ZmxRange => self.zmx_stop_face(),
            _ => Some(0),
        };
        if on {
            if at.is_some() {
                self.stop = at;
            }
        } else if self.stop == at {
            self.stop = None;
        }
    }

    /// .zmx の取り込みの範囲にある .zmx の絞りの面（要素の面の番号。ファイルが読めない・範囲に無ければ None）
    pub fn zmx_stop_face(&self) -> Option<usize> {
        let path = self.source_file();
        if path.is_empty() {
            return None;
        }
        let range = self.range();
        let mut b = serde_json::Map::new();
        if range[0] != 0 {
            b.insert("from".into(), json!(range[0]));
        }
        if range[1] != 0 {
            b.insert("to".into(), json!(range[1]));
        }
        lensbench_project::upgrade::zmx_stop_face(std::path::Path::new(path), &b)
            .ok()
            .flatten()
    }

    /// ON/OFF（ブロックの on。ON/OFF を持たない種類は常に ON）
    pub fn on(&self) -> bool {
        if !self.kind.has_on() {
            return true;
        }
        self.block.place().is_none_or(|p| p.on)
    }

    /// ON/OFF を書く（ON/OFF を持つ種類だけ）
    pub fn set_on(&mut self, v: bool) {
        if !self.kind.has_on() {
            return;
        }
        if let Some(p) = self.block.place_mut() {
            p.on = v;
        }
    }

    /// OFF のとき同じ長さの空気で残す（ブロックの off が "air"。既定は詰める）
    pub fn off_air(&self) -> bool {
        self.kind.has_on()
            && self.kind.has_off_mode()
            && self.block.place().is_some_and(|p| p.off == OffMode::Air)
    }

    /// OFF の残し方を書く（選べる種類だけ）
    pub fn set_off_air(&mut self, on: bool) {
        if !(self.kind.has_on() && self.kind.has_off_mode()) {
            return;
        }
        if let Some(p) = self.block.place_mut() {
            p.off = if on { OffMode::Air } else { OffMode::Collapse };
        }
    }

    /// 偏心 x・y [mm]（ブロックの decenter。置き方を持たない種類は 0）
    pub fn decenter(&self) -> [f64; 2] {
        match self.block.place() {
            Some(p) if place_fields(self.kind) => p.decenter,
            _ => [0.0; 2],
        }
    }

    /// 傾き x・y・z [deg]（ブロックの tilt。置き方を持たない種類は 0。鏡の傾きは [`Pick::mirror_tilt`]）
    pub fn tilt(&self) -> [f64; 3] {
        match self.block.place() {
            Some(p) if place_fields(self.kind) => p.tilt,
            _ => [0.0; 3],
        }
    }

    /// 偏心を書く（置き方を持つ種類だけ）
    pub fn set_decenter(&mut self, d: [f64; 2]) {
        if !place_fields(self.kind) {
            return;
        }
        if let Some(p) = self.block.place_mut() {
            p.decenter = d;
        }
    }

    /// 傾きを書く（置き方を持つ種類だけ）
    pub fn set_tilt(&mut self, t: [f64; 3]) {
        if !place_fields(self.kind) {
            return;
        }
        if let Some(p) = self.block.place_mut() {
            p.tilt = t;
        }
    }
}
