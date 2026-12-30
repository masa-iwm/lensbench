//! 位相で回折する面の位相（[`Diffraction`]）: Binary 2・Binary 1・回折格子・利用者定義の形の面の位相。
//!
//! 位相 Φ(x, y) [rad] は面の局所座標 x・y の関数で、面が曲がっていても x・y で測る（溝の間隔は頂点の接平面に投影した間隔）。
//! 面を通る光線の光路長に (λ/2π) Φ を足し、n′k′ の接線成分に (λ/2π) ∇Φ の接平面への射影を足す。屈折でも反射でも、
//! 光が −z へ進む所でも同じ符号（OpticStudio 26.1 の実測と同じ）。追跡は [`crate::batch`] の `diffract_step` の 1 か所

use crate::biconic::{XyPoly, MAX_TERMS};
use crate::param::Kind;
use crate::surface::{Binary2, Surface};
use crate::usershape::UserShape;
use std::sync::Arc;

/// 回折格子: 溝は面の局所 x に平行で、溝の間隔は y について一定。位相 Φ = 2π · order · lines_per_mm · y
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Grating {
    /// 溝の密度 [本/mm]
    pub lines_per_mm: f64,
    /// 回折次数（+1 は光線を +y へ曲げる）
    #[serde(default = "first")]
    pub order: f64,
}

fn first() -> f64 {
    1.0
}

impl Default for Grating {
    fn default() -> Self {
        Grating {
            lines_per_mm: 0.0,
            order: 1.0,
        }
    }
}

impl Grating {
    /// 位相 [rad] と (∂Φ/∂x, ∂Φ/∂y)
    pub fn phase(&self, y: f64) -> (f64, f64, f64) {
        let g = std::f64::consts::TAU * self.order * self.lines_per_mm;
        (g * y, 0.0, g)
    }
}

/// Binary 1 の位相 Φ = order · Σ a_ij (x/N)^i (y/N)^j（係数の単位は rad）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Binary1 {
    /// 回折次数 M
    #[serde(default = "first")]
    pub order: f64,
    /// 位相の多項式（係数 a は rad）
    pub poly: XyPoly,
}

impl Binary1 {
    /// 位相 [rad] と (∂Φ/∂x, ∂Φ/∂y)
    pub fn phase(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (p, px, py) = self.poly.eval(x, y);
        (self.order * p, self.order * px, self.order * py)
    }
}

/// 面の位相（[`Surface::diffraction`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Diffraction<'a> {
    Binary2(&'a Binary2),
    Binary1(&'a Binary1),
    Grating(Grating),
    /// 利用者定義の形の面が足す位相
    User(&'a UserShape),
}

impl Diffraction<'_> {
    /// 位相 [rad] と (∂Φ/∂x, ∂Φ/∂y)。求まらない点の位相は NaN
    pub fn phase(&self, x: f64, y: f64) -> (f64, f64, f64) {
        match self {
            Diffraction::Binary2(b) => b.phase(x, y),
            Diffraction::Binary1(b) => b.phase(x, y),
            Diffraction::Grating(g) => g.phase(y),
            Diffraction::User(u) => u.phase(x, y).unwrap_or((f64::NAN, 0.0, 0.0)),
        }
    }

    /// 位相が面の軸のまわりに回転対称か（値によらず種類で決める。Binary 1 は x² + y² の項だけでも否。ただし回折しない格子は対称）
    pub fn symmetric(&self) -> bool {
        match self {
            Diffraction::Binary2(_) => true,
            Diffraction::Grating(g) => g.order == 0.0 || g.lines_per_mm == 0.0,
            Diffraction::Binary1(_) | Diffraction::User(_) => false,
        }
    }

    /// 頂点での ∂²Φ/∂y²（`xs` なら ∂²Φ/∂x²）[rad/mm²]: 近軸の屈折力に当たる項。`semi` は面のクリア半径（利用者定義の
    /// 位相の差分の幅）。
    ///
    /// 位相の 1 次の項（回折格子の全部、Binary 1 の x・y）は近軸に入れない: 光軸は回折した向きに沿って続くとみなす
    /// （45° の鏡と同じ）。OpticStudio は回折格子では同じで、Binary 1 では 1 次の項を近軸の光線の角度に足す
    pub fn paraxial(&self, semi: f64, xs: bool) -> f64 {
        match self {
            Diffraction::Binary2(b) => {
                b.order * 2.0 * b.coef.first().copied().unwrap_or(0.0) / (b.norm * b.norm)
            }
            Diffraction::Binary1(b) => {
                let a = if xs {
                    b.poly.get(2, 0)
                } else {
                    b.poly.get(0, 2)
                };
                b.order * 2.0 * a / (b.poly.norm() * b.poly.norm())
            }
            Diffraction::Grating(_) => 0.0,
            Diffraction::User(u) => {
                let h = crate::usershape::paraxial_step(semi);
                if xs {
                    u.paraxial_dphi_x(h)
                } else {
                    u.paraxial_dphi(h)
                }
            }
        }
    }
}

impl Surface {
    /// 回折の面の値 kind（溝の密度・次数・位相の係数）。この面が持たない値は None
    pub fn phase_param(&self, kind: Kind) -> Option<f64> {
        match kind {
            Kind::Lines => self.grating().map(|g| g.lines_per_mm),
            Kind::Order => (self.grating().map(|g| g.order))
                .or_else(|| self.bin1().map(|b| b.order))
                .or_else(|| self.bin2().map(|b| b.order)),
            Kind::Phase(k) if usize::from(k) < MAX_TERMS => {
                let c = self.bin1()?.poly.coef();
                Some(c.get(usize::from(k)).copied().unwrap_or(0.0))
            }
            _ => None,
        }
    }

    /// 回折の面の値 kind を v に。この面が持たない値なら false
    pub fn set_phase_param(&mut self, kind: Kind, v: f64) -> bool {
        if self.phase_param(kind).is_none() {
            return false;
        }
        if let Some(g) = self.grating_mut() {
            match kind {
                Kind::Lines => g.lines_per_mm = v,
                _ => g.order = v,
            }
        } else if let Some(b) = self.bin1_mut().and_then(|b| b.as_mut()) {
            match kind {
                Kind::Phase(k) => Arc::make_mut(b).poly.set(usize::from(k), v),
                _ => Arc::make_mut(b).order = v,
            }
        } else if let Some(b) = self.bin2_mut().and_then(|b| b.as_mut()) {
            Arc::make_mut(b).order = v;
        }
        true
    }

    /// 形のほかに、光線の曲げ方が軸のまわりに回転対称でないか: 後ろの GRIN の公差の項・形の傾き、回折の位相
    pub(crate) fn asymmetric_medium_or_phase(&self) -> bool {
        self.grin().is_some_and(|g| !g.symmetric())
            || self.diffraction().is_some_and(|p| !p.symmetric())
    }

    /// 面が光線に足す位相（回折しない面は None）
    #[inline]
    pub fn diffraction(&self) -> Option<Diffraction<'_>> {
        use crate::form::Form;
        match &self.form {
            Form::Binary2 { bin2, .. } => bin2.as_deref().map(Diffraction::Binary2),
            Form::Binary1 { bin1, .. } => bin1.as_deref().map(Diffraction::Binary1),
            Form::Grating { grating } => Some(Diffraction::Grating(*grating)),
            Form::UserShape { shape: Some(u) } if u.has_phase() => Some(Diffraction::User(u)),
            _ => None,
        }
    }
}
