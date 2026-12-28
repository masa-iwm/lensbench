//! 射影方式: 画角 θ と理想の像高 h の関係 h = f·g(θ)。システムの設定（[`crate::system::Prescription::projection`]）と、
//! 面のモデル `ideal_mapping`（[`crate::usersurf`]）が同じ式を使う

use crate::pchip::Pchip;
use crate::{invalid, Result};
use std::f64::consts::{FRAC_PI_2, PI};

/// 射影方式。JSON は `"tan"`・`"theta"`・`"sin"`・`"equisolid"`・`"stereographic"`・`{"poly": [c₁, c₂, …]}`・
/// `{"table": {"theta_deg": […], "ratio": […]}}`
#[derive(
    Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    /// h = f tan θ（中心射影。90° まで）
    #[default]
    Tan,
    /// h = f θ（等距離射影）
    Theta,
    /// h = f sin θ（正射影。90° まで）
    Sin,
    /// h = 2 f sin(θ/2)（等立体角射影）
    Equisolid,
    /// h = 2 f tan(θ/2)（立体射影）
    Stereographic,
    /// h = f (θ + c₁ θ³ + c₂ θ⁵ + …)（θ は rad）の c₁, c₂, …
    Poly(Vec<f64>),
    /// h/f の表
    Table(ProjectionTable),
}

/// 画角と h/f の表。間は区分 3 次（PCHIP）で補間する
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "ProjectionTableSpec", into = "ProjectionTableSpec")]
pub struct ProjectionTable(Pchip);

/// [`ProjectionTable`] の書き出しの形
#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProjectionTableSpec {
    /// 画角 [deg]（0 から増える）
    theta_deg: Vec<f64>,
    /// 像高と焦点距離の比 h/f（0 から増える）
    ratio: Vec<f64>,
}

impl TryFrom<ProjectionTableSpec> for ProjectionTable {
    type Error = crate::Error;
    fn try_from(s: ProjectionTableSpec) -> Result<Self> {
        let Some(t) = Pchip::new(s.theta_deg, s.ratio) else {
            invalid!("projection table: theta_deg and ratio need 2 or more finite values of the same length, with theta_deg ascending");
        };
        Ok(ProjectionTable(t))
    }
}

impl From<ProjectionTable> for ProjectionTableSpec {
    fn from(t: ProjectionTable) -> Self {
        let (x, y) = t.0.points();
        ProjectionTableSpec {
            theta_deg: x.to_vec(),
            ratio: y.to_vec(),
        }
    }
}

impl schemars::JsonSchema for ProjectionTable {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ProjectionTable".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        ProjectionTableSpec::json_schema(g)
    }
}

impl ProjectionTable {
    /// 補間の表から（x は画角 [deg]）
    pub(crate) fn of(t: Pchip) -> ProjectionTable {
        ProjectionTable(t)
    }

    /// 点の並び（画角 [deg], h/f）から
    pub fn new(points: &[[f64; 2]]) -> Result<ProjectionTable> {
        ProjectionTableSpec {
            theta_deg: points.iter().map(|p| p[0]).collect(),
            ratio: points.iter().map(|p| p[1]).collect(),
        }
        .try_into()
    }

    /// 点の並び（画角 [deg], h/f）
    pub fn points(&self) -> Vec<[f64; 2]> {
        let (x, y) = self.0.points();
        x.iter().zip(y).map(|(&x, &y)| [x, y]).collect()
    }

    /// 画角 0 での傾き [1/rad]
    pub(crate) fn slope0(&self) -> f64 {
        self.0.start_slope().to_degrees()
    }
}

/// 範囲の端の余裕（相対）。端の視野は、度・方向余弦・像高との往復の丸めで端をわずかに超えるので、端とみなす
const EDGE: f64 = 1e-9;

/// 端 max までの値。端を丸めの分だけ超えた値は端にする（超えていれば None）
fn within(v: f64, max: f64) -> Option<f64> {
    (v >= 0.0 && v <= max * (1.0 + EDGE)).then(|| v.min(max))
}

/// 多項式の g′(θ) の符号を見る刻み [rad]
const POLY_STEP: f64 = PI / 180.0;

impl Projection {
    /// 名前だけで書ける方式（JSON の名前は [`Projection::key`]）
    pub const NAMED: [Projection; 5] = [
        Projection::Tan,
        Projection::Theta,
        Projection::Sin,
        Projection::Equisolid,
        Projection::Stereographic,
    ];

    /// JSON の名前（多項式と表はオブジェクトの鍵）
    pub fn key(&self) -> &'static str {
        match self {
            Projection::Tan => "tan",
            Projection::Theta => "theta",
            Projection::Sin => "sin",
            Projection::Equisolid => "equisolid",
            Projection::Stereographic => "stereographic",
            Projection::Poly(_) => "poly",
            Projection::Table(_) => "table",
        }
    }

    /// 名前だけで書ける方式 `key` の式（ほかの名前は None）
    pub fn formula_of(key: &str) -> Option<&'static str> {
        let mut all = Self::NAMED.iter();
        all.find(|p| p.key() == key).map(Projection::formula)
    }

    /// 式の文字（文と図の見出し用）
    pub fn formula(&self) -> &'static str {
        match self {
            Projection::Tan => "f tan θ",
            Projection::Theta => "f θ",
            Projection::Sin => "f sin θ",
            Projection::Equisolid => "2f sin(θ/2)",
            Projection::Stereographic => "2f tan(θ/2)",
            Projection::Poly(_) => "f (θ + c₁θ³ + …)",
            Projection::Table(_) => "h/f table",
        }
    }

    /// この方式の理想の像高（視野の種類・システムの数の「近軸像高」）の名前。英語の訳の鍵
    pub fn image_height_name(&self) -> &'static str {
        match self {
            Projection::Tan => "Paraxial image height",
            Projection::Theta => "Ideal image height (f θ)",
            Projection::Sin => "Ideal image height (f sin θ)",
            Projection::Equisolid => "Ideal image height (2f sin(θ/2))",
            Projection::Stereographic => "Ideal image height (2f tan(θ/2))",
            Projection::Poly(_) => "Ideal image height (polynomial)",
            Projection::Table(_) => "Ideal image height (table)",
        }
    }

    pub fn is_tan(&self) -> bool {
        *self == Projection::Tan
    }

    /// 使える値か（多項式の係数、表の並び）
    pub fn check(&self) -> Result<()> {
        match self {
            Projection::Poly(c) if !c.iter().all(|a| a.is_finite()) => {
                invalid!("projection poly: the coefficients must be finite");
            }
            Projection::Table(t) => {
                let (x, y) = t.0.points();
                if x[0] != 0.0 || y[0] != 0.0 || x[x.len() - 1] > 180.0 {
                    invalid!("projection table: it must start at θ = 0, h/f = 0 and end at 180° or below");
                }
                if y.windows(2).any(|w| !(w[1] > w[0])) {
                    invalid!("projection table: ratio must be ascending");
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 式の値 g(θ)（θ は rad。使える範囲は見ない。表の外は None）
    pub(crate) fn raw(&self, th: f64) -> Option<f64> {
        Some(match self {
            Projection::Tan => th.tan(),
            Projection::Theta => th,
            Projection::Sin => th.sin(),
            Projection::Equisolid => 2.0 * (th / 2.0).sin(),
            Projection::Stereographic => 2.0 * (th / 2.0).tan(),
            Projection::Poly(c) => {
                let t2 = th * th;
                let (mut s, mut p) = (th, th);
                for a in c {
                    p *= t2;
                    s += a * p;
                }
                s
            }
            Projection::Table(t) => t.0.eval(th.to_degrees())?,
        })
    }

    /// 多項式の g′(θ)
    fn poly_slope(c: &[f64], th: f64) -> f64 {
        let t2 = th * th;
        let (mut s, mut p) = (1.0, 1.0);
        for (i, a) in c.iter().enumerate() {
            p *= t2;
            s += (2 * i + 3) as f64 * a * p;
        }
        s
    }

    /// g が増え続ける画角の上限 [rad]
    pub fn max_angle(&self) -> f64 {
        match self {
            Projection::Tan | Projection::Sin => FRAC_PI_2,
            Projection::Theta | Projection::Equisolid | Projection::Stereographic => PI,
            Projection::Poly(c) => {
                let up = |t: f64| Self::poly_slope(c, t) > 0.0;
                let steps = (PI / POLY_STEP).round() as usize;
                match (1..=steps).find(|&k| !up(k as f64 * POLY_STEP)) {
                    None => PI,
                    Some(k) => bisect((k - 1) as f64 * POLY_STEP, k as f64 * POLY_STEP, up),
                }
            }
            Projection::Table(t) => {
                let x = t.0.points().0;
                x[x.len() - 1].to_radians()
            }
        }
    }

    /// 画角 θ [rad]（0 以上）の h/f。射影で表せない画角は None
    pub fn ratio(&self, th: f64) -> Option<f64> {
        let th = within(th, self.max_angle())?;
        // tan θ・tan(θ/2) は上限で無限大
        if th >= self.max_angle() && matches!(self, Projection::Tan | Projection::Stereographic) {
            return None;
        }
        // 表の終わりの角度は rad と度の往復で最後の桁がずれる
        self.raw(th).or_else(|| self.max_ratio())
    }

    /// 表せる h/f の上限（tan・stereographic は上限が無いので None）
    pub fn max_ratio(&self) -> Option<f64> {
        match self {
            Projection::Tan | Projection::Stereographic => None,
            Projection::Table(t) => t.0.points().1.last().copied(),
            _ => self.raw(self.max_angle()),
        }
    }

    /// h/f = r（0 以上）の画角 θ [rad]。表せない高さは None
    pub fn angle(&self, r: f64) -> Option<f64> {
        let r = within(r, self.max_ratio().unwrap_or(f64::MAX))?;
        Some(match self {
            Projection::Tan => r.atan(),
            Projection::Theta => r,
            Projection::Sin => r.asin(),
            Projection::Equisolid => 2.0 * (r / 2.0).asin(),
            Projection::Stereographic => 2.0 * (r / 2.0).atan(),
            Projection::Poly(_) | Projection::Table(_) => bisect(0.0, self.max_angle(), |t| {
                self.raw(t).is_some_and(|g| g < r)
            }),
        })
    }
}

/// low では成り立ち high では成り立たない条件の境（倍精度で分けられなくなるまで二分する）
fn bisect(mut low: f64, mut high: f64, holds: impl Fn(f64) -> bool) -> f64 {
    loop {
        let m = 0.5 * (low + high);
        if m <= low || m >= high {
            return high;
        }
        if holds(m) {
            low = m;
        } else {
            high = m;
        }
    }
}
