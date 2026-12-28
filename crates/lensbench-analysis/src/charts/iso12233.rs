//! ISO 12233:2000 の解像度の図の形を参考にした図（16:9）。規格に適合する図ではなく、要素の位置・太さ・本数をそろえて
//! 式から描く。
//!
//! 寸法は ISO 12233:2000 に沿って公開されている図（S. H. Westin, "ISO 12233 Test Chart", Cornell University）から
//! 読んだ値。長さは mm、原点は図の左上、x は右、y は下で、図の高さは [`H`] = 200 mm。細かさ v は 100 LW/PH を 1 とし、
//! 線の太さは 2 / v mm。枠の外の黒い縁と矢印、説明の文は描かない。

use super::raster::{clip, digits_width, Layer, P};

/// 図の高さ
pub const H: f64 = 200.0;
/// 図の幅（16:9）
pub const W: f64 = H * 16.0 / 9.0;
/// 図の中心の x
const CX: f64 = W / 2.0;
/// いちばん細かい線の細かさ [LW/PH]（大きい 9 本線のくさびの端）
pub const FINEST: f64 = 2000.0;

/// 目盛りの線の太さ
const TICK: f64 = 0.5;
/// 目盛りの数字の高さ
const TEXT: f64 = 3.6;

/// 細かさ v の線の太さ
pub(super) fn width(v: f64) -> f64 {
    2.0 / v
}

pub(super) fn poly(l: &mut Layer, p: &[P]) {
    l.polys.push(p.to_vec());
}

/// 中心 c に数字を書く
pub(super) fn label(l: &mut Layer, text: &str, c: P) {
    l.digits(
        text,
        [c[0] - digits_width(text, TEXT) / 2.0, c[1] - TEXT / 2.0],
        TEXT,
    );
}

/// くさび: n 本の線を、中心の線 a → b に沿って細かさ v0 → v1（位置に比例）で並べる。線と間は同じ太さ
pub(super) struct Wedge {
    pub n: usize,
    pub a: P,
    pub b: P,
    pub v0: f64,
    pub v1: f64,
}

impl Wedge {
    /// 端 a から b へ割合 t の、中心の線から横に d の点（横は進む向きを (−uy, ux) に回した向き）
    fn at(&self, t: f64, d: f64) -> P {
        let (dx, dy) = (self.b[0] - self.a[0], self.b[1] - self.a[1]);
        let l = dx.hypot(dy);
        [
            self.a[0] + dx * t - dy / l * d,
            self.a[1] + dy * t + dx / l * d,
        ]
    }

    fn v(&self, t: f64) -> f64 {
        self.v0 + (self.v1 - self.v0) * t
    }

    /// 細かさ v の所の半分の幅
    pub(super) fn half(&self, v: f64) -> f64 {
        (2 * self.n - 1) as f64 * width(v) / 2.0
    }

    pub(super) fn draw(&self, l: &mut Layer) {
        // 縁は曲線（太さが位置に反比例）なので、細かく折れ線にする
        let len = (self.b[0] - self.a[0]).hypot(self.b[1] - self.a[1]);
        let m = (len * 4.0).ceil() as usize;
        for k in 0..self.n {
            let side = |i: usize, e: usize| {
                let t = i as f64 / m as f64;
                let v = self.v(t);
                self.at(t, (2 * k + e) as f64 * width(v) - self.half(v))
            };
            let mut p: Vec<P> = (0..=m).map(|i| side(i, 0)).collect();
            p.extend((0..=m).rev().map(|i| side(i, 1)));
            l.polys.push(p);
        }
    }

    /// 細かさ v の所の目盛り。side（±1）の側へ、中心の線から d0〜d1
    pub(super) fn tick(&self, l: &mut Layer, v: f64, side: f64, d0: f64, d1: f64) {
        let t = (v - self.v0) / (self.v1 - self.v0);
        l.line(self.at(t, side * d0), self.at(t, side * d1), TICK);
    }

    /// 細かさ v の数字。中心の線から d の所の外に、1 mm あけて置く
    pub(super) fn number(&self, l: &mut Layer, v: f64, side: f64, d: f64) {
        let t = (v - self.v0) / (self.v1 - self.v0);
        let text = format!("{v:.0}");
        let (p, q) = (self.at(t, 0.0), self.at(t, 1.0));
        let half =
            ((q[0] - p[0]).abs() * digits_width(&text, TEXT) + (q[1] - p[1]).abs() * TEXT) / 2.0;
        label(l, &text, self.at(t, side * (d + 1.0 + half)));
    }
}

/// 矩形波の掃引: 長さ length の間に細かさ v0 から v1 まで（位置に比例）、線ごとに太さを変えて黒と白を交互に。at(s, d) は掃引の向きに s、横に d の点
pub(super) fn sweep(
    l: &mut Layer,
    [v0, v1]: [f64; 2],
    length: f64,
    across: f64,
    at: impl Fn(f64, f64) -> P,
) {
    let (mut s, mut black) = (0.0, true);
    while s < length {
        let e = (s + width(v0 + (v1 - v0) * s / length)).min(length);
        if black {
            poly(l, &[at(s, 0.0), at(e, 0.0), at(e, across), at(s, across)]);
        }
        (s, black) = (e, !black);
    }
}

/// 傾けた矩形波の塊（12 × 10 mm、線は 10 mm で 1 mm ずれる）を 10 個並べ、横に text の所に細かさを書く。at は
/// [`sweep`] と同じ
fn bursts(l: &mut Layer, text: f64, at: impl Fn(f64, f64) -> P) {
    for (k, v) in [1.0, 3.0, 5.0, 7.0, 9.0, 10.0, 8.0, 6.0, 4.0, 2.0]
        .into_iter()
        .enumerate()
    {
        let (s0, w) = (14.0 * k as f64, width(v));
        let mut n = 0;
        while 2.0 * n as f64 * w < 13.0 {
            let a = 2.0 * n as f64 * w;
            let band = [[a, 0.0], [a + w, 0.0], [a + w - 1.0, 10.0], [a - 1.0, 10.0]];
            let p = clip(&band, 0.0, 0.0, 12.0, 10.0);
            if p.len() >= 3 {
                poly(
                    l,
                    &p.iter().map(|q| at(s0 + q[0], q[1])).collect::<Vec<_>>(),
                );
            }
            n += 1;
        }
        label(l, &format!("{v:.0}"), at(s0 + 6.0, text));
        // 塊の間の黒
        if k < 9 {
            let (a, b) = (s0 + 12.0, s0 + 14.0);
            poly(l, &[at(a, 0.0), at(b, 0.0), at(b, 10.0), at(a, 10.0)]);
        }
    }
}

/// 四隅の 1 組: 5 本線（細かさ 1〜6）と 9 本線（5〜10）の縦と横のくさびを十字に。(mx, my) は左上の組からの反転
fn corner(l: &mut Layer, white: &mut Layer, mx: bool, my: bool) {
    let at = |x: f64, y: f64| [if mx { W - x } else { x }, if my { H - y } else { y }];
    let c = [W / 2.0 - 140.0, 50.0];
    let wedge = |n, a: P, b: P, v0, v1| Wedge {
        n,
        a: at(a[0], a[1]),
        b: at(b[0], b[1]),
        v0,
        v1,
    };
    // 1 回の反転で、進む向きに対する横の向きが逆になる
    let m = if mx != my { -1.0 } else { 1.0 };
    let (coarse, fine) = ([1.0, 6.0], [10.0, 5.0]);
    for (n, v, a, b, side) in [
        (5, coarse, [c[0], c[1] - 32.0], [c[0], c[1] - 2.0], -1.0),
        (5, coarse, [c[0] - 32.0, c[1]], [c[0] - 2.0, c[1]], -1.0),
        (9, fine, [c[0], c[1] + 2.0], [c[0], c[1] + 32.0], 1.0),
        (9, fine, [c[0] + 2.0, c[1]], [c[0] + 32.0, c[1]], 1.0),
    ] {
        let w = wedge(n, a, b, v[0], v[1]);
        w.draw(l);
        for k in 1..=4 {
            let v = w.v(k as f64 / 5.0);
            // 5 本線の目盛りは線に沿い、9 本線の目盛りは同じ位置にそろえる
            let d = if n == 5 { w.half(v) + 2.0 } else { 6.0 };
            w.tick(l, v, side * m, d, d + 3.0);
            w.number(l, v, side * m, d + 3.0);
        }
    }
    let p = at(c[0], c[1]);
    l.rect(p[0] - 2.0, p[1] - 2.0, p[0] + 2.0, p[1] + 2.0);
    white.rect(p[0] - 1.0, p[1] - 1.0, p[0] + 1.0, p[1] + 1.0);
}

/// 中央の大きいくさび（縦と横の 5 本線・9 本線）と、斜め 45 度のくさび
fn wedges(l: &mut Layer) {
    let (y, z) = (H / 2.0 - 70.0, H / 2.0 - 10.0);
    let mid = H / 2.0;
    // 細かさ 1〜6 は 1/4 ごとに、5〜20 は 1 ごとに目盛り。
    // 横のくさびの細かい側の端は、中央の円の図に当たるので付けない
    for (a, b) in [
        ([CX - 26.0, y], [CX - 26.0, z]),
        ([CX - 70.0, mid], [CX - 10.0, mid]),
    ] {
        let w = Wedge {
            n: 5,
            a,
            b,
            v0: 1.0,
            v1: 6.0,
        };
        w.draw(l);
        for k in 0..=if a[0] == b[0] { 20 } else { 19 } {
            let v = 1.0 + k as f64 / 4.0;
            let d = w.half(v) + 2.0;
            let len = match k % 4 {
                0 => 6.0,
                2 => 4.0,
                _ => 2.0,
            };
            w.tick(l, v, 1.0, d, d + len);
            if k % 4 == 0 {
                w.number(l, v, 1.0, d + len);
            }
        }
    }
    for (a, b) in [
        ([CX + 25.0, y], [CX + 25.0, z]),
        ([CX + 70.0, mid], [CX + 10.0, mid]),
    ] {
        let w = Wedge {
            n: 9,
            a,
            b,
            v0: 5.0,
            v1: 20.0,
        };
        w.draw(l);
        for k in 5..=if a[0] == b[0] { 20 } else { 19 } {
            let v = k as f64;
            let d = w.half(v) + 2.0;
            let even = k % 2 == 0;
            w.tick(l, v, -1.0, d, d + if even { 6.0 } else { 4.0 });
            if even {
                w.number(l, v, -1.0, d + 6.0);
            }
        }
    }
    // 斜め: 長さ 30、中心の線の始めの点と向き
    let d = 30.0 / 2f64.sqrt();
    for (n, a, s, v0, v1) in [
        (5, [CX + 72.37, 33.36], -1.0, 1.0, 6.0),
        (9, [CX - 74.4, 30.4], 1.0, 5.0, 10.0),
    ] {
        let w = Wedge {
            n,
            a,
            b: [a[0] + s * d, a[1] + d],
            v0,
            v1,
        };
        w.draw(l);
        for k in 1..=4 {
            let v = w.v(k as f64 / 5.0);
            let d = if n == 5 { w.half(v) + 2.0 } else { 6.0 };
            w.tick(l, v, -s, d, d + 3.0);
            w.number(l, v, -s, d + 3.0);
        }
    }
}

/// 傾いた黒い図形（SFR を測る斜めの縁）と、大きい 2 本の棒の角の印
fn slanted(l: &mut Layer) {
    let mut shape = |x: f64, y: f64, p: &[P]| {
        poly(
            l,
            &p.iter().map(|q| [x + q[0], y + q[1]]).collect::<Vec<_>>(),
        )
    };
    // 縦（1 : 10）と横（6 : 60）の棒
    shape(
        CX - 2.0,
        22.0,
        &[[0.0, 0.0], [10.0, 0.0], [4.0, 60.0], [-6.0, 60.0]],
    );
    shape(
        CX - 30.0,
        125.0,
        &[[0.0, 0.0], [60.0, 6.0], [60.0, 16.0], [0.0, 10.0]],
    );
    // 1 : 15 に傾けた正方形
    for (x, y) in [(CX - 172.0, 14.0), (CX - 123.0, 25.0)] {
        let right = CX + if y < 20.0 { 158.0 } else { 108.0 };
        let low = if y < 20.0 { 170.0 } else { 159.0 };
        for (x, y) in [(x, y), (x, low), (right, y), (right, low)] {
            shape(x, y, &[[0.0, 0.0], [15.0, 1.0], [14.0, 16.0], [-1.0, 15.0]]);
        }
    }
    // 1 : 10 に傾けた H（縦の棒 2 本と、その間の横の棒）
    for x in [CX - 172.0, CX + 108.0] {
        shape(
            x,
            80.0,
            &[
                [4.0, 0.0],
                [14.0, 0.0],
                [12.693, 13.069],
                [52.303, 17.03],
                [54.0, 0.0],
                [64.0, 0.0],
                [60.0, 40.0],
                [50.0, 40.0],
                [51.307, 26.931],
                [11.697, 22.97],
                [10.0, 40.0],
                [0.0, 40.0],
            ],
        );
    }
    // ひし形
    shape(
        CX + 60.0,
        75.0,
        &[[0.0, -15.0], [15.0, 0.0], [0.0, 15.0], [-15.0, 0.0]],
    );
    // 棒の角の外の、かぎ形の印（角の点と、そこから延びる向き）
    for (x, y, sx, sy) in [
        (CX - 12.5, 23.5, -1.0, -1.0),
        (CX + 12.5, 23.864, 1.0, -1.0),
        (CX + 12.5, 80.5, 1.0, 1.0),
        (CX - 12.5, 80.5, -1.0, 1.0),
        (CX - 28.136, 145.5, -1.0, 1.0),
        (CX - 27.773, 120.5, -1.0, -1.0),
        (CX + 28.864, 120.5, 1.0, -1.0),
        (CX + 28.864, 145.5, 1.0, 1.0),
    ] {
        l.line([x - sx * 0.5, y], [x + sx * 4.5, y], 1.0);
        l.line([x, y - sy * 0.5], [x, y + sy * 4.5], 1.0);
    }
    // 棒の端の T 形の印（縦の線の中心と横の線の中心）
    for (v, h) in [
        ([CX - 0.5, 18.5], [CX + 2.0, 18.5]),
        ([CX + 1.0, 85.5], [CX - 1.5, 85.5]),
        ([CX - 33.5, 131.5], [CX - 33.5, 134.0]),
        ([CX + 33.5, 135.0], [CX + 33.5, 132.5]),
    ] {
        l.rect(v[0] - 0.5, v[1] - 2.5, v[0] + 0.5, v[1] + 2.5);
        l.rect(h[0] - 2.5, h[1] - 0.5, h[0] + 2.5, h[1] + 0.5);
    }
}

/// 中央の円の図: 黒い正方形の上に、45 度の線の左下は粗い輪、右上は細かい輪。輪の太さは半径に比例して細かくなる
fn rings(l: &mut Layer, white: &mut Layer) {
    let c = [CX, H / 2.0];
    l.rect(c[0] - 10.0, c[1] - 10.0, c[0] + 10.0, c[1] + 10.0);
    white.arc(c, 0.0, 2.0, 0.0, 360.0);
    // 円の端での細かさと、そこまでに入る白い輪の数
    for (v_end, n, a0) in [(2.5, 3, 45.0), (10.0, 12, -135.0)] {
        let mut r = 2.0;
        for k in 0..2 * n {
            let e = r + width(1.0 + (v_end - 1.0) * r / 8.5);
            if k % 2 == 1 {
                white.arc(c, r, e, a0, a0 + 180.0);
            }
            r = e;
        }
    }
}

/// 位置合わせの印・縦横比の印・傾いた長い線・円
fn marks(l: &mut Layer) {
    let mut arrow = |tip: P, d: P| {
        let base = [tip[0] + d[0] * 10.0, tip[1] + d[1] * 10.0];
        let n = [-d[1] * 3.0, d[0] * 3.0];
        poly(
            l,
            &[
                tip,
                [base[0] + n[0], base[1] + n[1]],
                [base[0] - n[0], base[1] - n[1]],
            ],
        );
    };
    for x in [CX - 80.0, CX + 80.0] {
        arrow([x, 0.0], [0.0, 1.0]);
        arrow([x, H], [0.0, -1.0]);
    }
    for y in [3.0, H - 3.0] {
        arrow([0.0, y], [1.0, 0.0]);
        arrow([W, y], [-1.0, 0.0]);
        // 縦横比 3:2・4:3・1:1 の左右の端
        for a in [1.5, 4.0 / 3.0, 1.0] {
            arrow([CX - a * H / 2.0, y], [1.0, 0.0]);
            arrow([CX + a * H / 2.0, y], [-1.0, 0.0]);
        }
    }
    for (a, text) in [
        (16.0 / 9.0, "16:9"),
        (1.5, "3:2"),
        (4.0 / 3.0, "4:3"),
        (1.0, "1:1"),
    ] {
        for y in [7.8, H - 7.8] {
            label(l, text, [CX - a * H / 2.0 + 5.5, y]);
            label(l, text, [CX + a * H / 2.0 - 5.5, y]);
        }
    }
    for a in [1.5, 4.0 / 3.0, 1.0] {
        for (x0, x1) in [
            (CX - a * H / 2.0 - 2.0, CX - a * H / 2.0),
            (CX + a * H / 2.0, CX + a * H / 2.0 + 2.0),
        ] {
            l.rect(x0, 0.0, x1, 12.0);
            l.rect(x0, H - 12.0, x1, H);
        }
    }
    for (x, y, thin) in [(CX - 85.0, 178.0, CX - 90.0), (CX + 80.0, 24.0, CX + 85.0)] {
        l.rect(x, y - 4.0, x + 5.0, y + 4.0);
        l.rect(thin, y - 2.0, thin + 5.0, y + 2.0);
    }
    l.line([CX - 97.0, 20.0], [CX - 102.0, 180.0], 1.0);
    l.line([CX - 101.0, 18.0], [CX + 99.0, 12.0], 1.0);
    let c = [CX - 65.0, 70.0];
    l.arc(c, 13.0, 14.0, 0.0, 360.0);
    let q = 13.5 / 2f64.sqrt();
    for (x, y) in [(13.5, 0.0), (0.0, 13.5), (q, q), (q, -q)] {
        l.line([c[0] - x, c[1] - y], [c[0] + x, c[1] + y], 1.0);
    }
}

/// 細い線の列（細かさ 1〜10）と、下の端の市松と縞（10 mm ずつ）
fn fine_lines(l: &mut Layer) {
    for k in 0..10 {
        let (w, s) = (width(k as f64 + 1.0), 10.0 * k as f64);
        l.rect(CX - 49.0 + s, 6.0, CX - 41.0 + s, 6.0 + w);
        l.rect(CX + 100.0, 51.0 + s, CX + 100.0 + w, 59.0 + s);
    }
    for (v, a) in [("1", -4.0), ("10", 102.0)] {
        label(l, v, [CX - 49.0 + a, 7.0]);
        label(l, v, [CX + 101.0, 51.0 + a]);
    }
    let (x, y) = (CX - 25.0, 188.0);
    for (x, n) in [(x, 10), (x + 10.0, 5)] {
        let d = 10.0 / n as f64;
        for j in 0..n {
            // 1 mm の市松は左上が黒、2 mm の市松は左上が白
            for i in ((j + n) % 2..n).step_by(2) {
                let (a, b) = (x + i as f64 * d, y + j as f64 * d);
                l.rect(a, b, a + d, b + d);
            }
        }
    }
    for k in 0..3 {
        let a = 4.0 * k as f64;
        l.rect(x + 20.0 + a, y, x + 22.0 + a, y + 10.0);
        l.rect(x + 40.0, y + a, x + 50.0, y + a + 2.0);
    }
    // 45 度の縞（太さ 2）
    let w = 2.0 * 2f64.sqrt();
    for k in [-3.0, -1.0, 1.0, 3.0] {
        let a = k * w;
        let band = [
            [a - w / 2.0, 0.0],
            [a + w / 2.0, 0.0],
            [a + w / 2.0 + 10.0, 10.0],
            [a - w / 2.0 + 10.0, 10.0],
        ];
        let p = clip(&band, 0.0, 0.0, 10.0, 10.0);
        poly(
            l,
            &p.iter()
                .map(|q| [x + 30.0 + q[0], y + q[1]])
                .collect::<Vec<_>>(),
        );
    }
}

/// 白地に塗る組（黒、その上の白）
pub fn layers() -> Vec<Layer> {
    let (mut l, mut white) = (Layer::gray(0.0), Layer::gray(1.0));
    marks(&mut l);
    fine_lines(&mut l);
    wedges(&mut l);
    for (mx, my) in [(false, false), (true, false), (false, true), (true, true)] {
        corner(&mut l, &mut white, mx, my);
    }
    slanted(&mut l);
    rings(&mut l, &mut white);
    // 下の横の列と、左右の縦の列
    let x0 = CX - 70.0;
    sweep(&mut l, [1.0, 10.0], 140.0, 10.0, |s, d| [x0 + s, 165.0 + d]);
    sweep(&mut l, [1.0, 10.0], 140.0, 10.0, |s, d| {
        [CX - 90.0 + d, 30.0 + s]
    });
    bursts(&mut l, -3.0, |s, d| [CX - 69.0 + s, 155.0 + d]);
    bursts(&mut l, -4.0, |s, d| [CX + 90.0 - d, 31.0 + s]);
    for k in 1..=10 {
        let s = 140.0 * (k as f64 - 1.0) / 9.0;
        l.rect(x0 + s - 0.5, 175.0, x0 + s + 0.5, 177.0);
        label(&mut l, &k.to_string(), [x0 + s, 178.0 + TEXT / 2.0]);
        l.rect(CX - 92.0, 29.5 + s, CX - 90.0, 30.5 + s);
        label(&mut l, &k.to_string(), [CX - 95.0, 30.0 + s]);
    }
    vec![l, white]
}
