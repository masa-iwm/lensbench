//! 鏡の要素（[`ElemKind::Mirror`]）: 鏡のブロックをそのまま持つ（文書モデル 3 段目）。欄（半径・円錐係数・傾き・
//! 半直径・膜・往路を戻る）はブロックの項目（面 `surface`・`fold`・置き方）を読み書きし、欄の無い項目は残す

use lensbench_project::{Block, PartSource, Semi, SurfAction, SurfSpec};
use serde_json::{json, Value};

use super::raw::read_block;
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

/// 欄（半径・円錐係数・半直径・膜）で書ける鏡の面か（形・非球面・働き・面の傾きの無いもの）
fn plain(s: &SurfSpec) -> bool {
    let bare = SurfSpec {
        comment: s.comment.clone(),
        radius: s.radius,
        c: s.c,
        conic: s.conic,
        aperture: s.aperture,
        coating: s.coating.clone(),
        semi: s.semi,
        mech: s.mech,
        chip: s.chip,
        action: s.action.clone(),
        ..Default::default()
    };
    *s == bare && matches!(s.action, None | Some(SurfAction::Reflect))
}

impl Pick {
    /// カタログの鏡（面は品から。半直径・膜は面の上書き）。平面の 45° 折り曲げで置く
    pub fn catalog_mirror(src: PartSource) -> Pick {
        let mut p = Pick::new(ElemKind::Mirror);
        p.set_block(
            read_block(&json!({"type": "mirror", "fold": [45.0, 0.0], "source": src}))
                .expect("mirror block"),
        );
        p
    }

    /// カタログの鏡の出どころ
    pub fn mirror_source(&self) -> Option<&PartSource> {
        match &self.block {
            Block::Mirror { source, .. } => source.as_ref(),
            _ => None,
        }
    }

    /// 欄で書けない鏡（Zernike・Grid Sag・非球面・働きつきなど、.zmx を分けた鏡）の面。欄（半径・半直径・膜）は使わない
    pub fn mirror_shaped(&self) -> Option<&SurfSpec> {
        match &self.block {
            Block::Mirror { surface, .. } if !plain(surface) => Some(surface),
            _ => None,
        }
    }

    /// 鏡の半径・円錐係数・往路を戻るか（鏡でなければ既定）
    pub fn mirror(&self) -> MirrorData {
        match &self.block {
            Block::Mirror { surface, back, .. } if self.kind == ElemKind::Mirror => MirrorData {
                radius: surface.radius.unwrap_or_else(|| match surface.c {
                    Some(c) if c != 0.0 => 1.0 / c,
                    _ => 0.0,
                }),
                conic: surface.conic,
                back: *back,
            },
            _ => MirrorData::default(),
        }
    }

    /// 鏡の半径・円錐係数・往路を戻るかを書く。往路を戻るかを変えると、傾きは折り曲げ（`fold`）と鏡の傾き
    /// （置き方の `tilt`）の間で移す（[`Pick::mirror_tilt`] は同じ値のまま）
    pub fn set_mirror(&mut self, m: MirrorData) {
        let t = self.mirror_tilt();
        let r0 = self.mirror().radius;
        if let Block::Mirror {
            source: Some(_),
            back,
            ..
        } = &mut self.block
        {
            // カタログの鏡の曲率は品のもの（変えるのは面の上書き）
            *back = m.back;
        } else if let Block::Mirror { surface, back, .. } = &mut self.block {
            // 曲率は変わったときだけ書き直す（c で書いた鏡の値をビットのまま残す）
            if m.radius != r0 {
                surface.c = None;
                surface.radius = (m.radius != 0.0).then_some(m.radius);
            }
            surface.conic = m.conic;
            *back = m.back;
        }
        self.set_mirror_tilt(t);
    }

    /// 鏡の傾き x・y [deg]: 折り曲げる鏡は `fold`、往路を戻る鏡は置き方の `tilt`（鏡だけの傾き）
    pub fn mirror_tilt(&self) -> [f64; 2] {
        match &self.block {
            Block::Mirror {
                back: true, place, ..
            } => [place.tilt[0], place.tilt[1]],
            Block::Mirror { fold, .. } => *fold,
            _ => [0.0; 2],
        }
    }

    pub fn set_mirror_tilt(&mut self, t: [f64; 2]) {
        if let Block::Mirror {
            fold, back, place, ..
        } = &mut self.block
        {
            if *back {
                *fold = [0.0; 2];
                place.tilt[0] = t[0];
                place.tilt[1] = t[1];
            } else {
                *fold = t;
                place.tilt[0] = 0.0;
                place.tilt[1] = 0.0;
            }
        }
    }

    /// 鏡の膜
    pub fn mirror_coat(&self) -> &str {
        if self.mirror_source().is_some() {
            return self
                .face_set(0, "coating")
                .and_then(Value::as_str)
                .unwrap_or("");
        }
        match &self.block {
            Block::Mirror { surface, .. } => &surface.coating,
            _ => "",
        }
    }

    pub fn set_mirror_coat(&mut self, c: &str) {
        if self.mirror_source().is_some() {
            self.with_edits(|v| v.retain(|e| !(e.surface == 0 && e.field == "coating")));
            if !c.trim().is_empty() {
                self.set_edit(0, "coating", json!(c.trim()));
            }
            return;
        }
        if let Block::Mirror { surface, .. } = &mut self.block {
            surface.coating = c.trim().to_string();
        }
    }

    /// 鏡の半直径（自動は 0）
    pub fn mirror_semi(&self) -> f64 {
        if self.mirror_source().is_some() {
            return self
                .face_set(0, "semi")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
        }
        match &self.block {
            Block::Mirror { surface, .. } => match surface.semi {
                Some(Semi::Value(v)) => v,
                _ => 0.0,
            },
            _ => 0.0,
        }
    }

    /// 鏡の半直径を書く（0 は自動）
    pub fn set_mirror_semi(&mut self, v: f64) {
        if self.mirror_source().is_some() {
            self.with_edits(|v| v.retain(|e| !(e.surface == 0 && e.field == "semi")));
            if v != 0.0 {
                self.set_edit(0, "semi", json!(v));
            }
            return;
        }
        if let Block::Mirror { surface, .. } = &mut self.block {
            surface.semi = (v != 0.0).then_some(Semi::Value(v));
        }
    }
}

/// 新しい鏡の要素（平面、45° 折り曲げ、半直径 12.7 mm）
pub(super) fn new_mirror(p: &mut Pick) {
    debug_assert_eq!(p.kind, ElemKind::Mirror);
    p.set_block(
        read_block(&json!({"type": "mirror", "fold": [45.0, 0.0], "surface": { "semi": 12.7 } }))
            .expect("mirror block"),
    );
}
