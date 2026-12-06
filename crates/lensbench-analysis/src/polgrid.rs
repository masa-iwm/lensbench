//! 偏光追跡を粗い瞳格子で行い、全光線へ補間して Jones 行列を配る。
//!
//! 伝搬の位相 exp(−ik·OPL) を除いた Jones 行列（[`lensbench_core::system::System::trace_pol_launch`] の phase = false）は
//! 瞳の上で滑らかなので、正規化瞳座標の [−1, 1]² の正規の格子（nx × ny 点）で偏光追跡し、その値を 2 次元の
//! 3 次スプライン（not-a-knot の 1 次元スプラインのテンソル積）で補間する。全光線の偏光追跡より速い
//! （偏光追跡は普通の追跡の約 10 倍かかる）。
//!
//! 格子点の扱い:
//! - 追跡が止まった・けられた格子点（瞳の縁の外側など）は、格子の上で最も近い有効な点の値で埋める。
//! - 瞳の内側（px² + py² ≤ 1）で欠けた格子点は「欠け」として返す（[`PolGrid::missing`]）。欠けた点から
//!   [`BAD_MARGIN`] 点の範囲のセルにある光線は NaN にする（黙って埋めない）。
//!
//! 値は格子点ごとに 8 つの複素数: Jones 行列 [xx, xy, yx, yy]（行 = 出射の x・y、列 = 入射の x・y）と
//! z 成分 [z_x, z_y]（列 = 入射の x・y）、物体空間の光線の向きの単位ベクトルの、物体の座標系での x・y 成分 [kx, ky]
//! （実部だけ）。
//! 追跡の入射は物体の座標系の x・y の単位ベクトルを光線に垂直な面へ射影したもの（規格化しない）。入射の偏光 (Jx, Jy) は
//! OpticStudio の系の偏光と同じく、光線に垂直な面の正規直交の基底 e_x' = x の射影を規格化したもの、e_y' = k × e_x' で
//! E = Jx·e_x' + Jy·e_y' とし、追跡の線形性で 2 つの列の重ね合わせに直す（[`basis_coeffs`]）。
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::grid::Grid2;
use lensbench_core::interp::Spline;
use lensbench_core::pupil::{PupilGrid, Rim};
use lensbench_core::system::{Launch, PolIn, RecSel, System};
use lensbench_core::{invalid, Result};

/// 格子点ごとの値の数（Jones 4 + z 成分 2 + 物体空間の向き 2）
#[doc(hidden)]
pub const NV: usize = 8;

/// 大域座標の向き d（物体空間の光線）を、物体の座標系（面 1 の変換の前、入射の偏光 (Ex, Ey) を測る座標系）の単位ベクトルに
/// したときの x・y 成分
pub fn obj_dir(sys: &System, d: [f64; 3]) -> [f64; 2] {
    let r = sys.frames().obj.r;
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    [0, 1].map(|c| (r[0][c] * d[0] + r[1][c] * d[1] + r[2][c] * d[2]) / n)
}

/// 入射の偏光 j = (Jx, Jy) の場 E = Jx·e_x' + Jy·e_y'（e_x' = x の射影を規格化、e_y' = k × e_x'。OpticStudio の
/// 系の偏光の基底、2026 R1.01 で実測）を、追跡の入射の x・y の射影 p_x = x − kx·k・p_y = y − ky·k の重ね合わせ
/// a·p_x + b·p_y で表した (a, b)。(kx, ky) は物体の座標系の光線の単位ベクトルの x・y 成分（[`obj_dir`]、kz > 0）。
/// |E|² = |Jx|² + |Jy|² なので、透過率は出射の |a·E_x + b·E_y|² を |j|² で割る
pub fn basis_coeffs(j: [C64; 2], kx: f64, ky: f64) -> [C64; 2] {
    let s = (1.0 - kx * kx).sqrt();
    let kz = (1.0 - kx * kx - ky * ky).max(0.0).sqrt();
    // e_y' = k × x / s = (kx·ky / (s·kz))·p_x + (s / kz)·p_y（グラム行列の行列式は kz²）
    [j[0] / s + j[1] * (kx * ky / (s * kz)), j[1] * (s / kz)]
}

/// 欠けた格子点から何点の範囲のセルの光線を補間しないか（スプラインは大域なので、埋めた値の影響は
/// 1 点離れるごとに約 0.27 倍に減る。2 点で 4×4 の近傍の外側にもう 1 点の余裕）
pub(crate) const BAD_MARGIN: usize = 2;

/// 補間に使う 1 軸の格子の点数の下限（not-a-knot のスプラインに 4 点要る）
pub const MIN_POINTS: usize = 4;

/// 粗い瞳格子での偏光追跡の結果と、補間の係数
#[derive(Debug, Clone)]
pub struct PolGrid {
    /// 格子点の値（座標は正規化瞳座標 px・py の [`axis`]、行 = py。欠けた点は最も近い有効な点の値）
    pub f: Grid2<[C64; NV]>,
    /// ∂f/∂px・∂f/∂py・∂²f/∂px∂py（スプラインの節点での微分）
    pub fx: Vec<[C64; NV]>,
    pub fy: Vec<[C64; NV]>,
    pub fxy: Vec<[C64; NV]>,
    /// 瞳の内側で欠けた格子点（j * nx + i）
    pub missing: Vec<usize>,
    /// 補間に使えない格子点（欠けた点。missing と同じ集合を引きやすい形で）
    pub bad: Vec<bool>,
}

/// 1 軸の格子の座標（[−1, 1] を n − 1 等分、[`PupilGrid::Linear`] の座標）
pub fn axis(n: usize) -> Vec<f64> {
    PupilGrid::Linear {
        n,
        rim: Rim::Padded,
    }
    .axis()
    .unwrap_or_default()
}

impl PolGrid {
    /// 光線の始め方 l（[`Launch::Pupil`]。px・py は無視して格子に置き換える）の物体・ケラレ係数で、
    /// 波長 w の偏光追跡を nx × ny の格子で行う（伝搬の位相なし）
    pub fn trace(
        sys: &System,
        l: &Launch,
        w: usize,
        coat: &Coatings,
        nx: usize,
        ny: usize,
    ) -> Result<PolGrid> {
        if nx < MIN_POINTS || ny < MIN_POINTS {
            invalid!("the polarization grid needs {MIN_POINTS} points or more on each axis ({nx} × {ny})");
        }
        let (ax, ay) = (axis(nx), axis(ny));
        let mut gx = Vec::with_capacity(nx * ny);
        let mut gy = Vec::with_capacity(nx * ny);
        for &y in &ay {
            for &x in &ax {
                gx.push(x);
                gy.push(y);
            }
        }
        let gl = match *l {
            Launch::Pupil {
                spec,
                signed,
                vig,
                hxy,
                ..
            } => Launch::Pupil {
                spec,
                signed,
                px: &gx,
                py: &gy,
                vig,
                hxy,
            },
            _ => invalid!("the polarization grid is only for rays started in pupil coordinates (normalized, signed)"),
        };
        let x = [C64::new(1.0, 0.0), C64::new(0.0, 0.0)];
        let y = [C64::new(0.0, 0.0), C64::new(1.0, 0.0)];
        let p = sys.trace_pol_launch(&gl, w, PolIn::new(&[x, y], coat).no_phase(), RecSel::Off)?;
        let n = nx * ny;
        let mut vals = vec![[C64::new(0.0, 0.0); NV]; n];
        let mut good = vec![false; n];
        for k in 0..n {
            let e = &p.e[k];
            let (ex, ey) = (e[0], e[1]);
            let [kx, ky] = obj_dir(sys, p.trace.k0[k]).map(|c| C64::new(c, 0.0));
            let v = [ex[0], ey[0], ex[1], ey[1], ex[2], ey[2], kx, ky];
            if p.trace.ok(k) && v.iter().all(|c| c.re.is_finite() && c.im.is_finite()) {
                vals[k] = v;
                good[k] = true;
            }
        }
        if !good.iter().any(|&g| g) {
            invalid!("no point of the polarization grid passes");
        }
        let inside = |k: usize| Rim::Padded.inside(gx[k], gy[k]);
        let missing: Vec<usize> = (0..n).filter(|&k| !good[k] && inside(k)).collect();
        let mut bad = vec![false; n];
        missing.iter().for_each(|&k| bad[k] = true);
        fill_nearest(&mut vals, &good, nx, ny);
        let (hx, hy) = (2.0 / (nx - 1) as f64, 2.0 / (ny - 1) as f64);
        let sx = SlopeOp::new(nx, hx);
        let sy = SlopeOp::new(ny, hy);
        let fx = sx.along_x(&vals, nx, ny);
        let fy = sy.along_y(&vals, nx, ny);
        let fxy = sx.along_x(&fy, nx, ny);
        Ok(PolGrid {
            f: Grid2::new(ax, ay, vals),
            fx,
            fy,
            fxy,
            missing,
            bad,
        })
    }

    /// px の向きの格子点の数
    pub fn nx(&self) -> usize {
        self.f.nx()
    }

    /// py の向きの格子点の数
    pub fn ny(&self) -> usize {
        self.f.ny()
    }

    /// 格子点の値（Jones 行列 [xx, xy, yx, yy]、z 成分 [z_x, z_y]、物体空間の向き [kx, ky]。欠けた点は最も近い有効な点の値で埋めたもの）
    pub fn values(&self) -> &Grid2<[C64; NV]> {
        &self.f
    }

    /// 瞳の内側で欠けた格子点の座標 (px, py)
    pub fn missing(&self) -> Vec<[f64; 2]> {
        let (ax, ay, nx) = (self.f.x(), self.f.y(), self.nx());
        self.missing
            .iter()
            .map(|&k| [ax[k % nx], ay[k / nx]])
            .collect()
    }

    /// 正規化瞳座標 (px, py) での補間値。格子の外（|p| > 1）は端の多項式を延ばす。セルから
    /// [`BAD_MARGIN`] 点の範囲に欠けた格子点があれば None
    pub fn eval(&self, px: f64, py: f64) -> Option<[C64; NV]> {
        if !(px.is_finite() && py.is_finite()) {
            return None;
        }
        let (nx, ny) = (self.nx(), self.ny());
        let f = self.f.data();
        let (hx, hy) = (2.0 / (nx - 1) as f64, 2.0 / (ny - 1) as f64);
        let cell = |p: f64, h: f64, n: usize| -> (usize, f64) {
            let s = (p + 1.0) / h;
            let i = (s.floor().max(0.0) as usize).min(n - 2);
            (i, s - i as f64)
        };
        let (i, t) = cell(px, hx, nx);
        let (j, u) = cell(py, hy, ny);
        if !self.missing.is_empty() {
            let m = BAD_MARGIN;
            let (i0, i1) = (i.saturating_sub(m), (i + 1 + m).min(nx - 1));
            let (j0, j1) = (j.saturating_sub(m), (j + 1 + m).min(ny - 1));
            for jj in j0..=j1 {
                for ii in i0..=i1 {
                    if self.bad[jj * nx + ii] {
                        return None;
                    }
                }
            }
        }
        // 3 次 Hermite の基底（値と、h を掛けた微分）
        let h = |s: f64| {
            let (s2, s3) = (s * s, s * s * s);
            (
                [2.0 * s3 - 3.0 * s2 + 1.0, -2.0 * s3 + 3.0 * s2],
                [s3 - 2.0 * s2 + s, s3 - s2],
            )
        };
        let (ax, bx) = h(t);
        let (ay, by) = h(u);
        let mut out = [C64::new(0.0, 0.0); NV];
        for (b, jj) in [j, j + 1].into_iter().enumerate() {
            for (a, ii) in [i, i + 1].into_iter().enumerate() {
                let k = jj * nx + ii;
                let w0 = ax[a] * ay[b];
                let w1 = bx[a] * ay[b] * hx;
                let w2 = ax[a] * by[b] * hy;
                let w3 = bx[a] * by[b] * hx * hy;
                for c in 0..NV {
                    out[c] += f[k][c] * w0
                        + self.fx[k][c] * w1
                        + self.fy[k][c] * w2
                        + self.fxy[k][c] * w3;
                }
            }
        }
        Some(out)
    }
}

/// 有効でない点を、格子の上で最も近い（添字の距離の 2 乗が最小、同じなら添字の小さい）有効な点の値で埋める
#[doc(hidden)]
pub fn fill_nearest(v: &mut [[C64; NV]], good: &[bool], nx: usize, ny: usize) {
    let gk: Vec<usize> = (0..nx * ny).filter(|&k| good[k]).collect();
    for k in 0..nx * ny {
        if good[k] {
            continue;
        }
        let (i, j) = ((k % nx) as i64, (k / nx) as i64);
        let mut best = (i64::MAX, 0);
        for &q in &gk {
            let (a, b) = ((q % nx) as i64 - i, (q / nx) as i64 - j);
            let d = a * a + b * b;
            if d < best.0 {
                best = (d, q);
            }
        }
        v[k] = v[best.1];
    }
}

/// 等間隔 n 点の値から not-a-knot の 3 次スプラインの節点の傾きを出す線形の演算子（n × n の行列）
#[doc(hidden)]
pub struct SlopeOp {
    n: usize,
    pub m: Vec<f64>,
}

impl SlopeOp {
    #[doc(hidden)]
    pub fn new(n: usize, h: f64) -> SlopeOp {
        // 傾きは値について線形なので、単位の値 e_c のスプラインの傾きが演算子の列 c（膜の表と同じスプライン）
        let x: Vec<f64> = (0..n).map(|i| i as f64 * h).collect();
        let mut m = vec![0.0; n * n];
        for c in 0..n {
            let mut e = vec![0.0; n];
            e[c] = 1.0;
            let d = Spline::not_a_knot_slopes(&x, &e)
                .expect("equally spaced nodes with MIN_POINTS (4) points or more");
            for (i, v) in d.into_iter().enumerate() {
                m[i * n + c] = v;
            }
        }
        SlopeOp { n, m }
    }

    fn apply(&self, src: &[[C64; NV]], dst: &mut [[C64; NV]], idx: impl Fn(usize) -> usize) {
        let n = self.n;
        for i in 0..n {
            let mut acc = [C64::new(0.0, 0.0); NV];
            for c in 0..n {
                let w = self.m[i * n + c];
                if w != 0.0 {
                    let s = &src[idx(c)];
                    for q in 0..NV {
                        acc[q] += s[q] * w;
                    }
                }
            }
            dst[idx(i)] = acc;
        }
    }

    /// 各行（py 一定）に沿った傾き
    #[doc(hidden)]
    pub fn along_x(&self, v: &[[C64; NV]], nx: usize, ny: usize) -> Vec<[C64; NV]> {
        let mut d = vec![[C64::new(0.0, 0.0); NV]; nx * ny];
        for j in 0..ny {
            self.apply(v, &mut d, |i| j * nx + i);
        }
        d
    }

    /// 各列（px 一定）に沿った傾き
    #[doc(hidden)]
    pub fn along_y(&self, v: &[[C64; NV]], nx: usize, ny: usize) -> Vec<[C64; NV]> {
        let mut d = vec![[C64::new(0.0, 0.0); NV]; nx * ny];
        for i in 0..nx {
            self.apply(v, &mut d, |j| j * nx + i);
        }
        d
    }
}
