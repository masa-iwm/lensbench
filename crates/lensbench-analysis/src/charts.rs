//! イメージシミュレーションの元画像のサンプル（解像度の図など）。画像のファイルは持たず、図形から必要な画素の数で描く。
//!
//! 線の細かさは、画像の高さに入る線の数 LW/PH（白と黒を別々に数える）で表す。像面での 1 mm あたりの線の組の数は、画像の高さの
//! 像が H mm のとき LW/PH ÷ (2 H)。

pub mod cipa;
pub mod iso12233;
pub mod iso12233_2024;
pub mod raster;

use crate::imagesim::SimImage;
use lensbench_core::error::Result;
use lensbench_core::invalid;
use raster::Layer;

/// 元画像のサンプル
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Chart {
    /// 黒地に白のグリッドと、升目の中心の点
    #[default]
    Grid,
    /// [`Chart::Grid`] の RGB の形（線は白、点は赤・緑・青・白の順）
    ColorGrid,
    /// 黒地に白い点の並び（RGB。点像の形と色を見る）
    Points,
    /// 市松模様
    Checker,
    /// USAF 1951 の形の 3 本線
    Usaf1951,
    /// 明るさの階段
    GraySteps,
    /// ISO 12233:2000 の図の形を参考にした図（16:9。[`iso12233`]）
    Iso12233Style,
    /// CIPA の解像度の図（ISO 12233:2024 附属書 A）の寸法に沿った図（3:2。[`cipa`]）
    CipaStyle,
    /// サイン波の星（ISO 12233:2024 附属書 E の寸法。29:27。[`iso12233_2024`]）
    SineStar,
    /// 斜めの星（ISO 12233:2024 附属書 C の寸法。3:2。[`iso12233_2024`]）
    SlantedStar,
}

/// [`Chart::Grid`] の座標の一辺（1 単位が 512 画素で描いたときの 1 画素）
const GRID: f64 = 512.0;
/// [`Chart::Usaf1951`] のグループ 0 の要素 1 の線の細かさ [LW/PH]
const USAF_FIRST: f64 = 40.0;
/// [`Chart::Usaf1951`] のグループの数
const USAF_GROUPS: usize = 5;
/// [`Chart::Points`] の一辺の点の数
const POINTS: usize = 9;

impl Chart {
    pub const ALL: [Chart; 10] = [
        Chart::Grid,
        Chart::ColorGrid,
        Chart::Points,
        Chart::Checker,
        Chart::Usaf1951,
        Chart::GraySteps,
        Chart::Iso12233Style,
        Chart::CipaStyle,
        Chart::SineStar,
        Chart::SlantedStar,
    ];

    /// 名前（CLI・serve・Python）
    pub fn name(self) -> &'static str {
        match self {
            Chart::Grid => "grid",
            Chart::ColorGrid => "color-grid",
            Chart::Points => "points",
            Chart::Checker => "checker",
            Chart::Usaf1951 => "usaf-1951",
            Chart::GraySteps => "gray-steps",
            Chart::Iso12233Style => "iso-12233-style",
            Chart::CipaStyle => "cipa-style",
            Chart::SineStar => "sine-star",
            Chart::SlantedStar => "slanted-star",
        }
    }

    pub fn from_name(name: &str) -> Option<Chart> {
        Chart::ALL.into_iter().find(|c| c.name() == name)
    }

    /// 高さの画素の数の既定（いちばん細かい線が 1 画素より細くならない大きさ。規格の図に沿ったものは、
    /// 2000 画素を超えると計算が重いので 1080 画素にして、それより細かい線は灰色につぶす）
    pub fn default_height(self) -> usize {
        match self {
            Chart::Usaf1951 => 1280,
            Chart::Iso12233Style | Chart::CipaStyle | Chart::SineStar | Chart::SlantedStar => 1080,
            _ => 512,
        }
    }

    /// いちばん細かい線 [LW/PH]（線の無い図は None）
    pub fn finest(self) -> Option<f64> {
        match self {
            Chart::Grid | Chart::ColorGrid => Some(GRID / 2.0),
            Chart::Checker => Some(8.0),
            Chart::Usaf1951 => Some(usaf_lw_ph(USAF_GROUPS - 1, 6)),
            Chart::Iso12233Style => Some(iso12233::FINEST),
            Chart::CipaStyle => Some(cipa::FINEST),
            Chart::SineStar => Some(iso12233_2024::star_finest()),
            Chart::Points | Chart::GraySteps | Chart::SlantedStar => None,
        }
    }

    /// 幅 ÷ 高さ
    fn aspect(self) -> f64 {
        match self {
            Chart::Iso12233Style => iso12233::W / iso12233::H,
            Chart::CipaStyle => cipa::W / cipa::H,
            Chart::SineStar => iso12233_2024::STAR_W / iso12233_2024::STAR_H,
            Chart::SlantedStar => iso12233_2024::EDGE_W / iso12233_2024::EDGE_H,
            _ => 1.0,
        }
    }

    /// 高さ height 画素の画像に描く（幅は図の縦横比から。1 画素に満たない端数は丸める）
    pub fn draw(self, height: usize) -> Result<SimImage> {
        if height < 16 {
            invalid!("chart height {height}: give 16 pixels or more");
        }
        let n = height;
        let w = (n as f64 * self.aspect()).round() as usize;
        let (unit, base, layers, gray) = match self {
            Chart::Grid => (GRID, 0.0, grid(false), true),
            Chart::ColorGrid => (GRID, 0.0, grid(true), false),
            Chart::Points => (n as f64, 0.0, points(n), false),
            Chart::Checker => (8.0, 0.0, checker(), true),
            Chart::Usaf1951 => (1.0, 1.0, usaf(), true),
            Chart::GraySteps => (1.0, 0.0, gray_steps(), true),
            Chart::Iso12233Style => (iso12233::H, 1.0, iso12233::layers(), true),
            Chart::CipaStyle => (cipa::H, 1.0, cipa::layers(), true),
            Chart::SineStar => (
                iso12233_2024::STAR_H,
                iso12233_2024::STAR_BACK,
                iso12233_2024::star_under(),
                true,
            ),
            Chart::SlantedStar => (
                iso12233_2024::EDGE_H,
                iso12233_2024::EDGE_BACK,
                iso12233_2024::edge_layers(),
                true,
            ),
        };
        // 塗る間の差分の配列と、チャンネルごとの値（サイン波の星は、円の覆う割合も）
        let nc = match self {
            Chart::SineStar => 2,
            _ if gray => 1,
            _ => 3,
        };
        lensbench_core::mem::need(
            lensbench_core::mem::size::F64
                .saturating_mul(nc + 1)
                .saturating_mul(lensbench_core::mem::area(w + 2, n)),
            "chart image",
        )?;
        let scale = n as f64 / unit;
        let mut channels = raster::paint((w, n), scale, [base; 3], &layers, gray);
        if self == Chart::SineStar {
            iso12233_2024::paint_star(&mut channels, (w, n), scale);
        }
        Ok(SimImage {
            width: w,
            height: n,
            channels,
        })
    }
}

fn grid(color: bool) -> Vec<Layer> {
    let n = 8;
    let step = GRID / n as f64;
    let mut lines = Layer::gray(1.0);
    for k in 0..n {
        let a = k as f64 * step;
        lines.rect(a, 0.0, a + 2.0, GRID);
        lines.rect(0.0, a, GRID, a + 2.0);
    }
    lines.rect(GRID - 1.0, 0.0, GRID, GRID);
    lines.rect(0.0, GRID - 1.0, GRID, GRID);
    let colors = [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let mut out = vec![lines];
    out.extend(colors.map(Layer::new));
    for j in 0..n {
        for i in 0..n {
            let c = if color { (i + 2 * j) % 4 } else { 3 };
            let (x, y) = (i as f64 * step + 31.0, j as f64 * step + 31.0);
            out[1 + c].rect(x, y, x + 3.0, y + 3.0);
        }
    }
    out.retain(|l| !l.polys.is_empty());
    out
}

/// 1 点は一辺 2 画素（描く画素の数によらない。真ん中の点は画像の中心）
fn points(height: usize) -> Vec<Layer> {
    let h = height as f64;
    let mut l = Layer::gray(1.0);
    for j in 0..POINTS {
        for i in 0..POINTS {
            let at = |k: usize| (k as f64 + 0.5) / POINTS as f64 * h;
            let (x, y) = (at(i), at(j));
            l.rect(x - 1.0, y - 1.0, x + 1.0, y + 1.0);
        }
    }
    vec![l]
}

fn checker() -> Vec<Layer> {
    let mut l = Layer::gray(1.0);
    for j in 0..8 {
        for i in (j % 2..8).step_by(2) {
            let (x, y) = (i as f64, j as f64);
            l.rect(x, y, x + 1.0, y + 1.0);
        }
    }
    vec![l]
}

/// USAF 1951 の細かさの並び: グループが 1 つ進むと 2 倍、要素（1〜6）が 1 つ進むと 2^(1/6) 倍
pub fn usaf_lw_ph(group: usize, element: usize) -> f64 {
    USAF_FIRST * 2f64.powf(group as f64 + (element as f64 - 1.0) / 6.0)
}

/// グループを左から右へ、要素を上から下へ並べる。1 つの要素は、長さが太さの 5 倍の 3 本線の横と縦
fn usaf() -> Vec<Layer> {
    let mut l = Layer::gray(0.0);
    // グループ g の列の幅は、要素 1 の線の太さの 17 倍（番号・横の組・縦の組と間）
    let col = |g: usize| 17.0 / usaf_lw_ph(g, 1);
    let total: f64 = (0..USAF_GROUPS).map(col).sum();
    let mut x = (1.0 - total) / 2.0;
    for g in 0..USAF_GROUPS {
        let w1 = 1.0 / usaf_lw_ph(g, 1);
        let mut y = 0.13;
        l.digits(&g.to_string(), [x + 8.0 * w1, y - 4.0 * w1], 3.0 * w1);
        for e in 1..=6 {
            let w = 1.0 / usaf_lw_ph(g, e);
            l.digits(&e.to_string(), [x, y + 1.0 * w], 3.0 * w);
            for k in 0..3 {
                let a = 2.0 * k as f64 * w;
                let (x0, x1) = (x + 3.5 * w1, x + 3.5 * w1 + 7.0 * w);
                l.rect(x0, y + a, x0 + 5.0 * w, y + a + w);
                l.rect(x1 + a, y, x1 + a + w, y + 5.0 * w);
            }
            y += 7.0 * w;
        }
        x += col(g);
    }
    vec![l]
}

/// 0〜1 を 0.1 ずつの 11 段。上の半分は左から右へ、下の半分は右から左へ明るくなる
fn gray_steps() -> Vec<Layer> {
    (0..=10)
        .map(|k| {
            let mut l = Layer::gray(k as f64 / 10.0);
            let at = |i: usize| i as f64 / 11.0;
            l.rect(at(k), 0.0, at(k + 1), 0.5);
            l.rect(at(10 - k), 0.5, at(11 - k), 1.0);
            l
        })
        .collect()
}
