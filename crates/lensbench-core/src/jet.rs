//! 波長の微分を分散式から正確に求めるための数（3 次までのテイラー級数 [`Jet3`]）と、f64 と同じ式で書くための
//! 型の約束 [`Re`]。
//!
//! 屈折率の式（分散式・温度の換算・空気・モデルガラス）は `Re` で 1 回だけ書き、f64 で呼べば今までと同じ演算の順で
//! 同じビットの値、`Jet3` で呼べば同じ値と 1〜3 次の微分が出る（差分の丸めと刻みの誤差が無い）。

use std::ops::{Add, Div, Mul, Neg, Sub};

/// 屈折率の式を書く数（f64 か [`Jet3`]）
pub trait Re:
    Copy
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    /// 定数
    fn k(x: f64) -> Self;
    /// 値（微分を捨てる）
    fn v(self) -> f64;
    fn sqrt(self) -> Self;
    fn powi(self, n: i32) -> Self;
    fn powf(self, a: f64) -> Self;
    /// 微分を持たない関数 f（拡張の材料・GRIN の表など）を当てる。`Jet3` では微分を差分で求める
    fn map_num(self, f: &dyn Fn(f64) -> f64) -> Self;
}

/// x の n 乗を、2 乗と掛け算の並びで求める（n の 2 進の桁を下から見る。負の n は逆数）。
///
/// `f64::powi` は丸めが 1 通りに決まっていない。指数がコンパイル時に決まればコンパイラがこの並びに展開するが、
/// 実行時の値のときは OS によって数学ライブラリの pow になり、最後の 1 ビットが変わることがある。屈折率の式の
/// 整数乗は、f64 でも [`Jet3`] でも、指数の渡し方や OS によらず同じビットにしたいので、[`Re::powi`] はどちらの型も
/// この関数で掛ける
#[inline]
pub fn powi(x: f64, n: i32) -> f64 {
    let (mut r, mut a, mut b) = (1.0, x, n.unsigned_abs());
    loop {
        if b & 1 == 1 {
            r *= a;
        }
        b >>= 1;
        if b == 0 {
            break;
        }
        a *= a;
    }
    if n < 0 {
        1.0 / r
    } else {
        r
    }
}

impl Re for f64 {
    #[inline(always)]
    fn k(x: f64) -> f64 {
        x
    }
    #[inline(always)]
    fn v(self) -> f64 {
        self
    }
    #[inline(always)]
    fn sqrt(self) -> f64 {
        f64::sqrt(self)
    }
    #[inline(always)]
    fn powi(self, n: i32) -> f64 {
        powi(self, n)
    }
    #[inline(always)]
    fn powf(self, a: f64) -> f64 {
        f64::powf(self, a)
    }
    #[inline(always)]
    fn map_num(self, f: &dyn Fn(f64) -> f64) -> f64 {
        f(self)
    }
}

/// x(λ₀ + h) = c₀ + c₁ h + c₂ h² + c₃ h³（h の 4 次から先は捨てる）。微分は c₁、2 c₂、6 c₃
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jet3(pub [f64; 4]);

impl Jet3 {
    /// 変数 λ そのもの（λ₀ で展開）
    pub fn var(x: f64) -> Jet3 {
        Jet3([x, 1.0, 0.0, 0.0])
    }
    /// 1〜3 次の微分（x′、x″、x‴）
    pub fn d(self) -> [f64; 3] {
        [self.0[1], 2.0 * self.0[2], 6.0 * self.0[3]]
    }
    /// 値 g₀ と g の x₀ でのテイラー係数 g₁〜g₃（g⁽ᵏ⁾/k!）から g(x) を作る
    fn compose(self, g: [f64; 4]) -> Jet3 {
        let [_, x1, x2, x3] = self.0;
        Jet3([
            g[0],
            g[1] * x1,
            g[1] * x2 + g[2] * x1 * x1,
            g[1] * x3 + 2.0 * g[2] * x1 * x2 + g[3] * x1 * x1 * x1,
        ])
    }
}

impl Add for Jet3 {
    type Output = Jet3;
    #[inline]
    fn add(self, b: Jet3) -> Jet3 {
        let a = self.0;
        Jet3([a[0] + b.0[0], a[1] + b.0[1], a[2] + b.0[2], a[3] + b.0[3]])
    }
}

impl Sub for Jet3 {
    type Output = Jet3;
    #[inline]
    fn sub(self, b: Jet3) -> Jet3 {
        let a = self.0;
        Jet3([a[0] - b.0[0], a[1] - b.0[1], a[2] - b.0[2], a[3] - b.0[3]])
    }
}

impl Neg for Jet3 {
    type Output = Jet3;
    #[inline]
    fn neg(self) -> Jet3 {
        Jet3(self.0.map(|x| -x))
    }
}

impl Mul for Jet3 {
    type Output = Jet3;
    #[inline]
    fn mul(self, b: Jet3) -> Jet3 {
        let (a, b) = (self.0, b.0);
        Jet3([
            a[0] * b[0],
            a[0] * b[1] + a[1] * b[0],
            a[0] * b[2] + a[1] * b[1] + a[2] * b[0],
            a[0] * b[3] + a[1] * b[2] + a[2] * b[1] + a[3] * b[0],
        ])
    }
}

impl Div for Jet3 {
    type Output = Jet3;
    #[inline]
    fn div(self, b: Jet3) -> Jet3 {
        let (a, b) = (self.0, b.0);
        let q0 = a[0] / b[0];
        let q1 = (a[1] - b[1] * q0) / b[0];
        let q2 = (a[2] - b[1] * q1 - b[2] * q0) / b[0];
        let q3 = (a[3] - b[1] * q2 - b[2] * q1 - b[3] * q0) / b[0];
        Jet3([q0, q1, q2, q3])
    }
}

impl Re for Jet3 {
    fn k(x: f64) -> Jet3 {
        Jet3([x, 0.0, 0.0, 0.0])
    }
    fn v(self) -> f64 {
        self.0[0]
    }
    fn sqrt(self) -> Jet3 {
        let x = self.0[0];
        let r = x.sqrt();
        // (x^½)′ = ½ x^−½、″ = −¼ x^−3/2、‴ = 3/8 x^−5/2（を k! で割る）
        self.compose([r, 0.5 / r, -0.125 / (r * x), 0.0625 / (r * x * x)])
    }
    fn powi(self, n: i32) -> Jet3 {
        let x = self.0[0];
        let nf = n as f64;
        self.compose([
            powi(x, n),
            nf * powi(x, n - 1),
            nf * (nf - 1.0) / 2.0 * powi(x, n - 2),
            nf * (nf - 1.0) * (nf - 2.0) / 6.0 * powi(x, n - 3),
        ])
    }
    fn powf(self, a: f64) -> Jet3 {
        let x = self.0[0];
        self.compose([
            x.powf(a),
            a * x.powf(a - 1.0),
            a * (a - 1.0) / 2.0 * x.powf(a - 2.0),
            a * (a - 1.0) * (a - 2.0) / 6.0 * x.powf(a - 3.0),
        ])
    }
    fn map_num(self, f: &dyn Fn(f64) -> f64) -> Jet3 {
        let x = self.0[0];
        // 7 点の中心差分（1・2 次は刻みの 6 次、3 次は 4 次の誤差）。刻みは丸め（≈ ε/h³）と打ち切りの釣り合いで x の 0.5 %
        let h = 5e-3 * x.abs().max(1e-3);
        let fm: [f64; 7] = std::array::from_fn(|i| f(x + (i as f64 - 3.0) * h));
        let [m3, m2, m1, f0, p1, p2, p3] = fm;
        let d1 = (-m3 + 9.0 * m2 - 45.0 * m1 + 45.0 * p1 - 9.0 * p2 + p3) / (60.0 * h);
        let d2 = (2.0 * m3 - 27.0 * m2 + 270.0 * m1 - 490.0 * f0 + 270.0 * p1 - 27.0 * p2
            + 2.0 * p3)
            / (180.0 * h * h);
        let d3 = (m3 - 8.0 * m2 + 13.0 * m1 - 13.0 * p1 + 8.0 * p2 - p3) / (8.0 * h * h * h);
        self.compose([f0, d1, d2 / 2.0, d3 / 6.0])
    }
}
