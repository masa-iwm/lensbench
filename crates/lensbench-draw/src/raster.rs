//! 画素の図（色の図・照度・干渉縞）: 値の格子と、それを色の画素の束（[`Rgba`] の並び）にする所、色の帯。
//! 画素の束をテクスチャに上げて軸の上に置くのはツールキットの側

use crate::color::Rgba;
use crate::geom::{v2, Rect2};
use crate::prim::Prim;

/// 2 次元の値の格子（行 0 が上 = +y）。NaN は透明
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f64>,
    /// 図の座標の範囲 [x0, x1, y0, y1]（画素の端）
    pub extent: [f64; 4],
}

impl Grid {
    /// 下の行（-y）から並んだ値 v（番号 j·w + i）を、上の行からの格子に
    pub fn from_bottom_rows(w: usize, h: usize, v: &[f64], extent: [f64; 4]) -> Option<Grid> {
        if w == 0 || h == 0 || v.len() != w * h {
            return None;
        }
        let mut out = Vec::with_capacity(w * h);
        for row in v.chunks_exact(w).rev() {
            out.extend_from_slice(row);
        }
        Some(Grid {
            w,
            h,
            v: out,
            extent,
        })
    }

    /// 有限な値の最小・最大
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut r: Option<(f64, f64)> = None;
        for &x in self.v.iter().filter(|x| x.is_finite()) {
            r = Some(r.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        }
        r
    }

    /// 図の座標 (x, y) の値
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        let [x0, x1, y0, y1] = self.extent;
        let ix = ((x - x0) / (x1 - x0) * self.w as f64).floor();
        let iy = ((y1 - y) / (y1 - y0) * self.h as f64).floor();
        if ix < 0.0 || iy < 0.0 || ix >= self.w as f64 || iy >= self.h as f64 {
            return None;
        }
        let v = self.v[iy as usize * self.w + ix as usize];
        v.is_finite().then_some(v)
    }

    /// 対数（log10）の格子と色の範囲: 正の最大（無ければ 1）から decades 桁の下までを見せ、それより下は下の端に
    pub fn log10(&self, decades: f64) -> (Grid, f64, f64) {
        let peak = self
            .range()
            .map(|r| r.1)
            .filter(|x| *x > 0.0)
            .unwrap_or(1.0);
        let floor = peak * 10f64.powf(-decades);
        let mut lg = self.clone();
        for x in lg.v.iter_mut() {
            *x = x.max(floor).log10();
        }
        let hi = peak.log10();
        (lg, hi - decades, hi)
    }

    /// 色の画素の束（行 0 が上）。lo・hi は色の範囲、color は 0〜1 の位置の色（NaN の値は透明）
    pub fn pixels(&self, lo: f64, hi: f64, color: impl Fn(f64) -> [u8; 3]) -> Vec<Rgba> {
        let span = if hi > lo { hi - lo } else { 1.0 };
        self.v
            .iter()
            .map(|&x| {
                if x.is_finite() {
                    let [r, g, b] = color((x - lo) / span);
                    Rgba::rgb(r, g, b)
                } else {
                    Rgba::default()
                }
            })
            .collect()
    }

    /// 画素の束を作り直すかを決める鍵: 値・大きさ・色の範囲と、色の表の番号 tag から。
    /// 毎フレーム全画素を通すので、SipHash ではなく 64 ビットずつ混ぜる軽いもの
    pub fn key(&self, lo: f64, hi: f64, tag: u64) -> u64 {
        let mix = |h: u64, x: u64| (h.rotate_left(5) ^ x).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        let mut h = 0u64;
        for x in &self.v {
            h = mix(h, x.to_bits());
        }
        for x in [
            self.w as u64,
            self.h as u64,
            tag,
            lo.to_bits(),
            hi.to_bits(),
        ] {
            h = mix(h, x);
        }
        h
    }

    /// 値を k 倍の細かさに双一次で補間する（4 つの隣が有限な所だけ。干渉縞を滑らかに）
    pub fn upsample(&self, k: usize) -> Grid {
        if k <= 1 || self.w < 2 || self.h < 2 {
            return self.clone();
        }
        let (w, h) = (self.w * k, self.h * k);
        let mut v = vec![f64::NAN; w * h];
        let g = |x: usize, y: usize| self.v[y * self.w + x];
        for oy in 0..h {
            // 画素の中心の位置（元の画素の単位）
            let fy = ((oy as f64 + 0.5) / k as f64 - 0.5).clamp(0.0, (self.h - 1) as f64);
            let y0 = (fy.floor() as usize).min(self.h - 2);
            let ty = fy - y0 as f64;
            for ox in 0..w {
                let fx = ((ox as f64 + 0.5) / k as f64 - 0.5).clamp(0.0, (self.w - 1) as f64);
                let x0 = (fx.floor() as usize).min(self.w - 2);
                let tx = fx - x0 as f64;
                let near = g(
                    (fx.round() as usize).min(self.w - 1),
                    (fy.round() as usize).min(self.h - 1),
                );
                if !near.is_finite() {
                    continue;
                }
                let q = [g(x0, y0), g(x0 + 1, y0), g(x0, y0 + 1), g(x0 + 1, y0 + 1)];
                v[oy * w + ox] = if q.iter().all(|x| x.is_finite()) {
                    (q[0] * (1.0 - tx) + q[1] * tx) * (1.0 - ty)
                        + (q[2] * (1.0 - tx) + q[3] * tx) * ty
                } else {
                    near
                };
            }
        }
        Grid {
            w,
            h,
            v,
            extent: self.extent,
        }
    }

    /// 参照球との干渉縞: Δ = scale·W + (xtilt·px + ytilt·py)/2、I = (1 + cos 2πΔ)/2（OpticStudio の Interferogram）。
    /// 値は波面 W [波]、xtilt・ytilt は瞳の直径あたりの傾きの縞の数
    pub fn interferogram(&self, scale: f64, xtilt: f64, ytilt: f64) -> Grid {
        let [x0, x1, y0, y1] = self.extent;
        let mut out = self.clone();
        for iy in 0..self.h {
            let py = y1 - (iy as f64 + 0.5) / self.h as f64 * (y1 - y0);
            for ix in 0..self.w {
                let px = x0 + (ix as f64 + 0.5) / self.w as f64 * (x1 - x0);
                let w = self.v[iy * self.w + ix];
                out.v[iy * self.w + ix] = if w.is_finite() {
                    let d = scale * w + (xtilt * px + ytilt * py) / 2.0;
                    0.5 * (1.0 + (std::f64::consts::TAU * d).cos())
                } else {
                    f64::NAN
                };
            }
        }
        out
    }
}

/// 色そのものの画素（premultiply していない [r, g, b, a]）を [`Rgba`] の束に
pub fn unmultiplied(px: &[[u8; 4]]) -> Vec<Rgba> {
    px.iter()
        .map(|&[r, g, b, a]| Rgba::unmultiplied(r, g, b, a))
        .collect()
}

/// 色の帯の段の数
pub const COLORBAR_STEPS: usize = 32;

/// 縦の色の帯（下が 0、上が 1）を r に塗る形: [`COLORBAR_STEPS`] 段の矩形で、段ごとに中ほどの色。縁はツールキットの側
pub fn colorbar(r: Rect2, color: impl Fn(f64) -> [u8; 3]) -> Vec<Prim<'static>> {
    let n = COLORBAR_STEPS;
    let bh = r.height();
    (0..n)
        .map(|k| {
            let t0 = k as f32 / n as f32;
            let t1 = (k + 1) as f32 / n as f32;
            let [cr, cg, cb] = color((t0 + t1) as f64 / 2.0);
            Prim::Fill(
                Rect2::from_two_pos(
                    v2(r.left(), r.bottom() - t1 * bh),
                    v2(r.right(), r.bottom() - t0 * bh),
                ),
                Rgba::rgb(cr, cg, cb),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;
