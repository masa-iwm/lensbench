//! POP の場の位相の地図（2 次元でつなげたもの）と、その Zernike の当てはめ。
//!
//! 位相は [`Beam::u`]（パイロットの傾きと放物面を除いた場）の偏角に、パイロットと同じ曲率の球面波との差を
//! 戻したもの（パイロットの球面波からの位相。光線の波面が基準の球面から測るのと同じ）。照度が最大の 1e-3 倍以上の標本だけを、
//! 照度の高い順に（つながりの良い順に）隣からつなぐ（品質で導く位相のつなぎ）。隣との位相の差（2π の
//! 折り返しを除いたもの）が π/2 を超える標本（回折の縞の 0 の点の近く・標本化の足りない所）と、信頼できる
//! 標本のうち照度が最大のものとつながらない島は「信頼できない」として、地図には残すが Zernike の当てはめから外す。
//!
//! Zernike は波の単位の波面 W = φ/(2π)（wavefront・zernike の OPD と同じ向き。位相の約束 exp(−ikL) なので
//! 光路が短い（進んでいる）所が正）を、照度で重み付けした最小二乗で Standard の項に当てはめる。

use crate::analysis::{fit_zernike_points, zern_nm, ZernBasis, ZernKind};
use crate::pop::Beam;
use lensbench_core::error::Result;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f64::consts::PI;

/// 地図に入れる照度の下限（最大に対する比）
pub const PHASE_THRESHOLD: f64 = 1e-3;
/// 隣との位相の差がこれを超える標本は信頼できない [rad]
pub const STEP_LIMIT: f64 = 0.5 * PI;

/// 2 次元でつなげた位相の地図（行優先: [j·nx + i]、j は +y の向き）
#[derive(Debug, Clone)]
pub struct PhaseMap {
    pub nx: usize,
    pub ny: usize,
    /// パイロットの傾きと球面を除いた位相 [rad]（照度が最大の 1e-3 倍未満は None）
    pub phase: Vec<Option<f64>>,
    /// 当てはめに使ってよい標本
    pub reliable: Vec<bool>,
}

impl PhaseMap {
    /// 地図にあるが信頼できない標本の数
    pub fn unreliable(&self) -> usize {
        self.phase
            .iter()
            .zip(&self.reliable)
            .filter(|(p, r)| p.is_some() && !**r)
            .count()
    }
}

/// 2π の折り返しを除いた差（−π..π）
fn wrap(d: f64) -> f64 {
    d - 2.0 * PI * (d / (2.0 * PI)).round()
}

/// 曲率 κ（[`crate::pop::Pilot::curv`] と同じ向き: 負が集光）の球面波の、中心を通る軸から r² の所の平面の上での
/// 光路 sgn(κ)·(√(R² + r²) − R)（R = 1/|κ|。r² の項は κr²/2）
fn sphere_opl(kap: f64, r2: f64) -> f64 {
    if kap == 0.0 {
        return 0.0;
    }
    let rr = 1.0 / kap.abs();
    // 打ち消しの誤差を避けて √(R² + r²) − R は r²/(√(R² + r²) + R) で
    kap.signum() * r2 / ((rr * rr + r2).sqrt() + rr)
}

/// 標本 q のパイロットの中心からの r²
fn r2_of(b: &Beam, q: usize) -> f64 {
    let (x, y) = (b.x(q % b.nx) - b.x0, b.y(q / b.nx) - b.y0);
    x * x + y * y
}

/// 標本 q（[j·nx + i]）の、パイロットの傾きと球面波を除いた位相 [rad]（−π..π）。[`Beam::u`] はパイロットの
/// 放物面 κr²/2 を除いたものなので、同じ曲率の球面波の平面の上での光路（[`sphere_opl`]）との差
/// （−r⁴/(8R³) + r⁶/(16R⁵) − …、R = 1/|κ|）の分を戻す
pub fn sphere_arg(b: &Beam, q: usize) -> f64 {
    let kap = b.pilot.curv;
    let r2 = r2_of(b, q);
    wrap(b.u[q].arg() + b.k() * (sphere_opl(kap, r2) - 0.5 * kap * r2))
}

/// 位相の地図を作る
pub fn phase_map(b: &Beam) -> PhaseMap {
    let (nx, ny) = (b.nx, b.ny);
    let ir = b.irradiance();
    let th = PHASE_THRESHOLD * ir.iter().copied().fold(0.0, f64::max);
    let inside: Vec<bool> = ir.iter().map(|&v| v > 0.0 && v >= th).collect();
    let arg: Vec<f64> = (0..nx * ny).map(|q| sphere_arg(b, q)).collect();
    let neighbours = |k: usize| {
        let (i, j) = (k % nx, k / nx);
        [
            (i > 0).then(|| k - 1),
            (i + 1 < nx).then(|| k + 1),
            (j > 0).then(|| k - nx),
            (j + 1 < ny).then(|| k + nx),
        ]
        .into_iter()
        .flatten()
    };
    // 隣との差が大きい標本
    let mut reliable: Vec<bool> = (0..nx * ny)
        .map(|k| {
            inside[k]
                && neighbours(k)
                    .filter(|&q| inside[q])
                    .all(|q| wrap(arg[q] - arg[k]).abs() <= STEP_LIMIT)
        })
        .collect();
    // 照度の高い順（信頼できる標本が先）につなぐ。同じなら番号の小さい順で、結果は一通りに決まる
    let qual: Vec<(bool, u64)> = (0..nx * ny)
        .map(|k| (reliable[k], ir[k].to_bits()))
        .collect();
    let key = |k: usize| (qual[k].0, qual[k].1, Reverse(k));
    let mut phase: Vec<Option<f64>> = vec![None; nx * ny];
    let mut order: Vec<usize> = (0..nx * ny).filter(|&k| inside[k]).collect();
    order.sort_by_key(|&k| Reverse(key(k)));
    let mut first = true;
    for &seed in &order {
        if phase[seed].is_some() {
            continue;
        }
        // 最初の島（信頼できる標本のうち照度が最大のものを含む）以外は位相の基準が無いので信頼できない
        phase[seed] = Some(arg[seed]);
        let mut island = vec![seed];
        let mut heap = BinaryHeap::new();
        for q in neighbours(seed).filter(|&q| inside[q]) {
            heap.push((key(q), seed));
        }
        while let Some(((_, _, Reverse(k)), from)) = heap.pop() {
            if phase[k].is_some() {
                continue;
            }
            let p = phase[from].unwrap_or(arg[from]);
            phase[k] = Some(p + wrap(arg[k] - p));
            island.push(k);
            for q in neighbours(k).filter(|&q| inside[q] && phase[q].is_none()) {
                heap.push((key(q), k));
            }
        }
        if !first {
            for k in island {
                reliable[k] = false;
            }
        }
        first = false;
    }
    PhaseMap {
        nx,
        ny,
        phase,
        reliable,
    }
}

/// POP の場の Zernike の当てはめの結果
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct BeamZernike {
    /// 当てはめの円の中心 [mm]（格子の座標）
    pub center: (f64, f64),
    /// 当てはめの円の半径 [mm]（正規化の半径）
    pub radius: f64,
    /// 基準の球面波の中心までの距離 [mm]（伝搬の向きに正。平面波なら無限大）
    pub sphere: f64,
    /// Standard の係数 Z1.. [波]
    pub coef: Vec<f64>,
    /// 照度で重み付けした波面の RMS（ピストンを除く）[波]
    pub rms: f64,
    /// 当てはめの残りの RMS（照度で重み付け）[波]
    pub rms_residual: f64,
    /// 当てはめに使った標本の数
    pub points: usize,
    /// 円の中で地図にあるが信頼できないので外した標本の数
    pub excluded: usize,
    /// 外した標本の照度の割合（円の中の地図にある標本の照度の和に対して）
    pub excluded_power: f64,
}

/// 位相の地図を Standard の Zernike（terms 項）に当てはめる。circle は (x, y, 半径) [mm]（格子の座標）。
/// 省けば中心は照度の重心、半径は地図にある標本のうち重心から最も遠いものまで。sphere は基準の球面波の中心までの
/// 距離 [mm]（伝搬の向きに正: 平面の先の点に集まる波。中心はパイロットの軸の上）。省けばパイロットの球面波。
/// 光線の波面（像点を中心とする参照球）と比べるときは、終わりの平面から像点までの距離を与える
pub fn beam_zernike(
    b: &Beam,
    m: &PhaseMap,
    circle: Option<(f64, f64, f64)>,
    terms: usize,
    sphere: Option<f64>,
) -> Result<BeamZernike> {
    let kp = b.pilot.curv;
    let kref = match sphere {
        None => kp,
        Some(d) if d.is_finite() && d != 0.0 => -1.0 / d,
        Some(d) => lensbench_core::invalid!(
            "reference sphere distance must be finite and nonzero, got {d}"
        ),
    };
    let (nx, ny) = (m.nx, m.ny);
    let (cx, cy, r) = match circle {
        Some(c) => c,
        None => {
            let (cx, cy) = b.centroid();
            let mut r2: f64 = 0.0;
            for j in 0..ny {
                for i in 0..nx {
                    if m.phase[j * nx + i].is_some() {
                        let (x, y) = (b.x(i) - cx, b.y(j) - cy);
                        r2 = r2.max(x * x + y * y);
                    }
                }
            }
            // 標本の中心から画素の半分だけ外まで
            (cx, cy, r2.sqrt() + 0.5 * b.dx.hypot(b.dy))
        }
    };
    if !(r > 0.0 && r.is_finite() && cx.is_finite() && cy.is_finite()) {
        lensbench_core::invalid!("Zernike circle: radius must be positive, got {r}");
    }
    let (mut px, mut py, mut v, mut sw) = (vec![], vec![], vec![], vec![]);
    let (mut excluded, mut p_in, mut p_out) = (0usize, 0.0, 0.0);
    for j in 0..ny {
        for i in 0..nx {
            let k = j * nx + i;
            let Some(ph) = m.phase[k] else { continue };
            let (x, y) = ((b.x(i) - cx) / r, (b.y(j) - cy) / r);
            if x * x + y * y > 1.0 {
                continue;
            }
            let w = b.u[k].norm_sqr();
            p_in += w;
            if !m.reliable[k] {
                excluded += 1;
                p_out += w;
                continue;
            }
            px.push(x);
            py.push(y);
            let r2 = r2_of(b, k);
            let dref = b.k() * (sphere_opl(kref, r2) - sphere_opl(kp, r2));
            v.push((ph + dref) / (2.0 * PI));
            sw.push(w.sqrt());
        }
    }
    if v.len() < terms.max(1) * 2 {
        lensbench_core::invalid!(
            "Zernike fit: only {} usable samples in the circle (center {cx}, {cy}, radius {r} mm) for {terms} terms; increase n or enlarge the circle",
            v.len()
        );
    }
    let basis = ZernBasis::new(ZernKind::Standard, &zern_nm(ZernKind::Standard, terms));
    let coef = fit_zernike_points(&basis, &px, &py, &v, Some(&sw));
    // 重み付きの平均と RMS、残り
    let sumw: f64 = sw.iter().map(|s| s * s).sum();
    let mean = v.iter().zip(&sw).map(|(a, s)| a * s * s).sum::<f64>() / sumw;
    let mut row = vec![0.0; coef.len()];
    let (mut s_all, mut s_res) = (0.0, 0.0);
    for k in 0..v.len() {
        basis.eval(px[k], py[k], &mut row, 1);
        let fit: f64 = row.iter().zip(&coef).map(|(a, c)| a * c).sum();
        let w = sw[k] * sw[k];
        s_all += w * (v[k] - mean).powi(2);
        s_res += w * (v[k] - fit).powi(2);
    }
    Ok(BeamZernike {
        center: (cx, cy),
        radius: r,
        sphere: if kref == 0.0 {
            f64::INFINITY
        } else {
            -1.0 / kref
        },
        coef,
        rms: (s_all / sumw).sqrt(),
        rms_residual: (s_res / sumw).sqrt(),
        points: v.len(),
        excluded,
        excluded_power: if p_in > 0.0 { p_out / p_in } else { 0.0 },
    })
}
