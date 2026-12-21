//! `lensbench-draw` の点・矩形と egui の間の写し

use egui::{Pos2, Rect, Vec2};
use lensbench_draw::geom::{v2, Rect2, V2};

pub fn pos(p: V2) -> Pos2 {
    Pos2::new(p.x, p.y)
}

pub fn vec(p: V2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

pub fn v(p: Pos2) -> V2 {
    v2(p.x, p.y)
}

pub fn vv(p: Vec2) -> V2 {
    v2(p.x, p.y)
}

pub fn rect(r: Rect2) -> Rect {
    Rect::from_min_max(pos(r.min), pos(r.max))
}

pub fn rect2(r: Rect) -> Rect2 {
    Rect2::from_min_max(v(r.min), v(r.max))
}
