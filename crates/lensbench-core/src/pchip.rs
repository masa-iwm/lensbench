//! 表の点の間の補間: 単調な区分 3 次エルミート（Fritsch–Carlson）。点の値を通り、点の間で点の値を行き過ぎない

/// 点 (x, y) を通る区分 3 次の補間
#[derive(Debug, Clone, PartialEq)]
pub struct Pchip {
    x: Vec<f64>,
    y: Vec<f64>,
    d: Vec<f64>,
}

impl Pchip {
    /// x は昇順。点が 2 つ未満・数が違う・昇順でない・有限でない値があれば None
    pub fn new(x: Vec<f64>, y: Vec<f64>) -> Option<Pchip> {
        let n = x.len();
        if n < 2 || y.len() != n {
            return None;
        }
        if x.windows(2).any(|w| !(w[1] > w[0])) || !x.iter().chain(&y).all(|v| v.is_finite()) {
            return None;
        }
        let h: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
        let s: Vec<f64> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / h[i]).collect();
        let mut d = vec![0.0; n];
        if n == 2 {
            d = vec![s[0]; 2];
        } else {
            for i in 1..n - 1 {
                d[i] = if s[i - 1] * s[i] <= 0.0 {
                    0.0
                } else {
                    let (w1, w2) = (2.0 * h[i] + h[i - 1], h[i] + 2.0 * h[i - 1]);
                    (w1 + w2) / (w1 / s[i - 1] + w2 / s[i])
                };
            }
            let end = |h0: f64, h1: f64, s0: f64, s1: f64| {
                let e = ((2.0 * h0 + h1) * s0 - h0 * s1) / (h0 + h1);
                if e * s0 <= 0.0 {
                    0.0
                } else if s0 * s1 <= 0.0 && e.abs() > 3.0 * s0.abs() {
                    3.0 * s0
                } else {
                    e
                }
            };
            d[0] = end(h[0], h[1], s[0], s[1]);
            d[n - 1] = end(h[n - 2], h[n - 3], s[n - 2], s[n - 3]);
        }
        Some(Pchip { x, y, d })
    }

    /// 点の x と y
    pub fn points(&self) -> (&[f64], &[f64]) {
        (&self.x, &self.y)
    }

    /// 最初の点の傾き
    pub fn start_slope(&self) -> f64 {
        self.d[0]
    }

    /// t の値（表の範囲の外は None）。表の点では点の値そのもの
    pub fn eval(&self, t: f64) -> Option<f64> {
        let n = self.x.len();
        if !(t >= self.x[0] && t <= self.x[n - 1]) {
            return None;
        }
        let i = match self.x.partition_point(|&v| v <= t) {
            0 => 0,
            k => (k - 1).min(n - 2),
        };
        let h = self.x[i + 1] - self.x[i];
        let u = (t - self.x[i]) / h;
        let (u2, u3) = (u * u, u * u * u);
        Some(
            (2.0 * u3 - 3.0 * u2 + 1.0) * self.y[i]
                + (u3 - 2.0 * u2 + u) * h * self.d[i]
                + (-2.0 * u3 + 3.0 * u2) * self.y[i + 1]
                + (u3 - u2) * h * self.d[i + 1],
        )
    }
}
