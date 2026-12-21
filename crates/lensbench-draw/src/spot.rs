//! スポット図の見え方（拡大・移動）。点は µm、縦は上が正

use crate::geom::{v2, V2};
use crate::nav::PanZoom;

/// スポット図の拡大の倍率 z（1 が全体）と、枠の中心に来る点 off [µm]（縦は上が正）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpotView {
    pub z: f32,
    pub off: V2,
}

impl SpotView {
    /// 全体表示
    pub const FIT: SpotView = SpotView {
        z: 1.0,
        off: V2::ZERO,
    };

    /// 操作 pz を当てる（戻る・進むは先に [`crate::nav::History::step`] で）。center は枠の中心（画面）、
    /// s0 は倍率 1 の 1 µm の画面の長さ [px]。拡大は指した点を動かさず、全体より縮小しない
    pub fn apply(&mut self, pz: &PanZoom, center: V2, s0: f32) {
        if pz.reset {
            *self = Self::FIT;
            return;
        }
        let SpotView { mut z, mut off } = *self;
        // 画面の px の差を µm に（y は上が正）
        let to_um = |v: V2, z: f32| v2(v.x, -v.y) / (s0 * z);
        off -= to_um(pz.pan, z);
        if let Some(p) = pz.at {
            let d = p - center;
            let under = off + to_um(d, z);
            z = (z * pz.zoom).clamp(1.0, 1e4);
            off = under - to_um(d, z);
        }
        if z <= 1.0 + 1e-4 {
            off = V2::ZERO;
        }
        *self = SpotView { z, off };
    }
}

impl Default for SpotView {
    fn default() -> Self {
        Self::FIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 指した所の点は拡大しても動かず、移動は画面の向き（縦は上が正）、全体に戻すと中心へ
    #[test]
    fn spot_zoom_keeps_point_under_pointer() {
        let c = v2(100.0, 100.0);
        let s0 = 2.0;
        let mut v = SpotView::FIT;
        v.apply(
            &PanZoom {
                zoom: 4.0,
                at: Some(v2(120.0, 90.0)),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        // 指した点 (20, -10) px は倍率 1 で (10, 5) µm
        let under = v.off + v2(20.0, 10.0) / (s0 * v.z);
        assert_eq!(v.z, 4.0);
        assert!((under - v2(10.0, 5.0)).length() < 1e-5, "{v:?}");
        let before = v.off;
        v.apply(
            &PanZoom {
                pan: v2(8.0, 8.0),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert!((v.off - (before + v2(-1.0, 1.0))).length() < 1e-6, "{v:?}");
        // 縮小は全体まで（中心に戻る）
        v.apply(
            &PanZoom {
                zoom: 0.01,
                at: Some(c),
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert_eq!(v, SpotView::FIT);
        v.z = 3.0;
        v.apply(
            &PanZoom {
                reset: true,
                ..PanZoom::NONE
            },
            c,
            s0,
        );
        assert_eq!(v, SpotView::FIT);
    }
}
