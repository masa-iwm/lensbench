//! 機構部品の壁を、伝えている場に掛ける（[`Parts`]）。
//!
//! 光線の追跡は区間の直線が壁に当たるかを見る。場は平面ごとにしか無いので、穴の両端（z0・z1）の平面と、壁の中にある面の上で
//! 切る。穴の中は直線で進むので、平行に近い光なら 2 つの端で同じ所が切れる。閉じた壁は中ほどの平面 1 つ、部品の軸を横切って
//! 進む光は、部品に一番近い平面で、その点を通る軸の向きの直線が壁に当たるかを見る。

use crate::pop::Beam;
use lensbench_core::math::*;
use lensbench_core::mech::{landings, segment_clipped, Bore, Landing, MechPart, Outline};
use lensbench_core::system::System;

use super::Plane;

/// 部品の軸とビームの軸の角度の余弦がこれより小さければ、穴を通るのでなく横切るとみなす
const ALONG: f64 = 0.5;
/// 平面の位置が区間の端に一致するとみなす長さ [mm]
const TOUCH: f64 = 1e-9;
/// 壁の端の面から、この長さ [mm] より中にある面の点を壁の中とみなす（光線の追跡で、端に触れるだけの光線を切らないのと同じ）
const INSIDE: f64 = 1e-6;
/// 壁の場所の見積もりで、穴の半径を細く見る割合と、壁に掛かるとみなすパワーの割合
const NARROW: f64 = 0.3;
const MAYBE: f64 = 1e-8;
/// 見積もりに使う格子の一辺の点の数の上限
const COARSE: usize = 128;
/// これより少ないパワーしか切らない平面では、場を作り直さない（途中の平面へ伝え直す丸めを入れない）
pub(super) const NEGLIGIBLE: f64 = 1e-6;

struct Body<'a> {
    part: &'a MechPart,
    o: V3,
    m: M3,
    walls: Vec<Bore>,
    outline: Outline,
}

/// 光線を切る設定の系の機構部品
pub(super) struct Parts<'a> {
    bodies: Vec<Body<'a>>,
    lands: Vec<Landing>,
}

/// 場を切る平面
#[derive(Debug, Clone, Copy)]
pub(super) struct Cut {
    /// 今の場の平面からの、伝搬の向きの距離 [mm]
    pub(super) t: f64,
    /// 部品の番号
    part: usize,
    how: How,
}

#[derive(Debug, Clone, Copy)]
enum How {
    /// 部品の z の平面で、半径 r の外（0 なら全部）
    Ring { z: f64, r: f64 },
    /// 区間 [t0, t1]（平面から）の直線が壁に当たる所
    Across { t0: f64, t1: f64 },
}

/// 壁を grow だけ太らせたときの穴の半径（見積もりでは [`NARROW`] の割合も細く見る）
fn narrow(r: f64, grow: f64) -> f64 {
    if grow > 0.0 {
        (r * (1.0 - NARROW) - grow).max(0.0)
    } else {
        r
    }
}

/// 画素（幅 pix）のうち、境までの符号付きの距離 m（中が正）の中にある割合
fn soft(m: f64, pix: f64) -> f64 {
    (0.5 + m / pix).clamp(0.0, 1.0)
}

impl<'a> Parts<'a> {
    /// 部品で切らない系は None。座標の決まらない部品は、光線の追跡と同じく飛ばす
    pub(super) fn new(s: &'a System) -> Option<Self> {
        if !s.mech_clip || s.mechanics.is_empty() {
            return None;
        }
        let fr: Vec<_> = s.mechanics.iter().map(|p| p.frame(s).ok()).collect();
        let lands = landings(s, &s.mechanics, &fr);
        let bodies = (s.mechanics.iter().zip(&fr))
            .filter_map(|(part, f)| {
                f.map(|(o, m)| Body {
                    part,
                    o,
                    m,
                    walls: part.walls(),
                    outline: part.outline(),
                })
            })
            .collect();
        Some(Parts { bodies, lands })
    }

    pub(super) fn name(&self, c: &Cut) -> &str {
        &self.bodies[c.part].part.name
    }

    /// 平面 pl の場の軸（点 p・向き k）が伝搬の向きに距離 d だけ進む間に、場を切る平面（近い順）。今の平面の上の穴の端は、
    /// 前の区間の終わりで掛けてあるので、最初の区間（first）だけ見る
    pub(super) fn cuts(&self, pl: &Plane, p: V3, k: V3, d: f64, first: bool) -> Vec<Cut> {
        let mut out = Vec::new();
        if !(d > 0.0) {
            return out;
        }
        let fwd = dot(k, pl.ez);
        for (part, b) in self.bodies.iter().enumerate() {
            let (q, u) = (mtv(&b.m, sub(p, b.o)), mtv(&b.m, k));
            if u[2].abs() < ALONG {
                let [z0, z1] = b.part.z_range();
                let t = dot(k, sub(add(b.o, scale(col(&b.m, 2), 0.5 * (z0 + z1))), p)) * fwd;
                let t = t.clamp(0.0, d);
                let how = How::Across { t0: -t, t1: d - t };
                out.push(Cut { t, part, how });
                continue;
            }
            // 部品の z の平面までの、伝搬の向きの距離
            let at = |z: f64| (z - q[2]) / u[2] * fwd;
            for w in &b.walls {
                let (ta, tb) = (at(w.z0), at(w.z1));
                if w.radius > 0.0 {
                    let near = if first { -TOUCH } else { TOUCH };
                    // 長さ 0 の穴は 1 度だけ
                    let ends = 1 + usize::from((tb - ta).abs() > TOUCH);
                    for (z, t) in [(w.z0, ta), (w.z1, tb)].into_iter().take(ends) {
                        if (near..=d + TOUCH).contains(&t) {
                            let how = How::Ring { z, r: w.radius };
                            let t = t.clamp(0.0, d);
                            out.push(Cut { t, part, how });
                        }
                    }
                } else {
                    // 閉じた壁: 区間と重なる範囲の真ん中（面に触れるだけなら切らない）
                    let (lo, hi) = (ta.min(tb).max(0.0), ta.max(tb).min(d));
                    if hi - lo > 2.0 * INSIDE {
                        let t = 0.5 * (lo + hi);
                        let how = How::Ring {
                            z: q[2] + t / fwd * u[2],
                            r: 0.0,
                        };
                        out.push(Cut { t, part, how });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    }

    /// 平面 c の点 p（大域）を向き k で通る光のうち、部品に切られずに残る割合。pix は画素の幅、grow は壁を太らせる長さ
    fn open(&self, c: &Cut, p: V3, k: V3, pix: f64, grow: f64) -> f64 {
        let b = &self.bodies[c.part];
        let at = |v: V3| mtv(&b.m, sub(v, b.o));
        match c.how {
            How::Ring { z, r } => {
                let (q, u) = (at(p), mtv(&b.m, k));
                let s = (z - q[2]) / u[2];
                let (x, y) = (q[0] + s * u[0], q[1] + s * u[1]);
                1.0 - ring(x, y, narrow(r, grow), &b.outline, grow, pix)
            }
            How::Across { t0, t1 } => {
                let (u, v) = (at(add(p, scale(k, t0))), at(add(p, scale(k, t1))));
                let hit = (b.walls.iter()).any(|w| segment_clipped(u, v, w, &b.outline));
                if hit {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }

    /// 平面 pl の場 b を c まで（距離 t）伝えると、壁に掛かりそうか。パイロットの向きの直線と回折の広がりの見積もりで、広めに見る
    pub(super) fn may_cut(&self, c: &Cut, t: f64, b: &Beam, pl: &Plane) -> bool {
        let (ex, ey) = crate::pop::extent(b);
        let grow = 4.0 * b.wl / b.index * t / ex.min(ey).max(b.dx) + b.dx.max(b.dy);
        let (mut cut, mut sum) = (0.0, 0.0);
        let p = b.pilot;
        // 見積もりなので、細かい格子は間引く
        let (si, sj) = (b.nx.div_ceil(COARSE), b.ny.div_ceil(COARSE));
        for j in (0..b.ny).step_by(sj) {
            for i in (0..b.nx).step_by(si) {
                let w = b.u[j * b.nx + i].norm_sqr();
                if w == 0.0 {
                    continue;
                }
                sum += w;
                let (x, y) = (b.x(i), b.y(j));
                let k = pl.dir(p.ax + p.curv * (x - b.x0), p.ay + p.curv * (y - b.y0));
                let q = add(pl.point(x, y), scale(k, t / dot(k, pl.ez)));
                cut += w * (1.0 - self.open(c, q, k, b.dx, grow));
            }
        }
        cut > MAYBE * sum
    }

    /// 平面 pl（c の平面）の場 b に、部品の壁を掛ける。k は軸の向き
    pub(super) fn apply(&self, c: &Cut, b: &mut Beam, pl: &Plane, k: V3) {
        let pix = (b.dx * b.dy).sqrt();
        for j in 0..b.ny {
            for i in 0..b.nx {
                let f = self.open(c, pl.point(b.x(i), b.y(j)), k, pix, 0.0);
                if f < 1.0 {
                    b.u[j * b.nx + i] *= f;
                }
            }
        }
    }

    /// 面 j の上の点 pts（大域）に掛かり得る部品。点ごとに全部の部品を見ないよう、点の範囲と軸上の範囲の重ならない
    /// 部品を先に除く
    pub(super) fn on_surface(&self, j: usize, pts: impl Iterator<Item = V3>) -> OnSurface<'_> {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in pts {
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
        let mid = scale(add(lo, hi), 0.5);
        let half = scale(sub(hi, lo), 0.5);
        let near = |b: &&Body| {
            let ez = col(&b.m, 2);
            let z = dot(ez, sub(mid, b.o));
            let r = (0..3).map(|c| ez[c].abs() * half[c]).sum::<f64>();
            (b.walls.iter()).any(|w| z + r > w.z0.min(w.z1) && z - r < w.z0.max(w.z1))
        };
        OnSurface {
            lands: self.lands.iter().filter(|l| l.surface == j).collect(),
            bodies: self.bodies.iter().filter(near).collect(),
        }
    }
}

/// 面 1 つの上の点に掛かり得る部品（[`Parts::on_surface`]）
pub(super) struct OnSurface<'a> {
    lands: Vec<&'a Landing>,
    bodies: Vec<&'a Body<'a>>,
}

impl OnSurface<'_> {
    /// 面の上の点 p（大域）を通る光のうち、壁の中（穴の外）と、部品が保持する素子の外を除いた割合
    pub(super) fn open(&self, p: V3, pix: f64) -> f64 {
        if self.lands.iter().any(|l| l.misses(p)) {
            return 0.0;
        }
        let mut f = 1.0;
        for b in &self.bodies {
            let q = mtv(&b.m, sub(p, b.o));
            for w in &b.walls {
                let (lo, hi) = (w.z0.min(w.z1), w.z0.max(w.z1));
                if q[2] > lo + INSIDE && q[2] < hi - INSIDE {
                    f *= 1.0 - ring(q[0], q[1], w.radius, &b.outline, 0.0, pix);
                }
            }
        }
        f
    }
}

/// 部品の座標の点 (x, y) の画素のうち、半径 r の外で外形の内側（壁）の割合
fn ring(x: f64, y: f64, r: f64, body: &Outline, grow: f64, pix: f64) -> f64 {
    let d = x.hypot(y);
    let out = if body.square { x.abs().max(y.abs()) } else { d };
    let hole = if r > 0.0 { soft(d - r, pix) } else { 1.0 };
    if body.half.is_finite() {
        hole * soft(body.half + grow - out, pix)
    } else {
        hole
    }
}
