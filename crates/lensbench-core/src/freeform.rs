//! 回転対称でない矢高の面: Zernike Standard Sag・Zernike Fringe Sag・Grid Sag。
//!
//! どれも「基準の面（曲率 c・円錐係数 k・偶数次非球面 r^2〜r^16）＋追加の矢高 z(x, y)」の形で、
//! 交点はニュートン法、屈折・反射の法線は (−∂z/∂x, −∂z/∂y, 1) で求める（[`crate::shape::Shape`]・[`isect_with`]）。
//! ほかの面タイプ（のフレネル面・回折面など）も、交点用の形と屈折用の傾きを分けて同じ道具で扱える
//! （[`isect_with`]）。
//!
//! - Zernike Standard Sag: 項は Noll の順で規格化したもの（Z1 = 1, Z2 = 2ρ cos φ, Z3 = 2ρ sin φ,
//!   Z4 = √3 (2ρ² − 1), Z5 = √6 ρ² sin 2φ, Z6 = √6 ρ² cos 2φ, …、231 項まで）。
//! - Zernike Fringe Sag: 規格化しない Fringe（University of Arizona）の順の 37 項。
//! - ρ = r / 正規化半径、φ は +x から +y へ測る角。外挿しないときは ρ > 1 で Zernike の項を 0 にする。
//! - Grid Sag: 長方形の格子の値（矢高と ∂z/∂x・∂z/∂y・∂²z/∂x∂y）を双三次（または双一次）で補間する。

use crate::batch::lanes::{sel, Lanes, Mask};
use crate::grid_points;
use crate::math::*;
use crate::surface::{SurfType, Surface};

/// Zernike の矢高の項
///
/// serde では内部の `groups` を書き出さず、読み直したら `coef` から作り直す。
/// 項の数が [`ZernSag::max_terms`] を超えるものは読み直しでエラーにする
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(try_from = "ZernSagData")]
pub struct ZernSag {
    /// Fringe の順（規格化なし）か、Standard（Noll の順、規格化）か
    pub fringe: bool,
    /// 正規化半径 [mm]
    pub norm: f64,
    /// 項 1, 2, … の係数 [mm]
    pub coef: Vec<f64>,
    /// 正規化半径の外でも Zernike の項を使うか
    pub extrapolate: bool,
    /// Zernike の項の中心の偏心（Zern Decenter X・Y）[mm]。ρ・φ は (x − dx, y − dy) から
    pub dx: f64,
    /// Zernike の項の中心の偏心 y [mm]
    pub dy: f64,
    /// (m, cos か) ごとにまとめた多項式（項の係数と規格化を掛けたもの）
    #[serde(skip)]
    #[doc(hidden)]
    pub groups: ZPoly,
}

/// [`ZernSag`] の serde の読み直し用（内部の多項式なし）。順番は ZernSag の書き出しと同じ
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(rename = "ZernSag")]
struct ZernSagData {
    /// Fringe の順（規格化なし）か、Standard（Noll の順、規格化）か
    fringe: bool,
    /// 正規化半径 [mm]
    norm: f64,
    /// 項 1, 2, … の係数 [mm]
    coef: Vec<f64>,
    /// 正規化半径の外でも Zernike の項を使うか
    extrapolate: bool,
    /// Zernike の項の中心の偏心（Zern Decenter X・Y）[mm]。省けば 0
    #[serde(default)]
    dx: f64,
    /// Zernike の項の中心の偏心 y [mm]。省けば 0
    #[serde(default)]
    dy: f64,
}

impl TryFrom<ZernSagData> for ZernSag {
    type Error = String;
    fn try_from(d: ZernSagData) -> Result<ZernSag, String> {
        let max = ZernSag::max_terms(d.fringe);
        if d.coef.len() > max {
            return Err(format!("{} Zernike terms (at most {max})", d.coef.len()));
        }
        let mut z = ZernSag::new(d.fringe, d.norm, d.coef, d.extrapolate);
        z.dx = d.dx;
        z.dy = d.dy;
        Ok(z)
    }
}

/// 項 j（1 から）の (n, m, cos か)。Standard は Noll、Fringe は Fringe の順
pub fn zern_nm(j: usize, fringe: bool) -> (u32, u32, bool) {
    assert!(j >= 1);
    if fringe {
        // (n + m)/2 = g の組ごとに m = g, g−1, …, 0（n = 2g − m）、m > 0 は cos・sin の順。
        // g ≤ 5 の 36 項のあとの 37 項目だけは (12, 0)
        if j == 37 {
            return (12, 0, true);
        }
        let mut k = 1;
        let mut g = 0u32;
        loop {
            for m in (0..=g).rev() {
                let n = 2 * g - m;
                if m == 0 {
                    if k == j {
                        return (n, 0, true);
                    }
                    k += 1;
                } else {
                    if k == j {
                        return (n, m, true);
                    }
                    if k + 1 == j {
                        return (n, m, false);
                    }
                    k += 2;
                }
            }
            g += 1;
        }
    }
    let mut n = 0usize;
    while (n + 1) * (n + 2) / 2 < j {
        n += 1;
    }
    let k = j - n * (n + 1) / 2 - 1;
    let m = if n.is_multiple_of(2) {
        2 * k.div_ceil(2)
    } else {
        2 * (k / 2) + 1
    };
    // m > 0: j が偶数なら cos、奇数なら sin（Noll）
    (n as u32, m as u32, m == 0 || j.is_multiple_of(2))
}

/// 項 j（1 から）が x について奇関数か（面を x について裏返すと係数の符号が変わる）
pub fn zern_odd_x(j: usize, fringe: bool) -> bool {
    let (_, m, cs) = zern_nm(j, fringe);
    (m % 2 == 1) == cs
}

/// 項 (n, m) の規格化の係数（Standard は √(n + 1)・√(2(n + 1))、Fringe は 1）
pub fn radial_norm(n: u32, m: u32, normalize: bool) -> f64 {
    if !normalize {
        1.0
    } else if m == 0 {
        ((n + 1) as f64).sqrt()
    } else {
        (2.0 * (n + 1) as f64).sqrt()
    }
}

/// (m, cos か) ごとにまとめた項: Σ_k a_k Q_k(x) の x = 2ρ² − 1 のべきの係数。Q_k = P_k^(0, m)（Jacobi 多項式）で、
/// R_(m+2k)^m(ρ) = ρ^m Q_k(2ρ² − 1)
#[derive(Debug, Clone, PartialEq)]
#[doc(hidden)]
pub struct ZGroup {
    m: u32,
    cos: bool,
    /// x のべきの係数（低い次数から）
    px: Vec<f64>,
}

impl ZGroup {
    /// `a`: Q_k の係数（項の係数と規格化を掛けたもの、k = (n − m)/2 の順）。
    ///
    /// 係数は Q_k の 3 項漸化式で作る。ρ² のべきにすると係数が交互の符号で 1e5 台になり ρ → 1 で 3e-10 ずれたが、
    /// 区間の中心の x のべきなら 3e-13 に収まり（n ≤ 20）、光線ごとの評価は Horner（漸化式をそのまま回すより 3 倍ほど速い）
    #[doc(hidden)]
    pub fn new(m: u32, cos: bool, a: Vec<f64>) -> ZGroup {
        let b = m as f64;
        let n = a.len();
        let mut px = vec![0.0; n];
        // Q_0 = 1、Q_1 = 1 + (m + 2)(x − 1)/2
        let h = 0.5 * (b + 2.0);
        let (mut q0, mut q1) = (vec![1.0], vec![1.0 - h, h]);
        px[0] = a[0];
        if n > 1 {
            px[0] += a[1] * q1[0];
            px[1] += a[1] * q1[1];
        }
        for (k, &ak) in a.iter().enumerate().skip(2) {
            // 2k(k + m)(2k + m − 2) Q_k = (2k + m − 1)[(2k + m)(2k + m − 2) x − m²] Q_(k−1)
            //                              − 2(k − 1)(k + m − 1)(2k + m) Q_(k−2)
            let kf = k as f64;
            let c = 2.0 * kf + b;
            let c0 = 2.0 * kf * (kf + b) * (c - 2.0);
            let al = (c - 1.0) * c * (c - 2.0) / c0;
            let be = -(c - 1.0) * b * b / c0;
            let ga = 2.0 * (kf - 1.0) * (kf + b - 1.0) * c / c0;
            let mut q2 = vec![0.0; k + 1];
            for (i, &v) in q1.iter().enumerate() {
                q2[i + 1] += al * v;
                q2[i] += be * v;
            }
            for (i, &v) in q0.iter().enumerate() {
                q2[i] -= ga * v;
            }
            for (i, &v) in q2.iter().enumerate() {
                px[i] += ak * v;
            }
            (q0, q1) = (q1, q2);
        }
        ZGroup { m, cos, px }
    }

    /// Σ_k a_k Q_k(x) と d/dx
    #[doc(hidden)]
    pub fn eval(&self, x: f64) -> (f64, f64) {
        horner(&self.px, x)
    }
}

/// Σ c_i x^i と d/dx（c は低い次数から）
#[inline(always)]
fn horner(c: &[f64], x: f64) -> (f64, f64) {
    let (mut v, mut d) = (0.0, 0.0);
    for &c in c.iter().rev() {
        d = d * x + v;
        v = v * x + c;
    }
    (v, d)
}

/// 群（[`ZGroup`]）を並べたもの。光線ごとの評価で群ごとの確保の先を辿らないよう、係数は 1 本の配列につなぐ
#[derive(Debug, Clone, PartialEq, Default)]
#[doc(hidden)]
pub struct ZPoly {
    /// 群ごとの m・cos か・係数の範囲（m の小さい順。m = 0 は高々 1 つで先頭）
    heads: Vec<ZHead>,
    /// 群の x のべきの係数をつないだもの
    px: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ZHead {
    m: u32,
    cos: bool,
    /// px の中の範囲
    start: u32,
    end: u32,
}

impl ZPoly {
    fn from_groups(groups: impl IntoIterator<Item = ZGroup>) -> ZPoly {
        let mut p = ZPoly::default();
        for g in groups {
            let start = p.px.len() as u32;
            p.px.extend_from_slice(&g.px);
            p.heads.push(ZHead {
                m: g.m,
                cos: g.cos,
                start,
                end: p.px.len() as u32,
            });
        }
        p
    }
}

impl ZernSag {
    pub fn new(fringe: bool, norm: f64, coef: Vec<f64>, extrapolate: bool) -> ZernSag {
        let mut z = ZernSag {
            fringe,
            norm,
            coef,
            extrapolate,
            dx: 0.0,
            dy: 0.0,
            groups: ZPoly::default(),
        };
        z.rebuild();
        z
    }

    /// 係数を変えたあとに呼ぶ（まとめた多項式を作り直す）
    pub fn rebuild(&mut self) {
        let mut g: Vec<(u32, bool, Vec<f64>)> = Vec::new();
        for (i, &a) in self.coef.iter().enumerate() {
            if a == 0.0 {
                continue;
            }
            let (n, m, cs) = zern_nm(i + 1, self.fringe);
            let k = ((n - m) / 2) as usize;
            let e = match g.iter_mut().position(|e| e.0 == m && e.1 == cs) {
                Some(k) => &mut g[k].2,
                None => {
                    g.push((m, cs, Vec::new()));
                    &mut g.last_mut().expect("row pushed above").2
                }
            };
            if e.len() <= k {
                e.resize(k + 1, 0.0);
            }
            e[k] += a * radial_norm(n, m, !self.fringe);
        }
        g.sort_by_key(|e| (e.0, !e.1));
        self.groups = ZPoly::from_groups(g.into_iter().map(|(m, cs, a)| ZGroup::new(m, cs, a)));
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    fn eval_chunks_l<V: Lanes, const NEED_Z: bool>(&self, x: V, y: V) -> (V, V, V) {
        if self.groups.heads.is_empty() {
            let zero = V::splat(0.0);
            return (zero, zero, zero);
        }
        if let (Some([x0, x1]), Some([y0, y1])) = (V::split8(x), V::split8(y)) {
            let xs = [x0, x1];
            let ys = [y0, y1];
            let zero8 = crate::batch::lanes::plain::F::<8>::splat(0.0);
            let mut z = [zero8; 2];
            let mut zx = [zero8; 2];
            let mut zy = [zero8; 2];
            for i in 0..2 {
                (z[i], zx[i], zy[i]) = eval_groups_l::<_, NEED_Z>(
                    &self.groups,
                    self.norm,
                    self.extrapolate,
                    xs[i] - self.dx,
                    ys[i] - self.dy,
                );
            }
            return (
                V::join8(z[0], z[1]),
                V::join8(zx[0], zx[1]),
                V::join8(zy[0], zy[1]),
            );
        }
        eval_groups_l::<V, NEED_Z>(
            &self.groups,
            self.norm,
            self.extrapolate,
            x - self.dx,
            y - self.dy,
        )
    }

    /// [`ZernSag::eval`] の光線の組の版（追跡の内側用。光線ごとの値は同じビット）
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(crate) fn eval_l<V: Lanes>(&self, x: V, y: V) -> (V, V, V) {
        self.eval_chunks_l::<V, true>(x, y)
    }

    /// [`ZernSag::eval_l`] の勾配 (∂/∂x, ∂/∂y) だけの版（法線の計算で不要な矢高 z を省く）
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(crate) fn eval_grad_l<V: Lanes>(&self, x: V, y: V) -> (V, V) {
        let (_, zx, zy) = self.eval_chunks_l::<V, false>(x, y);
        (zx, zy)
    }

    /// Zernike の項の和と (∂/∂x, ∂/∂y)
    pub fn eval(&self, x: f64, y: f64) -> (f64, f64, f64) {
        if self.groups.heads.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        eval_groups(
            &self.groups,
            self.norm,
            self.extrapolate,
            x - self.dx,
            y - self.dy,
        )
    }

    /// 項 j（1 から）だけの値（係数 1）と (∂/∂x, ∂/∂y)。感度 dz/dA_j に使う
    ///
    /// 項ひとつの多項式は係数に依らないので、項の数の上限までは一度だけ作って使い回す（光線・パラメータごとに
    /// 呼ばれるので、呼ぶたびに作ると確保が重い）
    pub fn term(&self, j: usize, x: f64, y: f64) -> (f64, f64, f64) {
        static TERMS: std::sync::OnceLock<[Vec<ZPoly>; 2]> = std::sync::OnceLock::new();
        let terms = TERMS.get_or_init(|| {
            [false, true].map(|fringe| {
                (1..=ZernSag::max_terms(fringe))
                    .map(|j| term_group(j, fringe))
                    .collect()
            })
        });
        let own;
        let g = match j
            .checked_sub(1)
            .and_then(|i| terms[self.fringe as usize].get(i))
        {
            Some(g) => g,
            None => {
                own = term_group(j, self.fringe);
                &own
            }
        };
        let (x, y) = (x - self.dx, y - self.dy);
        eval_groups(g, self.norm, self.extrapolate, x, y)
    }

    /// 面を z について裏返す（z → −z）: 項の係数の符号を全部変える
    pub fn negate(&mut self) {
        self.coef.iter_mut().for_each(|a| *a = -*a);
        self.rebuild();
    }

    /// 面を x について裏返す（z(x, y) → z(−x, y)）: φ → π − φ で cos mφ は (−1)^m 倍、sin mφ は −(−1)^m 倍。
    /// 項の中心の偏心 x も符号を変える
    pub fn mirror_x(&mut self) {
        for (i, a) in self.coef.iter_mut().enumerate() {
            if zern_odd_x(i + 1, self.fringe) {
                *a = -*a;
            }
        }
        self.dx = -self.dx;
        self.rebuild();
    }

    /// 係数を coef に替えたもの
    pub fn with_coef(mut self, coef: Vec<f64>) -> ZernSag {
        self.coef = coef;
        self.rebuild();
        self
    }

    /// 頂点のまわりに deg [deg] だけ（x から y へ）回す。同じ (n, m) の cos・sin の項の組を回し、項の中心も回す
    pub fn turn(&mut self, deg: f64) {
        if deg == 0.0 {
            return;
        }
        // cos の項のすぐ隣（Noll は前後のどちらか、Fringe は次）に sin の項がある
        let n = self.coef.len() + 1;
        self.coef
            .resize(n.min(ZernSag::max_terms(self.fringe)), 0.0);
        for i in 0..self.coef.len().saturating_sub(1) {
            let (a, b) = (zern_nm(i + 1, self.fringe), zern_nm(i + 2, self.fringe));
            if a.1 == 0 || (a.0, a.1) != (b.0, b.1) {
                continue;
            }
            let (c, s) = if a.2 { (i, i + 1) } else { (i + 1, i) };
            let (sn, cs) = (deg * a.1 as f64).to_radians().sin_cos();
            let (p, q) = (self.coef[c], self.coef[s]);
            self.coef[c] = p * cs - q * sn;
            self.coef[s] = p * sn + q * cs;
        }
        let (sn, cs) = deg.to_radians().sin_cos();
        (self.dx, self.dy) = (self.dx * cs - self.dy * sn, self.dx * sn + self.dy * cs);
        self.rebuild();
    }

    /// 同じ形を、もう一方の順（Fringe ↔ Standard）の係数で書いたもの（同じ順ならそのまま）。もう一方の順に無い項
    /// （Fringe の 37 項に無い、Standard の高次の項）の係数が 0 でなければ、その項の番号（1 から）を誤りに返す
    pub fn with_order(&self, fringe: bool) -> std::result::Result<ZernSag, usize> {
        if fringe == self.fringe {
            return Ok(self.clone());
        }
        let mut coef = Vec::new();
        for (i, &a) in self.coef.iter().enumerate() {
            if a == 0.0 {
                continue;
            }
            let (n, m, cs) = zern_nm(i + 1, self.fringe);
            let j = (1..=ZernSag::max_terms(fringe)).find(|&j| zern_nm(j, fringe) == (n, m, cs));
            let j = j.ok_or(i + 1)?;
            if coef.len() < j {
                coef.resize(j, 0.0);
            }
            coef[j - 1] = a * radial_norm(n, m, !self.fringe) / radial_norm(n, m, !fringe);
        }
        // 項の数（表に出す欄の数）は減らさない
        let len = self.coef.len().min(ZernSag::max_terms(fringe));
        if coef.len() < len {
            coef.resize(len, 0.0);
        }
        let mut z = ZernSag::new(fringe, self.norm, coef, self.extrapolate);
        (z.dx, z.dy) = (self.dx, self.dy);
        Ok(z)
    }

    /// 項の数の上限（Standard 231、Fringe 37。OpticStudio と同じ）
    pub fn max_terms(fringe: bool) -> usize {
        if fringe {
            37
        } else {
            231
        }
    }
}

/// 項 j（1 から）だけの多項式（係数 1）
fn term_group(j: usize, fringe: bool) -> ZPoly {
    let (n, m, cs) = zern_nm(j, fringe);
    let k = ((n - m) / 2) as usize;
    let mut p = vec![0.0; k + 1];
    p[k] = radial_norm(n, m, !fringe);
    ZPoly::from_groups([ZGroup::new(m, cs, p)])
}

/// Σ_(m, cos/sin) A(u, v) P(ρ²) と (∂/∂x, ∂/∂y)
fn eval_groups(g: &ZPoly, norm: f64, extrapolate: bool, x: f64, y: f64) -> (f64, f64, f64) {
    if !(norm > 0.0) {
        return (0.0, 0.0, 0.0);
    }
    let (u, v) = (x / norm, y / norm);
    let r2 = u * u + v * v;
    if !extrapolate && r2 > 1.0 {
        return (0.0, 0.0, 0.0);
    }
    // x = 2ρ² − 1 の多項式 Σ a_k Q_k(x) と d/dx。dP/d(ρ²) = 2 d/dx なので、∂/∂u は 2u·dP/d(ρ²)·A = 4u·d/dx·A
    // （2 のべきを掛けるだけなので、(2u)(2 d/dx) と丸めは同じ）
    let x2 = 2.0 * r2 - 1.0;
    let (u4, v4) = (4.0 * u, 4.0 * v);
    let px = &g.px[..];
    let (mut z, mut zu, mut zv) = (0.0, 0.0, 0.0);
    let mut heads = &g.heads[..];
    // m = 0 の群（あれば先頭に 1 つ）: A = 1、∂A/∂u = ∂A/∂v = 0
    if let Some((h, rest)) = heads.split_first() {
        if h.m == 0 {
            let (pv, dq) = horner(&px[h.start as usize..h.end as usize], x2);
            z += pv * 1.0;
            zu += u4 * dq * 1.0 + pv * 0.0;
            zv += v4 * dq * 1.0 + pv * 0.0;
            heads = rest;
        }
    }
    // w^m = (u + i v)^m の実部・虚部。群は m の小さい順なので、要る m まで漸化式で進める
    // （(wr, wi) が w^m、(pr, pi) が w^(m−1)）
    let (mut wr, mut wi, mut pr, mut pi) = (1.0, 0.0, 0.0, 0.0);
    let mut k = 0;
    for h in heads {
        debug_assert!(h.m >= k.max(1));
        while k < h.m {
            (pr, pi) = (wr, wi);
            wr = pr * u - pi * v;
            wi = pr * v + pi * u;
            k += 1;
        }
        let (pv, dq) = horner(&px[h.start as usize..h.end as usize], x2);
        // A = Re w^m（cos）か Im w^m（sin）、∂A/∂u・∂A/∂v
        let mf = h.m as f64;
        let (a, au, av) = if h.cos {
            (wr, mf * pr, -mf * pi)
        } else {
            (wi, mf * pi, mf * pr)
        };
        z += pv * a;
        zu += u4 * dq * a + pv * au;
        zv += v4 * dq * a + pv * av;
    }
    (z, zu / norm, zv / norm)
}

/// [`horner`] の光線の組の版
#[cfg_attr(not(debug_assertions), inline(always))]
fn horner_l<V: Lanes>(c: &[f64], x: V) -> (V, V) {
    let (mut v, mut d) = (V::splat(0.0), V::splat(0.0));
    for &c in c.iter().rev() {
        d = d * x + v;
        v = v * x + c;
    }
    (v, d)
}

/// [`eval_groups`] の光線の組の版。同じ演算を同じ順に書いたもので、光線ごとの値は同じビット
/// （正規化半径の外の光線は、計算した値を捨てて 0 にする）。`NEED_Z = false` のときは勾配だけ求め、矢高 z を省く
#[cfg_attr(not(debug_assertions), inline(always))]
fn eval_groups_l<V: Lanes, const NEED_Z: bool>(
    g: &ZPoly,
    norm: f64,
    extrapolate: bool,
    x: V,
    y: V,
) -> (V, V, V) {
    let zero = V::splat(0.0);
    if !(norm > 0.0) {
        return (zero, zero, zero);
    }
    let (u, v) = (x / norm, y / norm);
    let x2 = (u * u + v * v) * 2.0 - 1.0;
    let (u4, v4) = (u * 4.0, v * 4.0);
    let px = &g.px[..];
    let (mut z, mut zu, mut zv) = (zero, zero, zero);
    let mut heads = &g.heads[..];
    if let Some((h, rest)) = heads.split_first() {
        if h.m == 0 {
            let (pv, dq) = horner_l(&px[h.start as usize..h.end as usize], x2);
            if NEED_Z {
                z += pv * 1.0;
            }
            zu += u4 * dq * 1.0 + pv * 0.0;
            zv += v4 * dq * 1.0 + pv * 0.0;
            heads = rest;
        }
    }
    let (mut wr, mut wi, mut pr, mut pi) = (V::splat(1.0), zero, zero, zero);
    let mut k = 0;
    for h in heads {
        debug_assert!(h.m >= k.max(1));
        while k < h.m {
            (pr, pi) = (wr, wi);
            wr = pr * u - pi * v;
            wi = pr * v + pi * u;
            k += 1;
        }
        let (pv, dq) = horner_l(&px[h.start as usize..h.end as usize], x2);
        let mf = h.m as f64;
        let (a, au, av) = if h.cos {
            (wr, pr * mf, pi * -mf)
        } else {
            (wi, pi * mf, pr * mf)
        };
        if NEED_Z {
            z += pv * a;
        }
        zu += u4 * dq * a + pv * au;
        zv += v4 * dq * a + pv * av;
    }
    let (zu, zv) = (zu / norm, zv / norm);
    if extrapolate {
        (z, zu, zv)
    } else {
        let out = (u * u + v * v).gt(1.0);
        (
            if NEED_Z {
                V::select(out, zero, z)
            } else {
                zero
            },
            V::select(out, zero, zu),
            V::select(out, zero, zv),
        )
    }
}

/// Grid Sag の格子
// serde では読み直すときに [`GridSag::check`] で確かめる
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(try_from = "GridSagData")]
pub struct GridSag {
    /// x の点の数
    pub nx: usize,
    /// y の点の数
    pub ny: usize,
    /// 格子の間隔 [mm]
    pub dx: f64,
    /// y の格子の間隔 [mm]
    pub dy: f64,
    /// 格子の中心の偏心 [mm]
    pub xdec: f64,
    /// 格子の中心の偏心 y [mm]
    pub ydec: f64,
    /// 点ごとの (z, ∂z/∂x, ∂z/∂y, ∂²z/∂x∂y)。並びは y の小さい行から、行の中は x の小さい点から
    /// （iy * nx + ix）。単位は mm
    #[serde(serialize_with = "grid_points::write_points")]
    #[schemars(with = "grid_points::PointsSchema")]
    pub z: Vec<[f64; 4]>,
    /// 値のない点（1 つも無ければ書き出さない）
    #[serde(
        serialize_with = "grid_points::write_marks",
        skip_serializing_if = "grid_points::no_marks"
    )]
    #[schemars(with = "grid_points::MarksSchema")]
    pub nodata: Vec<bool>,
    /// 双一次で補間する（false は双三次）。双一次では傾きも格子点の傾きの双一次補間
    pub linear: bool,
    /// 双三次の升目ごとの多項式の係数（[`GridSag::cells`]、初めて評価するときに作る）。値・微分・nodata を
    /// 書き換えたら [`GridCells::default`] に戻す（negate・mirror_x・fill_derivs は自分で戻す）
    #[serde(skip)]
    #[schemars(skip)]
    pub cells: GridCells,
}

/// [`GridSag`] の serde の読み直し用（確かめる前の値）。順番は GridSag の書き出しと同じ
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[schemars(rename = "GridSag")]
struct GridSagData {
    /// x の点の数
    nx: usize,
    /// y の点の数
    ny: usize,
    /// 格子の間隔 [mm]
    dx: f64,
    /// y の格子の間隔 [mm]
    dy: f64,
    /// 格子の中心の偏心 [mm]
    xdec: f64,
    /// 格子の中心の偏心 y [mm]
    ydec: f64,
    /// 点ごとの (z, ∂z/∂x, ∂z/∂y, ∂²z/∂x∂y)。並びは y の小さい行から、行の中は x の小さい点から
    /// （iy * nx + ix）。単位は mm。書き出すのは Base64 の形で、読むのは数の並びでもよい
    #[serde(deserialize_with = "grid_points::read_points")]
    #[schemars(with = "grid_points::PointsSchema")]
    z: Vec<[f64; 4]>,
    /// 値のない点（省けば無し）。書き出すのは Base64 の形で、読むのは真偽の並びでもよい
    #[serde(default, deserialize_with = "grid_points::read_marks")]
    #[schemars(with = "grid_points::MarksSchema")]
    nodata: Vec<bool>,
    /// 双一次で補間する（false は双三次）。双一次では傾きも格子点の傾きの双一次補間
    linear: bool,
}

impl TryFrom<GridSagData> for GridSag {
    type Error = String;
    fn try_from(d: GridSagData) -> Result<GridSag, String> {
        let g = GridSag {
            nx: d.nx,
            ny: d.ny,
            dx: d.dx,
            dy: d.dy,
            xdec: d.xdec,
            ydec: d.ydec,
            nodata: grid_points::trim_marks(d.nodata, d.z.len()),
            z: d.z,
            linear: d.linear,
            cells: GridCells::default(),
        };
        g.check()?;
        Ok(g)
    }
}

/// [`GridSag::cells`] の入れ物（比べる・写す・表示するときは中身を見ない）
#[derive(Clone, Default)]
pub struct GridCells(std::sync::OnceLock<std::sync::Arc<Vec<[f64; 16]>>>);

impl std::fmt::Debug for GridCells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GridCells")
    }
}

impl PartialEq for GridCells {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// [`GridSag::eval`] の光線の組の版（光線ごとの値は同じビット）。同じ光線の組で何度も呼ぶとき（ニュートン法の
/// 反復）のために光線ごとの升目の係数を控え、升目が前の呼び出しと同じ光線は係数を読み直さない
pub(crate) struct GridLanes<'a, V: Lanes> {
    g: &'a GridSag,
    /// 光線ごとの控えの升目の番号（−1 は未設定、−2 は格子の外）
    key: V,
    a: [V; 16],
}

impl<'a, V: Lanes> GridLanes<'a, V> {
    pub(crate) fn new(g: &'a GridSag) -> Self {
        GridLanes {
            g,
            key: V::splat(-1.0),
            a: [V::splat(0.0); 16],
        }
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(crate) fn eval(&mut self, x: V, y: V) -> (V, V, V) {
        let g = self.g;
        let nan = V::splat(f64::NAN);
        if g.nx < 2 || g.ny < 2 {
            return (nan, nan, nan);
        }
        if g.linear {
            let (mut z, mut zx, mut zy) = (nan, nan, nan);
            for i in 0..V::N {
                if let Some((a, ax, ay)) = g.eval(x[i], y[i]) {
                    z[i] = a;
                    zx[i] = ax;
                    zy[i] = ay;
                }
            }
            return (z, zx, zy);
        }
        let cells = g.cells();
        let zero = V::splat(0.0);
        // grid_cell と同じ演算を光線の組で（切り捨ては 0 以上で 2^52 を足して引く丸めと 1 の戻しで、floor と同じ値）
        let (nx, ny) = (g.nx, g.ny);
        let fx = (x - V::splat(g.xdec)) / V::splat(g.dx) + V::splat((nx - 1) as f64 / 2.0);
        let fy = (y - V::splat(g.ydec)) / V::splat(g.dy) + V::splat((ny - 1) as f64 / 2.0);
        let lim = |f: V, n: usize| f.ge(-1e-12) & f.le((n - 1) as f64 + 1e-12);
        let inside = lim(fx, nx) & lim(fy, ny);
        let cell = |f: V, n: usize| {
            let f = f.max0();
            let big = V::splat(4503599627370496.0);
            let r = (f + big) - big;
            let r = sel(r.gt(f), r - V::splat(1.0), r);
            let top = V::splat((n - 2) as f64);
            sel(r.gt(top), top, r)
        };
        let (ix, iy) = (cell(fx, nx), cell(fy, ny));
        let t = sel(inside, fx - ix, zero);
        let s = sel(inside, fy - iy, zero);
        let key = sel(inside, iy * V::splat((nx - 1) as f64) + ix, V::splat(-2.0));
        if key.ne(self.key).any() {
            for i in 0..V::N {
                let k = key[i];
                if k != self.key[i] {
                    if k >= 0.0 {
                        let c = &cells[k as usize];
                        for m in 0..16 {
                            self.a[m][i] = c[m];
                        }
                    } else {
                        // 格子の外は係数 0（値・傾き 0）
                        for m in 0..16 {
                            self.a[m][i] = 0.0;
                        }
                    }
                }
            }
            self.key = key;
        }
        let (z, zt, zs) = cell_poly(&self.a, t, s, V::splat(2.0), V::splat(3.0));
        (z, zt / V::splat(g.dx), zs / V::splat(g.dy))
    }
}

/// 升目の左下の格子点と升目の中の位置 (t, s)。格子の外なら None
#[cfg_attr(not(debug_assertions), inline(always))]
fn grid_cell(g: &GridSag, x: f64, y: f64) -> Option<(usize, usize, f64, f64)> {
    let (nx, ny) = (g.nx, g.ny);
    let fx = (x - g.xdec) / g.dx + (nx - 1) as f64 / 2.0;
    let fy = (y - g.ydec) / g.dy + (ny - 1) as f64 / 2.0;
    let lim = |f: f64, n: usize| f >= -1e-12 && f <= (n - 1) as f64 + 1e-12;
    if !(lim(fx, nx) && lim(fy, ny)) {
        return None;
    }
    // f ≥ −1e-12 なので、0 に向かう切り捨て（負は 0 に飽和）が floor して 0 以上にしたものと同じ
    // （floor は SSE2 だけの組み立てでは libm の呼び出しになり、光線ごとの評価で重い）
    let ix = (fx as usize).min(nx - 2);
    let iy = (fy as usize).min(ny - 2);
    Some((ix, iy, fx - ix as f64, fy - iy as f64))
}

/// 升目の係数の行 j（s^j の係数）の t の多項式と t の微分
#[cfg_attr(not(debug_assertions), inline(always))]
fn cell_row<V: Copy + std::ops::Add<Output = V> + std::ops::Mul<Output = V>>(
    a: &[V; 16],
    j: usize,
    t: V,
    two: V,
    three: V,
) -> (V, V) {
    let (a0, a1, a2, a3) = (a[j], a[4 + j], a[8 + j], a[12 + j]);
    (
        ((a3 * t + a2) * t + a1) * t + a0,
        (three * a3 * t + two * a2) * t + a1,
    )
}

/// 升目の係数 a（t^i s^j の係数が a[4 i + j]）の多項式の値と (∂/∂t, ∂/∂s)。足す順を決めておき、光線の組の版
/// （[`GridLanes::eval`]）と同じビットにする
#[cfg_attr(not(debug_assertions), inline(always))]
fn cell_poly<V: Copy + std::ops::Add<Output = V> + std::ops::Mul<Output = V>>(
    a: &[V; 16],
    t: V,
    s: V,
    two: V,
    three: V,
) -> (V, V, V) {
    let (r0, d0) = cell_row(a, 0, t, two, three);
    let (r1, d1) = cell_row(a, 1, t, two, three);
    let (r2, d2) = cell_row(a, 2, t, two, three);
    let (r3, d3) = cell_row(a, 3, t, two, three);
    let z = ((r3 * s + r2) * s + r1) * s + r0;
    let zt = ((d3 * s + d2) * s + d1) * s + d0;
    let zs = (three * r3 * s + two * r2) * s + r1;
    (z, zt, zs)
}

impl GridSag {
    /// 面を z について裏返す（z → −z）: 値と微分の符号を全部変える
    pub fn negate(&mut self) {
        self.cells = GridCells::default();
        for p in &mut self.z {
            p.iter_mut().for_each(|a| *a = -*a);
        }
    }

    /// 面を x について裏返す（z(x, y) → z(−x, y)）: 各行の点の並びを逆にし、∂z/∂x・∂²z/∂x∂y の符号を変える。
    /// 中心の偏心 x も符号を変える
    pub fn mirror_x(&mut self) {
        self.cells = GridCells::default();
        let nx = self.nx;
        if nx > 0 {
            for row in self.z.chunks_mut(nx) {
                row.reverse();
                for p in row {
                    p[1] = -p[1];
                    p[3] = -p[3];
                }
            }
            for row in self.nodata.chunks_mut(nx) {
                row.reverse();
            }
        }
        self.xdec = -self.xdec;
    }
    /// 双三次の升目ごとの多項式の係数（t^i s^j の係数が [4 i + j]、t・s は升目の中の 0〜1 の位置）。格子点の値と
    /// 微分（間隔を掛けて t・s の微分にしたもの）から、3 次のエルミート補間をテンソル積の形で展開する。
    /// 値のない点に掛かる升目は NaN
    pub fn cells(&self) -> &[[f64; 16]] {
        self.cells.0.get_or_init(|| {
            let (nx, ny) = (self.nx, self.ny);
            if nx < 2 || ny < 2 {
                return std::sync::Arc::new(Vec::new());
            }
            // エルミートの基底を t の冪に直す行列（[f(0), f(1), f'(0), f'(1)] → [1, t, t², t³] の係数）
            const M: [[f64; 4]; 4] = [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [-3.0, 3.0, -2.0, -1.0],
                [2.0, -2.0, 1.0, 1.0],
            ];
            let mut out = Vec::with_capacity((nx - 1) * (ny - 1));
            for iy in 0..ny - 1 {
                for ix in 0..nx - 1 {
                    let at = |a: usize, b: usize| (iy + b) * nx + ix + a;
                    if [at(0, 0), at(1, 0), at(0, 1), at(1, 1)]
                        .iter()
                        .any(|&k| self.nodata[k])
                    {
                        out.push([f64::NAN; 16]);
                        continue;
                    }
                    let p = |a: usize, b: usize| self.z[at(a, b)];
                    // F[r][c]: r は t の向きの [f(0), f(1), f'(0), f'(1)]、c は s の向きの同じ並び
                    let mut f = [[0.0; 4]; 4];
                    for a in 0..2 {
                        for b in 0..2 {
                            let q = p(a, b);
                            f[a][b] = q[0];
                            f[a][2 + b] = q[2] * self.dy;
                            f[2 + a][b] = q[1] * self.dx;
                            f[2 + a][2 + b] = q[3] * self.dx * self.dy;
                        }
                    }
                    // A = M F Mᵀ
                    let mut mf = [[0.0; 4]; 4];
                    for i in 0..4 {
                        for c in 0..4 {
                            mf[i][c] = (0..4).map(|r| M[i][r] * f[r][c]).sum();
                        }
                    }
                    let mut a = [0.0; 16];
                    for i in 0..4 {
                        for j in 0..4 {
                            a[4 * i + j] = (0..4).map(|c| mf[i][c] * M[j][c]).sum();
                        }
                    }
                    out.push(a);
                }
            }
            std::sync::Arc::new(out)
        })
    }

    /// 格子の値と (∂/∂x, ∂/∂y)。格子の外は 0（OpticStudio と同じ）、値のない点に掛かる升目は None
    pub fn eval(&self, x: f64, y: f64) -> Option<(f64, f64, f64)> {
        let (nx, ny) = (self.nx, self.ny);
        if nx < 2 || ny < 2 {
            return None;
        }
        let Some((ix, iy, t, s)) = grid_cell(self, x, y) else {
            return Some((0.0, 0.0, 0.0));
        };
        if self.linear {
            let at = |i: usize, j: usize| j * nx + i;
            let idx = [
                at(ix, iy),
                at(ix + 1, iy),
                at(ix, iy + 1),
                at(ix + 1, iy + 1),
            ];
            if idx.iter().any(|&k| self.nodata[k]) {
                return None;
            }
            let p = idx.map(|k| self.z[k]);
            // 双一次: 矢高は z の、傾きは格子点の ∂z/∂x・∂z/∂y の双一次補間（OpticStudio 26.1 と同じ。矢高の
            // 微分ではないので、矢高と傾きは厳密には合わない。OpticStudio との照合で G2 の方向が 3e-13 で一致）
            let bl = |c: usize| {
                p[0][c] * (1.0 - t) * (1.0 - s)
                    + p[1][c] * t * (1.0 - s)
                    + p[2][c] * (1.0 - t) * s
                    + p[3][c] * t * s
            };
            return Some((bl(0), bl(1), bl(2)));
        }
        let a = &self.cells()[iy * (nx - 1) + ix];
        if a[0].is_nan() {
            return None;
        }
        let (z, zt, zs) = cell_poly(a, t, s, 2.0, 3.0);
        Some((z, zt / self.dx, zs / self.dy))
    }

    /// |x| ≤ hx・|y| ≤ hy に掛かる升目の補間の値の範囲 [最小, 最大]（0 を含む: 格子の外は 0）。双三次は升目ごとの多項式の
    /// Bernstein 係数の範囲で、補間の値は必ずこの中に入る（格子点の間の膨らみも含む）
    pub fn range(&self, hx: f64, hy: f64) -> [f64; 2] {
        let mut out = [0.0f64; 2];
        let (nx, ny) = (self.nx, self.ny);
        if nx < 2 || ny < 2 {
            return out;
        }
        let mut take = |z: f64| {
            if z.is_finite() {
                out = [out[0].min(z), out[1].max(z)];
            }
        };
        let near = |i: usize, n: usize, d: f64, dec: f64, h: f64| {
            let at = |i: usize| dec + (i as f64 - (n - 1) as f64 / 2.0) * d;
            let (a, b) = (at(i), at(i + 1));
            a.min(b) <= h && a.max(b) >= -h
        };
        let cells: &[[f64; 16]] = if self.linear { &[] } else { self.cells() };
        // 冪の係数 → Bernstein 係数（1 次元）
        let bern = |a: [f64; 4]| {
            [
                a[0],
                a[0] + a[1] / 3.0,
                a[0] + (2.0 * a[1] + a[2]) / 3.0,
                a[0] + a[1] + a[2] + a[3],
            ]
        };
        for iy in (0..ny - 1).filter(|&i| near(i, ny, self.dy, self.ydec, hy)) {
            for ix in (0..nx - 1).filter(|&i| near(i, nx, self.dx, self.xdec, hx)) {
                if let Some(a) = cells.get(iy * (nx - 1) + ix) {
                    // 行（t の冪）ごとに s の向きを直してから、列ごとに t の向きを直す
                    let r = [0, 1, 2, 3]
                        .map(|i| bern([a[4 * i], a[4 * i + 1], a[4 * i + 2], a[4 * i + 3]]));
                    for j in 0..4 {
                        bern([r[0][j], r[1][j], r[2][j], r[3][j]])
                            .into_iter()
                            .for_each(&mut take);
                    }
                } else {
                    for k in [0, 1, nx, nx + 1] {
                        let k = iy * nx + ix + k;
                        if !self.nodata[k] {
                            take(self.z[k][0]);
                        }
                    }
                }
            }
        }
        out
    }

    /// 評価できる格子か: 点は縦横 2 つ以上、間隔は正、値と「値のない点」の印は点の数だけ、値は有限
    /// （値のない点の値は見ない）
    pub fn check(&self) -> Result<(), String> {
        let (nx, ny) = (self.nx, self.ny);
        if nx < 2 || ny < 2 {
            return Err(format!("Grid Sag grid {nx}×{ny} (at least 2×2 points)"));
        }
        let (z, nodata) = (self.z.len(), self.nodata.len());
        if nx.checked_mul(ny) != Some(z) || nodata != z {
            return Err(format!(
                "Grid Sag grid {nx}×{ny} has {z} points and {nodata} nodata flags"
            ));
        }
        let (dx, dy) = (self.dx, self.dy);
        let ok = |d: f64| d > 0.0 && d.is_finite();
        if !(ok(dx) && ok(dy)) {
            return Err(format!(
                "Grid Sag grid spacing {dx} {dy} (must be positive)"
            ));
        }
        let bad = |(p, &no): (&[f64; 4], &bool)| !no && p.iter().any(|v| !v.is_finite());
        if let Some(k) = self.z.iter().zip(&self.nodata).position(bad) {
            return Err(format!(
                "Grid Sag grid: point {} of row {} is not finite",
                k % nx,
                k / nx
            ));
        }
        if !(self.xdec.is_finite() && self.ydec.is_finite()) {
            return Err("Grid Sag grid: the decenter is not finite".into());
        }
        Ok(())
    }

    /// OpticStudio の .DAT（1 行目 `nx ny delx dely unitflag xdec ydec`、続いて点ごとに
    /// `z dz/dx dz/dy d2z/dxdy nodata`。上の行（+y）から、行の中は −x から）を読む。
    /// 単位（0 mm・1 cm・2 inch・3 m）は mm に直す
    pub fn from_dat(text: &str) -> crate::Result<GridSag> {
        let mut lines = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('!'));
        let head: Vec<f64> = lines
            .next()
            .ok_or("empty file")?
            .split_whitespace()
            .map(|v| v.parse::<f64>().map_err(|e| format!("{v}: {e}")))
            .collect::<Result<_, _>>()?;
        if head.len() < 4 {
            return Err("line 1 must be nx ny delx dely unitflag xdec ydec".into());
        }
        // 点の数は 1〜2^24 の整数（負・小数・巨大な値で確保があふれない）
        let count = |v: f64, what: &str| -> crate::Result<usize> {
            if v.fract() == 0.0 && (1.0..=16_777_216.0).contains(&v) {
                Ok(v as usize)
            } else {
                Err(format!("{what} {v} must be an integer 1 to 16777216").into())
            }
        };
        let (nx, ny) = (count(head[0], "nx")?, count(head[1], "ny")?);
        if nx * ny > 16_777_216 {
            return Err(format!("too many points {nx}×{ny} (up to 16777216)").into());
        }
        let unit = head.get(4).copied().unwrap_or(0.0) as i32;
        let sc = match unit {
            0 => 1.0,
            1 => 10.0,
            2 => 25.4,
            3 => 1000.0,
            u => return Err(format!("unit number {u}").into()),
        };
        let mut z = vec![[0.0; 4]; nx * ny];
        let mut nodata = vec![false; nx * ny];
        for r in 0..nx * ny {
            let l = lines
                .next()
                .ok_or_else(|| format!("too few points ({r} / {})", nx * ny))?;
            let v: Vec<f64> = l
                .split_whitespace()
                .map(|v| v.parse::<f64>().map_err(|e| format!("{v}: {e}")))
                .collect::<Result<_, _>>()?;
            let (row, ix) = (r / nx, r % nx);
            let k = (ny - 1 - row) * nx + ix;
            let g = |i: usize| v.get(i).copied().unwrap_or(0.0);
            z[k] = [g(0) * sc, g(1), g(2), g(3) / sc];
            nodata[k] = g(4) != 0.0;
            // 値のない点の値は使わない。隣の点の傾きを差分で作るときに広がらないように、有限でない値は 0 に
            if nodata[k] {
                z[k] = z[k].map(|v| if v.is_finite() { v } else { 0.0 });
            }
        }
        let mut g = GridSag {
            nx,
            ny,
            dx: head[2] * sc,
            dy: head[3] * sc,
            xdec: head.get(5).copied().unwrap_or(0.0) * sc,
            ydec: head.get(6).copied().unwrap_or(0.0) * sc,
            z,
            nodata,
            linear: false,
            cells: GridCells::default(),
        };
        if g.z
            .iter()
            .all(|p| p[1] == 0.0 && p[2] == 0.0 && p[3] == 0.0)
        {
            g.fill_derivs();
        }
        g.check()?;
        Ok(g)
    }

    /// 微分を矢高の差分で求める（.DAT に微分がないとき。OpticStudio と同じく numpy.gradient の形:
    /// 内側は中心差分、端は片側の 1 次差分。∂²z/∂x∂y は ∂z/∂x の y 方向の差分）
    pub fn fill_derivs(&mut self) {
        self.cells = GridCells::default();
        let (nx, ny) = (self.nx, self.ny);
        let grad = |f: &dyn Fn(usize) -> f64, n: usize, h: f64, i: usize| -> f64 {
            if n < 2 {
                0.0
            } else if i == 0 {
                (f(1) - f(0)) / h
            } else if i == n - 1 {
                (f(n - 1) - f(n - 2)) / h
            } else {
                (f(i + 1) - f(i - 1)) / (2.0 * h)
            }
        };
        let z: Vec<f64> = self.z.iter().map(|p| p[0]).collect();
        let mut zx = vec![0.0; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                zx[j * nx + i] = grad(&|k| z[j * nx + k], nx, self.dx, i);
                self.z[j * nx + i][2] = grad(&|k| z[k * nx + i], ny, self.dy, j);
            }
        }
        for j in 0..ny {
            for i in 0..nx {
                self.z[j * nx + i][1] = zx[j * nx + i];
                self.z[j * nx + i][3] = grad(&|k| zx[k * nx + i], ny, self.dy, j);
            }
        }
    }
}

/// 回転対称でない矢高の面タイプか（[`crate::shape::Shape::is_freeform`]。面の値によらない）
pub fn is_freeform(t: SurfType) -> bool {
    Surface {
        form: crate::surface::Form::of(t),
        ..Default::default()
    }
    .shape()
    .is_freeform()
}

/// 面の矢高と (∂z/∂x, ∂z/∂y)（面の局所座標）。面の外（基準の面の平方根が負、値のない格子点）は NaN。
/// 形どおり（[`crate::shape::Shape::sag`]、追跡と同じ形）: トロイダル面は x・y の曲線、Cylinder Fresnel は y だけの
/// 基板、Fresnel・理想レンズ・Jones などは頂点の平面（Fresnel の曲率は屈折の傾きだけで、面は平らな基板）。
/// 以前は回転対称でない面のほかを c・k・asph の偶数次非球面として求めていた
pub fn sag_xy(d: &Surface, x: f64, y: f64) -> (f64, f64, f64) {
    d.shape().sag(x, y)
}

/// 基準の二次曲面（c・k）との交点までの距離（頂点面上か、頂点面にほぼ沿う光線では頂点に最も近い点の pl から方向 kl に）。
/// 交わらなければ 0
fn conic_isect(c: f64, k: f64, pl: V3, kl: V3, sig: f64) -> f64 {
    if c == 0.0 {
        return 0.0;
    }
    let mut ff = c * (pl[0] * pl[0] + pl[1] * pl[1]);
    let mut gg = kl[2] - c * (pl[0] * kl[0] + pl[1] * kl[1]);
    let aa = c * (kl[0] * kl[0] + kl[1] * kl[1] + (1.0 + k) * kl[2] * kl[2]);
    if crate::shape::is_grazing(kl) {
        let kz = pl[2] * (1.0 + k) * c;
        ff += kz * pl[2] - 2.0 * pl[2];
        gg -= kz * kl[2];
    }
    let disc = gg * gg - aa * ff;
    if disc >= 0.0 {
        let s = crate::shape::conic_root(ff, gg, aa, disc, sig);
        if s.is_finite() {
            return s;
        }
    }
    0.0
}

/// 形 f(x, y) = (z, ∂z/∂x, ∂z/∂y) の面との交点までの距離（pl から方向 kl に）。
/// 初期値は二次曲面（c・k）との交点（[`conic_isect`]）、その後ニュートン法。収束しなければ true も返す
pub(crate) fn isect_with(
    c: f64,
    k: f64,
    pl: V3,
    kl: V3,
    sig: f64,
    f: impl Fn(f64, f64) -> (f64, f64, f64),
) -> (f64, bool) {
    isect_from(conic_isect(c, k, pl, kl, sig), pl, kl, f)
}

/// [`isect_with`] の、初期値 s から始める反復
pub(crate) fn isect_from(
    mut s: f64,
    pl: V3,
    kl: V3,
    f: impl Fn(f64, f64) -> (f64, f64, f64),
) -> (f64, bool) {
    let mut ok = false;
    for _ in 0..60 {
        let q = add(pl, scale(kl, s));
        let (z, zx, zy) = f(q[0], q[1]);
        let ds = (q[2] - z) / (kl[2] - zx * kl[0] - zy * kl[1]);
        s -= ds;
        ok = crate::trace::newton_done(ds, s, z);
        if !(ds.abs() > crate::trace::newton_tol(s, z)) {
            break;
        }
    }
    (s, !ok)
}
