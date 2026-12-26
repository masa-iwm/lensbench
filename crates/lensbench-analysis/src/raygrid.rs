//! 瞳の格子の光線の追跡と画素への補間（干渉の解析で共通）: 1 本の経路の光線の格子（[`RayGrid`]）、検出面の画素への
//! 三角形の補間（[`rasterize`]）、ファイバの入射偏光（[`InputPol`]）と偏光追跡（[`trace_path`]・[`trace_jones`]）。
//!
//! 単色の干渉縞（lensbench-analysis の interference）と、拡張のプラグイン（干渉の計算など）が使う。
//!
//! - 強度は幾何光学: 瞳の格子のセル 1 つを三角形 2 つに分け、三角形ごとに
//!   ファイバのモードの重み（ファイバ端の方向余弦のガウス）× 方向余弦の面積 / 検出面の面積。
//!   画素は、その中心を含む最初の三角形の値を取る（ねじれた三角形 = 折り返しは除く）。
//! - 場は中心波長の偏光追跡の Jones ベクトル（検出面の局所 x・y、約束は exp(−i k L)、[`lensbench_core::phase`]）、
//!   光路長は追跡した波長ごと。画素の値は三角形の重心座標で補間する。

use lensbench_core::coating::{Coatings, C64};
use lensbench_core::math::V3;
use lensbench_core::mech::{Rim, Rims};
use lensbench_core::par::scoped;
use lensbench_core::surface::{Aperture, Surface};
use lensbench_core::system::{FieldSel, Launch, PolIn, RecSel, System};
use lensbench_core::{invalid, Result};
use rayon::prelude::*;
use std::borrow::Cow;

fn czero() -> C64 {
    C64::new(0.0, 0.0)
}

// ---------------------------------------------------------------------------------------------------------------
// 光線の格子と画素への補間

/// 瞳の G × G の格子（正規化瞳座標 −1〜1 を等間隔、行優先で q = iy·G + ix）。座標と単位円の中の判定の 1 か所
/// （[`trace_jones`] と、それと同じ光線を追い直す側・微分の計算が同じ点を指すように）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PupilGrid {
    g: usize,
}

impl PupilGrid {
    /// 一辺 g 点の格子（g ≥ 2 が前提。端の点が瞳の縁 ±1 に来る。入口の trace_jones などが g < 2 を誤りにしている）
    pub fn new(g: usize) -> Self {
        debug_assert!(
            g >= 2,
            "the pupil grid needs at least 2 points per side (got {g})"
        );
        Self { g }
    }

    /// 一辺の点の数
    #[inline]
    pub fn g(&self) -> usize {
        self.g
    }

    /// 格子点 q の正規化瞳座標 [px, py]
    #[inline]
    pub fn coords(&self, q: usize) -> [f64; 2] {
        let g = self.g;
        [
            -1.0 + 2.0 * (q % g) as f64 / (g - 1) as f64,
            -1.0 + 2.0 * (q / g) as f64 / (g - 1) as f64,
        ]
    }

    /// 格子点 q が単位円の中（縁を含む）か
    #[inline]
    pub fn inside(&self, q: usize) -> bool {
        let [x, y] = self.coords(q);
        x * x + y * y <= 1.0
    }

    /// 単位円の中の格子点（行優先）の (番号, px, py)。[`trace_jones`] が追う光線の並び
    pub fn rays(&self) -> (Vec<usize>, Vec<f64>, Vec<f64>) {
        self.rays_where(|q| self.inside(q))
    }

    /// 格子点 q が単位円のすぐ外で、単位円にかかる区間の双三次の支え（4 × 4 の節）になり得るか（半径 1 + 3 h まで、
    /// h は格子の間隔）
    #[inline]
    pub fn rim(&self, q: usize) -> bool {
        let [x, y] = self.coords(q);
        let h = 2.0 / (self.g - 1) as f64;
        // 中か（[`PupilGrid::inside`]、2 乗の和で決める）の否定にする（hypot と 2 乗の和で r = 1 の点が抜けない）
        !self.inside(q) && x.hypot(y) <= 1.0 + 3.0 * h
    }

    /// 単位円の中と、そのすぐ外（[`PupilGrid::rim`]）の格子点の (番号, px, py)。[`trace_jones_edge`] が追う光線の並び
    pub fn rays_rim(&self) -> (Vec<usize>, Vec<f64>, Vec<f64>) {
        self.rays_where(|q| self.inside(q) || self.rim(q))
    }

    fn rays_where(&self, f: impl Fn(usize) -> bool) -> (Vec<usize>, Vec<f64>, Vec<f64>) {
        let idx: Vec<usize> = (0..self.g * self.g).filter(|&q| f(q)).collect();
        let px = idx.iter().map(|&q| self.coords(q)[0]).collect();
        let py = idx.iter().map(|&q| self.coords(q)[1]).collect();
        (idx, px, py)
    }
}

/// 1 本の経路の光線の格子（瞳の G × G、番号 = iy·G + ix、瞳座標 −1 + 2·i/(G−1)）
#[derive(Debug, Clone, PartialEq)]
pub struct RayGrid {
    pub g: usize,
    /// 検出面に届いた光線（瞳の円の外・ケラレ・開口の外は false）
    pub ok: Vec<bool>,
    /// 検出面の局所座標の位置 [mm]
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    /// ファイバ端での方向余弦（モードの重みに使う）
    pub sx: Vec<f64>,
    pub sy: Vec<f64>,
    /// [波長][光線] の光路長 [mm]（波長 0 = 中心）。どの波長も中心波長の検出面の着地点 (xs, ys) での値（[`trace_jones`] が
    /// 波長ごとの着地点のずれを 1 次で直す）
    pub l: Vec<Vec<f64>>,
    /// 検出面の局所 x・y の場（中心波長、約束は exp(−i k L)）
    pub ex: Vec<C64>,
    pub ey: Vec<C64>,
    /// 無限遠物体で光線が 1 点に集まる面が見つからず、`sx`・`sy` に瞳の座標の 1e-4 倍を入れた（モードの重みが
    /// ほぼ一様になる。[`trace_jones`]）
    pub mode_fallback: bool,
}

impl RayGrid {
    pub fn new(g: usize, nw: usize) -> RayGrid {
        let n = g * g;
        RayGrid {
            g,
            ok: vec![false; n],
            xs: vec![0.0; n],
            ys: vec![0.0; n],
            sx: vec![0.0; n],
            sy: vec![0.0; n],
            l: vec![vec![0.0; n]; nw],
            ex: vec![czero(); n],
            ey: vec![czero(); n],
            mode_fallback: false,
        }
    }

    /// 配列の大きさが G² か確かめる
    pub fn check(&self) -> Result<()> {
        let n = self.g * self.g;
        if self.g < 2
            || self.ok.len() != n
            || [&self.xs, &self.ys, &self.sx, &self.sy]
                .iter()
                .any(|v| v.len() != n)
            || self.l.is_empty()
            || self.l.iter().any(|v| v.len() != n)
            || self.ex.len() != n
            || self.ey.len() != n
        {
            invalid!("the ray grid size doesn't match (G = {})", self.g);
        }
        Ok(())
    }
}

/// 画素の格子（N × N、画素 (i, j) の中心は (x0 + i·dx, y0 + j·dx)、番号 j·N + i）に補間した 1 本の経路
#[derive(Debug, Clone)]
pub struct PixelData {
    pub n: usize,
    pub x0: f64,
    pub y0: f64,
    pub dx: f64,
    pub ok: Vec<bool>,
    /// 強度（モードの重み × 方向余弦の面積 / 検出面の面積）
    pub i: Vec<f64>,
    pub l: Vec<Vec<f64>>,
    pub ex: Vec<C64>,
    pub ey: Vec<C64>,
    /// 折り返した（向きが逆の）三角形の割合
    pub fold_fraction: f64,
}

/// ファイバのモードの重み（方向余弦のガウス、NA で 1/e²）。NA が無限大なら一様（重み 1、単色の干渉縞が使う）
pub fn mode_weight(sx: f64, sy: f64, na: f64) -> f64 {
    if na == f64::INFINITY {
        return 1.0;
    }
    (-2.0 * (sx * sx + sy * sy) / (na * na)).exp() / (std::f64::consts::PI * na * na / 2.0)
}

fn tri_area(x: &[f64], y: &[f64], t: [usize; 3]) -> f64 {
    0.5 * ((x[t[1]] - x[t[0]]) * (y[t[2]] - y[t[0]]) - (x[t[2]] - x[t[0]]) * (y[t[1]] - y[t[0]]))
}

/// 光線の格子を画素の格子へ（瞳のセルごとに三角形 2 つ）。画素はその中心を含む最初の三角形の値を取る
pub fn rasterize(r: &RayGrid, npx: usize, x0: f64, y0: f64, dx: f64, na: f64) -> PixelData {
    rasterize_with(r, None, npx, x0, y0, dx, na).0
}

/// [`rasterize`] に、光線ごとの複素の値をもう 1 つ（`extra`、場の z 成分など）同じ三角形・同じ重みで補間して添える
/// （1 回の走査で。`extra` が無ければ空の列）
pub fn rasterize_with(
    r: &RayGrid,
    extra: Option<&[C64]>,
    npx: usize,
    x0: f64,
    y0: f64,
    dx: f64,
    na: f64,
) -> (PixelData, Vec<C64>) {
    let nw = r.l.len();
    let g = r.g;
    let mut tris = Vec::new();
    for iy in 0..g - 1 {
        for ix in 0..g - 1 {
            let a = iy * g + ix;
            let (b, c) = (a + 1, a + g);
            let d = c + 1;
            if r.ok[a] && r.ok[b] && r.ok[d] {
                tris.push([a, b, d]);
            }
            if r.ok[a] && r.ok[d] && r.ok[c] {
                tris.push([a, d, c]);
            }
        }
    }
    // 多い方の向き。裏返った三角形（折り返し・焦線）は除く
    let pos = tris
        .iter()
        .filter(|t| tri_area(&r.xs, &r.ys, **t) > 0.0)
        .count();
    let sgn = if pos * 2 >= tris.len() { 1.0 } else { -1.0 };
    let mut fold = 0usize;
    // 使う三角形: 頂点、強度、行の範囲
    let mut good: Vec<([usize; 3], f64, usize, usize)> = Vec::with_capacity(tris.len());
    let last = npx as i64 - 1;
    for t in &tris {
        let a_s = tri_area(&r.xs, &r.ys, *t);
        if a_s * sgn <= 0.0 {
            fold += 1;
            continue;
        }
        let a_d = tri_area(&r.sx, &r.sy, *t).abs();
        let w = (mode_weight(r.sx[t[0]], r.sy[t[0]], na)
            + mode_weight(r.sx[t[1]], r.sy[t[1]], na)
            + mode_weight(r.sx[t[2]], r.sy[t[2]], na))
            / 3.0;
        let (ya, yb, yc) = (r.ys[t[0]], r.ys[t[1]], r.ys[t[2]]);
        let j0 = (((ya.min(yb.min(yc)) - y0) / dx).floor() as i64).max(0);
        let j1 = (((ya.max(yb.max(yc)) - y0) / dx).ceil() as i64).min(last);
        if j0 > j1 {
            good.push((*t, w * a_d / a_s.abs(), 1, 0));
            continue;
        }
        good.push((*t, w * a_d / a_s.abs(), j0 as usize, j1 as usize));
    }
    // 行ごとに、その行に掛かる三角形の番号（good の順のまま）。行 × 三角形の総当たりを避ける
    let mut start = vec![0usize; npx + 1];
    for &(_, _, j0, j1) in &good {
        for j in j0..=j1 {
            start[j + 1] += 1;
        }
    }
    for j in 0..npx {
        start[j + 1] += start[j];
    }
    let mut fill = start.clone();
    let mut by_row = vec![0usize; start[npx]];
    for (k, &(_, _, j0, j1)) in good.iter().enumerate() {
        for j in j0..=j1 {
            by_row[fill[j]] = k;
            fill[j] += 1;
        }
    }
    let n2 = npx * npx;
    let mut ok = vec![false; n2];
    let mut ii = vec![0.0; n2];
    let mut ll = vec![0.0; n2 * nw];
    let mut ex = vec![czero(); n2];
    let mut ey = vec![czero(); n2];
    // 無いときも行ごとに分ける都合で同じ大きさを作り、返すときに捨てる
    let mut ez = vec![czero(); n2];
    // 行ごとに並列。行の中では三角形を同じ順に見るので、最初に覆った三角形が勝つ（逐次と同じ結果）
    type Cols<'a> = ((&'a mut [bool], &'a mut [f64]), &'a mut [f64]);
    type Row<'a> = (
        usize,
        ((Cols<'a>, (&'a mut [C64], &'a mut [C64])), &'a mut [C64]),
    );
    let row = |(j, ((((okr, ir), lr), (exr, eyr)), ezr)): Row| {
        let y = y0 + j as f64 * dx;
        for &k in &by_row[start[j]..start[j + 1]] {
            let (t, irr, _, _) = good[k];
            let (xa, ya, xb, yb, xc, yc) = (
                r.xs[t[0]], r.ys[t[0]], r.xs[t[1]], r.ys[t[1]], r.xs[t[2]], r.ys[t[2]],
            );
            let i0 = (((xa.min(xb.min(xc)) - x0) / dx).floor() as i64).max(0);
            let i1 = (((xa.max(xb.max(xc)) - x0) / dx).ceil() as i64).min(last);
            if i0 > i1 {
                continue;
            }
            let den = (yb - yc) * (xa - xc) + (xc - xb) * (ya - yc);
            for i in i0 as usize..=i1 as usize {
                if okr[i] {
                    continue;
                }
                let x = x0 + i as f64 * dx;
                let l1 = ((yb - yc) * (x - xc) + (xc - xb) * (y - yc)) / den;
                let l2 = ((yc - ya) * (x - xc) + (xa - xc) * (y - yc)) / den;
                let l3 = 1.0 - l1 - l2;
                if l1 < -1e-12 || l2 < -1e-12 || l3 < -1e-12 {
                    continue;
                }
                okr[i] = true;
                ir[i] = irr;
                for w in 0..nw {
                    lr[w * npx + i] = l1 * r.l[w][t[0]] + l2 * r.l[w][t[1]] + l3 * r.l[w][t[2]];
                }
                exr[i] = r.ex[t[0]] * l1 + r.ex[t[1]] * l2 + r.ex[t[2]] * l3;
                eyr[i] = r.ey[t[0]] * l1 + r.ey[t[1]] * l2 + r.ey[t[2]] * l3;
                if let Some(z) = extra {
                    ezr[i] = z[t[0]] * l1 + z[t[1]] * l2 + z[t[2]] * l3;
                }
            }
        }
    };
    // 逐次の指定では rayon を使わない（fork した子プロセスでも動く）
    if lensbench_core::par::sequential() {
        ok.chunks_mut(npx)
            .zip(ii.chunks_mut(npx))
            .zip(ll.chunks_mut(npx * nw))
            .zip(ex.chunks_mut(npx).zip(ey.chunks_mut(npx)))
            .zip(ez.chunks_mut(npx))
            .enumerate()
            .for_each(row);
    } else {
        ok.par_chunks_mut(npx)
            .zip(ii.par_chunks_mut(npx))
            .zip(ll.par_chunks_mut(npx * nw))
            .zip(ex.par_chunks_mut(npx).zip(ey.par_chunks_mut(npx)))
            .zip(ez.par_chunks_mut(npx))
            .enumerate()
            .for_each(scoped(row));
    }
    // 行ごとの [波長][画素] を [波長][全画素] に並べ直す
    let mut l = vec![vec![0.0; n2]; nw];
    for j in 0..npx {
        for w in 0..nw {
            l[w][j * npx..(j + 1) * npx]
                .copy_from_slice(&ll[j * npx * nw + w * npx..j * npx * nw + (w + 1) * npx]);
        }
    }
    let p = PixelData {
        n: npx,
        x0,
        y0,
        dx,
        ok,
        i: ii,
        l,
        ex,
        ey,
        fold_fraction: if tris.is_empty() {
            0.0
        } else {
            fold as f64 / tris.len() as f64
        },
    };
    (p, if extra.is_some() { ez } else { Vec::new() })
}

// ---------------------------------------------------------------------------------------------------------------
// 追跡

/// ファイバの入射偏光（物体の座標系の Jones ベクトル、約束は exp(−i k L)）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputPol {
    X,
    Y,
    /// 直線（x から測った角度 [deg]）
    Angle(f64),
    /// 円 +（x → y の向きに回る、S3 > 0）
    CircularPlus,
    CircularMinus,
}

impl InputPol {
    pub fn jones(self) -> [C64; 2] {
        let r = 0.5f64.sqrt();
        match self {
            InputPol::X => [C64::new(1.0, 0.0), czero()],
            InputPol::Y => [czero(), C64::new(1.0, 0.0)],
            InputPol::Angle(d) => [
                C64::new(d.to_radians().cos(), 0.0),
                C64::new(d.to_radians().sin(), 0.0),
            ],
            InputPol::CircularPlus => [C64::new(r, 0.0), C64::new(0.0, -r)],
            InputPol::CircularMinus => [C64::new(r, 0.0), C64::new(0.0, r)],
        }
    }

    pub fn parse(s: &str) -> Result<InputPol> {
        let t = s.trim().to_ascii_lowercase();
        Ok(match t.as_str() {
            "x" | "s" => InputPol::X,
            "y" | "p" => InputPol::Y,
            "+" | "circ+" | "circular+" | "rcp" => InputPol::CircularPlus,
            "-" | "circ-" | "circular-" | "lcp" => InputPol::CircularMinus,
            _ => match t.parse::<f64>() {
                Ok(d) => InputPol::Angle(d),
                Err(_) => invalid!("input polarization {s} (x, y, angle [deg], circ+, circ-)"),
            },
        })
    }
}

/// 位相の項（理想レンズ）がある系か
fn has_phase_terms(sys: &System) -> bool {
    sys.surfaces
        .iter()
        .any(|s| !s.ignore && s.action().is_ideal())
}

/// 1 本の経路（系 `sys` = その構成、波長は追跡する波長 [`traced_wavelengths`] に置き換え、主波長 0）の光線の格子を
/// 瞳 G × G で追う。視野 `field`、入射偏光 `input`、膜 `coat`。
///
/// - 光路長: 生の光路長（物体から最後の面まで）。理想レンズがあれば、瞳の中は位相を含めた光路（主光線の生の
///   光路長 + (光線 − 主光線) の位相込みの光路）
/// - ファイバ端の方向余弦: 有限物体は物体点からの方向。無限遠物体は視野の光線が 1 点に集まる最初の面での方向
///   （その面がなければ一様な瞳）
/// - 場: 中心波長の偏光追跡を検出面の局所 x・y で（exp(−i k L) の約束）
pub fn trace_path(
    sys: &System,
    field: FieldSel,
    g: usize,
    input: InputPol,
    coat: &Coatings,
) -> Result<RayGrid> {
    let t = trace_jones(sys, field, g, coat, None)?;
    let jin = input.jones();
    let mut r = t.rays;
    for q in 0..g * g {
        if r.ok[q] {
            let j = t.jones[q];
            r.ex[q] = j[0][0] * jin[0] + j[0][1] * jin[1];
            r.ey[q] = j[1][0] * jin[0] + j[1][1] * jin[1];
        }
    }
    Ok(r)
}

/// 光線ごとの、光が通る範囲の縁を決めたもの（[`JonesGrid::edge_of`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeOf {
    /// 瞳の単位円
    Pupil,
    /// 面の開口（数で決めた半径の浮動開口を含む）
    Surface(usize),
    /// 機構部品の壁か、部品が保持する素子の範囲
    Part(Rim),
}

/// [`trace_jones`] の結果: 光線の格子（場 `ex`・`ey` は 0 のまま）、光線ごとの Jones 行列（行 = 検出面の局所 x・y、
/// 列 = ファイバ端の入射 x・y、中心波長、exp(−i k L) の約束）と、面 `surf` を指定したときのその面の局所座標の交点
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct JonesGrid {
    pub rays: RayGrid,
    pub jones: Vec<[[C64; 2]; 2]>,
    /// 指定面の交点 [mm]（面を指定しないときは空。有効でない光線は NaN）
    pub xf: Vec<f64>,
    pub yf: Vec<f64>,
    /// [波長][光線] の、光路長を中心波長の着地点へ移した量 [mm]（`rays.l` に足してある。波長 0 は 0）。
    /// 引けば各波長の光線の着地点での値になる（追跡の照合用）
    pub landing: Vec<Vec<f64>>,
    /// 光線ごとの、光が通る範囲の縁までの符号付きの距離 [正規化瞳の半径の単位]（中が正。[`trace_jones_edge`] だけ、
    /// ほかは空）。縁は瞳の単位円と、光線をける開口。値（位置・光路長・方向・Jones）のある光線（けられた光線と単位円の
    /// すぐ外の光線を含む）は有限、ほかは NaN。`rays.ok` は値があって距離が 0 以上の光線
    pub edge: Vec<f64>,
    /// [`JonesGrid::edge`] を決めた縁と、開口の面なら距離のその面の交点 (x, y) についての勾配（瞳の単位 / mm）。
    /// 縁までの距離のパラメータ微分は、勾配 · 交点の動きに、瞳から開口の面への倍率の変化の分を足したもの
    /// （[`edge_distance_tangent`]）。[`trace_jones_edge`] だけ、ほかは空
    /// （開口の面でなければ勾配は 0）
    pub edge_of: Vec<EdgeOf>,
    pub edge_dm: Vec<[f64; 2]>,
}

/// [`trace_path`] と同じ追跡で、入射の x・y の 2 つを追って Jones 行列にする。`surf` を指定すると、その面の
/// 局所座標の交点も記録する（全視野干渉の解析格子を指定面の座標で作るため）。
pub fn trace_jones(
    sys: &System,
    field: FieldSel,
    g: usize,
    coat: &Coatings,
    surf: Option<usize>,
) -> Result<JonesGrid> {
    trace_jones_in(sys, field, g, coat, surf, false)
}

/// [`trace_jones`] に、光が通る範囲の縁までの距離（[`JonesGrid::edge`]）を足したもの。単位円のすぐ外の光線
/// （[`PupilGrid::rim`]）も追い、けられた光線もそのまま追った値を残す（補間の支え）。縁までの距離は、光線をける開口・
/// 機構部品の壁（[`Rims`]）ごとの縁までの距離 [mm]（けられた所の交点）を、瞳の格子の差分で求めた勾配で瞳の単位に直したものと、
/// 単位円までの距離 1 − r の最小。値のある範囲を瞳の格子の区間でなく、この距離の補間で点ごとに決めるため。縁は中心波長で
/// 光線をけたものだけを見る。自動の半径の浮動開口ではけない（半径は光束から決めたもので、ほかの波長の縁の光線を
/// わずかにけるのは半径の決め方による）。数で決めた半径の縁ではける
pub fn trace_jones_edge(
    sys: &System,
    field: FieldSel,
    g: usize,
    coat: &Coatings,
    surf: Option<usize>,
) -> Result<JonesGrid> {
    let auto = |d: &Surface| d.semi_auto && matches!(d.ap, Aperture::Floating { .. });
    if !sys.floating_clip || !sys.surfaces.iter().any(auto) {
        return trace_jones_in(sys, field, g, coat, surf, true);
    }
    let mut s = sys.clone();
    s.edit(|p| {
        for d in p.surfaces.iter_mut().filter(|d| auto(d)) {
            d.ap = Aperture::None;
        }
        Ok(())
    })?;
    trace_jones_in(&s, field, g, coat, surf, true)
}

/// 瞳の格子 g × g の値 `m`（値のない点は NaN）を、差分の勾配の大きさで割った値（縁までの距離の 1 次の近似、
/// [瞳の半径の単位]）と、その勾配の大きさ。勾配を求められない点（隣に値がない）は、符号だけを残して半間隔
/// （勾配は NaN）。勾配が 0 の中の点は無限大（この開口では距離を決めない）
fn distance_by_gradient(g: usize, m: &[f64]) -> Vec<(f64, f64)> {
    let h = 2.0 / (g - 1) as f64;
    let at = |q: usize| Some(m[q]).filter(|v| v.is_finite());
    (0..g * g)
        .map(|q| {
            let c = m[q];
            if !c.is_finite() {
                return (c, f64::NAN);
            }
            let [gx, gy] = grid_gradient(g, q, &at);
            let n = gx.unwrap_or(0.0).hypot(gy.unwrap_or(0.0));
            if gx.is_none() && gy.is_none() {
                (0.5 * h * c.signum(), f64::NAN)
            } else if !(n > 0.0) {
                // 隣はあるが差分の勾配が 0（対称な光束の中心が矩形の開口の縁と平行な尾根に乗るなど）: 中の光線なら
                // この開口は 1 次では縁に近づかない（勾配が小さいほど遠い極限）ので距離を決めない。丸めで勾配が 0 か
                // ごく小さいかが変わっても（大域座標の基準面を変えたときなど）同じ答えにする
                (
                    if c > 0.0 {
                        f64::INFINITY
                    } else {
                        0.5 * h * c.signum()
                    },
                    f64::NAN,
                )
            } else {
                (c / n, n)
            }
        })
        .collect()
}

/// 瞳の格子 g × g の点 q での値 `at`（値のない点は None）の差分の勾配 (x, y) [瞳の半径あたり]: 両隣に値があれば
/// 中心差分、片方だけなら片側差分、どちらも無ければ None。[`distance_by_gradient`] と、その変化
/// （[`edge_distance_tangent`]）が同じ差分を使うための共通の形
pub fn grid_gradient(g: usize, q: usize, at: &dyn Fn(usize) -> Option<f64>) -> [Option<f64>; 2] {
    let h = 2.0 / (g - 1) as f64;
    let Some(c) = at(q) else {
        return [None, None];
    };
    let (i, j) = (q % g, q / g);
    let diff = |lo: Option<f64>, hi: Option<f64>| match (lo, hi) {
        (Some(a), Some(b)) => Some((b - a) / (2.0 * h)),
        (None, Some(b)) => Some((b - c) / h),
        (Some(a), None) => Some((c - a) / h),
        (None, None) => None,
    };
    [
        diff(
            (i > 0).then(|| at(q - 1)).flatten(),
            (i + 1 < g).then(|| at(q + 1)).flatten(),
        ),
        diff(
            (j > 0).then(|| at(q - g)).flatten(),
            (j + 1 < g).then(|| at(q + g)).flatten(),
        ),
    ]
}

/// 開口の縁までの距離 d = m / n（[`distance_by_gradient`]、n = |∇m| は格子の差分の勾配の大きさ）の、開口までの
/// 余裕 m の変化 `dm`（m と同じ点に値がある）による 1 次の変化 dd = dm / n − d (∇m · ∇dm) / n²。
/// 第 2 項は瞳から開口の面への倍率（勾配の大きさ）の変化で、縁から離れた点（d が大きい点）ほど効く。
/// 距離を勾配で決めない点（隣が無い・勾配が 0）は 0
pub fn edge_distance_tangent(
    g: usize,
    q: usize,
    m: &dyn Fn(usize) -> Option<f64>,
    dm: &dyn Fn(usize) -> Option<f64>,
) -> f64 {
    let (Some(c), Some(dc)) = (m(q), dm(q)) else {
        return 0.0;
    };
    let [gx, gy] = grid_gradient(g, q, m);
    let n = gx.unwrap_or(0.0).hypot(gy.unwrap_or(0.0));
    if !(n > 0.0 && n.is_finite()) {
        return 0.0;
    }
    let [ex, ey] = grid_gradient(g, q, dm);
    let dn = (gx.unwrap_or(0.0) * ex.unwrap_or(0.0) + gy.unwrap_or(0.0) * ey.unwrap_or(0.0)) / n;
    let v = dc / n - c / n * dn / n;
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

fn trace_jones_in(
    sys: &System,
    field: FieldSel,
    g: usize,
    coat: &Coatings,
    surf: Option<usize>,
    with_edge: bool,
) -> Result<JonesGrid> {
    if let Some(s) = surf {
        if s == 0 || s > sys.image() {
            invalid!("surface {s} is out of range (1 to {})", sys.image());
        }
    }
    if g < 2 {
        invalid!("the pupil grid must be 2 or more");
    }
    if sys.primary != 0 {
        invalid!("the primary wavelength must be the center wavelength (wavelength 1)");
    }
    let nw = sys.wavelengths.len();
    let mut r = RayGrid::new(g, nw);
    let pg = PupilGrid::new(g);
    let (idx, pxs, pys) = if with_edge { pg.rays_rim() } else { pg.rays() };
    // 縁を求めるときは、けられた光線も値を残す（追跡はけられても続く）
    let pass = |t: &lensbench_core::system::Trace, m: usize| {
        if with_edge {
            t.rays[m].status.is_ok()
        } else {
            t.ok(m)
        }
    };
    let mut good = vec![false; g * g];
    for &q in &idx {
        good[q] = true;
    }
    let phase = has_phase_terms(sys);
    // 中心波長の検出面の着地点の z（曲がった検出面でも 3 次元で直すため）
    let mut zs0 = vec![0.0; g * g];
    let mut landing = vec![vec![0.0; g * g]; nw];
    let mut t0 = None;
    // 中心波長は偏光追跡 1 回で光線と場を得る（同じ光線を通常の追跡でもう一度追わない）。指定面の交点も一緒に
    // 記録する。物体・ケラレ係数は try_trace と同じ
    let (hx, hy) = sys.field_sel_norm(field, 0)?;
    let launch = Launch::Pupil {
        spec: sys.object_spec(hx, hy)?,
        signed: false,
        px: &pxs,
        py: &pys,
        vig: Some(sys.vig_factors(hx, hy)?),
        hxy: Some((hx, hy)),
    };
    let surfs = surf.map(|s| [s]);
    let rec = surfs.as_ref().map_or(RecSel::Off, |s| RecSel::Surfs(s));
    let pols = [[C64::new(1.0, 0.0), czero()], [czero(), C64::new(1.0, 0.0)]];
    let pt = sys.trace_pol_launch(&launch, 0, PolIn::new(&pols, coat).no_phase(), rec)?;
    let (mut center, pol_e) = (Some(pt.trace), pt.e);
    // 縁を求めるときは、けられた光線も値を使い、機構部品でけられたかを見るのは中心波長だけ
    let free = if with_edge {
        sys.without_mech_clip()?
    } else {
        Cow::Borrowed(sys)
    };
    for w in 0..nw {
        let t = match center.take() {
            Some(mut t) => {
                t.hx_hy = (hx, hy);
                t
            }
            None => free.try_trace(field, &pxs, &pys, Some(w), None, false)?,
        };
        let chief = if phase {
            let c = sys.try_trace(field, &[0.0], &[0.0], Some(w), None, false)?;
            if !c.traced(0) {
                invalid!("the chief ray doesn't reach the sensor");
            }
            Some((c.opl_os[0], c.opl_os[0] + c.rays[0].lens_opd))
        } else {
            None
        };
        // 像空間の屈折率（向きの符号は使わない）
        let nimg = sys.image_index(w).abs();
        for (m, &q) in idx.iter().enumerate() {
            if !pass(&t, m) {
                good[q] = false;
                continue;
            }
            let lraw = t.opl_os[m];
            let mut l = match chief {
                Some((craw, cpath)) => craw + (lraw + t.rays[m].lens_opd - cpath),
                None => lraw,
            };
            if w == 0 {
                r.xs[q] = t.rays[m].xyz[0];
                r.ys[q] = t.rays[m].xyz[1];
                zs0[q] = t.rays[m].xyz[2];
            } else if good[q] {
                // 波長 w の光線は中心波長の着地点 x0 とは別の点 x_w に着く（倍率の色収差）。格子の値は中心波長の
                // 着地点の値なので、波面を 1 次で x0 へ移す: L_w(x0) = L_w(x_w) + n s_w·(x0 − x_w)（アイコナール）
                let (p, d) = (t.rays[m].xyz, t.rays[m].lmn);
                let dl = nimg
                    * (d[0] * (r.xs[q] - p[0]) + d[1] * (r.ys[q] - p[1]) + d[2] * (zs0[q] - p[2]));
                landing[w][q] = dl;
                l += dl;
            }
            r.l[w][q] = l;
        }
        if w == 0 {
            t0 = Some(t);
        }
    }
    let t0 = t0.expect("first sample set above");
    // ファイバ端の方向余弦
    if !sys.infinite() {
        let of = sys.object_frame();
        for (m, &q) in idx.iter().enumerate() {
            // 物体の座標系へ（回転の列が軸）
            let d = lensbench_core::math::mtv(&of.r, t0.k0[m]);
            r.sx[q] = d[0];
            r.sy[q] = d[1];
        }
    } else {
        let probe = [(0.0, 0.0), (0.7, 0.0), (-0.7, 0.0), (0.0, 0.7), (0.0, -0.7)];
        let ppx: Vec<f64> = probe.iter().map(|p| p.0).collect();
        let ppy: Vec<f64> = probe.iter().map(|p| p.1).collect();
        let ima = sys.image();
        let tp = sys.try_trace(field, &ppx, &ppy, Some(0), None, RecSel::All)?;
        let mut fs = None;
        for k in 1..ima {
            let Some(rec) = tp.rec_at(k) else { continue };
            let pts: Vec<V3> = rec.xyz.clone();
            if pts.iter().any(|p| !p[0].is_finite()) {
                continue;
            }
            if pts
                .iter()
                .all(|p| (p[0] - pts[0][0]).abs() < 1e-6 && (p[1] - pts[0][1]).abs() < 1e-6)
            {
                fs = Some(k);
                break;
            }
        }
        match fs {
            None => {
                r.mode_fallback = true;
                for (m, &q) in idx.iter().enumerate() {
                    r.sx[q] = 1e-4 * pxs[m];
                    r.sy[q] = 1e-4 * pys[m];
                }
            }
            Some(fsurf) => {
                let ta =
                    sys.try_trace(field, &pxs, &pys, Some(0), None, RecSel::Surfs(&[fsurf]))?;
                let rec = ta.rec_at(fsurf).expect("record");
                for (m, &q) in idx.iter().enumerate() {
                    let d = rec.lmn[m];
                    if !d[0].is_finite() {
                        good[q] = false;
                        continue;
                    }
                    r.sx[q] = d[0];
                    r.sy[q] = d[1];
                }
            }
        }
    }
    // 偏光: 検出面の局所 x・y の場。伝搬の位相を除いた振幅（OpticStudio の E = J exp(−i k L_raw)、約束は
    // [`lensbench_core::phase`] の exp(−i k L)）
    let mut jones = vec![[[czero(); 2]; 2]; g * g];
    for (m, &q) in idx.iter().enumerate() {
        if !pass(&t0, m) || !good[q] {
            good[q] = false;
            continue;
        }
        for (b, pol) in pol_e[m].iter().enumerate().take(2) {
            jones[q][0][b] = pol[0];
            jones[q][1][b] = pol[1];
        }
    }
    let (mut xf, mut yf) = (Vec::new(), Vec::new());
    if let Some(s) = surf {
        xf = vec![f64::NAN; g * g];
        yf = vec![f64::NAN; g * g];
        let tr = &t0;
        if let Some(rec) = tr.rec_at(s) {
            for (m, &q) in idx.iter().enumerate() {
                if good[q] && pass(tr, m) && rec.xyz[m][0].is_finite() {
                    xf[q] = rec.xyz[m][0];
                    yf[q] = rec.xyz[m][1];
                }
            }
        }
    }
    let (mut edge_of, mut edge_dm) = (Vec::new(), Vec::new());
    let edge = if with_edge {
        // 中心波長で光線をけた面（けられた最初の面）の開口ごとの縁までの距離
        let mut vs: Vec<usize> = t0.rays.iter().map(|r| r.vig).filter(|&v| v > 0).collect();
        vs.sort_unstable();
        vs.dedup();
        edge_of = vec![EdgeOf::Pupil; g * g];
        edge_dm = vec![[0.0; 2]; g * g];
        let mut edge: Vec<f64> = (0..g * g)
            .map(|q| {
                if good[q] {
                    let [x, y] = pg.coords(q);
                    // 2 乗の和の平方根（中か [`PupilGrid::inside`] と同じ境: 中の光線は 0 以上）
                    1.0 - (x * x + y * y).sqrt()
                } else {
                    f64::NAN
                }
            })
            .collect();
        if !vs.is_empty() {
            let last = vs.last().copied();
            let ta = free.try_trace(field, &pxs, &pys, Some(0), last, RecSel::Surfs(&vs))?;
            for &k in &vs {
                let ap = sys.surfaces[k].ap;
                let rec = ta.rec_at(k).expect("record");
                let mut m = vec![f64::NAN; g * g];
                let mut at = vec![[f64::NAN; 2]; g * g];
                for (i, &q) in idx.iter().enumerate() {
                    let p = rec.xyz[i];
                    if good[q] && p[0].is_finite() {
                        m[q] = lensbench_core::trace::aperture_margin(ap, p[0], p[1]);
                        at[q] = [p[0], p[1]];
                    }
                }
                for (q, (d, n)) in distance_by_gradient(g, &m).into_iter().enumerate() {
                    if !edge[q].is_finite() {
                        continue;
                    }
                    let d = if d.is_nan() { f64::NEG_INFINITY } else { d };
                    if d < edge[q] {
                        edge[q] = d;
                        edge_of[q] = EdgeOf::Surface(k);
                        // 距離の、開口の面の交点での勾配（中心差分）/ 瞳での勾配の大きさ
                        let [x, y] = at[q];
                        let dl = 1e-6 * x.abs().max(y.abs()).max(1.0);
                        let mg = |a: f64, b: f64| lensbench_core::trace::aperture_margin(ap, a, b);
                        edge_dm[q] = if n.is_finite() {
                            [
                                (mg(x + dl, y) - mg(x - dl, y)) / (2.0 * dl * n),
                                (mg(x, y + dl) - mg(x, y - dl)) / (2.0 * dl * n),
                            ]
                        } else {
                            [0.0; 2]
                        };
                    }
                }
            }
        }
        // 機構部品の壁（光線を最初にけったものごと）
        if let Some(rims) = Rims::new(sys).filter(|_| t0.rays.iter().any(|r| r.vig > 0)) {
            // 部品が切った縁は、けられた光線だけを追って探す（部品が切らない系では全部を追わない）
            let hit: Vec<usize> = (0..pxs.len()).filter(|&i| t0.rays[i].vig > 0).collect();
            let (hx, hy): (Vec<f64>, Vec<f64>) = hit.iter().map(|&i| (pxs[i], pys[i])).unzip();
            let vig: Vec<usize> = hit.iter().map(|&i| t0.rays[i].vig).collect();
            // 区間の両端だけを記録し、最後の区間の終わりまで追う
            let trace = |px: &[f64], py: &[f64], to: &[usize]| {
                let rec = Rims::record(sys, to.iter().copied());
                let last = rec.last().copied();
                free.try_trace(field, px, py, Some(0), last, RecSel::Surfs(&rec))
            };
            let cut = rims.cutting(&vig, &trace(&hx, &hy, &vs)?);
            if !cut.is_empty() {
                let to: Vec<usize> = cut.iter().map(|r| r.to).collect();
                let ta = trace(&pxs, &pys, &to)?;
                for rim in cut {
                    let mut m = vec![f64::NAN; g * g];
                    for (&q, v) in idx.iter().zip(rims.margins(&ta, &rim)) {
                        if good[q] {
                            m[q] = v;
                        }
                    }
                    for (q, (d, _)) in distance_by_gradient(g, &m).into_iter().enumerate() {
                        // 壁の所を通らない光線（NaN）は、この壁では限らない
                        if edge[q].is_finite() && d < edge[q] {
                            edge[q] = d;
                            edge_of[q] = EdgeOf::Part(rim);
                            edge_dm[q] = [0.0; 2];
                        }
                    }
                }
            }
        }
        // 単位円の外の光線は距離が 0 に丸まっても（r = 1 の格子点）使う光線にしない
        for (q, (o, e)) in good.iter_mut().zip(&edge).enumerate() {
            *o = *o && *e >= 0.0 && pg.inside(q);
        }
        edge
    } else {
        Vec::new()
    };
    r.ok = good;
    Ok(JonesGrid {
        rays: r,
        jones,
        xf,
        yf,
        landing,
        edge,
        edge_of,
        edge_dm,
    })
}
