//! 2D の図の形の並び（[`Shapes`]）。図は毎フレーム描き直すが、形は系を変えるまで、画面への写し方は図を動かすまで同じ。
//! 面の多い系の玉と光線は数万の点を持つので、点の範囲と、最後の写し方で間引いた画面の線を覚えておく

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::geom::{bounds, V2};
use crate::poly::{thin, triangulate_cached};
use crate::view2d::{Solid, Xform};

/// 間引く幅 [px]（これより近い点は画面で見分けられない）
const TOL: f32 = 0.2;

/// 図の形
pub trait Shape: Clone {
    /// 画面の形
    type Drawn;
    /// 点 [z, y] mm
    fn pts(&self) -> &[[f64; 2]];
    /// 写し方 `xf` での画面の形（見分けられない点は間引く）
    fn draw(&self, xf: Xform) -> Self::Drawn;
}

/// 2D の光線: 色の番号（[`crate::rays::FAINT`] の印付き）と点
pub type Ray2 = (usize, Vec<[f64; 2]>);

impl Shape for Ray2 {
    type Drawn = Vec<V2>;
    fn pts(&self) -> &[[f64; 2]] {
        &self.1
    }
    fn draw(&self, xf: Xform) -> Vec<V2> {
        thin(self.1.iter().map(|&q| xf.to(q)).collect(), TOL)
    }
}

/// 玉の断面の、閉じた縁（最後の点は最初と同じ）と、塗る三角形（点の番号）
pub type Outline = (Vec<V2>, Arc<Vec<[usize; 3]>>);

impl Shape for Solid {
    type Drawn = Outline;
    fn pts(&self) -> &[[f64; 2]] {
        &self.pts
    }
    /// 凹面のある玉（両凹・メニスカス）の断面は凸でないので、三角形に分けて塗る
    fn draw(&self, xf: Xform) -> Outline {
        let closed = self.pts.iter().chain(self.pts.first());
        let line = thin(closed.map(|&q| xf.to(q)).collect(), TOL);
        let tris = triangulate_cached(&line[..line.len().saturating_sub(1)]);
        (line, tris)
    }
}

/// 最後の写し方と、それで描いた形
type Seen<T> = Option<(Xform, Arc<Vec<T>>)>;

/// 図の形の並び
#[derive(Debug)]
pub struct Shapes<T: Shape> {
    items: Vec<T>,
    bounds: OnceLock<[[f64; 2]; 2]>,
    seen: Mutex<Seen<T::Drawn>>,
}

impl<T: Shape> Shapes<T> {
    /// 形を書き換える（覚えは捨てる）
    pub fn items_mut(&mut self) -> &mut [T] {
        self.bounds = OnceLock::new();
        self.seen = Mutex::new(None);
        &mut self.items
    }

    /// 全部の点の [最小, 最大]（点が無ければ [∞, -∞]）
    pub fn bounds(&self) -> [[f64; 2]; 2] {
        let pts = || bounds(self.items.iter().flat_map(Shape::pts));
        *self.bounds.get_or_init(pts)
    }

    /// 写し方 `xf` での画面の形（並びは同じ）
    pub fn on_screen(&self, xf: Xform) -> Arc<Vec<T::Drawn>> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, drawn)) = seen.as_ref().filter(|(at, _)| *at == xf) {
            return Arc::clone(drawn);
        }
        let drawn = Arc::new(self.items.iter().map(|s| s.draw(xf)).collect());
        *seen = Some((xf, Arc::clone(&drawn)));
        drawn
    }
}

impl<T: Shape> From<Vec<T>> for Shapes<T> {
    fn from(items: Vec<T>) -> Shapes<T> {
        Shapes {
            items,
            bounds: OnceLock::new(),
            seen: Mutex::new(None),
        }
    }
}

impl<T: Shape> Default for Shapes<T> {
    fn default() -> Shapes<T> {
        Vec::new().into()
    }
}

impl<T: Shape> Clone for Shapes<T> {
    fn clone(&self) -> Shapes<T> {
        self.items.clone().into()
    }
}

impl<T: Shape> FromIterator<T> for Shapes<T> {
    fn from_iter<I: IntoIterator<Item = T>>(it: I) -> Shapes<T> {
        Vec::from_iter(it).into()
    }
}

impl<T: Shape> IntoIterator for Shapes<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl<'a, T: Shape> IntoIterator for &'a Shapes<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

impl<T: Shape> std::ops::Deref for Shapes<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 覚えた線は写し方が同じ間だけ使い、写し方か形が変われば作り直す
    #[test]
    fn remembered_lines_follow_the_view_and_the_shapes() {
        let line = |h: f64| vec![[0.0, h], [1.0, h + 1e-6], [2.0, h], [3.0, h + 5.0]];
        let mut rays = Shapes::from(vec![(1, line(0.0)), (2, line(-4.0))]);
        let at = |s: f64| Xform {
            center: V2::ZERO,
            cz: 0.0,
            cy: 0.0,
            s,
        };
        let fresh = |r: &Shapes<Ray2>, xf| r.clone().on_screen(xf);
        let one = rays.on_screen(at(10.0));
        assert_eq!(one[0].len(), 3);
        assert!(Arc::ptr_eq(&one, &rays.on_screen(at(10.0))));
        let two = rays.on_screen(at(20.0));
        assert_ne!(one, two);
        assert_eq!(two, fresh(&rays, at(20.0)));
        assert_eq!(rays.bounds(), [[0.0, -4.0], [3.0, 5.0]]);
        rays.items_mut()[0].1[3] = [9.0, 8.0];
        assert_eq!(rays.bounds(), [[0.0, -4.0], [9.0, 8.0]]);
        let new = rays.on_screen(at(20.0));
        assert_ne!(two, new);
        assert_eq!(new, fresh(&rays, at(20.0)));
    }

    /// 玉の縁は閉じ、三角形は縁の点の中を指す
    #[test]
    fn a_solid_is_a_closed_outline_with_triangles() {
        let pts = vec![[0.0, -5.0], [4.0, -5.0], [2.0, 0.0], [4.0, 5.0], [0.0, 5.0]];
        let solid = Solid {
            pts,
            ..Default::default()
        };
        let xf = Xform {
            center: V2::ZERO,
            cz: 0.0,
            cy: 0.0,
            s: 10.0,
        };
        let (line, tris) = solid.draw(xf);
        assert_eq!((line.len(), line.first()), (6, line.last()));
        assert!(tris.len() == 3 && tris.iter().flatten().all(|&i| i < 5));
    }
}
