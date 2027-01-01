//! 速い集光の自由空間の伝搬: Rayleigh-Sommerfeld の積分を、入力の座標を角度の正弦に移して Fresnel の積分にする

use super::*;

/// 出力の窓の中心 c から見た、距離 d の平面の座標の移し
struct Sine {
    d: f64,
    c: (f64, f64),
}

impl Sine {
    /// c から点 p までの距離
    fn r(&self, p: (f64, f64)) -> f64 {
        let (x, y) = (p.0 - self.c.0, p.1 - self.c.1);
        (self.d * self.d + x * x + y * y).sqrt()
    }

    /// 点 p を、c からのずれ ρ の代わりに ρ d/r（d × 角度の正弦）に
    fn to(&self, p: (f64, f64)) -> (f64, f64) {
        let g = self.d / self.r(p);
        (
            self.c.0 + (p.0 - self.c.0) * g,
            self.c.1 + (p.1 - self.c.1) * g,
        )
    }

    /// [`Sine::to`] の逆（角度が 90° 以上になる点は None）
    fn back(&self, q: (f64, f64)) -> Option<(f64, f64)> {
        let (x, y) = (q.0 - self.c.0, q.1 - self.c.1);
        let s2 = self.d * self.d - x * x - y * y;
        let g = (s2 > 0.0).then(|| self.d / s2.sqrt())?;
        Some((self.c.0 + x * g, self.c.1 + y * g))
    }
}

/// 距離 d だけ離れた、出力の窓 plan の場を、Rayleigh-Sommerfeld の核 (d/r) exp(−ikr)/r を窓の中心 c のまわりで展開して求める。
///
/// 出力の点 c + ξ までの距離は r(ρ) − ξ·ρ/r + ξ²/(2r)（1 次の係数は角度の正弦 ρ/r。Fresnel の核では正接 ρ/d で、像が
/// 角度の余弦の分だけ縮み、パワーが cos⁴ の分だけ減る）。入力の点を X = ρ d/r の格子へ移せば 1 次の項が Fresnel の積分の核と
/// 同じになり、0 次の項（窓の中心での位相）は入力の場に掛ける。移した格子の面積の伸び縮み (r/d)⁴ と核の振幅 d/r² を合わせた
/// 振幅 (r/d)² でパワーが保たれる。戻す fresnel_error は 2 次から上の残りの誤差の目安
pub(super) fn corrected_fresnel(b: &Beam, d: f64, plan: &pop::Prop) -> Result<pop::Prop> {
    let o = &plan.beam;
    let k = b.k();
    let m = Sine { d, c: (o.x0, o.y0) };
    // 移した格子: 入力の格子の全体が入る範囲
    let (mut x, mut y) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for j in 0..b.ny {
        for i in 0..b.nx {
            let q = m.to((b.x(i), b.y(j)));
            x = (x.0.min(q.0), x.1.max(q.0));
            y = (y.0.min(q.1), y.1.max(q.1));
        }
    }
    let mut nb = Beam {
        dx: (x.1 - x.0) / (b.nx as f64 - 1.0).max(1.0),
        dy: (y.1 - y.0) / (b.ny as f64 - 1.0).max(1.0),
        x0: (x.0 + x.1) / 2.0,
        y0: (y.0 + y.1) / 2.0,
        ..b.clone()
    };
    // 移した後のパイロットの傾き: 格子の中心での、全体の位相（入力のパイロットと窓の中心までの距離）の傾き
    let mid = m.back((nb.x0, nb.y0)).unwrap_or((b.x0, b.y0));
    let (rx, ry, r) = (mid.0 - m.c.0, mid.1 - m.c.1, m.r(mid));
    let p = b.pilot;
    let gx = p.ax + p.curv * (mid.0 - b.x0) + rx / r;
    let gy = p.ay + p.curv * (mid.1 - b.y0) + ry / r;
    let along = (gx * rx + gy * ry) / (d * d);
    nb.pilot.ax = r / d * (gx + along * rx) - (nb.x0 - m.c.0) / d;
    nb.pilot.ay = r / d * (gy + along * ry) - (nb.y0 - m.c.1) / d;
    // 点 p の Rayleigh-Sommerfeld の位相と、移した点の Fresnel の位相の差（出力の点 c での。d は引いてある）
    let gap = |p: (f64, f64), q: (f64, f64), c: (f64, f64)| {
        let h2 = (p.0 - c.0).powi(2) + (p.1 - c.1).powi(2);
        let f2 = (q.0 - c.0).powi(2) + (q.1 - c.1).powi(2);
        k * (h2 / ((d * d + h2).sqrt() + d) - f2 / (2.0 * d))
    };
    // 移すときに補間する場: 振幅と、移した後のパイロットに対する残りの位相まで入れておく（滑らかで、補間で振幅が欠けない）
    let moved = |nb: &Beam| -> Vec<C64> {
        let mut v = vec![C64::new(0.0, 0.0); b.u.len()];
        for (at, u) in b.u.iter().enumerate().filter(|x| x.1.norm_sqr() > 0.0) {
            let p = (b.x(at % b.nx), b.y(at / b.nx));
            let q = m.to(p);
            let ph = b.pilot_phase(p.0, p.1) - nb.pilot_phase(q.0, q.1) + gap(p, q, m.c);
            v[at] = u * C64::from_polar((m.r(p) / d).powi(2), -ph);
        }
        v
    };
    // 入力のパイロットの曲率は放物面で当てはめたもので、球面の波ではこの座標の曲率（窓の中心に集まる波なら −1/d）とずれる。
    // 残りの位相の変わり方が小さいほうを使う
    let mut v = moved(&nb);
    let mut to_center = nb.clone();
    to_center.pilot.curv = -1.0 / d;
    to_center.pilot.ax = -(nb.x0 - m.c.0) / d;
    to_center.pilot.ay = -(nb.y0 - m.c.1) / d;
    let u = moved(&to_center);
    if rough(b, &u) < rough(b, &v) {
        (v, nb) = (u, to_center);
    }
    let th = 1e-6 * b.peak();
    let corners = [
        (o.x(0), o.y(0)),
        (o.x(o.nx - 1), o.y(0)),
        (o.x(0), o.y(o.ny - 1)),
        (o.x(o.nx - 1), o.y(o.ny - 1)),
    ];
    let mut err: f64 = 0.0;
    for (at, _) in (b.u.iter().enumerate()).filter(|x| x.1.norm_sqr() > th) {
        let p = (b.x(at % b.nx), b.y(at / b.nx));
        let q = m.to(p);
        for c in corners {
            err = err.max((gap(p, q, c) - gap(p, q, m.c)).abs());
        }
    }
    for j in 0..nb.ny {
        lensbench_core::par::check_cancel()?;
        for i in 0..nb.nx {
            let at = m.back((nb.x(i), nb.y(j)));
            nb.u[j * nb.nx + i] = at.map_or(C64::new(0.0, 0.0), |p| cubic(b, &v, p));
        }
    }
    let out = OutGrid {
        n: Some((o.nx, o.ny)),
        half: Some((o.dx * o.nx as f64 / 2.0, o.dy * o.ny as f64 / 2.0)),
        center: Some(m.c),
    };
    let mut r = pop::propagate(&nb, d, PopMethod::Fresnel, out)?;
    // 結果のパイロットは、移す前の格子で決めたものに
    let t = Beam {
        u: Vec::new(),
        ..o.clone()
    };
    for j in 0..t.ny {
        for i in 0..t.nx {
            let c = C64::from_polar(1.0, t.pilot_phase(t.x(i), t.y(j)));
            r.beam.u[j * t.nx + i] = r.beam.field(i, j) * c;
        }
    }
    r.beam = Beam { u: r.beam.u, ..t };
    r.fresnel_error = err;
    Ok(r)
}

/// 格子 b の上の値 v の、隣の標本との差の 2 乗の和
fn rough(b: &Beam, v: &[C64]) -> f64 {
    let x = (v.chunks(b.nx)).flat_map(|r| r.windows(2).map(|w| (w[1] - w[0]).norm_sqr()));
    let y = (v.iter().zip(&v[b.nx..])).map(|(a, c)| (c - a).norm_sqr());
    x.sum::<f64>() + y.sum::<f64>()
}

/// 格子 b の上の値 v の、点 p での 3 次の補間（4 × 4 点の Lagrange。格子の外は 0）
fn cubic(b: &Beam, v: &[C64], p: (f64, f64)) -> C64 {
    let fi = (p.0 - b.x0) / b.dx + (b.nx as f64 - 1.0) / 2.0;
    let fj = (p.1 - b.y0) / b.dy + (b.ny as f64 - 1.0) / 2.0;
    let (i0, j0) = (fi.floor(), fj.floor());
    let w = |t: f64| {
        [
            -t * (t - 1.0) * (t - 2.0) / 6.0,
            (t + 1.0) * (t - 1.0) * (t - 2.0) / 2.0,
            -(t + 1.0) * t * (t - 2.0) / 2.0,
            (t + 1.0) * t * (t - 1.0) / 6.0,
        ]
    };
    let (wx, wy) = (w(fi - i0), w(fj - j0));
    let mut s = C64::new(0.0, 0.0);
    for (jj, cy) in wy.iter().enumerate() {
        let j = j0 + jj as f64 - 1.0;
        if j < 0.0 || j >= b.ny as f64 {
            continue;
        }
        for (ii, cx) in wx.iter().enumerate() {
            let i = i0 + ii as f64 - 1.0;
            if i >= 0.0 && i < b.nx as f64 {
                s += v[j as usize * b.nx + i as usize] * (cx * cy);
            }
        }
    }
    s
}
