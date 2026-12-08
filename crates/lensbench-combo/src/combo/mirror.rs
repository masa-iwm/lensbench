//! 鏡の要素（[`ElemKind::Mirror`]）: 鏡のブロックをそのまま持つ（文書モデル 3 段目）。欄（半径・円錐係数・傾き・
//! 半直径・膜・往路を戻る）はブロックの項目を読み書きし、開口・行などの欄の無い項目は残す

use serde_json::{json, Value};

use super::{ElemKind, Pick};

/// 鏡の欄の値（[`Pick::mirror`]。ブロックの項目から読む）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MirrorData {
    /// 曲率半径 [mm]（0 は平面）
    pub radius: f64,
    /// コーニック
    pub conic: f64,
    /// 往路を戻る（ダブルパス・干渉計の腕の端）
    pub back: bool,
}

impl Pick {
    /// 行で書いた鏡（Zernike・Grid Sag など、.zmx を分けた鏡）の行。欄（半径・半直径・膜）は使わない
    pub fn mirror_row(&self) -> Option<&Value> {
        self.extra.get("row").filter(|r| !r.is_null())
    }

    /// 鏡の半径・円錐係数・往路を戻るか（鏡でなければ既定）
    pub fn mirror(&self) -> MirrorData {
        if self.kind != ElemKind::Mirror {
            return MirrorData::default();
        }
        MirrorData {
            radius: self.num("radius"),
            conic: self.num("conic"),
            back: self.extra["back"] == true,
        }
    }

    /// 鏡の半径・円錐係数・往路を戻るかを書く（既定の値の項目は書かない）
    pub fn set_mirror(&mut self, m: MirrorData) {
        self.mirror_field("radius", (m.radius != 0.0).then(|| json!(m.radius)));
        self.mirror_field("conic", (m.conic != 0.0).then(|| json!(m.conic)));
        self.mirror_field("back", m.back.then(|| json!(true)));
    }

    /// 鏡の傾き x・y [deg]
    pub fn mirror_tilt(&self) -> [f64; 2] {
        let t = &self.extra["tilt"];
        [0, 1].map(|i| t[i].as_f64().unwrap_or(0.0))
    }

    pub fn set_mirror_tilt(&mut self, t: [f64; 2]) {
        self.mirror_field("tilt", (t != [0.0; 2]).then(|| json!(t)));
    }

    /// 鏡の膜（行で書いた鏡は行の中なので空）
    pub fn mirror_coat(&self) -> &str {
        self.extra["coat"].as_str().unwrap_or("")
    }

    pub fn set_mirror_coat(&mut self, c: &str) {
        let c = c.trim();
        self.mirror_field("coat", (!c.is_empty()).then(|| json!(c)));
    }

    /// 鏡の半直径（行で書いた鏡は行の semi）
    pub fn mirror_semi(&self) -> f64 {
        match self.mirror_row() {
            Some(r) => r["semi"].as_f64().unwrap_or(0.0),
            None => self.num("semi"),
        }
    }

    fn mirror_field(&mut self, k: &str, v: Option<Value>) {
        if !self.extra.is_object() {
            self.extra = json!({ "type": "mirror" });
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

/// 新しい鏡の要素（平面、45° 折り曲げ、半直径 12.7 mm）
pub(super) fn new_mirror(p: &mut Pick) {
    debug_assert_eq!(p.kind, ElemKind::Mirror);
    p.extra = json!({ "type": "mirror", "tilt": [45.0, 0.0], "semi": 12.7 });
}
