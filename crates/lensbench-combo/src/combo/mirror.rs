//! 鏡の要素（[`ElemKind::Mirror`]）: 鏡のブロックをそのまま持つ（文書モデル 3 段目）。欄（半径・円錐係数・傾き・
//! 半直径・膜・往路を戻る）はブロックの項目を読み書きし、開口・行などの欄の無い項目は残す

use lensbench_project::Block;
use serde_json::json;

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

impl Pick {
    /// 行で書いた鏡（Zernike・Grid Sag など、.zmx を分けた鏡）の行。欄（半径・半直径・膜）は使わない
    pub fn mirror_row(&self) -> Option<&lensbench_project::sysfile_v2::Row> {
        match &self.block {
            Block::Mirror { row: Some(r), .. } => Some(r),
            _ => None,
        }
    }

    /// 鏡の半径・円錐係数・往路を戻るか（鏡でなければ既定）
    pub fn mirror(&self) -> MirrorData {
        match &self.block {
            Block::Mirror {
                radius,
                conic,
                back,
                ..
            } if self.kind == ElemKind::Mirror => MirrorData {
                radius: radius.unwrap_or(0.0),
                conic: *conic,
                back: *back,
            },
            _ => MirrorData::default(),
        }
    }

    /// 鏡の半径・円錐係数・往路を戻るかを書く
    pub fn set_mirror(&mut self, m: MirrorData) {
        if let Block::Mirror {
            radius,
            conic,
            back,
            ..
        } = &mut self.block
        {
            *radius = (m.radius != 0.0).then_some(m.radius);
            *conic = m.conic;
            *back = m.back;
        }
    }

    /// 鏡の傾き x・y [deg]
    pub fn mirror_tilt(&self) -> [f64; 2] {
        match &self.block {
            Block::Mirror { tilt, .. } => *tilt,
            _ => [0.0; 2],
        }
    }

    pub fn set_mirror_tilt(&mut self, t: [f64; 2]) {
        if let Block::Mirror { tilt, .. } = &mut self.block {
            *tilt = t;
        }
    }

    /// 鏡の膜（行で書いた鏡は行の中なので空）
    pub fn mirror_coat(&self) -> &str {
        match &self.block {
            Block::Mirror { coat, .. } => coat,
            _ => "",
        }
    }

    pub fn set_mirror_coat(&mut self, c: &str) {
        if let Block::Mirror { coat, .. } = &mut self.block {
            *coat = c.trim().to_string();
        }
    }

    /// 鏡の半直径（行で書いた鏡は行の semi）
    pub fn mirror_semi(&self) -> f64 {
        match &self.block {
            Block::Mirror { row: Some(r), .. } => match r.semi {
                Some(lensbench_project::sysfile_v2::Semi::Value(v)) => v,
                _ => 0.0,
            },
            Block::Mirror { semi, .. } => *semi,
            _ => 0.0,
        }
    }
}

/// 新しい鏡の要素（平面、45° 折り曲げ、半直径 12.7 mm）
pub(super) fn new_mirror(p: &mut Pick) {
    debug_assert_eq!(p.kind, ElemKind::Mirror);
    p.block = read_block(&json!({ "type": "mirror", "tilt": [45.0, 0.0], "semi": 12.7 }))
        .expect("mirror block");
}
