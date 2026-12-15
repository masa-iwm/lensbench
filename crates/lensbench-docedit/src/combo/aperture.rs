//! 開口・遮蔽の要素（[`super::ElemKind::Aperture`]）: 開口を 1 つ持つ面のブロック（`surfaces` の面 1 つ）をそのまま持つ
//! （文書モデル 3 段目）。形と寸法はブロックの面の `aperture` から読み、欄はそこへ書く

use crate::combo::prelude::*;
use lensbench_project::Block;
use serde_json::json;

use super::{ApData, ApShape};

/// 開口・遮蔽の要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait ApertureEdit {
    /// 開口の形・寸法・外径 semi・偏心 dec を面の `aperture` に書き、面の semi を図の縦の広がりにする
    /// （面のほかの項目は残す）
    fn set_ap(&mut self, ap: ApData, semi: f64, dec: [f64; 2]);
}

impl ApertureEdit for Block {
    fn set_ap(&mut self, ap: ApData, semi: f64, dec: [f64; 2]) {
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
        if !matches!(self, Block::Surfaces { surfaces, .. } if !surfaces.is_empty()) {
            self.set_block(
                super::raw::read_block(&json!({ "type": "surfaces", "surfaces": [{ "t": 0.0 }] }))
                    .expect("surfaces block"),
            );
        }
        if let Block::Surfaces { surfaces, .. } = self {
            surfaces[0].aperture = Some(a);
            surfaces[0].semi = Some(lensbench_project::Semi::Value(crate::block_read::extent(
                ap, semi, dec,
            )));
        }
    }
}

/// 新しい開口の要素（円、外径 5 mm）
pub(super) fn new_aperture(p: &mut Block) {
    p.set_ap(ApData::DEFAULT, 5.0, [0.0; 2]);
}
