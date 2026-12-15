//! 鏡の要素（[`ElemKind::Mirror`]）: 鏡のブロックをそのまま持つ（文書モデル 3 段目）。欄（半径・円錐係数・傾き・
//! 半直径・膜・往路を戻る）はブロックの項目（面 `surface`・`fold`・置き方）を読み書きし、欄の無い項目は残す

use crate::block_read::BlockRead;
use crate::elem::prelude::*;
use lensbench_project::{Block, PartSource, Semi, SurfAction, SurfSpec};
use serde_json::{json, Value};

use super::raw::read_block;
use super::ElemKind;

/// 鏡の欄の値（[`Block::mirror`]。ブロックの項目から読む）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MirrorData {
    /// 曲率半径 [mm]（0 は平面）
    pub radius: f64,
    /// コーニック
    pub conic: f64,
    /// 往路を戻る（ダブルパス・干渉計の腕の端）
    pub back: bool,
    /// 軸外の鏡の、親の面の頂点から切り出しの中心までの x・y [mm]（ブロックの `off_axis`。[0, 0] は軸上）
    pub off_axis: [f64; 2],
}

impl MirrorData {
    /// 傾きを置き方の `tilt`（鏡だけの傾き）で持つ鏡か: 往路を戻る鏡と軸外の鏡（光軸の向きは面から決まり、`fold` は無い）
    pub fn own_tilt(&self) -> bool {
        self.back || self.off_axis != [0.0; 2]
    }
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

/// カタログの鏡を置く折り曲げの角度 [deg]。品の仕様の入射角 `aoi_deg`（数か範囲 [下, 上]）があればそれに合わせ、
/// 無ければ平面鏡は 45°、曲率のある鏡（凹・凸）は 0°（光軸に垂直に置いて折り返し、光軸が反転して続く）。
/// 範囲は、平面鏡は 45° が入ればそのまま、ほかは範囲の下の端（曲率のある鏡は収差の少ない小さい角度）
pub fn catalog_mirror_fold(curved: bool, aoi: Option<&serde_json::Value>) -> [f64; 2] {
    let want = if curved { 0.0 } else { 45.0 };
    let a = match aoi {
        Some(v) if v.is_number() => v.as_f64(),
        Some(serde_json::Value::Array(r)) => {
            // 範囲は [下, 上]（逆の順でも小さい方が下の端）
            let v: Vec<f64> = r.iter().filter_map(|x| x.as_f64()).collect();
            let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (lo <= hi).then_some(if lo <= want && want <= hi { want } else { lo })
        }
        _ => None,
    };
    // 折り曲げは 0〜90°（品のデータの外れた値はそこへ収める）
    [
        a.filter(|x| x.is_finite())
            .map_or(want, |x| x.clamp(0.0, 90.0)),
        0.0,
    ]
}

/// 鏡の要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait MirrorEdit {
    /// カタログの鏡（面は品から。半直径・膜は面の上書き）。fold は折り曲げの角度 x・y [deg]
    /// （既定の角度の決め方は [`catalog_mirror_fold`]）
    fn catalog_mirror(src: PartSource, fold: [f64; 2]) -> Block;
    /// 欄で書けない鏡（Zernike・Grid Sag・非球面・働きつきなど、.zmx を分けた鏡）の面。欄（半径・半直径・膜）は使わない
    fn mirror_shaped(&self) -> Option<&SurfSpec>;
    /// 鏡の半径・円錐係数・往路を戻るか（鏡でなければ既定）
    fn mirror(&self) -> MirrorData;
    /// 鏡の半径・円錐係数・往路を戻るかを書く。往路を戻るかを変えると、傾きは折り曲げ（`fold`）と鏡の傾き
    /// （置き方の `tilt`）の間で移す（[`Block::mirror_tilt`] は同じ値のまま）
    fn set_mirror(&mut self, m: MirrorData);
    /// 鏡の傾き x・y [deg]: 折り曲げる鏡は `fold`、往路を戻る鏡・軸外の鏡は置き方の `tilt`（鏡だけの傾き）
    fn mirror_tilt(&self) -> [f64; 2];
    fn set_mirror_tilt(&mut self, t: [f64; 2]);
    /// 鏡の膜
    fn mirror_coat(&self) -> &str;
    fn set_mirror_coat(&mut self, c: &str);
    /// 鏡の半直径を書く（0 は自動）
    fn set_mirror_semi(&mut self, v: f64);
}

impl MirrorEdit for Block {
    fn catalog_mirror(src: PartSource, fold: [f64; 2]) -> Block {
        let mut p = Block::new(ElemKind::Mirror);
        p.set_block(
            read_block(&json!({"type": "mirror", "fold": fold, "source": src}))
                .expect("mirror block"),
        );
        p
    }

    fn mirror_shaped(&self) -> Option<&SurfSpec> {
        match self {
            Block::Mirror { surface, .. } if !plain(surface) => Some(surface),
            _ => None,
        }
    }

    fn mirror(&self) -> MirrorData {
        match self {
            Block::Mirror {
                surface,
                back,
                off_axis,
                ..
            } if self.kind() == ElemKind::Mirror => MirrorData {
                off_axis: *off_axis,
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

    fn set_mirror(&mut self, m: MirrorData) {
        let m0 = self.mirror();
        // 軸外にする・軸上に戻すと、折り曲げの角は意味が変わるので傾きは 0 から
        let off = |m: &MirrorData| m.off_axis != [0.0; 2];
        let t = if off(&m) != off(&m0) {
            [0.0; 2]
        } else {
            self.mirror_tilt()
        };
        let r0 = m0.radius;
        if let Block::Mirror {
            source: Some(_),
            back,
            off_axis,
            ..
        } = self
        {
            // カタログの鏡の曲率は品のもの（変えるのは面の上書き）
            *back = m.back;
            *off_axis = m.off_axis;
        } else if let Block::Mirror {
            surface,
            back,
            off_axis,
            ..
        } = self
        {
            *off_axis = m.off_axis;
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

    fn mirror_tilt(&self) -> [f64; 2] {
        match self {
            Block::Mirror { place, .. } if self.mirror().own_tilt() => {
                [place.tilt[0], place.tilt[1]]
            }
            Block::Mirror { fold, .. } => *fold,
            _ => [0.0; 2],
        }
    }

    fn set_mirror_tilt(&mut self, t: [f64; 2]) {
        let own = self.mirror().own_tilt();
        if let Block::Mirror { fold, place, .. } = self {
            if own {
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

    fn mirror_coat(&self) -> &str {
        if self.mirror_source().is_some() {
            return self
                .face_set(0, "coating")
                .and_then(Value::as_str)
                .unwrap_or("");
        }
        match self {
            Block::Mirror { surface, .. } => &surface.coating,
            _ => "",
        }
    }

    fn set_mirror_coat(&mut self, c: &str) {
        if self.mirror_source().is_some() {
            self.with_edits(|v| v.retain(|e| !(e.surface == 0 && e.field == "coating")));
            if !c.trim().is_empty() {
                self.set_edit(0, "coating", json!(c.trim()));
            }
            return;
        }
        if let Block::Mirror { surface, .. } = self {
            surface.coating = c.trim().to_string();
        }
    }

    fn set_mirror_semi(&mut self, v: f64) {
        if self.mirror_source().is_some() {
            self.with_edits(|v| v.retain(|e| !(e.surface == 0 && e.field == "semi")));
            if v != 0.0 {
                self.set_edit(0, "semi", json!(v));
            }
            return;
        }
        if let Block::Mirror { surface, .. } = self {
            surface.semi = (v != 0.0).then_some(Semi::Value(v));
        }
    }
}

/// 新しい鏡の要素（平面、45° 折り曲げ、半直径 12.7 mm）
pub(super) fn new_mirror(p: &mut Block) {
    p.set_block(
        read_block(&json!({"type": "mirror", "fold": [45.0, 0.0], "surface": { "semi": 12.7 } }))
            .expect("mirror block"),
    );
}
