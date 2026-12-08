//! 要素の種類を変える・差し替える（[`Pick::retyped`]・[`Pick::replaced_by`]）

use super::*;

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
                r.special().is_none()
                    || serde_json::from_value::<lensbench_project::SurfSpec>(r.json())
                        .is_ok_and(|q| lensbench_project::spec_reversible(&q))
            });
        kind && (faces || self.reversed())
    }

    /// 玉を反転して置く（ブロックの reversed）
    pub fn reversed(&self) -> bool {
        self.extra["reversed"] == true
    }

    /// 玉の反転を書く（反転を持つ種類だけ。ユーザーカタログの項目は群なので持たない）
    pub fn set_reversed(&mut self, on: bool) {
        let lens = matches!(
            self.kind,
            ElemKind::Catalog | ElemKind::Zmx | ElemKind::Lens | ElemKind::Plate
        ) && !self.is_user_item();
        if let Some(o) = self.extra.as_object_mut().filter(|_| lens) {
            if on {
                o.insert("reversed".into(), json!(true));
            } else {
                o.remove("reversed");
            }
        }
    }

    /// 前面を絞りにする（玉のブロックの stop。.zmx の取り込みは .zmx の絞りを使うか、ブロックの stop で既定は使う）
    pub fn stop_front(&self) -> bool {
        match self.kind {
            ElemKind::ZmxRange => self.extra["stop"] != false,
            _ => self.extra["stop"] == true,
        }
    }

    /// 前面を絞りにするかを書く（前面を絞りにできる種類だけ）
    pub fn set_stop_front(&mut self, on: bool) {
        let ok = self.kind == ElemKind::ZmxRange || self.can_stop_front();
        let Some(o) = self.extra.as_object_mut().filter(|_| ok) else {
            return;
        };
        match (self.kind == ElemKind::ZmxRange, on) {
            (true, true) | (false, false) => {
                o.remove("stop");
            }
            (true, false) => {
                o.insert("stop".into(), json!(false));
            }
            (false, true) => {
                o.insert("stop".into(), json!(true));
            }
        }
    }

    /// ON/OFF（ブロックの on。ON/OFF を持たない種類は常に ON）
    pub fn on(&self) -> bool {
        !self.kind.has_on() || self.extra["on"] != false
    }

    /// ON/OFF を書く（ON/OFF を持つ種類だけ）
    pub fn set_on(&mut self, on: bool) {
        let ok = self.kind.has_on();
        self.put(ok, "on", (!on).then(|| json!(false)));
    }

    /// OFF のとき同じ長さの空気で残す（ブロックの off が "air"。既定は詰める）
    pub fn off_air(&self) -> bool {
        self.kind.has_on() && self.kind.has_off_mode() && self.extra["off"] == "air"
    }

    /// OFF の残し方を書く（選べる種類だけ）
    pub fn set_off_air(&mut self, on: bool) {
        let ok = self.kind.has_on() && self.kind.has_off_mode();
        self.put(ok, "off", on.then(|| json!("air")));
    }

    /// 偏心 x・y [mm]（ブロックの decenter。置き方を持たない種類は 0）
    pub fn decenter(&self) -> [f64; 2] {
        if place_fields(self.kind) {
            nums(&self.extra["decenter"])
        } else {
            [0.0; 2]
        }
    }

    /// 傾き x・y・z [deg]（ブロックの tilt。置き方を持たない種類は 0。鏡の傾きは [`Pick::mirror_tilt`]）
    pub fn tilt(&self) -> [f64; 3] {
        if place_fields(self.kind) {
            nums(&self.extra["tilt"])
        } else {
            [0.0; 3]
        }
    }

    /// 偏心を書く（置き方を持つ種類だけ。0 なら書かない）
    pub fn set_decenter(&mut self, d: [f64; 2]) {
        let ok = place_fields(self.kind);
        self.put(ok, "decenter", (d != [0.0; 2]).then(|| json!(d)));
    }

    /// 傾きを書く（置き方を持つ種類だけ。0 なら書かない）
    pub fn set_tilt(&mut self, t: [f64; 3]) {
        let ok = place_fields(self.kind);
        self.put(ok, "tilt", (t != [0.0; 3]).then(|| json!(t)));
    }

    /// ブロックの項目 k を v に（None なら外す）。ok でなければ何もしない
    fn put(&mut self, ok: bool, k: &str, v: Option<Value>) {
        if !ok {
            return;
        }
        if !self.extra.is_object() {
            self.extra = json!({});
        }
        let o = self.extra.as_object_mut().expect("object");
        match v {
            Some(v) => {
                o.insert(k.into(), v);
            }
            None => {
                o.remove(k);
            }
        }
    }
}

/// 数の並び（足りない所・数でない所は 0）
fn nums<const N: usize>(v: &Value) -> [f64; N] {
    let mut a = [0.0; N];
    for (i, x) in a.iter_mut().enumerate() {
        *x = v[i].as_f64().unwrap_or(0.0);
    }
    a
}
