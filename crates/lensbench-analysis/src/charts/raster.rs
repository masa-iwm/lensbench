//! チャートの図形（多角形）を画素に塗る。画素の値は図形が覆う面積の割合から厳密に求める（斜めの縁も、縁の位置が
//! 画素の端数でも、点で標本化したときの段にならない）。

use std::f64::consts::PI;

/// 点（チャートの座標。x は右、y は下）
pub type P = [f64; 2];

/// 同じ色で塗る図形の組。組の中の図形の重なりは 1 回だけ塗り、組は並びの順に上へ重ねる
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layer {
    /// 色 [R, G, B]（0〜1、明るさに線形）
    pub color: [f64; 3],
    /// 閉じた多角形（自分と交わらない）
    pub polys: Vec<Vec<P>>,
}

impl Layer {
    pub fn new(color: [f64; 3]) -> Layer {
        Layer {
            color,
            polys: Vec::new(),
        }
    }

    /// 灰色（明るさ v）の組
    pub fn gray(v: f64) -> Layer {
        Layer::new([v; 3])
    }

    /// 軸に平行な長方形 [x0, x1] × [y0, y1]
    pub fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.polys
            .push(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    }

    /// 太さ w の線分（端は a・b で切れる）
    pub fn line(&mut self, a: P, b: P, w: f64) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        if !(l > 0.0) {
            return;
        }
        let (nx, ny) = (-dy / l * w / 2.0, dx / l * w / 2.0);
        self.polys.push(vec![
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ]);
    }

    /// 円の輪（半径 r0〜r1）の、角 a0〜a1 [度]（x から y（下）へ）の部分。r0 = 0 なら扇（全周なら円）
    pub fn arc(&mut self, c: P, r0: f64, r1: f64, a0: f64, a1: f64) {
        let n = (((a1 - a0) / 360.0).abs() * 512.0).ceil().max(2.0) as usize;
        // 弦で結ぶと円より小さくなるので、面積が円と同じになる半径に広げる
        let half = (a1 - a0).to_radians() / n as f64 / 2.0;
        let k = (half / (half.sin() * half.cos())).sqrt();
        let at = |r: f64, i: usize| {
            let a = (a0 + (a1 - a0) * i as f64 / n as f64) * PI / 180.0;
            [c[0] + k * r * a.cos(), c[1] + k * r * a.sin()]
        };
        let mut p: Vec<P> = (0..=n).map(|i| at(r1, i)).collect();
        if r0 > 0.0 {
            p.extend((0..=n).rev().map(|i| at(r0, i)));
        } else {
            p.push(c);
        }
        self.polys.push(p);
    }

    /// 数字（と「:」）を、左上 at・高さ h で書く。返り値は書いた幅
    pub fn digits(&mut self, text: &str, at: P, h: f64) -> f64 {
        let w = 0.55 * h;
        let mut x = at[0];
        for c in text.chars() {
            for s in strokes(c) {
                for q in s.windows(2) {
                    let p = |v: P| [x + v[0] * w, at[1] + v[1] * h];
                    let (a, b) = (p(q[0]), p(q[1]));
                    // 折れ目に隙間ができないよう、両端を太さの半分だけ延ばす
                    let t = 0.12 * h;
                    let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
                    let e = [(b[0] - a[0]) / l * t / 2.0, (b[1] - a[1]) / l * t / 2.0];
                    self.line([a[0] - e[0], a[1] - e[1]], [b[0] + e[0], b[1] + e[1]], t);
                }
            }
            x += digit_step(c) * h;
        }
        x - at[0]
    }
}

/// [`Layer::digits`] の 1 字の送り（高さに対する比）
fn digit_step(c: char) -> f64 {
    match c {
        ':' => 0.4,
        _ => 0.8,
    }
}

/// [`Layer::digits`] で書く幅
pub fn digits_width(text: &str, h: f64) -> f64 {
    text.chars().map(|c| digit_step(c) * h).sum()
}

/// 凸の多角形を長方形 [x0, x1] × [y0, y1] で切る（重ならなければ空）
pub fn clip(p: &[P], x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    let mut p = p.to_vec();
    // (座標の軸, 境目, 残す向き)
    for (k, c, s) in [(0, x0, 1.0), (0, x1, -1.0), (1, y0, 1.0), (1, y1, -1.0)] {
        let mut out = Vec::with_capacity(p.len() + 1);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (da, db) = (s * (a[k] - c), s * (b[k] - c));
            if da >= 0.0 {
                out.push(a);
            }
            if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                let t = da / (da - db);
                out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        p = out;
    }
    p
}

/// 数字の画（幅 1・高さ 1 の枠、y は下）
fn strokes(c: char) -> Vec<Vec<P>> {
    let (l, r, t, m, b) = (0.0, 1.0, 0.0, 0.5, 1.0);
    match c {
        '0' => vec![vec![[l, t], [r, t], [r, b], [l, b], [l, t]]],
        '1' => vec![vec![[0.15, 0.2], [0.5, t], [0.5, b]]],
        '2' => vec![vec![[l, t], [r, t], [r, m], [l, m], [l, b], [r, b]]],
        '3' => vec![vec![[l, t], [r, t], [r, b], [l, b]], vec![[0.2, m], [r, m]]],
        '4' => vec![vec![[l, t], [l, m], [r, m]], vec![[r, t], [r, b]]],
        '5' => vec![vec![[r, t], [l, t], [l, m], [r, m], [r, b], [l, b]]],
        '6' => vec![vec![[r, t], [l, t], [l, b], [r, b], [r, m], [l, m]]],
        '7' => vec![vec![[l, t], [r, t], [0.4, b]]],
        '8' => vec![
            vec![[l, t], [r, t], [r, b], [l, b], [l, t]],
            vec![[l, m], [r, m]],
        ],
        '9' => vec![vec![[r, m], [l, m], [l, t], [r, t], [r, b], [l, b]]],
        ':' => vec![
            vec![[0.15, 0.25], [0.15, 0.33]],
            vec![[0.15, 0.7], [0.15, 0.78]],
        ],
        _ => vec![],
    }
}

/// 組を順に塗る。scale はチャートの 1 単位の画素の数、base は地の色。返り値はチャンネルごと（行優先、行 0 が上）で、
/// gray なら 1 つ（R の値）、そうでなければ R・G・B
pub fn paint(
    (w, h): (usize, usize),
    scale: f64,
    base: [f64; 3],
    layers: &[Layer],
    gray: bool,
) -> Vec<Vec<f64>> {
    let nc = if gray { 1 } else { 3 };
    let mut out: Vec<Vec<f64>> = (0..nc).map(|c| vec![base[c]; w * h]).collect();
    paint_over(&mut out, (w, h), scale, layers);
    out
}

/// 描いてある画像 out（[`paint`] の返り値の形）の上に、組を順に塗る
pub fn paint_over(out: &mut [Vec<f64>], (w, h): (usize, usize), scale: f64, layers: &[Layer]) {
    // 行ごとの、符号つきの面積の差分（左から足すと覆う割合になる。右の端に 2 列の余り）
    let row = w + 2;
    let mut acc = vec![0.0; row * h];
    for l in layers {
        acc.fill(0.0);
        for p in &l.polys {
            // 回る向きによらず正に足す
            let area: f64 = (0..p.len())
                .map(|i| {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    a[0] * b[1] - b[0] * a[1]
                })
                .sum();
            let sign = if area < 0.0 { 1.0 } else { -1.0 };
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                edge(
                    &mut acc,
                    (w, h),
                    a.map(|v| v * scale),
                    b.map(|v| v * scale),
                    sign,
                );
            }
        }
        for j in 0..h {
            let mut sum = 0.0;
            for i in 0..w {
                sum += acc[j * row + i];
                // 足し引きの丸めの残りで、覆っていない画素が 0 でなくならないように
                let c = match sum {
                    s if s < 1e-9 => continue,
                    s if s > 1.0 - 1e-9 => 1.0,
                    s => s,
                };
                for (k, o) in out.iter_mut().enumerate() {
                    let v = &mut o[j * w + i];
                    *v += (l.color[k] - *v) * c;
                }
            }
        }
    }
}

/// 辺 a → b（画素の座標）の右側の面積を、行ごとの差分に足す
fn edge(acc: &mut [f64], (w, h): (usize, usize), a: P, b: P, sign: f64) {
    if a[1] == b[1] {
        return;
    }
    let (dir, a, b) = if a[1] < b[1] {
        (sign, a, b)
    } else {
        (-sign, b, a)
    };
    let slope = (b[0] - a[0]) / (b[1] - a[1]);
    let (y0, y1) = (a[1].max(0.0), b[1].min(h as f64));
    if y0 >= y1 {
        return;
    }
    let x = |y: f64| a[0] + (y - a[1]) * slope;
    // 画像の左右の端を横切る y（そこで分け、外の部分は端に沿う辺にする）
    let side = [0.0, w as f64].map(|c| match slope {
        0.0 => y0,
        _ => a[1] + (c - a[0]) / slope,
    });
    for j in y0 as usize..(y1.ceil() as usize).min(h) {
        let (t, u) = (y0.max(j as f64), y1.min(j as f64 + 1.0));
        let mut cuts = [t, side[0].clamp(t, u), side[1].clamp(t, u), u];
        cuts.sort_by(f64::total_cmp);
        let line = &mut acc[j * (w + 2)..(j + 1) * (w + 2)];
        for q in cuts.windows(2).filter(|q| q[0] < q[1]) {
            let at = |y: f64| x(y).clamp(0.0, w as f64);
            piece(line, at(q[0]), at(q[1]), dir * (q[1] - q[0]));
        }
    }
}

/// 1 行の中の辺の一部（x が xa〜xb に一様に広がる、高さと符号が d）の右側の面積を差分に足す
fn piece(line: &mut [f64], xa: f64, xb: f64, d: f64) {
    let (lo, hi) = (xa.min(xb), xa.max(xb));
    // 画素 i までの右側の面積の累計の差を足す。累計は、辺が [lo, hi] に一様に広がるとしたときの
    // ∫ (i + 1 − x) dx（画素の中では二次式）
    let cum = |i: f64| -> f64 {
        // x ≤ i の部分の、i までの長さの平均
        if i <= lo {
            0.0
        } else if i >= hi {
            i - 0.5 * (lo + hi)
        } else {
            (i - lo) * (i - lo) / (2.0 * (hi - lo))
        }
    };
    let (i0, i1) = (
        lo.floor() as usize,
        hi.ceil().max(lo.floor() + 1.0) as usize,
    );
    let (mut before, mut last) = (0.0, 0.0);
    for (i, v) in line.iter_mut().enumerate().take(i1 + 1).skip(i0) {
        // 画素 i の覆う割合 = cum(i + 1) − cum(i)。差分にして足す
        let c = cum(i as f64 + 1.0);
        let cover = c - before;
        *v += d * (cover - last);
        before = c;
        last = cover;
    }
}
