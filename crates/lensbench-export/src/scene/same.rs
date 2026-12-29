//! 同じ所にある立体・面を見分けて 1 つにまとめる

use lensbench_core::math::*;
use lensbench_core::System;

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

/// 2 面で挟まれた立体の鍵（大きさは見ない。前後の面を入れ替えても同じ）
pub(super) fn pair_key(front: &Face, back: &Face) -> Vec<i64> {
    let (mut a, mut b) = (face_key(front), face_key(back));
    if a > b {
        std::mem::swap(&mut a, &mut b);
    }
    a.extend(b);
    a
}

impl Solid {
    /// 同じ位置・形の 2 面（[`pair_key`] が同じ。前後が入れ替わっていてもよい。外径 rim、四角い開口なら多面体 poly）を含む大きさに広げる
    pub(super) fn grow(&mut self, a: &Face, b: &Face, rim: f64, poly: Option<&Poly>) {
        let (f, r) = if face_key(&self.front) == face_key(a) {
            (a, b)
        } else {
            (b, a)
        };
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
    }

    /// 同じ位置・形の立体を見分ける鍵（前後の面を入れ替えても同じ）
    pub fn key(&self) -> Vec<i64> {
        let mut a = pair_key(&self.front, &self.back);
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
