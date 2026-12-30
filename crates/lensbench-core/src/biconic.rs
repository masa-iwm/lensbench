//! バイコーニック + XY 多項式の面（面の種類 [`crate::surface::SurfType::BiconicXy`]）。
//!
//! z = (cx x² + c y²) / (1 + √(1 − (1 + kx) cx² x² − (1 + k) c² y²)) + Σ a_ij (x/N)^i (y/N)^j
//!
//! - y の向きの曲率 c・円錐係数 k は面の値、x の向きの cx・kx は [`XSection`]。[`XSection`] の無い面は x も c・k
//!   （円錐面 + XY 多項式。c を変えると x の向きも一緒に変わる）
//! - 項だけの面・土台だけの面もこの種類。OpticStudio の Biconic（項なし）と Extended Polynomial（[`XSection`] なし）、
//!   アナモルフィック非球面（展開すると XY 多項式）を表せる
//!
//! 矢高と勾配は光線の組の式だけを書き、1 本ずつの評価は 1 本の組で呼ぶ（組の幅によらず同じビット）

use crate::batch::lanes::{sel, Lanes, One};
use crate::param::Kind;

/// XY 多項式の次数の上限（OpticStudio の Extended Polynomial の 230 項と同じ）
pub const MAX_DEGREE: u32 = 20;
/// XY 多項式の項の数の上限
pub const MAX_TERMS: usize = 230;

/// x の向きの断面の曲率 [1/mm] と円錐係数
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct XSection {
    /// x の向きの曲率 [1/mm]（0 は x の向きが平ら）
    pub c: f64,
    /// x の向きの円錐係数。省けば 0
    #[serde(default)]
    pub k: f64,
}

/// XY 多項式 Σ a_ij (x/N)^i (y/N)^j
///
/// 項の並びは次数の順、同じ次数の中は x の次数の大きい順（x, y, x², xy, y², …。[`term_index`]）。
/// serde では 0 でない項を `[i, j, a]` の並びで書く
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "XyData", into = "XyData")]
pub struct XyPoly {
    norm: f64,
    /// 項の係数 [mm]。末尾の 0 は持たない
    coef: Vec<f64>,
    rows: Rows,
}

/// [`XyPoly`] の serde の形
#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(rename = "XyPoly")]
#[serde(deny_unknown_fields)]
struct XyData {
    /// 正規化半径 N [mm]
    norm: f64,
    /// 項 [i, j, a]: a (x/N)^i (y/N)^j（a は mm、i + j は 1〜20）
    terms: Vec<(u32, u32, f64)>,
}

impl schemars::JsonSchema for XyPoly {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "XyPoly".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        XyData::json_schema(g)
    }
}

impl TryFrom<XyData> for XyPoly {
    type Error = String;
    fn try_from(d: XyData) -> Result<XyPoly, String> {
        XyPoly::from_terms(d.norm, &d.terms)
    }
}

impl From<XyPoly> for XyData {
    fn from(p: XyPoly) -> XyData {
        XyData {
            norm: p.norm,
            terms: p.terms().collect(),
        }
    }
}

/// 評価の順に並べた係数: y の次数ごとの、x のべきの多項式（低い次数から）
#[derive(Debug, Clone, PartialEq, Default)]
struct Rows {
    /// x の次数がどの項も偶数で、x² のべきで持っている
    even: bool,
    px: Vec<f64>,
    /// y の次数ごとの、px の中の終わり
    ends: Vec<u32>,
}

/// 項 x^i y^j の番号（0 から。i + j は 1 以上）
pub fn term_index(i: u32, j: u32) -> usize {
    let n = (i + j) as usize;
    n * (n + 1) / 2 - 1 + j as usize
}

/// 番号 k（0 から）の項の次数 (i, j)
pub fn term_powers(k: usize) -> (u32, u32) {
    let mut n = 1;
    while n * (n + 3) / 2 <= k {
        n += 1;
    }
    let j = k + 1 - n * (n + 1) / 2;
    ((n - j) as u32, j as u32)
}

/// m 番目だけが rp の、アナモルフィック係数の並び
fn only(m: usize, rp: [f64; 2]) -> Vec<[f64; 2]> {
    let mut v = vec![[0.0; 2]; m];
    v.push(rp);
    v
}

impl XyPoly {
    /// 係数の並び（[`term_index`] の順）から。正規化半径・係数が数でない、項が多すぎるときは誤り
    pub fn new(norm: f64, mut coef: Vec<f64>) -> Result<XyPoly, String> {
        if !(norm.is_finite() && norm > 0.0) {
            return Err(format!(
                "the normalization radius of the XY polynomial must be over 0 ({norm})"
            ));
        }
        while coef.last() == Some(&0.0) {
            coef.pop();
        }
        if coef.len() > MAX_TERMS {
            return Err(format!(
                "the XY polynomial has a term over degree {MAX_DEGREE}"
            ));
        }
        if let Some(k) = coef.iter().position(|a| !a.is_finite()) {
            let ((i, j), a) = (term_powers(k), coef[k]);
            return Err(format!("the coefficient of x^{i} y^{j} is {a}"));
        }
        let rows = Rows::of(&coef);
        Ok(XyPoly { norm, coef, rows })
    }

    /// 項 (i, j, a) の並びから
    pub fn from_terms(norm: f64, terms: &[(u32, u32, f64)]) -> Result<XyPoly, String> {
        let mut coef = Vec::new();
        let mut seen = [false; MAX_TERMS];
        for &(i, j, a) in terms {
            if i > MAX_DEGREE || j > MAX_DEGREE || !(1..=MAX_DEGREE).contains(&(i + j)) {
                return Err(format!(
                    "XY polynomial term x^{i} y^{j} (the degree is 1 to {MAX_DEGREE})"
                ));
            }
            let k = term_index(i, j);
            if std::mem::replace(&mut seen[k], true) {
                return Err(format!("XY polynomial term x^{i} y^{j} is written twice"));
            }
            if coef.len() <= k {
                coef.resize(k + 1, 0.0);
            }
            coef[k] = a;
        }
        XyPoly::new(norm, coef)
    }

    /// アナモルフィック非球面の係数から: [r, p] の並び（4・6・8・10 次の AR〜DR と AP〜DP）で、
    /// z = Σ r_n ((1 − p_n) x² + (1 + p_n) y²)^n（n = 2〜5。r_n は mm^(1−2n)）
    pub fn from_anamorphic(norm: f64, rp: &[[f64; 2]]) -> Result<XyPoly, String> {
        XyPoly::from_even_powers(norm, 2, rp)
    }

    /// 偶数次非球面の係数 a（r²・r⁴・… の順、[`Surface::asph`](crate::surface::Surface::asph)）と同じ形の項
    pub fn from_even_asph(norm: f64, a: &[f64]) -> Result<XyPoly, String> {
        let rp: Vec<[f64; 2]> = a.iter().map(|r| [*r, 0.0]).collect();
        XyPoly::from_even_powers(norm, 1, &rp)
    }

    /// Σ r_n ((1 − p_n) x² + (1 + p_n) y²)^n（rp は n = first からの [r, p]）を項に
    fn from_even_powers(norm: f64, first: u32, rp: &[[f64; 2]]) -> Result<XyPoly, String> {
        let mut coef = Vec::new();
        for (n, [r, p]) in (first..).zip(rp) {
            let mut choose = 1.0;
            for i in 0..=n {
                let at = term_index(2 * i, 2 * (n - i));
                coef.resize(coef.len().max(at + 1), 0.0);
                let shape = (1.0 - p).powi(i as i32) * (1.0 + p).powi((n - i) as i32);
                coef[at] = r * choose * shape * norm.powi(2 * n as i32);
                choose = choose * f64::from(n - i) / f64::from(i + 1);
            }
        }
        XyPoly::new(norm, coef)
    }

    /// [`XyPoly::from_anamorphic`] の逆（4〜10 次の [r, p]）。ほかの項があるか、その形で書けなければ None
    pub fn to_anamorphic(&self) -> Option<[[f64; 2]; 4]> {
        let rp: [Option<[f64; 2]>; 4] = std::array::from_fn(|m| {
            let n = m as u32 + 2;
            let get = |i: u32| self.get(2 * i, 2 * (n - i)) / self.norm.powi(2 * n as i32);
            let (x, y) = (get(n), get(0));
            let size = (0..=n).map(|i| get(i).abs()).fold(0.0, f64::max);
            if size == 0.0 {
                return Some([0.0, 0.0]);
            }
            let root = |v: f64| v.abs().powf(1.0 / f64::from(n));
            let p_of = |s: f64| {
                let (a, b) = (s * root(x), root(y));
                (b - a) / (a + b)
            };
            let r_of = |p: f64| match y.abs() > x.abs() {
                true => y / (1.0 + p).powi(n as i32),
                false => x / (1.0 - p).powi(n as i32),
            };
            [1.0, -1.0].iter().find_map(|&s| {
                let p = p_of(s);
                let r = r_of(p);
                let back = XyPoly::from_anamorphic(1.0, &only(m, [r, p])).ok()?;
                let same = |i| (back.get(2 * i, 2 * (n - i)) - get(i)).abs() <= 1e-9 * size;
                (0..=n).all(same).then_some([r, p])
            })
        });
        let [Some(a), Some(b), Some(c), Some(d)] = rp else {
            return None;
        };
        let even = |i: u32, j: u32| {
            i.is_multiple_of(2) && j.is_multiple_of(2) && (4..=10).contains(&(i + j))
        };
        self.terms()
            .all(|(i, j, _)| even(i, j))
            .then_some([a, b, c, d])
    }

    /// 正規化半径 N [mm]
    pub fn norm(&self) -> f64 {
        self.norm
    }

    /// 項の係数 [mm]（[`term_index`] の順、末尾の 0 は無い）
    pub fn coef(&self) -> &[f64] {
        &self.coef
    }

    /// 0 でない項 (i, j, a)
    pub fn terms(&self) -> impl Iterator<Item = (u32, u32, f64)> + '_ {
        (self.coef.iter().enumerate())
            .filter(|(_, a)| **a != 0.0)
            .map(|(k, &a)| {
                let (i, j) = term_powers(k);
                (i, j, a)
            })
    }

    /// 項 x^i y^j の係数
    pub fn get(&self, i: u32, j: u32) -> f64 {
        self.coef.get(term_index(i, j)).copied().unwrap_or(0.0)
    }

    /// 項の番号 k（[`term_index`]）の係数を a にする
    pub(crate) fn set(&mut self, k: usize, a: f64) {
        if self.coef.len() <= k {
            self.coef.resize(k + 1, 0.0);
        }
        self.coef[k] = a;
        while self.coef.last() == Some(&0.0) {
            self.coef.pop();
        }
        self.rows = Rows::of(&self.coef);
    }

    /// 項の番号 k の、係数 1 の値と (∂/∂x, ∂/∂y)
    fn term(&self, k: usize, x: f64, y: f64) -> [f64; 3] {
        let (i, j) = term_powers(k);
        let (u, v) = (x / self.norm, y / self.norm);
        let pow = |t: f64, n: u32| crate::jet::powi(t, n as i32);
        let slope = |t: f64, n: u32| match n {
            0 => 0.0,
            _ => f64::from(n) * pow(t, n - 1) / self.norm,
        };
        [
            pow(u, i) * pow(v, j),
            slope(u, i) * pow(v, j),
            pow(u, i) * slope(v, j),
        ]
    }

    fn map(&mut self, f: impl Fn(u32, f64) -> f64) {
        for (k, a) in self.coef.iter_mut().enumerate() {
            if *a != 0.0 {
                *a = f(term_powers(k).0, *a);
            }
        }
        self.rows = Rows::of(&self.coef);
    }

    /// 面を z について裏返す（z → −z）
    pub fn negate(&mut self) {
        self.map(|_, a| -a);
    }

    /// 面を x について裏返す（z(x, y) → z(−x, y)）: x の奇数次の項の符号を変える
    pub fn mirror_x(&mut self) {
        self.map(|i, a| if i.is_multiple_of(2) { a } else { -a });
    }

    /// 多項式の値と (∂/∂x, ∂/∂y) の光線の組の版。`NEED_Z = false` なら勾配だけ（値は 0）
    #[cfg_attr(not(debug_assertions), inline(always))]
    fn eval_l<V: Lanes, const NEED_Z: bool>(&self, x: V, y: V) -> (V, V, V) {
        let zero = V::splat(0.0);
        let (u, v) = (x / self.norm, y / self.norm);
        let w = if self.rows.even { u * u } else { u };
        // y のべきの Horner。行ごとに x のべきの Horner（値 p と微分 d）
        let (mut z, mut zu, mut zv) = (zero, zero, zero);
        let mut end = self.rows.px.len();
        for j in (0..self.rows.ends.len()).rev() {
            let start = match j {
                0 => 0,
                _ => self.rows.ends[j - 1] as usize,
            };
            let (mut p, mut d) = (zero, zero);
            for &c in self.rows.px[start..end].iter().rev() {
                d = d * w + p;
                p = p * w + c;
            }
            end = start;
            // 値 z は y の微分にも要るので、勾配だけのときは最後の行の分だけを省く
            zv = zv * v + z;
            if NEED_Z || j > 0 {
                z = z * v + p;
            }
            zu = zu * v + d;
        }
        if self.rows.even {
            zu = zu * u * 2.0;
        }
        (
            if NEED_Z { z } else { zero },
            zu / self.norm,
            zv / self.norm,
        )
    }

    /// 多項式の値と (∂/∂x, ∂/∂y)
    pub fn eval(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (z, zx, zy) = self.eval_l::<One, true>(One::splat(x), One::splat(y));
        (z[0], zx[0], zy[0])
    }
}

impl Rows {
    fn of(coef: &[f64]) -> Rows {
        let used = || (coef.iter().enumerate()).filter(|(_, a)| **a != 0.0);
        let even = used().all(|(k, _)| term_powers(k).0.is_multiple_of(2));
        let mut rows: Vec<Vec<f64>> = Vec::new();
        for (k, &a) in used() {
            let (i, j) = term_powers(k);
            let (i, j) = (if even { i / 2 } else { i } as usize, j as usize);
            if rows.len() <= j {
                rows.resize(j + 1, Vec::new());
            }
            if rows[j].len() <= i {
                rows[j].resize(i + 1, 0.0);
            }
            rows[j][i] = a;
        }
        let mut out = Rows {
            even,
            ..Default::default()
        };
        for r in rows {
            out.px.extend(r);
            out.ends.push(out.px.len() as u32);
        }
        out
    }
}

/// 面の形（[`crate::shape::Shape::BiconicXy`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiconicXy<'a> {
    /// y の向きの曲率・円錐係数
    pub c: f64,
    pub k: f64,
    /// x の向きの断面を別に持つ（持たなければ cx・kx は c・k と同じ値で、c・k を変えると一緒に変わる）
    pub own_x: bool,
    /// x の向きの曲率・円錐係数
    pub cx: f64,
    pub kx: f64,
    pub xy: Option<&'a XyPoly>,
}

impl BiconicXy<'_> {
    /// 土台も項も無い（頂点の平面）
    pub(crate) fn is_plane(&self) -> bool {
        self.c == 0.0 && self.cx == 0.0 && self.xy.is_none_or(|p| p.coef.is_empty())
    }

    /// 土台に近い二次曲面 cx x² + c y² + kz z² − 2z = 0 の (c, cx, kz)（交点の初めの値に使う。x・y の断面が同じなら
    /// 土台そのもの。違うときの z² の項は y の断面のもの、y に曲がらなければ x の断面のもの）
    pub(crate) fn quadric(&self) -> (f64, f64, f64) {
        let kz = if self.c != 0.0 {
            (1.0 + self.k) * self.c
        } else {
            (1.0 + self.kx) * self.cx
        };
        (self.c, self.cx, kz)
    }

    /// 近軸の曲率（(x の向き, y の向き)。x²・y² の項を含む）
    pub(crate) fn paraxial_curvs(&self) -> (f64, f64) {
        let of = |i, j| {
            self.xy
                .map_or(0.0, |p| 2.0 * p.get(i, j) / (p.norm * p.norm))
        };
        (self.cx + of(2, 0), self.c + of(0, 2))
    }

    /// 矢高と (∂z/∂x, ∂z/∂y) の光線の組の版。土台の外（平方根の中が負）は NaN、縁の上は勾配が有限でない。
    /// `NEED_Z = false` なら勾配だけ（矢高は使えない値）
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(crate) fn sag_l<V: Lanes, const NEED_Z: bool>(&self, x: V, y: V) -> (V, V, V) {
        let (ax, ay) = (
            (1.0 + self.kx) * self.cx * self.cx,
            (1.0 + self.k) * self.c * self.c,
        );
        let (x2, y2) = (x * x, y * y);
        let arg = V::splat(1.0) - x2 * ax - y2 * ay;
        let root = arg.max0().sqrt();
        let d = root + 1.0;
        let z = (x2 * self.cx + y2 * self.c) / d;
        let z = sel(arg.lt(-crate::shape::RIM), V::splat(f64::NAN), z);
        // ∂/∂x [(cx x² + c y²) / d]、d の微分は −ax x / root
        let zr = z / root;
        let zx = x * (zr * ax + 2.0 * self.cx) / d;
        let zy = y * (zr * ay + 2.0 * self.c) / d;
        match self.xy {
            Some(p) => {
                let (a, px, py) = p.eval_l::<V, NEED_Z>(x, y);
                (z + a, zx + px, zy + py)
            }
            None => (z, zx, zy),
        }
    }

    /// 形のパラメータ kind がこの形を変えるか
    pub(crate) fn takes(&self, kind: Kind) -> bool {
        match kind {
            Kind::Curv | Kind::Radius | Kind::Conic => true,
            Kind::CurvX | Kind::RadiusX | Kind::ConicX => self.own_x,
            Kind::Xy(k) => self.xy.is_some() && (k as usize) < MAX_TERMS,
            _ => false,
        }
    }

    /// 矢高と勾配 (z, ∂z/∂x, ∂z/∂y) の、形のパラメータ kind（[`BiconicXy::takes`] が真の物）による微分
    pub(crate) fn dsag(&self, kind: Kind, x: f64, y: f64) -> [f64; 3] {
        if let Kind::Xy(k) = kind {
            return self.xy.map_or([0.0; 3], |p| p.term(k as usize, x, y));
        }
        // u = cx x² + c y²、q = 1 − (1 + kx) cx² x² − (1 + k) c² y²、s = √q、D = 1 + s、z = u / D。
        // 変わる断面ごとに、u と q（とその勾配）の動きを足す
        let radius = matches!(kind, Kind::Radius | Kind::RadiusX);
        let conic = matches!(kind, Kind::Conic | Kind::ConicX);
        let of_x = matches!(kind, Kind::CurvX | Kind::RadiusX | Kind::ConicX);
        // 曲率 c・円錐係数 k の断面の、u と q の t² の係数の動き（t は x か y）
        let along = |c: f64, k: f64| {
            let (du, dq) = if conic {
                (0.0, -c * c)
            } else {
                (1.0, -2.0 * (1.0 + k) * c)
            };
            // 半径は dc/dR = −c²
            let f = if radius { -c * c } else { 1.0 };
            [du * f, dq * f]
        };
        let (cx, kx) = (self.cx, self.kx);
        let zero = [0.0; 2];
        let ux = if of_x || !self.own_x {
            along(cx, kx)
        } else {
            zero
        };
        let uy = if of_x { zero } else { along(self.c, self.k) };
        let (x2, y2) = (x * x, y * y);
        let u = cx * x2 + self.c * y2;
        let (ax, ay) = ((1.0 + kx) * cx * cx, (1.0 + self.k) * self.c * self.c);
        let s = (1.0 - ax * x2 - ay * y2).max(0.0).sqrt();
        let d = 1.0 + s;
        let du = ux[0] * x2 + uy[0] * y2;
        let ds = (ux[1] * x2 + uy[1] * y2) / (2.0 * s);
        let grad = |u1: f64, q1: f64, du1: f64, dq1: f64| {
            // u1・q1 は u・q の勾配、du1・dq1 はそのパラメータによる微分
            let s1 = q1 / (2.0 * s);
            let ds1 = (dq1 - 2.0 * s1 * ds) / (2.0 * s);
            (du1 - (u1 * ds + du * s1 + u * ds1) / d + 2.0 * u * s1 * ds / (d * d)) / d
        };
        [
            (du - u * ds / d) / d,
            grad(
                2.0 * cx * x,
                -2.0 * ax * x,
                2.0 * ux[0] * x,
                2.0 * ux[1] * x,
            ),
            grad(
                2.0 * self.c * y,
                -2.0 * ay * y,
                2.0 * uy[0] * y,
                2.0 * uy[1] * y,
            ),
        ]
    }

    /// 矢高と (∂z/∂x, ∂z/∂y)
    pub(crate) fn sag(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (z, zx, zy) = self.sag_l::<One, true>(One::splat(x), One::splat(y));
        (z[0], zx[0], zy[0])
    }
}
