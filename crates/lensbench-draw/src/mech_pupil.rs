//! 機構のケラレの瞳の図: 視野・波長ごとに瞳の格子の点を、点の結果（0 = 通る、-1 = 開口、-2 = 止まる、k ≥ 1 =
//! 最初に切った部品 k）の色で並べる（フットプリントのような見た目）。色・字・凡例はツールキットの側

use crate::color::Rgba;
use crate::geom::{v2, Rect2, V2};
use crate::prim::Prim;

/// 格子の間隔（正規化した瞳で）: 点の x の違う値の数から
pub fn pitch(px: &[f64]) -> f64 {
    let mut xs: Vec<f64> = px.to_vec();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    if xs.len() < 2 {
        2.0
    } else {
        2.0 / (xs.len() - 1) as f64
    }
}

/// 1 枚の図（正方形の rect）の塗る形: 瞳の縁の円（色 ring）と、点ごとの格子の升（色は結果 states から）。正規化
/// した瞳の半径 1 が図の半径（の少し内側）、上が +y。d は格子の間隔（[`pitch`]）
pub fn paint(
    rect: Rect2,
    px: &[f64],
    py: &[f64],
    d: f64,
    states: impl Iterator<Item = i64>,
    color: &dyn Fn(i64) -> Rgba,
    ring: Rgba,
) -> Vec<Prim<'static>> {
    let side = rect.width();
    let c0 = rect.center();
    let mut out = vec![Prim::Ring(c0, side * 0.5 - 1.0, ring, 1.0)];
    let scale = (side * 0.5 - 2.0) as f64 / (1.0 + 0.5 * d);
    let cell = ((d * scale) as f32 * 0.9).max(1.0);
    for ((x, y), q) in px.iter().zip(py).zip(states) {
        let c = c0 + v2((x * scale) as f32, -(y * scale) as f32);
        out.push(Prim::Fill(
            Rect2::from_center_size(c, V2::splat(cell)),
            color(q),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_of_the_grid() {
        assert!((pitch(&[-1.0, 0.0, 1.0, 0.0]) - 1.0).abs() < 1e-12);
        assert_eq!(pitch(&[0.0]), 2.0);
    }

    /// 縁の円と、点ごとの升（上が +y、色は結果から）
    #[test]
    fn cells_of_the_pupil() {
        let rect = Rect2::from_min_size(V2::ZERO, v2(132.0, 132.0));
        let col = |q: i64| Rgba::rgb((q + 2) as u8, 0, 0);
        let p = paint(
            rect,
            &[0.0, 1.0],
            &[0.0, 1.0],
            1.0,
            [0, -1].into_iter(),
            &col,
            Rgba::rgb(9, 9, 9),
        );
        assert_eq!(
            p[0],
            Prim::Ring(v2(66.0, 66.0), 65.0, Rgba::rgb(9, 9, 9), 1.0)
        );
        // 半径 64 px を 1.5 で割った 1 あたり、升は間隔の 9 割
        let k = 64.0 / 1.5;
        let Prim::Fill(r, c) = p[2] else {
            panic!("{:?}", p[2]);
        };
        assert!((r.center() - v2(66.0 + k as f32, 66.0 - k as f32)).length() < 1e-4);
        assert!((r.width() - (k * 0.9) as f32).abs() < 1e-4);
        assert_eq!(c, col(-1));
    }
}
