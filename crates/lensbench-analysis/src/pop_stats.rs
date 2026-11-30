//! POP の場の評価: 2 次モーメント（ISO 11146 の D4σ・M²・くびれの位置）と包囲エネルギー。
//!
//! 全体の場 E = u·exp(−i φ)（φ はパイロットの位相、[`Beam::pilot_phase`]）について、
//! 位置 x と向き θ（媒質の中の方向余弦、θ = (1/k)∂L/∂x）の 2 次モーメントを場から直接求める:
//!
//! - ⟨x⟩ = ∫x|E|² / P、⟨x²⟩ も同じ
//! - k⟨θ⟩ = ∫(φ′|u|² − Im(u*∂u)) / P（位相の約束 exp(−ikL) から θ = −(1/k)∂arg E/∂x）
//! - k²⟨θ²⟩ = ∫|∂u − i φ′ u|² / P
//! - k⟨xθ⟩ = ∫x(φ′|u|² − Im(u*∂u)) / P
//!
//! 分散 Vx・Vθ・共分散 C から M² = (4π/λ′)·√(Vx Vθ − C²)（λ′ = λ/n）、くびれまでの距離 −C/Vθ、
//! くびれの半径 2√(Vx − C²/Vθ)、Rayleigh 長 √((Vx − C²/Vθ)/Vθ)。∂u は 4 次の中心差分。
//! パイロットは解析的に入るので、集光する場でも残りの u が標本化できていれば正しい。

use crate::pop::Beam;
use lensbench_core::coating::C64;

/// 1 つの軸の 2 次モーメントの結果
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AxisStats {
    /// 重心 [mm]
    pub center: f64,
    /// D4σ の直径 [mm]（4·√Vx）
    pub d4s: f64,
    /// 向きの重心（方向余弦）
    pub tilt: f64,
    /// 向きの広がりの D4σ（全角、4·√Vθ）
    pub div: f64,
    /// M²
    pub m2: f64,
    /// 今の平面からくびれまでの距離 [mm]（伝搬の向きに正、負ならくびれは後ろ）
    pub waist_z: f64,
    /// くびれの D4σ 半径 [mm]（2·√V0）
    pub waist: f64,
    /// Rayleigh 長 [mm]
    pub rayleigh: f64,
}

/// x・y の 2 次モーメント
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BeamStats {
    pub x: AxisStats,
    pub y: AxisStats,
}

/// 包囲エネルギー
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Encircled {
    /// 重心 [mm]
    pub center: (f64, f64),
    /// 半径 [mm]
    pub r: Vec<f64>,
    /// 半径 r の円の中のパワーの割合
    pub frac: Vec<f64>,
}

impl Encircled {
    /// 割合 f を囲む半径（線形補間、届かなければ NaN）
    pub fn radius_at(&self, f: f64) -> f64 {
        for i in 1..self.r.len() {
            let (a, b) = (self.frac[i - 1], self.frac[i]);
            if b >= f && a < f {
                return self.r[i - 1] + (f - a) / (b - a) * (self.r[i] - self.r[i - 1]);
            }
        }
        if self.frac.first().is_some_and(|&a| a >= f) {
            return 0.0;
        }
        f64::NAN
    }
}

/// 4 次の中心差分（端は 2 次・片側）。i は並びの添字、pos は軸の上の位置（0..n）、step は軸の隣の添字の差
fn deriv(v: &[C64], i: usize, pos: usize, n: usize, step: usize, h: f64) -> C64 {
    let g = |k: isize| v[(i as isize + k * step as isize) as usize];
    if pos >= 2 && pos + 2 < n {
        (g(-2) - g(-1) * 8.0 + g(1) * 8.0 - g(2)) / (12.0 * h)
    } else if pos >= 1 && pos + 1 < n {
        (g(1) - g(-1)) / (2.0 * h)
    } else if pos + 1 < n {
        (g(1) - g(0)) / h
    } else if pos >= 1 {
        (g(0) - g(-1)) / h
    } else {
        C64::default()
    }
}

impl Beam {
    /// 2 次モーメント（D4σ・M²・くびれ）。パワーが 0 なら全部 0
    pub fn stats(&self) -> BeamStats {
        let k = self.k();
        let (nx, ny) = (self.nx, self.ny);
        let p = self.pilot;
        // 和: [P, x, x², kθ, k²θ², x·kθ]（x 用と y 用）
        let mut sx = [0.0f64; 6];
        let mut sy = [0.0f64; 6];
        for j in 0..ny {
            for i in 0..nx {
                let id = j * nx + i;
                let u = self.u[id];
                let w = u.norm_sqr();
                let (xx, yy) = (self.x(i) - self.x0, self.y(j) - self.y0);
                let (x, y) = (self.x(i), self.y(j));
                let ux = deriv(&self.u, id, i, nx, 1, self.dx);
                let uy = deriv(&self.u, id, j, ny, nx, self.dy);
                let fx = k * (p.ax + p.curv * xx);
                let fy = k * (p.ay + p.curv * yy);
                let tx = fx * w - (u.conj() * ux).im;
                let ty = fy * w - (u.conj() * uy).im;
                let ex = ux - C64::new(0.0, fx) * u;
                let ey = uy - C64::new(0.0, fy) * u;
                for (s, (c, t, e)) in [(&mut sx, (x, tx, ex)), (&mut sy, (y, ty, ey))] {
                    s[0] += w;
                    s[1] += w * c;
                    s[2] += w * c * c;
                    s[3] += t;
                    s[4] += e.norm_sqr();
                    s[5] += c * t;
                }
            }
        }
        let lam = self.wl / self.index;
        let axis = |s: [f64; 6]| -> AxisStats {
            if s[0] <= 0.0 {
                return AxisStats::default();
            }
            let m = |a: f64| a / s[0];
            let c = m(s[1]);
            let vx = (m(s[2]) - c * c).max(0.0);
            let t = m(s[3]) / k;
            let vt = (m(s[4]) / (k * k) - t * t).max(0.0);
            let cv = m(s[5]) / k - c * t;
            let det = (vx * vt - cv * cv).max(0.0);
            let (wz, v0) = if vt > 0.0 {
                (-cv / vt, (vx - cv * cv / vt).max(0.0))
            } else {
                (0.0, vx)
            };
            AxisStats {
                center: c,
                d4s: 4.0 * vx.sqrt(),
                tilt: t,
                div: 4.0 * vt.sqrt(),
                m2: 4.0 * std::f64::consts::PI / lam * det.sqrt(),
                waist_z: wz,
                waist: 2.0 * v0.sqrt(),
                rayleigh: if vt > 0.0 {
                    (v0 / vt).sqrt()
                } else {
                    f64::INFINITY
                },
            }
        };
        BeamStats {
            x: axis(sx),
            y: axis(sy),
        }
    }

    /// 重心を中心とする包囲エネルギー（半径 0 から格子の端まで nr 点、割合は全パワーに対して）
    pub fn encircled(&self, nr: usize) -> Encircled {
        let (cx, cy) = self.centroid();
        let nr = nr.max(2);
        let hx = 0.5 * self.nx as f64 * self.dx;
        let hy = 0.5 * self.ny as f64 * self.dy;
        let rmax = ((self.x0 - cx).abs() + hx).hypot((self.y0 - cy).abs() + hy);
        let dr = rmax / (nr - 1) as f64;
        // 半径の箱に標本を入れて累積（標本の中の照度は一様として、箱の幅を標本の大きさより細かくしない）
        let mut acc = vec![0.0f64; nr];
        let mut tot = 0.0;
        for j in 0..self.ny {
            for i in 0..self.nx {
                let w = self.u[j * self.nx + i].norm_sqr();
                if w == 0.0 {
                    continue;
                }
                tot += w;
                let r = (self.x(i) - cx).hypot(self.y(j) - cy);
                // 標本の半分の大きさの所で箱の境を越えるとして、半径 r の点を r に入れる（標本の中心で）
                let b = (r / dr).ceil() as usize;
                if b < nr {
                    acc[b] += w;
                }
            }
        }
        let mut frac = Vec::with_capacity(nr);
        let mut c = 0.0;
        for a in acc {
            c += a;
            frac.push(if tot > 0.0 { c / tot } else { 0.0 });
        }
        Encircled {
            center: (cx, cy),
            r: (0..nr).map(|i| i as f64 * dr).collect(),
            frac,
        }
    }
}
