//! CIPA の解像度の図（ISO 12233:2024 附属書 A）の寸法に沿った図（3:2 の有効な範囲）。規格の図の写しではなく、寸法から
//! 式で描く。規格に適合する図とは言わない。
//!
//! 長さは mm、原点は有効な範囲の左上、x は右、y は下。細かさ v は 100 LW/PH を 1 とし、線の太さは 2 / v mm。正方形・円・
//! 掃引・くさびの長さと太さは図 A.2〜A.5 の寸法、寸法の書かれていない要素（掃引の列の間、四隅の小さいくさび）の位置は
//! 0.5 mm にそろえた値。枠の外の印と説明の文は描かず、目盛りの長さと数字の形はここで決めたもの。
//!
//! CIPA DC-003-2020 の図 4.1（同じ図の写真）とも、正方形・中心の星・大小のくさび・掃引の位置が写真の 1 画素（約 0.5 mm）以内で
//! 合う。黒と白は反射率 0 と 1 で描く（紙の図では、同じ規格が大きい面の反射率の比 40〜80 を勧めている）。

use super::iso12233::{label, poly, sweep, Wedge};
use super::raster::{Layer, P};

/// 有効な範囲の高さと幅（図 A.2）
pub const H: f64 = 200.0;
pub const W: f64 = 300.0;
const C: P = [W / 2.0, H / 2.0];
/// いちばん細かい線 [LW/PH]（大きいくさびと細かい掃引の端）
pub const FINEST: f64 = 2500.0;

const TICK: f64 = 0.4;
/// 傾いた正方形の一辺（図 A.3）
const SQUARE: f64 = 13.0;
/// 掃引の列の幅と、細かさが 1 進む長さ（図 A.4）
const SWEEP: f64 = 7.0;
/// 大きいくさびの、細かさが 1 進む長さと、図の中心からの距離（図 A.5・A.3）
const WEDGE: f64 = 4.2;
const WEDGE_AT: f64 = 30.0;
/// 小さいくさびの長さ（図 A.5。細かさ 2〜20）
const SMALL: f64 = 37.7711;

/// 傾いた正方形の中心と傾き [度]。四隅の 8 つと中心の近くの 2 つ（図 A.3 の、頂点までの寸法から）
pub fn squares() -> Vec<(P, f64)> {
    let mut out = vec![
        ([C[0], C[1] - 20.0], 50.0),
        ([C[0] + 200f64.sqrt(), C[1] + 200f64.sqrt()], 5.0),
    ];
    for (dx, dy) in [(126.8333, 73.5), (92.5412, 66.3348)] {
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            out.push(([C[0] + sx * dx, C[1] + sy * dy], 5.0));
        }
    }
    out
}

/// 中心 c、一辺 a、傾き deg の正方形
fn square(c: P, a: f64, deg: f64) -> Vec<P> {
    let (s, k) = deg.to_radians().sin_cos();
    let h = a / 2.0;
    [[-h, -h], [h, -h], [h, h], [-h, h]]
        .iter()
        .map(|p| [c[0] + k * p[0] - s * p[1], c[1] + s * p[0] + k * p[1]])
        .collect()
}

/// 中心から n の向きに w、t の向きに u の点
fn at(n: P, t: P, w: f64, u: f64) -> P {
    [C[0] + n[0] * w + t[0] * u, C[1] + n[1] * w + t[1] * u]
}

/// 目盛りと数字を付ける細かさか（5 ごとと、始めの 2）
fn numbered(v: usize) -> bool {
    v == 2 || v.is_multiple_of(5)
}

/// 大きい 5 本線のくさび（細かさ 2〜25）。細かい端が、中心から n の向きに 30 mm の所にあり、t の向きへ粗くなる。
/// skip は、隣の要素に当たるので書かない数字（0 なら全部書く）
fn big_wedge(l: &mut Layer, n: P, t: P, skip: usize) {
    let w = Wedge {
        n: 5,
        a: at(n, t, WEDGE_AT, 23.0 * WEDGE),
        b: at(n, t, WEDGE_AT, 0.0),
        v0: 2.0,
        v1: 25.0,
    };
    w.draw(l);
    // くさびの横の向きのうち、図の中心の側
    let side = (n[0] * -t[1] + n[1] * t[0]).signum();
    for v in 2..=25 {
        let d = w.half(v as f64) + 1.0;
        let long = numbered(v) && v != skip;
        let e = d + if long { 3.0 } else { 2.0 };
        w.tick(l, v as f64, side, d, e);
        if long {
            w.number(l, v as f64, side, e);
        }
    }
}

/// 掃引の 2 列: 粗い列（細かさ 2〜15）は中心から 42〜49 mm、細かい列（14〜25）は 50〜57 mm。細かい列の先に 7 mm の正方形。
/// skip は [`big_wedge`] と同じ
fn sweeps(l: &mut Layer, n: P, t: P, skip: usize) {
    for (v0, v1, near, side) in [(2, 15, 42.0, -1.0), (14, 25, 50.0, 1.0)] {
        let len = (v1 - v0) as f64 * SWEEP;
        sweep(l, [v0 as f64, v1 as f64], len, SWEEP, |s, d| {
            at(n, t, near + d, len - s)
        });
        let edge = if side < 0.0 { near } else { near + SWEEP };
        for v in v0..=v1 {
            let u = (v1 - v) as f64 * SWEEP;
            let long = numbered(v) && v != skip;
            let e = edge + side * if long { 3.0 } else { 2.0 };
            l.line(at(n, t, edge, u), at(n, t, e, u), TICK);
            if long {
                label(l, &v.to_string(), at(n, t, e + side * 3.0, u));
            }
        }
    }
    let u = 11.0 * SWEEP + 1.8231;
    poly(
        l,
        &[
            at(n, t, 50.0, u),
            at(n, t, 57.0, u),
            at(n, t, 57.0, u + SWEEP),
            at(n, t, 50.0, u + SWEEP),
        ],
    );
}

/// 四隅の小さいくさび（細かさ 2〜20）: 上下の端の近くの横のものと、左右の縦のもの
fn small_wedges() -> Vec<Wedge> {
    let mut out = Vec::new();
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            let p = |x: f64, y: f64| [C[0] + sx * x, C[1] + sy * y];
            for (a, b) in [
                (p(103.5, 80.0), p(103.5 - SMALL, 80.0)),
                (p(106.5, 66.0), p(106.5, 66.0 - SMALL)),
            ] {
                out.push(Wedge {
                    n: 5,
                    a,
                    b,
                    v0: 2.0,
                    v1: 20.0,
                });
            }
        }
    }
    out
}

/// 有効な範囲の中の、上下の端の矢印と縦横比（3:2・4:3・1:1）の印
fn frames(l: &mut Layer) {
    let e = 10.0 / 3.0;
    for (half, text) in [(150.0, "3:2"), (400.0 / 3.0, "4:3"), (100.0, "1:1")] {
        for s in [-1.0, 1.0] {
            let x = C[0] + s * half;
            for (y, out) in [(e, 1.0), (H - e, -1.0)] {
                poly(l, &[[x, y], [x - s * 10.0, y - e], [x - s * 10.0, y + e]]);
                label(l, text, [x - s * 6.0, y + out * 6.0]);
                if half < 150.0 {
                    let edge = if out > 0.0 { 0.0 } else { H - 10.0 };
                    l.rect(x.min(x + s), edge, x.max(x + s), edge + 10.0);
                }
            }
        }
    }
}

/// 白地に塗る組（円、要素のまわりの白、要素の黒）
pub fn layers() -> Vec<Layer> {
    let (mut rings, mut clear, mut l) = (Layer::gray(0.0), Layer::gray(1.0), Layer::gray(0.0));
    // 太さ 0.03 mm の円（半径は 100 mm から、高さの 1/24 ずつ）
    for k in 0..9 {
        let r = 100.0 + H / 24.0 * k as f64;
        rings.arc(C, r - 0.015, r + 0.015, 0.0, 360.0);
    }
    // 円が要素の縁に掛からないように、まわりを白く抜く
    for (c, deg) in squares() {
        clear.polys.push(square(c, SQUARE + 4.0, deg));
        l.polys.push(square(c, SQUARE, deg));
    }
    for w in small_wedges() {
        let (x0, x1) = (w.a[0].min(w.b[0]), w.a[0].max(w.b[0]));
        let (y0, y1) = (w.a[1].min(w.b[1]), w.a[1].max(w.b[1]));
        let (dx, dy) = if x1 - x0 > y1 - y0 {
            (1.0, 5.5)
        } else {
            (5.5, 1.0)
        };
        clear.rect(x0 - dx, y0 - dy, x1 + dx, y1 + dy);
        w.draw(&mut l);
    }
    frames(&mut l);
    // 大きいくさびと掃引: 縦、横、斜め 45 度の 2 つ
    let q = 0.5f64.sqrt();
    let (down, up) = ([-q, q], [-q, -q]);
    for (n, t, skip_wedge, skip_sweep) in [
        ([1.0, 0.0], [0.0, -1.0], 0, 0),
        (down, [q, q], 20, 0),
        (up, [-q, q], 0, 25),
    ] {
        big_wedge(&mut l, n, t, skip_wedge);
        sweeps(&mut l, n, t, skip_sweep);
    }
    big_wedge(&mut l, [0.0, 1.0], [1.0, 0.0], 0);
    sweeps(&mut l, [0.0, -1.0], [-1.0, 0.0], 10);
    // 中心の、18 度ずつの扇（直径 15 mm）
    for k in 0..10 {
        let a = 18.0 + 36.0 * k as f64;
        l.arc(C, 0.0, 7.5, a - 9.0, a + 9.0);
    }
    vec![rings, clear, l]
}
