//! Zernike の当てはめ（OPD の最小二乗。OpticStudio の Zernike Coefficients）。最小二乗は [`lensbench_core::linalg`]。

use super::*;
use lensbench_core::linalg::{dot4, lstsq_cols, Cholesky};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZernKind {
    Fringe,
    Standard,
    /// 円環の上で直交する Zernike（Standard の順と正規化。遮蔽比は [`zernike_annular`] で与える）
    Annular,
}

/// 項 1..nterms の (n, m, cos なら true)
pub fn zern_nm(kind: ZernKind, nterms: usize) -> Vec<(usize, usize, bool)> {
    let fringe = kind == ZernKind::Fringe;
    if fringe {
        assert!(nterms <= 37, "Fringe Zernike has at most 37 terms");
    }
    (1..=nterms)
        .map(|j| {
            let (n, m, c) = lensbench_core::freeform::zern_nm(j, fringe);
            (n as usize, m as usize, c)
        })
        .collect()
}

/// 試験用: 区間 [a, b] の Gauss–Legendre の点と重み（core の opd::gauss_legendre と名前が重ならないように別の名前）
#[doc(hidden)]
pub fn gauss_legendre_ab(n: usize, a: f64, b: f64) -> (Vec<f64>, Vec<f64>) {
    gauss_legendre(n, a, b)
}

/// [a, b] の Gauss–Legendre の点と重み（n 点、次数 2n − 1 までの多項式で厳密）
fn gauss_legendre(n: usize, a: f64, b: f64) -> (Vec<f64>, Vec<f64>) {
    let (mut x, mut w) = (vec![0.0; n], vec![0.0; n]);
    for i in 0..n {
        // Legendre の根の近似から Newton
        let mut z = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
        let mut dp = 1.0;
        for _ in 0..100 {
            let (mut p0, mut p1) = (1.0, z);
            for k in 2..=n {
                let p2 = ((2 * k - 1) as f64 * z * p1 - (k - 1) as f64 * p0) / k as f64;
                p0 = p1;
                p1 = p2;
            }
            if n == 1 {
                p0 = 1.0;
                p1 = z;
            }
            dp = n as f64 * (z * p1 - p0) / (z * z - 1.0);
            let dz = p1 / dp;
            z -= dz;
            if dz.abs() < 1e-16 {
                break;
            }
        }
        x[i] = 0.5 * (a + b) + 0.5 * (b - a) * -z;
        w[i] = (b - a) / ((1.0 - z * z) * dp * dp);
    }
    (x, w)
}

/// 動径の漸化式の 1 段: P_{k+1} = (a·r² + b)·P_k − c·P_{k−1}（P_{−1} = 0）
#[derive(Clone, Copy)]
struct Step {
    a: f64,
    b: f64,
    c: f64,
}

/// ある m の動径の P_0（定数）と、P_1, P_2, … への段。R_n^m(r) = r^m · P_k(r²)、k = (n − m)/2。
///
/// r² のべきの係数で持つと、係数は次数とともに大きくなって符号が交代するので、r = 1 のそばで桁落ちする（40 次で
/// 1e-3、60 次で 1e6 の誤差）。直交多項式の 3 項の漸化式なら、どの次数でも丸めの大きさのまま
struct Radials {
    p0: f64,
    steps: Vec<Step>,
}

impl Radials {
    /// 円の上で直交する動径 P_0..P_kmax に scale(k) を掛けたもの（r = 1 で scale(k)）。P_k(r²) は Jacobi の
    /// 多項式 P_k^(0, m)(2r² − 1)
    fn disk(m: usize, kmax: usize, scale: impl Fn(usize) -> f64) -> Radials {
        let mf = m as f64;
        let steps = (0..kmax)
            .map(|k| {
                let (a, b, c) = if k == 0 {
                    (mf + 2.0, -(mf + 1.0), 0.0)
                } else {
                    let (k, t) = (k as f64, 2.0 * k as f64 + mf);
                    let d = 2.0 * (k + 1.0) * (k + mf + 1.0) * t;
                    (
                        2.0 * t * (t + 1.0) * (t + 2.0) / d,
                        -(t + 1.0) * (t * (t + 2.0) + mf * mf) / d,
                        2.0 * k * (k + mf) * (t + 2.0) / d,
                    )
                };
                Self::scaled(Step { a, b, c }, k, &scale)
            })
            .collect();
        Radials {
            p0: scale(0),
            steps,
        }
    }

    /// 円環 eps ≤ r ≤ 1 の上で直交する動径 P_0..P_kmax に scale(k) を掛けたもの（掛ける前は、円環の面積で平均した
    /// R² が 1/(n + 1)、R(1) > 0。Mahajan の円環 Zernike と同じ）。漸化式の係数は Stieltjes の手順で求める（内積は
    /// Gauss–Legendre で厳密）
    fn annular(m: usize, kmax: usize, eps: f64, scale: impl Fn(usize) -> f64) -> Radials {
        let (r, w) = gauss_legendre(m + 2 * kmax + 2, eps, 1.0);
        let area = 0.5 * (1.0 - eps * eps);
        let r2: Vec<f64> = r.iter().map(|r| r * r).collect();
        // 面積の平均の重み × r^(2m)
        let w: Vec<f64> = (r.iter().zip(&w))
            .map(|(&r, &w)| w * r * lensbench_core::jet::powi(r, 2 * m as i32) / area)
            .collect();
        let dot = |f: &dyn Fn(usize) -> f64| (0..w.len()).map(|i| w[i] * f(i)).sum::<f64>();
        // 平均した P² が 1/(n + 1) になる倍率（n = m + 2k）
        let unit =
            |p: &[f64], k: usize| 1.0 / (dot(&|i| p[i] * p[i]) * (m + 2 * k + 1) as f64).sqrt();
        let p0 = unit(&vec![1.0; w.len()], 0);
        let (mut prev, mut p) = (vec![0.0; w.len()], vec![p0; w.len()]);
        let mut steps = Vec::with_capacity(kmax);
        for k in 0..kmax {
            // (r² − α) P_k − β P_{k−1} を、前の 2 つと直交するように決めてから倍率をかける
            let alpha = dot(&|i| r2[i] * p[i] * p[i]) * (m + 2 * k + 1) as f64;
            let beta = match k {
                0 => 0.0,
                _ => dot(&|i| r2[i] * p[i] * prev[i]) * (m + 2 * k - 1) as f64,
            };
            let q: Vec<f64> = (0..w.len())
                .map(|i| (r2[i] - alpha) * p[i] - beta * prev[i])
                .collect();
            let a = unit(&q, k + 1);
            let s = Step {
                a,
                b: -alpha * a,
                c: beta * a,
            };
            prev = std::mem::replace(&mut p, q.iter().map(|q| q * a).collect());
            steps.push(Self::scaled(s, k, &scale));
        }
        Radials {
            p0: p0 * scale(0),
            steps,
        }
    }

    /// P_k → P_{k+1} の段を、P_k に scale(k) を掛けたものの段に直す
    fn scaled(s: Step, k: usize, scale: &impl Fn(usize) -> f64) -> Step {
        let up = scale(k + 1);
        Step {
            a: s.a * up / scale(k),
            b: s.b * up / scale(k),
            c: match k {
                0 => 0.0,
                _ => s.c * up / scale(k - 1),
            },
        }
    }
}

/// ある m の動径と、P_0, P_1, … を使う項（番号, cos なら true）
struct Order {
    rad: Radials,
    users: Vec<Vec<(usize, bool)>>,
}

/// 項ごとに前もって求めた Zernike 多項式。動径は R_n^m(r) = r^m · P(r²)（P は [`Radials`] の漸化式、正規化の係数込み）で、
/// cos と sin の組は同じ P を使う。r^m cos(mθ)・r^m sin(mθ) は (x + iy)^m の実部・虚部（平方根・割り算・三角関数なし）
pub struct ZernBasis {
    /// m = 0, 1, … の動径と項
    orders: Vec<Order>,
    len: usize,
}

impl ZernBasis {
    pub fn new(kind: ZernKind, nm: &[(usize, usize, bool)]) -> ZernBasis {
        ZernBasis::from_radials(nm, |m, kmax| {
            Radials::disk(m, kmax, |k| {
                let n = (m + 2 * k) as u32;
                lensbench_core::freeform::radial_norm(n, m as u32, kind != ZernKind::Fringe)
            })
        })
    }

    /// 円環（遮蔽比 eps、0 ≤ eps < 1）の上で直交する Zernike（OpticStudio の Zernike Annular、Standard の順と正規化）。
    /// eps = 0 なら Standard と同じ
    pub fn annular(nm: &[(usize, usize, bool)], eps: f64) -> ZernBasis {
        ZernBasis::from_radials(nm, |m, kmax| {
            Radials::annular(m, kmax, eps, |k| {
                lensbench_core::freeform::radial_norm((m + 2 * k) as u32, m as u32, true)
            })
        })
    }

    /// 項 (n, m, cos) の並びから。radials(m, kmax) はその m の動径 P_0..P_kmax（正規化込み）
    fn from_radials(
        nm: &[(usize, usize, bool)],
        radials: impl Fn(usize, usize) -> Radials,
    ) -> ZernBasis {
        assert!(nm.iter().all(|t| t.0 < 64), "Zernike orders go up to 63");
        let mmax = nm.iter().map(|t| t.1).max().unwrap_or(0);
        let mut users: Vec<Vec<Vec<(usize, bool)>>> = vec![Vec::new(); mmax + 1];
        for (j, &(n, m, cos)) in nm.iter().enumerate() {
            let (k, u) = ((n - m) / 2, &mut users[m]);
            if u.len() <= k {
                u.resize(k + 1, Vec::new());
            }
            u[k].push((j, cos));
        }
        let orders = users
            .into_iter()
            .enumerate()
            .map(|(m, users)| Order {
                rad: radials(m, users.len().saturating_sub(1)),
                users,
            })
            .collect();
        ZernBasis {
            orders,
            len: nm.len(),
        }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.len
    }

    /// 点 (px, py) での各項を out に書く（stride おきに、out[0], out[stride], ...）
    pub fn eval(&self, px: f64, py: f64, out: &mut [f64], stride: usize) {
        let r2 = px * px + py * py;
        // (x + iy)^m = r^m (cos mθ + i sin mθ)
        let (mut c, mut s) = (1.0, 0.0);
        for (m, o) in self.orders.iter().enumerate() {
            if m > 0 {
                (c, s) = (c * px - s * py, s * px + c * py);
            }
            let (mut prev, mut p) = (0.0, o.rad.p0);
            for (k, users) in o.users.iter().enumerate() {
                if k > 0 {
                    let t = o.rad.steps[k - 1];
                    (prev, p) = (p, (t.a * r2 + t.b) * p - t.c * prev);
                }
                for &(j, cos) in users {
                    out[j * stride] = p * if cos { c } else { s };
                }
            }
        }
    }
}

impl ZernBasis {
    /// 点の並び (px[i], py[i]) での各項を列優先で out に書く（項 j が out[j*ld..j*ld+len]、len = px.len() ≤ ld。
    /// 列の残り ld − len 個には触れない）。点についての演算は eval と同じ順なので、値は eval とビットまで同じ。
    /// 点の向きに回すのでベクトル化が効く
    pub fn eval_cols(&self, px: &[f64], py: &[f64], out: &mut [f64], ld: usize) {
        let len = px.len().min(py.len());
        assert!(len <= ld && out.len() >= ld * self.len);
        let (px, py) = (&px[..len], &py[..len]);
        let r2: Vec<f64> = px.iter().zip(py).map(|(x, y)| x * x + y * y).collect();
        let mut cm = vec![1.0; len];
        let mut sm = vec![0.0; len];
        let mut prev = vec![0.0; len];
        let mut p = vec![0.0; len];
        for (m, o) in self.orders.iter().enumerate() {
            if m > 0 {
                for i in 0..len {
                    let (c, s) = (cm[i], sm[i]);
                    cm[i] = c * px[i] - s * py[i];
                    sm[i] = s * px[i] + c * py[i];
                }
            }
            prev.fill(0.0);
            p.fill(o.rad.p0);
            for (k, users) in o.users.iter().enumerate() {
                if k > 0 {
                    let t = o.rad.steps[k - 1];
                    // prev に次の値を書いてから入れ替える
                    for ((q, &v), &r2) in prev.iter_mut().zip(&p).zip(&r2) {
                        *q = (t.a * r2 + t.b) * v - t.c * *q;
                    }
                    std::mem::swap(&mut prev, &mut p);
                }
                for &(j, cos) in users {
                    let col = &mut out[j * ld..j * ld + len];
                    let a = if cos { &cm } else { &sm };
                    for ((o, &v), &av) in col.iter_mut().zip(&p).zip(a) {
                        *o = v * av;
                    }
                }
            }
        }
    }
}

/// 瞳の点での Zernike 項（Standard は OpticStudio の正規化、Fringe は正規化なし）
pub fn zernike_row(px: f64, py: f64, kind: ZernKind, nm: &[(usize, usize, bool)]) -> Vec<f64> {
    let b = ZernBasis::new(kind, nm);
    let mut out = vec![0.0; nm.len()];
    b.eval(px, py, &mut out, 1);
    out
}

/// Zernike の当てはめで点を分ける塊の大きさ
const ZCH: usize = 256;

/// 列優先の塊 a（列の長さ ld は 4 の倍数、列の数 np は 4 の倍数で、足りない所は 0）の AᵀA の下三角
/// （i < n、j ≤ i）を g（n×n、行優先）に書く。各要素は、点を 4 つずつに分けた 4 本の和を最後に
/// (s0 + s1) + (s2 + s3) で足す（和の順は列の組の大きさや CPU によらず同じ）。列の組（TU 列 × TW 列）ごとに
/// 足すので、読み込み 1 回あたりの積和が多い
#[inline(always)]
#[doc(hidden)]
pub fn gram_tiles<const TU: usize, const TW: usize>(
    a: &[f64],
    ld: usize,
    np: usize,
    n: usize,
    g: &mut [f64],
) {
    const L: usize = 4;
    let h = ld / L;
    let col = |k: usize| -> &[[f64; L]] { a[k * ld..(k + 1) * ld].as_chunks::<L>().0 };
    for bi in (0..np).step_by(TU) {
        let ci: [&[[f64; L]]; TU] = std::array::from_fn(|k| col(bi + k));
        for bj in (0..bi + TU).step_by(TW) {
            let cj: [&[[f64; L]]; TW] = std::array::from_fn(|k| col(bj + k));
            let mut acc = [[[0.0f64; L]; TW]; TU];
            // 長さを h に切りそろえておくと、下の添字の範囲の検査が消えてコンパイラが並べる（無いと 2 倍遅い）
            let (ci, cj) = (ci.map(|c| &c[..h]), cj.map(|c| &c[..h]));
            for q in 0..h {
                for u in 0..TU {
                    let x = &ci[u][q];
                    for w in 0..TW {
                        let y = &cj[w][q];
                        for l in 0..L {
                            acc[u][w][l] += x[l] * y[l];
                        }
                    }
                }
            }
            for (u, au) in acc.iter().enumerate() {
                let i = bi + u;
                if i >= n {
                    break;
                }
                for (w, s) in au.iter().enumerate() {
                    let j = bj + w;
                    if j > i {
                        break;
                    }
                    g[i * n + j] = (s[0] + s[1]) + (s[2] + s[3]);
                }
            }
        }
    }
}

/// [`gram_tiles`]。x86_64 で AVX があれば、同じ関数を AVX を使ってよいとしてコンパイルしたもの（4 列 × 2 列の組。
/// コンパイラが 256 ビットのレジスタに並べる。wasm の simd128 はビルドの設定で同じく並ぶ）。積と和は別の命令で
/// 順も同じなので、値はどれでも同じ
#[doc(hidden)]
pub fn gram_block(a: &[f64], ld: usize, np: usize, n: usize, g: &mut [f64]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx") {
            // 安全: AVX があることを上で確かめた
            return unsafe { gram_block_avx(a, ld, np, n, g) };
        }
    }
    gram_tiles::<2, 2>(a, ld, np, n, g)
}

/// [`gram_block`] の AVX を使ってよいとしてコンパイルしたもの
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
pub(super) fn gram_block_avx(a: &[f64], ld: usize, np: usize, n: usize, g: &mut [f64]) {
    gram_tiles::<4, 2>(a, ld, np, n, g)
}

/// Zernike の当てはめの 1 回分の和: 点の塊（ZCH 点）ごとに項を列優先で求め、残差 r = v − A c（c が None なら
/// r = v）と Aᵀr、c が None なら AᵀA も足す。塊の分け方と足す順は固定なので、値はスレッド数によらない。
/// A は塊の中だけに置く（全体を持って使い回すより、ページの確保がない分だけ速い。項を求める時間は小さい）
pub(super) fn zern_pass(
    basis: &ZernBasis,
    px: &[f64],
    py: &[f64],
    v: &[f64],
    c: Option<&[f64]>,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    zern_pass_w(basis, px, py, v, None, c)
}

fn zern_pass_w(
    basis: &ZernBasis,
    px: &[f64],
    py: &[f64],
    v: &[f64],
    sqrt_w: Option<&[f64]>,
    c: Option<&[f64]>,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    use rayon::prelude::*;
    if let Some(sw) = sqrt_w {
        assert_eq!(sw.len(), v.len(), "weight length must match values");
    }
    let n = basis.len();
    // 列の数と長さを 4 の倍数にして、足りない所は 0（積和に効かない）
    let np = n.div_ceil(4) * 4;
    let gram = c.is_none();
    let part = |k: usize| {
        let lo = k * ZCH;
        let hi = (lo + ZCH).min(v.len());
        let len = hi - lo;
        let ld = len.div_ceil(4) * 4;
        let mut a = vec![0.0; ld * np];
        basis.eval_cols(&px[lo..hi], &py[lo..hi], &mut a, ld);
        let mut r: Vec<f64> = if let Some(sw) = sqrt_w {
            for col in a.chunks_exact_mut(ld).take(n) {
                for (ai, &wi) in col[..len].iter_mut().zip(&sw[lo..hi]) {
                    *ai *= wi;
                }
            }
            v[lo..hi]
                .iter()
                .zip(&sw[lo..hi])
                .map(|(&vi, &wi)| vi * wi)
                .collect()
        } else {
            v[lo..hi].to_vec()
        };
        if let Some(c) = c {
            for (col, &cj) in a.chunks_exact(ld).zip(c) {
                r.iter_mut().zip(col).for_each(|(ri, z)| *ri -= z * cj);
            }
        }
        let atr: Vec<f64> = a
            .chunks_exact(ld)
            .take(n)
            .map(|col| dot4(col, &r))
            .collect();
        let mut g = Vec::new();
        if gram {
            g = vec![0.0; n * n];
            gram_block(&a, ld, np, n, &mut g);
        }
        (g, atr, r)
    };
    let nch = v.len().div_ceil(ZCH);
    let parts: Vec<_> = if lensbench_core::par::sequential() {
        (0..nch).map(part).collect()
    } else {
        (0..nch).into_par_iter().map(scoped(part)).collect()
    };
    let mut g = if gram { vec![0.0; n * n] } else { Vec::new() };
    let mut atr = vec![0.0; n];
    let mut r = Vec::with_capacity(v.len());
    for (pg, pa, pr) in parts {
        g.iter_mut().zip(&pg).for_each(|(x, y)| *x += y);
        atr.iter_mut().zip(&pa).for_each(|(x, y)| *x += y);
        r.extend(pr);
    }
    if gram {
        for i in 0..n {
            for j in 0..i {
                g[j * n + i] = g[i * n + j];
            }
        }
    }
    (g, atr, r)
}

/// 点群 (px, py)（正規化瞳座標）での値 v の Zernike 最小二乗（重みなし、または平方根重み `sqrt_w` つき）。
/// 正規方程式 (AᵀW A) c = AᵀW v を点の塊ごとに並列・固定順で足し（スレッド数によらず同じ値）、
/// Cholesky + 残差による 1 回補正で解く（条件が悪いときは QR へ落とす）
pub fn fit_zernike_points(
    basis: &ZernBasis,
    px: &[f64],
    py: &[f64],
    v: &[f64],
    sqrt_w: Option<&[f64]>,
) -> Vec<f64> {
    let nt = basis.len();
    let m = v.len();
    let (g, atv, _) = zern_pass_w(basis, px, py, v, sqrt_w, None);
    let normal = Cholesky::new(&g, nt).and_then(|ch| {
        let mut c = ch.solve(&atv);
        let (_, atr, _) = zern_pass_w(basis, px, py, v, sqrt_w, Some(&c));
        let dc = ch.solve(&atr);
        let cn = c.iter().map(|x| x * x).sum::<f64>().sqrt();
        let dn = dc.iter().map(|x| x * x).sum::<f64>().sqrt();
        c.iter_mut().zip(&dc).for_each(|(x, d)| *x += d);
        (dn.is_finite() && dn <= 1e-6 * cn.max(1e-300)).then_some(c)
    });
    match normal {
        Some(c) => c,
        None => {
            let mut q = vec![0.0; m * nt];
            let mut row = vec![0.0; nt];
            let mut rhs = Vec::with_capacity(m);
            for (i, (&x, &y)) in px.iter().zip(py).enumerate() {
                basis.eval(x, y, &mut row, 1);
                let wi = sqrt_w.map_or(1.0, |s| s[i]);
                rhs.push(v[i] * wi);
                for (j, &z) in row.iter().enumerate() {
                    q[j * m + i] = z * wi;
                }
            }
            lstsq_cols(q, m, &rhs)
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Zernike {
    pub coef: Vec<f64>,
    pub kind: ZernKind,
    pub pv: f64,
    pub pv_centroid: f64,
    /// 当てはめの残りの RMS（重みなし）
    pub rms_fit: f64,
    pub max_fit: f64,
    /// ピストンを除いた RMS。rms_chief・rms_centroid・variance・strehl は瞳のアポダイゼーションの振幅で重みを付ける
    /// （係数と P-V には重みを入れない）
    pub rms_chief: f64,
    /// ピストンと傾きを除いた RMS（傾きの当てはめにも同じ重み）
    pub rms_centroid: f64,
    pub variance: f64,
    pub strehl: f64,
}

/// OPD の Zernike 当てはめ [波]（波面マップと同じ n×n の格子で最小二乗。OpticStudio の Zernike Coefficients）
pub fn zernike(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    kind: ZernKind,
    nterms: usize,
    n: usize,
    ref_primary: bool,
) -> Result<Zernike> {
    zernike_annular(s, field, w, kind, nterms, n, ref_primary, 0.0)
}

/// [`zernike`] の円環の版: kind が [`ZernKind::Annular`] なら遮蔽比 eps（瞳の半径に対する、0 ≤ eps < 1）の円環の上で
/// 直交する項で、正規化瞳の半径が eps より内側の点を使わずに当てはめる（OpticStudio の Zernike Annular Coefficients）。
/// ほかの kind では eps を使わない
#[allow(clippy::too_many_arguments)]
pub fn zernike_annular(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    kind: ZernKind,
    nterms: usize,
    n: usize,
    ref_primary: bool,
    eps: f64,
) -> Result<Zernike> {
    zernike_with(
        s,
        field,
        w,
        kind,
        nterms,
        n,
        ref_primary,
        eps,
        &ZernOpts::default(),
    )
}

/// Zernike の当てはめの追加の設定（OpticStudio の Zernike Coefficients の Ref OPD To Vertex・Surface・Sx/Sy/Sr）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ZernOpts {
    /// 部分開口 (Sx, Sy, Sr): 正規化瞳で中心 (Sx, Sy)・半径 Sr の円。格子と項はその円の座標 F（P = S + Sr F）の上
    pub sub: Option<[f64; 3]>,
    /// OPD を主光線でなく像面の頂点に対して測る: 主光線の像点の頂点からのずれ (x, y) の分の傾き
    /// −n′ (x Px + y Py) (EXPD/2) / |EXPP| / λ を足す（OpticStudio の Ref OPD To Vertex。ピストンは変えない）
    pub vertex: bool,
    /// 評価する面（None か像面なら像面）。[`at_surface`] の系で求める
    pub surface: Option<usize>,
}

/// [`zernike_annular`] に [`ZernOpts`] を足した形
#[allow(clippy::too_many_arguments)]
pub fn zernike_with(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    kind: ZernKind,
    nterms: usize,
    n: usize,
    ref_primary: bool,
    eps: f64,
    o: &ZernOpts,
) -> Result<Zernike> {
    if let Some(k) = o.surface.filter(|&k| k != s.image()) {
        let t = at_surface(s, k)?;
        let o = ZernOpts {
            surface: None,
            ..*o
        };
        return zernike_with(&t, field, w, kind, nterms, n, ref_primary, eps, &o);
    }
    let grid = PupilGrid::WavefrontMap(n);
    grid.check()?;
    if nterms == 0 || (kind == ZernKind::Fringe && nterms > 37) || nterms > 2016 {
        invalid!("{nterms} terms (Fringe 1 to 37, Standard 1 to 2016)");
    }
    let eps = if kind == ZernKind::Annular { eps } else { 0.0 };
    if !(0.0..1.0).contains(&eps) {
        invalid!("the obscuration ratio must be 0 or more and below 1 ({eps})");
    }
    if let Some([sx, sy, sr]) = o.sub {
        if !(sr > 0.0 && sr <= 1.0) || !sx.is_finite() || !sy.is_finite() {
            invalid!("the subaperture radius must be above 0 and at most 1 ({sr}), and the center finite");
        }
    }
    let (qx, qy, v, a) = zern_points(s, field, w, grid, ref_primary, eps, o)?;
    let nm = zern_nm(kind, nterms);
    let basis = if kind == ZernKind::Annular {
        ZernBasis::annular(&nm, eps)
    } else {
        ZernBasis::new(kind, &nm)
    };
    if v.len() < super::MIN_POINTS {
        invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no valid rays (all vignetted)");
    }
    if v.len() < nm.len() {
        invalid!("{} valid rays are fewer than {} terms", v.len(), nm.len());
    }
    // 正規方程式 (AᵀA) c = Aᵀv を点の塊ごとに足し（塊の分け方と足す順は固定なので、値はスレッド数によらない）、
    // Cholesky で解いて残差で 1 回補正する（Zernike の項は円の上でほぼ直交なので条件数は小さい）
    let c = fit_zernike_points(&basis, &qx, &qy, &v, None);
    let (_, _, res) = zern_pass(&basis, &qx, &qy, &v, Some(&c));
    // P-V は OpticStudio と同じく重みなしの傾きを除く。RMS は瞳の振幅で重みを付ける
    let vt = wave_rms::without_tilt(&qx, &qy, &v, None);
    let var_c = wave_rms::centroid_variance(&qx, &qy, &v, &a);
    let rms_c = var_c.sqrt();
    let nn = v.len() as f64;
    let ptp = |x: &[f64]| {
        x.iter().cloned().fold(f64::MIN, f64::max) - x.iter().cloned().fold(f64::MAX, f64::min)
    };
    Ok(Zernike {
        coef: c,
        kind,
        pv: ptp(&v),
        pv_centroid: ptp(&vt),
        rms_fit: (res.iter().map(|x| x * x).sum::<f64>() / nn).sqrt(),
        max_fit: res.iter().map(|x| x.abs()).fold(0.0, f64::max),
        rms_chief: wave_rms::variance(&v, &a).sqrt(),
        rms_centroid: rms_c,
        variance: rms_c * rms_c,
        strehl: (-(2.0 * std::f64::consts::PI * rms_c).powi(2)).exp(),
    })
}

/// 当てはめる点の格子の座標 x・y、OPD [波]、アポダイゼーションの振幅
type ZernPoints = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);

/// 当てはめる点（格子の座標 F と OPD [波]、RMS の重みにする振幅）。遮蔽比 eps の内側の点と、使えない光線は除く。
/// 部分開口・頂点の基準のときは格子を直接追う（瞳関数のキャッシュは使わない）。部分開口の円が全体の瞳（単位円）から
/// はみ出しても、その点も追う（OpticStudio と同じ。開口でけられた光線だけ除く）
fn zern_points(
    s: &System,
    field: FieldSel,
    w: Option<usize>,
    grid: PupilGrid,
    ref_primary: bool,
    eps: f64,
    o: &ZernOpts,
) -> Result<ZernPoints> {
    let e2 = eps * eps;
    let (mut qx, mut qy, mut v, mut amp) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    if o.sub.is_none() && !o.vertex {
        let r = PupilFunction::trace(s, field, w, grid, ref_primary)?;
        for i in 0..r.len() {
            let (x, y) = (r.samples.px[i], r.samples.py[i]);
            if e2 > 0.0 && x * x + y * y < e2 {
                continue;
            }
            if let Some(d) = r.get(i) {
                qx.push(x);
                qy.push(y);
                v.push(d);
                amp.push(r.amp[i]);
            }
        }
        return Ok((qx, qy, v, amp));
    }
    let [sx, sy, sr] = o.sub.unwrap_or([0.0, 0.0, 1.0]);
    let g = grid.samples();
    let (mut fx, mut fy, mut px, mut py) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (&x, &y) in g.px.iter().zip(&g.py) {
        if e2 > 0.0 && x * x + y * y < e2 {
            continue;
        }
        let (a, b) = (sx + sr * x, sy + sr * y);
        fx.push(x);
        fy.push(y);
        px.push(a);
        py.push(b);
    }
    // 部分開口の中心の光線を末尾に足す（OPD の基準を部分開口の中心に。OpticStudio と同じピストン）
    let center = o.sub.is_some() && (sx != 0.0 || sy != 0.0);
    if center {
        px.push(sx);
        py.push(sy);
    }
    let (op, chief) = opd_chief(s, field, &px, &py, w, ref_primary)?;
    // 部分開口の円が瞳からはみ出した所の点も当てはめに入るので、そこも確かめる
    let c = &chief.rays[0];
    lensbench_core::opd::check_reference(s, (c.xyz, c.lmn), &op.opd, |i| op.ok(i))?;
    let piston = if center {
        let i = px.len() - 1;
        px.pop();
        py.pop();
        if !(op.ok(i) && op.opd[i].is_finite()) {
            invalid!("the ray at the subaperture center ({sx}, {sy}) doesn't reach the image");
        }
        op.opd[i]
    } else {
        0.0
    };
    // 頂点の基準: 主光線の像点 (x, y) の分の傾き。傾きの大きさは近軸の像空間のマージナル光線の傾き
    // n′ (EXPD/2)/|EXPP|（OpticStudio 2026 R1.01 の D0・A0 の出力と合う）
    let (tx, ty) = if o.vertex {
        let wi = w.unwrap_or(s.primary);
        let c = chief.rays[0].xyz;
        let expp = s.exit_pupil();
        let u = if expp != 0.0 && expp.is_finite() {
            s.exit_pupil_diameter() / 2.0 / expp.abs()
        } else {
            0.0
        };
        let k = -s.image_index(wi) * u / s.wave(wi).mm();
        (k * c[0], k * c[1])
    } else {
        (0.0, 0.0)
    };
    // 振幅は部分開口の座標でなく、瞳全体の座標 (px, py) で決まる
    let apod = lensbench_core::pupil::ApodMap::new(s, field)?;
    for i in 0..px.len() {
        if op.ok(i) && op.opd[i].is_finite() {
            amp.push(apod.amp(px[i], py[i]));
            qx.push(fx[i]);
            qy.push(fy[i]);
            v.push(op.opd[i] - piston + tx * (px[i] - sx) + ty * (py[i] - sy));
        }
    }
    Ok((qx, qy, v, amp))
}
