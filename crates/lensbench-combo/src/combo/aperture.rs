//! 開口・遮蔽の要素（[`ElemKind::Aperture`]）: 開口を 1 つ持つ面のブロック（`surfaces` の面 1 つ）をそのまま持つ
//! （文書モデル 3 段目）。形と寸法はブロックの面の `aperture` から読み、欄はそこへ書く

use crate::block_read::BlockRead;
use lensbench_project::Block;
use serde_json::{json, Value};

use super::{ApData, ApShape, ElemKind, Pick};

impl Pick {
    /// 開口の形と寸法（開口の要素でなければ既定）
    pub fn ap(&self) -> ApData {
        self.block.ap()
    }

    /// 開口の偏心（`aperture` の dx・dy）
    pub fn ap_dec(&self) -> [f64; 2] {
        self.block.ap_dec()
    }

    /// 円の開口・遮蔽の外径、スパイダーの図の半径（面の semi から偏心を引いたもの）
    pub fn ap_semi(&self) -> f64 {
        self.block.ap_semi()
    }

    /// 開口の形・寸法・外径 semi・偏心 dec を面の `aperture` に書き、面の semi を図の縦の広がりにする
    /// （面のほかの項目は残す）
    pub fn set_ap(&mut self, ap: ApData, semi: f64, dec: [f64; 2]) {
        let [dx, dy] = dec;
        let a = match ap.shape {
            ApShape::Circle => json!({
                "type": "circular", "min": ap.min.max(0.0), "max": semi, "dx": dx, "dy": dy,
            }),
            ApShape::Rect => {
                json!({ "type": "rect", "hx": ap.half[0], "hy": ap.half[1], "dx": dx, "dy": dy })
            }
            ApShape::Ellipse => json!({
                "type": "ellipse", "hx": ap.half[0], "hy": ap.half[1], "dx": dx, "dy": dy,
            }),
            ApShape::Obscuration => json!({
                "type": "obscuration", "min": ap.min.max(0.0), "max": semi, "dx": dx, "dy": dy,
            }),
            ApShape::Spider => json!({
                "type": "spider", "width": ap.spider_width.max(0.0), "arms": ap.spider_arms.max(1),
                "dx": dx, "dy": dy,
            }),
        };
        let Ok(a) = serde_json::from_value::<lensbench_project::SurfAperture>(a) else {
            return;
        };
        if !matches!(&self.block, Block::Surfaces { surfaces, .. } if !surfaces.is_empty()) {
            self.set_block(
                super::raw::read_block(&json!({ "type": "surfaces", "surfaces": [{ "t": 0.0 }] }))
                    .expect("surfaces block"),
            );
        }
        if let Block::Surfaces { surfaces, .. } = &mut self.block {
            surfaces[0].aperture = Some(a);
            surfaces[0].semi = Some(lensbench_project::Semi::Value(crate::block_read::extent(
                ap, semi, dec,
            )));
        }
    }

    /// 開口・遮蔽の、図の縦の広がり（光軸から）。外の縁
    pub fn ap_extent(&self) -> f64 {
        self.block.ap_extent()
    }
}

/// ブロックが開口の要素で持てる面のブロックか（面 1 つ、厚さ 0、知っている形の開口）
pub fn is_aperture_block(b: &Value) -> bool {
    let Some([sf]) = b["surfaces"].as_array().map(Vec::as_slice) else {
        return false;
    };
    // 開口の要素が書くのは厚さ 0・開口・半径だけ（曲率・ガラス・膜などがあれば面の並びのまま開く）
    let only_ap = sf.as_object().is_some_and(|o| {
        o.keys()
            .all(|k| matches!(k.as_str(), "t" | "aperture" | "semi"))
    });
    b["type"] == "surfaces"
        && only_ap
        && sf["t"].as_f64().unwrap_or(0.0) == 0.0
        && matches!(
            sf["aperture"]["type"].as_str(),
            Some("circular" | "obscuration" | "rect" | "ellipse" | "spider")
        )
}

/// 新しい開口の要素（円、外径 5 mm）
pub(super) fn new_aperture(p: &mut Pick) {
    debug_assert_eq!(p.kind, ElemKind::Aperture);
    p.set_ap(ApData::DEFAULT, 5.0, [0.0; 2]);
}
