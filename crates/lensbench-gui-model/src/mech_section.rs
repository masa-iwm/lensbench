//! 機構部品の寸法の断面図: 軸を含む面の断面（横が z、縦が半径。上下に対称）。外形の壁を塗り、穴は抜く。座は保持径の
//! 縦の線、端のねじはオスなら外形の縁、メスなら穴の縁の太い線

use lensbench_draw::color::Rgba;
use lensbench_draw::geom::{v2, Rect2};
use lensbench_draw::prim::Prim;
use lensbench_project::MechSpec;

/// 図の色
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// 図の背景（穴を抜く色）
    pub back: Rgba,
    pub wall: Rgba,
    pub edge: Rgba,
    pub axis: Rgba,
    pub seat: Rgba,
    pub thread: Rgba,
}

/// 図の端から空ける幅 [px]
const PAD: f32 = 6.0;

/// 図の矩形 `rect` に部品 `s` の断面を描く形。大きさの無い部品は空
pub fn paint(rect: Rect2, s: &MechSpec, look: &Look) -> Vec<Prim<'static>> {
    let len = if s.length > 0.0 {
        s.length
    } else {
        s.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
    };
    let z0 = s.bores.iter().map(|b| b.z0).fold(0.0, f64::min);
    let z1 = s.bores.iter().map(|b| b.z1).fold(len, f64::max);
    let r_out = s.outer_diameter / 2.0;
    let r_max = s
        .bores
        .iter()
        .map(|b| b.diameter / 2.0)
        .chain(s.holds.map(|h| h.diameter.max(h.max_diameter) / 2.0))
        .fold(r_out, f64::max);
    if !(z1 > z0 && r_max > 0.0 && r_max.is_finite() && z1.is_finite()) {
        return Vec::new();
    }
    let inner = rect.shrink(PAD);
    let k = (inner.width() as f64 / (z1 - z0)).min(inner.height() as f64 / (2.0 * r_max));
    let cx = inner.center().x - ((z1 - z0) * k / 2.0) as f32;
    let cy = inner.center().y;
    let at = |z: f64, r: f64| v2(cx + ((z - z0) * k) as f32, cy - (r * k) as f32);
    let mut out = Vec::new();
    // 壁を塗って縁取ってから穴を抜く（縁の端の縦の辺と光軸の側の辺は、穴の所では穴の塗りで消える）
    if r_out > 0.0 && len > 0.0 {
        for sg in [1.0, -1.0] {
            let r = Rect2::from_two_pos(at(0.0, 0.0), at(len, sg * r_out));
            out.push(Prim::Fill(r, look.wall));
            // 太さ 1 の縁を矩形の内側に
            let e = r.shrink(0.5);
            let [a, b, c, d] = [
                v2(e.left(), e.top()),
                v2(e.right(), e.top()),
                v2(e.right(), e.bottom()),
                v2(e.left(), e.bottom()),
            ];
            out.extend([[a, b], [b, c], [c, d], [d, a]].map(|q| Prim::Seg(q, look.edge, 1.0)));
        }
    }
    for b in &s.bores {
        let r = b.diameter / 2.0;
        let hole = Rect2::from_two_pos(at(b.z0, r), at(b.z1, -r));
        out.push(Prim::Fill(hole, look.back));
        for r in [r, -r] {
            out.push(Prim::Seg([at(b.z0, r), at(b.z1, r)], look.edge, 1.0));
        }
    }
    // 光軸
    out.push(Prim::Seg(
        [v2(rect.left(), cy), v2(rect.right(), cy)],
        look.axis,
        1.0,
    ));
    // 座（保持する要素が当たる位置、保持径）
    if let Some(h) = &s.holds {
        let r = h.diameter / 2.0;
        out.push(Prim::Seg(
            [at(h.seat_z, r), at(h.seat_z, -r)],
            look.seat,
            2.0,
        ));
    }
    // 端のねじ: 前は 0 から奥へ、後ろは長さから手前へ（引っ込みの分ずらす）
    let bore_at = |z: f64| {
        s.bores
            .iter()
            .filter(|b| b.z0 <= z && z <= b.z1)
            .map(|b| b.diameter / 2.0)
            .fold(f64::NAN, f64::min)
    };
    for (t, front) in [(&s.front_thread, true), (&s.back_thread, false)] {
        let Some(t) = t else { continue };
        let (a, b) = if front {
            (t.recess, t.recess + t.length)
        } else {
            (len - t.recess - t.length, len - t.recess)
        };
        let r = if t.male {
            r_out
        } else {
            bore_at((a + b) / 2.0)
        };
        if !(r.is_finite() && r > 0.0 && b > a) {
            continue;
        }
        for r in [r, -r] {
            out.push(Prim::Seg([at(a, r), at(b, r)], look.thread, 3.0));
        }
    }
    out
}
