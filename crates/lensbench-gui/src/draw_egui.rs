//! `lensbench-draw` の形と egui の間の当て板: 点・矩形・色を写し、2D の図の塗る形の並びを egui の形にして塗る

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use lensbench_draw::color::Rgba;
use lensbench_draw::geom::{v2, Align, Rect2, V2};
use lensbench_draw::view2d::{Font, Prim};

pub(crate) fn pos(p: V2) -> Pos2 {
    Pos2::new(p.x, p.y)
}

pub(crate) fn vec(p: V2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

pub(crate) fn v(p: Pos2) -> V2 {
    v2(p.x, p.y)
}

pub(crate) fn rect(r: Rect2) -> Rect {
    Rect::from_min_max(pos(r.min), pos(r.max))
}

pub(crate) fn rect2(r: Rect) -> Rect2 {
    Rect2::from_min_max(v(r.min), v(r.max))
}

pub(crate) fn rgba(c: Color32) -> Rgba {
    Rgba(c.to_array())
}

pub(crate) fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_premultiplied(c.0[0], c.0[1], c.0[2], c.0[3])
}

pub(crate) fn font(f: Font) -> FontId {
    match f {
        Font::Prop(s) => FontId::proportional(s),
        Font::Mono(s) => FontId::monospace(s),
    }
}

fn align(a: [Align; 2]) -> Align2 {
    let one = |a: Align| match a {
        Align::Min => egui::Align::Min,
        Align::Center => egui::Align::Center,
        Align::Max => egui::Align::Max,
    };
    Align2([one(a[0]), one(a[1])])
}

/// 点の並びを写す（同じ大きさの型なので、並びの置き場はそのまま使い回される）
fn pts(p: Vec<V2>) -> Vec<Pos2> {
    p.into_iter().map(pos).collect()
}

/// 2D の図の形を並びの順に塗る
pub(crate) fn paint2(painter: &Painter, prims: Vec<Prim>) {
    for p in prims {
        match p {
            Prim::Seg(q, c, w) => {
                painter.line_segment([pos(q[0]), pos(q[1])], Stroke::new(w, color(c)));
            }
            Prim::Line(q, c, w) => {
                painter.add(Shape::line(pts(q), Stroke::new(w, color(c))));
            }
            Prim::Dashed(q, c, w, dash, gap) => {
                painter.add(Shape::dashed_line(
                    &pts(q),
                    Stroke::new(w, color(c)),
                    dash,
                    gap,
                ));
            }
            Prim::Convex(q, fill, c, w) => {
                painter.add(Shape::convex_polygon(
                    pts(q),
                    color(fill),
                    Stroke::new(w, color(c)),
                ));
            }
            Prim::Body(q, tris, fill, c, w) => {
                // 塗る網は閉じた線の最後（最初と同じ点）を除いた点で
                let mut mesh = egui::Mesh::default();
                for &p in &q[..q.len().saturating_sub(1)] {
                    mesh.colored_vertex(pos(p), color(fill));
                }
                for &[a, b, c] in tris.iter() {
                    mesh.add_triangle(a as u32, b as u32, c as u32);
                }
                painter.add(Shape::mesh(mesh));
                painter.add(Shape::line(pts(q), Stroke::new(w, color(c))));
            }
            Prim::Ring(c, r, col, w) => {
                painter.circle_stroke(pos(c), r, Stroke::new(w, color(col)));
            }
            Prim::Text(t) => {
                // Painter::text と同じ（字を複製しないよう組むところから）
                let c = color(t.color);
                let galley = painter.layout_no_wrap(t.text.into_owned(), font(t.font), c);
                let r = align(t.align).anchor_size(pos(t.pos), galley.size());
                painter.galley(r.min, galley, c);
            }
        }
    }
}
