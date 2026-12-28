//! ISO 12233:2024（第 5 版）の 2 つの図の寸法に沿った図: s-SFR のサイン波の星（附属書 E、表 E.1・E.2）と、e-SFR の斜めの星
//! （附属書 C、表 C.1）。規格の図の写しではなく、寸法から描く。規格に適合する図とは言わない。
//!
//! 規格の図から省いたもの: 斜めの星の図の、黒い縁・枠の矢印・中央のゾーンプレート・OECF を測る灰色（ISO 14524）・自動の検出の印。
//!
//! 値は反射率に比例した明るさ（0〜1）。

use super::raster::{paint, paint_over, Layer, P};
use std::f64::consts::{PI, TAU};

// ------------------------------------------------------------------------------------------ サイン波の星

/// サイン波の星の図の高さと幅 [mm]（表 E.2 の注 2）。原点は左上、y は下
pub const STAR_H: f64 = 270.0;
pub const STAR_W: f64 = 290.0;
/// 星の中心・直径・周期の数（表 E.2 の D）
const STAR_AT: P = [145.0, 135.0];
const STAR_D: f64 = 250.0;
pub const STAR_CYCLES: f64 = 144.0;
/// 中心の印の半径。規格では図の作り方しだい（表 E.1 の E）なので、ここで決めた値
const MARK_R: f64 = 5.0;
/// 地の明るさ（表 E.2 の C）
pub const STAR_BACK: f64 = 46.0 / 255.0;

/// サイン波の星のいちばん細かい所（中心の印の縁）の細かさ [LW/PH]
pub fn star_finest() -> f64 {
    star_lw_ph(MARK_R)
}

/// 中心から r [mm] の所の細かさ [LW/PH]
pub fn star_lw_ph(r: f64) -> f64 {
    2.0 * STAR_CYCLES * STAR_H / (TAU * r)
}

/// 星の下に塗る組（四隅の印と 16 枚の灰色）
pub fn star_under() -> Vec<Layer> {
    let square = |v: f64, x: f64, y: f64, w: f64, h: f64| {
        let mut l = Layer::gray(v);
        l.rect(x, y, x + w, y + h);
        l
    };
    let mut under = Vec::new();
    // A1〜A4: 40 × 30 の黒と、その中の 8 × 8 の白（中の白は表の座標のとおりで、上下で位置が鏡映しにはならない）
    for (x, y, wy) in [
        (0.0, 0.0, 6.0),
        (250.0, 0.0, 0.0),
        (0.0, 240.0, 256.0),
        (250.0, 240.0, 256.0),
    ] {
        under.push(square(0.0, x, y, 40.0, 30.0));
        under.push(square(1.0, x + 16.0, wy, 8.0, 8.0));
    }
    // B1〜B16: 20 × 20、白から黒まで等しい差
    for (k, [x, y]) in [
        [260.0, 50.0],
        [260.0, 30.0],
        [230.0, 0.0],
        [210.0, 0.0],
        [60.0, 0.0],
        [40.0, 0.0],
        [10.0, 30.0],
        [10.0, 50.0],
        [10.0, 200.0],
        [10.0, 220.0],
        [40.0, 250.0],
        [60.0, 250.0],
        [210.0, 250.0],
        [230.0, 250.0],
        [260.0, 220.0],
        [260.0, 200.0],
    ]
    .into_iter()
    .enumerate()
    {
        under.push(square(1.0 - k as f64 / 15.0, x, y, 20.0, 20.0));
    }
    under
}

/// 地と [`star_under`] を塗った画像（グレー）に、星と中心の印を重ねる。scale は 1 mm の画素の数
pub fn paint_star(out: &mut [Vec<f64>], (w, h): (usize, usize), scale: f64) {
    let mut disc = Layer::gray(1.0);
    disc.arc(STAR_AT, 0.0, STAR_D / 2.0, 0.0, 360.0);
    let cover = paint((w, h), scale, [0.0; 3], &[disc], true);
    let a = 1.0 / scale;
    for (o, c) in out.iter_mut().zip(&cover) {
        for (i, (v, &c)) in o.iter_mut().zip(c).enumerate() {
            if c > 0.0 {
                let p = [((i % w) as f64 + 0.5) * a, ((i / w) as f64 + 0.5) * a];
                *v += (star_value(p, a) - *v) * c;
            }
        }
    }
    // E: 向かい合う白 2 つと黒 2 つの円
    let (mut white, mut black) = (Layer::gray(1.0), Layer::gray(0.0));
    for (l, a) in [(&mut white, 0.0), (&mut black, 90.0)] {
        l.arc(STAR_AT, 0.0, MARK_R, a, a + 90.0);
        l.arc(STAR_AT, 0.0, MARK_R, a + 180.0, a + 270.0);
    }
    paint_over(out, (w, h), scale, &[white, black]);
}

/// 点 p [mm] を中心とする一辺 a [mm] の画素の中の、星の明るさの平均。周期は画素より十分ゆっくり変わるので、画素の中では
/// まっすぐなサイン波とみなして積分する
pub fn star_value(p: P, a: f64) -> f64 {
    let (x, y) = (p[0] - STAR_AT[0], p[1] - STAR_AT[1]);
    let r2 = x * x + y * y;
    if !(r2 > 0.0) {
        return 0.5;
    }
    let sinc = |u: f64| {
        if u.abs() < 1e-9 {
            1.0
        } else {
            (PI * u).sin() / (PI * u)
        }
    };
    let k = STAR_CYCLES / TAU / r2;
    let blur = sinc(k * y * a) * sinc(k * x * a);
    0.5 + 0.5 * (STAR_CYCLES * y.atan2(x)).cos() * blur
}

// ------------------------------------------------------------------------------------------ 斜めの星

/// 斜めの星の図の高さと幅（有効な範囲、3:2）
pub const EDGE_H: f64 = 200.0;
pub const EDGE_W: f64 = 300.0;
/// 地と、明るい方（地と同じ）の反射率、暗い方の反射率（表 C.1 の C・E。比は 4:1）
pub const EDGE_BACK: f64 = 0.20;
const EDGE_DARK: f64 = 0.05;
/// 星の一辺（有効な範囲の高さの 25 %）
const EDGE_SIDE: f64 = 0.25 * EDGE_H;

/// 斜めの星の中心。中央と、4:3 の画面の像高（対角の半分）の 50 % の左右・45 % の上下・70 % の対角
pub fn edge_centers() -> Vec<P> {
    let half = EDGE_H / 2.0 * 5.0 / 3.0;
    let mut out = vec![[0.0, 0.0]];
    for s in [-1.0, 1.0] {
        out.push([s * 0.5 * half, 0.0]);
        out.push([0.0, s * 0.45 * half]);
        for t in [-1.0, 1.0] {
            out.push([s * 0.7 * half * 0.8, t * 0.7 * half * 0.6]);
        }
    }
    out.iter()
        .map(|p| [EDGE_W / 2.0 + p[0], EDGE_H / 2.0 + p[1]])
        .collect()
}

/// 斜めの星の組: 正方形の中を 45° ずつに分け、上の向きから時計回りに 5°〜50° の暗い扇から 1 つおきに塗る
pub fn edge_layers() -> Vec<Layer> {
    let mut l = Layer::gray(EDGE_DARK);
    let h = EDGE_SIDE / 2.0;
    // 上の向きから時計回りに a [度] の、正方形の縁の点
    let rim = |a: f64| {
        let (s, c) = a.to_radians().sin_cos();
        let k = h / s.abs().max(c.abs());
        [k * s, -k * c]
    };
    for c in edge_centers() {
        for i in 0..4 {
            let a = 5.0 + 90.0 * i as f64;
            // 45°・135°…の角は、5° から 50° の間に 1 つずつ入る
            let p = [[0.0, 0.0], rim(a), rim(a + 40.0), rim(a + 45.0)];
            l.polys
                .push(p.iter().map(|q| [c[0] + q[0], c[1] + q[1]]).collect());
        }
    }
    vec![l]
}
