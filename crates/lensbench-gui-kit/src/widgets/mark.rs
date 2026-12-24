//! 開閉・候補の三角の印。字（▼ ⏷ ⏵）で出すと、縦の位置が字を持つフォントと先頭のフォントの寸法で変わり、
//! 横の文字とずれる（Windows の游ゴシックで 1〜2 px 上に出た）ので、形で描く

use egui::{pos2, Color32, Painter, Pos2, Shape, Stroke};

/// 三角の向き
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// 開いている・候補を開く
    Down,
    /// 閉じている
    Right,
}

/// c を真ん中に、底辺 w の三角の頂点
fn corners(c: Pos2, w: f32, dir: Dir) -> [Pos2; 3] {
    let (a, b) = (w / 2.0, w * 0.3);
    match dir {
        Dir::Down => [
            pos2(c.x - a, c.y - b),
            pos2(c.x + a, c.y - b),
            pos2(c.x, c.y + b),
        ],
        Dir::Right => [
            pos2(c.x - b, c.y - a),
            pos2(c.x + b, c.y),
            pos2(c.x - b, c.y + a),
        ],
    }
}

/// c を真ん中に、底辺 w の三角を描く
pub fn triangle(p: &Painter, c: Pos2, w: f32, dir: Dir, color: Color32) {
    let pts = corners(c, w, dir).to_vec();
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 印はどちらの向きでも、渡した点を真ん中にする
    #[test]
    fn triangles_are_centered() {
        for dir in [Dir::Down, Dir::Right] {
            let r = egui::Rect::from_points(&corners(pos2(30.0, 10.0), 8.0, dir));
            assert!((r.center() - pos2(30.0, 10.0)).length() < 1e-4, "{r:?}");
        }
    }
}
