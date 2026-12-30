//! 同じ所にある立体・面を見分けて 1 つにまとめる

use lensbench_core::math::*;
use lensbench_core::System;

use super::cut::{common, has_edge};
use super::{Face, Outline, Poly, Solid, SolidKind};

/// 立体・面の重なりを見分ける鍵（頂点・軸の向き・曲率を 1e-6 で丸めたもの）
pub(super) fn face_key(f: &Face) -> Vec<i64> {
    let q = |v: f64| (v * 1e6).round() as i64;
    let mut k: Vec<i64> = f.frame.o.iter().map(|&v| q(v)).collect();
    k.extend(f.axis().iter().map(|&v| q(v)));
    k.push(q(f.c * 1e3));
    k.push(q(f.cx * 1e3));
    k.extend(f.off.iter().map(|&v| q(v)));
    match f.outline {
        Outline::Circle => {}
        Outline::Ellipse(h) => k.extend([1, q(h[0]), q(h[1])]),
        Outline::Rect(h) => k.extend([2, q(h[0]), q(h[1])]),
    }
    k
}

/// 面の位置・向き・曲率だけの鍵（描く範囲の中心と形を見ない）
pub(super) fn place_key(f: &Face) -> Vec<i64> {
    face_key(&f.clone().whole())
}

/// 2 面で挟まれた立体の鍵（前後の面を入れ替えても同じ）
fn swapped(mut a: Vec<i64>, mut b: Vec<i64>) -> Vec<i64> {
    if a > b {
        std::mem::swap(&mut a, &mut b);
    }
    a.extend(b);
    a
}

/// 2 面で挟まれた立体の置き場所の鍵（大きさも開口の形も見ない）。同じなら [`Solid::grow`] で 1 つにできるかを見る
pub(super) fn pair_key(front: &Face, back: &Face) -> Vec<i64> {
    swapped(place_key(front), place_key(back))
}

/// 同じ面を 2 回通るときの、両方の回を含む描く範囲。開口の形が決まっているのが片方の回だけなら、その形。
/// 両方なら囲む形（1 つに決まらなければ大きい方）。離れた所の切り出し（1 つの親の面に並べた別の部品）と、
/// 切り出しがもう一方の回の中心を含まないとき（親の面の別の所に当たる回）は None
pub(super) fn join(a: &Face, b: &Face) -> Option<Face> {
    let (cut_a, cut_b) = (a.is_cut(), b.is_cut());
    if !cut_a || !cut_b {
        let (mut f, g) = if cut_b {
            (b.clone(), a)
        } else {
            (a.clone(), b)
        };
        if !cut_a && !cut_b {
            f.semi = f.semi.max(g.semi);
        } else if !f.covers(g.point(0.0, 0.0)) {
            // もう一方の回は、切り出しの外（軸の反対側など）にも当たりうる
            return None;
        }
        return Some(f);
    }
    let (ca, cb) = (a.point(0.0, 0.0), b.point(0.0, 0.0));
    if !a.covers(cb) && !b.covers(ca) {
        return None;
    }
    let larger = if b.area() > a.area() { b } else { a };
    let concentric = norm(sub(ca, cb)) <= 1e-9 * (1.0 + a.semi);
    if concentric && a.outline == b.outline && a.outline == Outline::Circle {
        return Some(larger.clone());
    }
    let same_kind = std::mem::discriminant(&a.outline) == std::mem::discriminant(&b.outline);
    let joined = common(a, (a.off, a.outline), b, (b.off, b.outline))
        .filter(|_| same_kind)
        .map(|[(c, o), _]| (a.clone().cut_to(c, o, 0.0), o))
        // 広げた先でサグが決まらない（縮められた）なら、広げない
        .filter(|(f, o)| f.outline == *o);
    Some(joined.map_or_else(|| larger.clone(), |(f, _)| f))
}

impl Solid {
    /// 同じ置き場所（[`pair_key`]）の 2 面（前後が入れ替わっていてもよい。外径 rim、四角い開口なら多面体 poly）を
    /// 含む大きさに広げる。1 つの親の面に並べた別の部品なら、何もせずに false
    pub(super) fn grow(&mut self, a: &Face, b: &Face, rim: f64, poly: Option<&Poly>) -> bool {
        let (f, r) = if place_key(&self.front) == place_key(a) {
            (a, b)
        } else {
            (b, a)
        };
        if self.poly.is_none() && poly.is_none() {
            let (Some(front), Some(back)) = (join(&self.front, f), join(&self.back, r)) else {
                return false;
            };
            if !front.is_cut() {
                self.rim = self.rim.max(rim);
            } else if has_edge(&front, &back) {
                self.rim = front.semi.max(back.semi);
            } else {
                // 広げると縁の厚みが無くなる玉は、大きい方の回のまま
                let new = f.is_cut() && (!self.front.is_cut() || f.area() > self.front.area());
                if new {
                    (self.front, self.back, self.rim) = (f.clone(), r.clone(), rim);
                }
                return true;
            }
            (self.front, self.back) = (front, back);
            return true;
        }
        if self.poly.is_none() {
            // 形の決まっている回の多面体に替える
            (self.front, self.back, self.rim) = (f.clone(), r.clone(), rim);
            self.poly = poly.cloned();
            return true;
        }
        self.front.semi = self.front.semi.max(f.semi);
        self.back.semi = self.back.semi.max(r.semi);
        self.rim = self.rim.max(rim);
        if let (Some(p), Some(q)) = (&self.poly, poly) {
            let inside = |v: V3| {
                p.faces
                    .iter()
                    .all(|(n, f)| dot(*n, sub(v, p.pts[f[0]])) <= 1e-6)
            };
            if !q.pts.iter().all(|&v| inside(v)) {
                let pts: Vec<V3> = p.pts.iter().chain(&q.pts).copied().collect();
                if let Some(h) = Poly::hull(&pts) {
                    self.poly = Some(h);
                }
            }
        }
        true
    }

    /// 同じ位置・形の立体を見分ける鍵（前後の面を入れ替えても同じ）
    pub fn key(&self) -> Vec<i64> {
        let mut a = swapped(face_key(&self.front), face_key(&self.back));
        a.push((self.rim * 1e6).round() as i64);
        // 形を別に持つ立体は、同じ面に置いた別の立体（六角柱の BS の 2 つの半分など）を頂点の重心で見分ける
        if let Some(p) = &self.poly {
            let c = p.pts.iter().fold([0.0; 3], |s, &q| add(s, q));
            a.extend(c.map(|v| (v / p.pts.len().max(1) as f64 * 1e6).round() as i64));
        }
        a
    }
}

/// BS のキューブの反射側の口だけを通ると、入る面〜分ける面と分ける面〜反射側の出る面の立体は
/// どちらもキューブの同じ半分（直角プリズム）になり、透過側の半分は面の並びに無い。続く 2 つの多面体の立体が
/// ガラスの中の鏡の面（分ける面）を挟んで同じ形なら、後ろの方をその面で折り返した半分に替える
/// （折り返した半分がもう描かれていれば替えない）。
pub(super) fn fill_split_halves(s: &System, solids: &mut [Solid]) {
    let same = |a: &Poly, b: &Poly| {
        let eps = 1e-9
            * a.pts
                .iter()
                .flat_map(|p| p.iter())
                .fold(1.0f64, |m, v| m.max(v.abs()));
        a.pts.len() == b.pts.len()
            && a.pts
                .iter()
                .all(|&p| b.pts.iter().any(|&q| norm(sub(p, q)) <= eps))
    };
    for i in 1..solids.len() {
        let (prev, cur) = (&solids[i - 1], &solids[i]);
        let j = cur.front.surf;
        if prev.back.surf != j
            || prev.kind != SolidKind::Glass
            || cur.kind != SolidKind::Glass
            || !s.surfaces[j].is_mirror()
            || cur.front.c != 0.0
        {
            continue;
        }
        let (Some(pa), Some(pb)) = (&prev.poly, &cur.poly) else {
            continue;
        };
        if !same(pa, pb) {
            continue;
        }
        // 分ける面の平面で折り返す
        let (o, n) = (cur.front.frame.o, cur.front.axis());
        let refl = |p: V3| sub(p, scale(n, 2.0 * dot(sub(p, o), n)));
        let pts: Vec<V3> = pb.pts.iter().map(|&p| refl(p)).collect();
        let Some(m) = Poly::hull(&pts) else {
            continue;
        };
        if solids
            .iter()
            .any(|sd| sd.poly.as_ref().is_some_and(|q| same(q, &m)))
        {
            continue;
        }
        solids[i].poly = Some(m);
    }
}
