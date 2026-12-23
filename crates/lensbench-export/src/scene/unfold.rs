//! 展開した図: 鏡の後ろを鏡映して、光軸をまっすぐに伸ばす

use lensbench_core::math::*;
use lensbench_core::system::Frame;
use lensbench_core::System;

/// 展開の写像 p ↦ a·p + b（a は直交行列。反射の数が奇数なら行列式が −1）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unfold {
    pub a: M3,
    pub b: V3,
}

impl Unfold {
    pub const ID: Unfold = Unfold { a: I3, b: [0.0; 3] };

    pub fn point(&self, p: V3) -> V3 {
        add(mv(&self.a, p), self.b)
    }

    pub fn frame(&self, f: Frame) -> Frame {
        Frame {
            o: self.point(f.o),
            r: mm(&self.a, &f.r),
        }
    }

    /// self の後に、点 o・法線 n の平面での鏡映を先にかけたもの（self ∘ 鏡映）
    #[doc(hidden)]
    pub fn then_mirror(&self, o: V3, n: V3) -> Unfold {
        let n = normalize(n);
        // 鏡映 q = (I − 2nnᵀ) p + 2(o·n) n
        let mut r = I3;
        for (i, ri) in r.iter_mut().enumerate() {
            for (j, rij) in ri.iter_mut().enumerate() {
                *rij -= 2.0 * n[i] * n[j];
            }
        }
        let t = scale(n, 2.0 * dot(o, n));
        Unfold {
            a: mm(&self.a, &r),
            b: self.point(t),
        }
    }
}

/// 面ごとの展開の写像（面へ来る光の区間、面から出る光の区間）。鏡（BS の反射を含む）の面で、
/// それより後ろを鏡の頂点の接平面で鏡映する。反射のない面は 2 つが同じ。
/// 動かさないのは大域座標の基準の面（`glrs`）へ来る光の区間なので、展開した後も基準の面の頂点が原点で、軸は基準の面の軸
pub fn unfold_maps(s: &System) -> Vec<(Unfold, Unfold)> {
    let fr = s.frames();
    let mut t = Unfold::ID;
    let mut out = Vec::with_capacity(s.surfaces.len());
    for (j, d) in s.surfaces.iter().enumerate() {
        let before = t;
        if j > 0 && d.is_mirror() && !d.ignore && !d.is_coord_break() {
            if let Some(f) = fr.surf[j] {
                t = t.then_mirror(f.o, col(&f.r, 2));
            }
        }
        out.push((before, t));
    }
    // 基準の面（描けなければ [`System::frames`] と同じく次の有効な面）が鏡より後ろなら、その面が動かないように戻す
    let valid = |j: &usize| fr.surf.get(*j).is_some_and(Option::is_some);
    let base = [s.glrs].into_iter().chain(1..out.len()).find(valid);
    let base = base.map_or(Unfold::ID, |j| out[j].0);
    if base != Unfold::ID {
        let back = transpose(&base.a);
        for u in out.iter_mut().flat_map(|(a, b)| [a, b]) {
            *u = Unfold {
                a: mm(&back, &u.a),
                b: mv(&back, sub(u.b, base.b)),
            };
        }
    }
    out
}
