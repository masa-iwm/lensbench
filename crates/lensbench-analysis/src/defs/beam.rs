//! 近軸ガウスビーム（Paraxial Gaussian Beam）

use lensbench_core::mem::{size, Load};
use lensbench_core::system::Section;
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::wave;
use super::{figs, figure_fns};
use crate::gauss;
use crate::registry::{Analysis, Cx, Meta};

/// ビームを追う断面
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// YZ 面（トロイダル面などは YZ 面の近軸の曲率）
    #[default]
    Y,
    /// XZ 面（トロイダル面は回転の曲率、円柱面は 0 で運ぶ）
    X,
}

/// 近軸ガウスビームの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct GaussParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Waist radius of the embedded Gaussian beam (1/e² intensity, in object space; the mixed-mode beam is √M² times larger)
    #[schemars(extend("x-min" = 0.0))]
    pub waist: f64,
    /// Distance from surface 1 to the waist (positive if the waist is after surface 1)
    pub surf1_to_waist: f64,
    /// M² factor of the beam (1 for a pure Gaussian)
    #[schemars(extend("x-min" = 1.0))]
    pub m2: f64,
    /// Cross section to trace (y or x)
    pub orientation: Orientation,
}

impl Default for GaussParams {
    fn default() -> Self {
        GaussParams {
            wave: None,
            waist: 0.5,
            surf1_to_waist: 0.0,
            m2: 1.0,
            orientation: Orientation::Y,
        }
    }
}

/// 近軸ガウスビームの 1 面（面の後の空間）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GaussRow {
    /// 面の番号
    pub surface: usize,
    /// 面の頂点でのビームの半径（1/e²、埋め込みのガウスビーム＝基本モード）
    #[serde(deserialize_with = "crate::nan::f")]
    pub size: f64,
    /// ウエストの半径（基本モード）
    #[serde(deserialize_with = "crate::nan::f")]
    pub waist: f64,
    /// ウエストから面の頂点までの距離（面の局所 z の向き。反射が偶数回なら、負は面がウエストより前＝ウエストはこの先）
    #[serde(deserialize_with = "crate::nan::f")]
    pub position: f64,
    /// 面の頂点での波面の曲率半径（面の局所 z の向き、反射が偶数回なら正は発散。ウエストの上なら null）
    pub radius: Option<f64>,
    /// 広がり角の半角 [rad]（媒質の中、基本モード）
    #[serde(deserialize_with = "crate::nan::f")]
    pub divergence: f64,
    /// M² の混合モードのビームの半径・ウエスト・広がり角（半径・ウエストは基本モードの √M² 倍、広がり角は atan(√M² w₀ / z_R)。曲率半径・位置・レイリー長は同じ）
    #[serde(deserialize_with = "crate::nan::f")]
    pub mixed_size: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub mixed_waist: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub mixed_divergence: f64,
    /// レイリー長（媒質の中）
    #[serde(deserialize_with = "crate::nan::f")]
    pub rayleigh: f64,
    /// 面の後の媒質の屈折率
    #[serde(deserialize_with = "crate::nan::f")]
    pub index: f64,
    /// 面の頂点の、展開した面 1 の頂点からの位置
    #[serde(deserialize_with = "crate::nan::f")]
    pub z: f64,
}

/// 近軸ガウスビームの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GaussOut {
    pub unit: String,
    /// 波長 [µm]
    #[serde(deserialize_with = "crate::nan::f")]
    pub wavelength: f64,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    pub m2: f64,
    /// 入射ビームのウエスト半径（設定の値。物体空間、埋め込みのガウスビーム）
    #[serde(deserialize_with = "crate::nan::f")]
    pub input_waist: f64,
    /// 面 1 から入射ビームのウエストまでの距離（設定の値）
    #[serde(deserialize_with = "crate::nan::f")]
    pub input_distance: f64,
    pub orientation: Orientation,
    /// 面 1 から像面まで（座標ブレーク・無視する面は直前の面と同じ値）
    pub rows: Vec<GaussRow>,
    /// 光軸に沿ったビームの半径（基本モード。混合モードは √M² 倍）: 面と面の間ごとの (展開した面 1 からの位置, 半径) の並び（GRIN の媒質・無限の間隔は入れない）
    pub profile: Vec<Vec<[f64; 2]>>,
    pub warnings: Vec<String>,
}

pub(super) struct Gauss;

impl Analysis for Gauss {
    type Params = GaussParams;
    type Output = GaussOut;
    figure_fns!(GaussOut, figs::gauss);
    fn meta(&self) -> Meta {
        Meta {
            name: "gaussian-beam",
            about: "Paraxial Gaussian beam: beam size, waist, waist position, wavefront radius, divergence and Rayleigh range after each surface",
            help: "Paraxial Gaussian beam (OpticStudio's Paraxial Gaussian Beam): the input beam given by the waist radius of its embedded Gaussian, the distance from surface 1 to the waist and M² is carried through the paraxial ABCD matrix of the system (from two paraxial rays), and for the space after each surface it reports the 1/e² beam radius at the vertex, the waist radius, the distance from the waist to the vertex (negative if the waist is downstream), the wavefront radius, the far-field half-angle divergence and the Rayleigh range in that medium, for the embedded Gaussian and for the mixed-mode beam (√M² times the radius and waist; divergence atan(√M² w₀ / z_R), √M² times at small angles). The position and the radius are signed along the local z of the surface (reversed after an odd number of mirrors, as in OpticStudio). The beam radius along the axis is in profile",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &GaussParams) -> Result<GaussOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        let sec = match p.orientation {
            Orientation::Y => Section::Y,
            Orientation::X => Section::X,
        };
        let g = gauss::gauss_section(
            s,
            &gauss::Beam {
                wave: w,
                waist: p.waist,
                surf1_to_waist: p.surf1_to_waist,
                m2: p.m2,
            },
            sec,
        )?;
        let m = p.m2.sqrt();
        let mut warnings = Vec::new();
        if s.surfaces.iter().any(|d| d.grin().is_some()) {
            warnings.push(
                "the beam is carried through the GRIN media paraxially, but the profile is not drawn inside them"
                    .into(),
            );
        }
        if let Some(j) = s.turned_power() {
            warnings.push(super::system::turned_warning(j));
        }
        Ok(GaussOut {
            unit: "mm".into(),
            wavelength: s.wavelengths[w],
            wave: w + 1,
            m2: p.m2,
            input_waist: p.waist,
            input_distance: p.surf1_to_waist,
            orientation: p.orientation,
            rows: g
                .rows
                .iter()
                .map(|r| GaussRow {
                    surface: r.surface,
                    size: r.size,
                    waist: r.waist,
                    position: r.position,
                    radius: r.radius.is_finite().then_some(r.radius),
                    divergence: r.divergence,
                    mixed_size: r.size * m,
                    mixed_waist: r.waist * m,
                    mixed_divergence: (r.waist * m / r.rayleigh).atan(),
                    rayleigh: r.rayleigh,
                    index: r.index,
                    z: r.z,
                })
                .collect(),
            profile: g.profile,
            warnings,
        })
    }
}

// ------------------------------------------------------------------------------- fiber-coupling

/// 単一モードファイバへの結合（Single Mode Fiber Coupling）の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FiberParams {
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// NA of the source fiber mode (far-field 1/e² intensity, n·sin θ)
    #[schemars(extend("x-min" = 0.0))]
    pub na_source: f64,
    /// NA of the receiver fiber mode (the source NA if omitted)
    pub na_receiver: Option<f64>,
    /// Source point x,y on the object surface (local)
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub source: Vec<f64>,
    /// Receiver point x,y on the image surface (local)
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub receiver: Vec<f64>,
    /// Number of directions on a side of the grid (odd)
    #[schemars(extend("x-min" = 3))]
    pub grid: usize,
    /// Largest sin θ sampled in object space (min(3·NA/n, 0.999) if omitted)
    pub na_max: Option<f64>,
    /// Count the light outside the system stop as loss (a circle of the stop radius on a stop without an aperture)
    pub clip_stop: bool,
}

impl Default for FiberParams {
    fn default() -> Self {
        FiberParams {
            wave: None,
            na_source: 0.1,
            na_receiver: None,
            source: vec![0.0, 0.0],
            receiver: vec![0.0, 0.0],
            grid: 101,
            na_max: None,
            clip_stop: true,
        }
    }
}

/// 単一モードファイバへの結合の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FiberOut {
    /// 波長 [µm]
    #[serde(deserialize_with = "crate::nan::f")]
    pub wavelength: f64,
    /// 結合効率（系の効率 × 受け側の効率、偏光なし）
    #[serde(deserialize_with = "crate::nan::f")]
    pub eta: f64,
    /// 系の効率（標本化した送り側の電力のうち受け側の点まで届いた割合）
    #[serde(deserialize_with = "crate::nan::f")]
    pub system: f64,
    /// 受け側の効率（eta / system）
    #[serde(deserialize_with = "crate::nan::f")]
    pub receiver: f64,
    /// 格子の隣り合う点の重なりの位相の差の最大 [rad]
    #[serde(deserialize_with = "crate::nan::f")]
    pub phase_step: f64,
    pub warnings: Vec<String>,
}

pub(super) struct FiberCoupling;

/// 2 つの値を [x, y] に
fn xy(v: &[f64], what: &str) -> Result<[f64; 2]> {
    match v {
        [a, b] => Ok([*a, *b]),
        _ => Err(Error::Invalid(format!("give 2 values for {what}"))),
    }
}

impl Analysis for FiberCoupling {
    type Params = FiberParams;
    type Output = FiberOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "fiber-coupling",
            about: "Single-mode fiber coupling: the efficiency from a source fiber at an object point into a receiver fiber at an image point",
            help: "Single-mode fiber coupling (OpticStudio's Single Mode Fiber Coupling, the FICL operand): both fibers have Gaussian modes given by their far-field 1/e² NA, the source at a point on the object surface and the receiver at a point on the image surface with its axis along the local z. Real rays on a grid of directions in object space give the angular eikonal at the receiver, and the overlap integral in the direction space of the receiver gives the coupling efficiency (eta = system × receiver; system is the fraction of the sampled source power reaching the receiver, receiver the mode overlap). Finite-object systems only. For a beam propagated by physical optics use pop-beam with fiber",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &FiberParams) -> Vec<Load> {
        vec![Load::new("pupil grid", &[p.grid, p.grid], size::RAY)]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &FiberParams) -> Result<FiberOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?.unwrap_or(s.primary);
        let o = crate::fiber::FiberOpts {
            na_source: p.na_source,
            na_receiver: p.na_receiver.unwrap_or(p.na_source),
            source: xy(&p.source, "source")?,
            receiver: xy(&p.receiver, "receiver")?,
            grid: p.grid,
            na_max: p.na_max,
            clip_stop: p.clip_stop,
        };
        let c = crate::fiber::fiber_coupling(s, w, &o, None)?;
        Ok(FiberOut {
            wavelength: s.wavelengths[w],
            eta: c.eta,
            system: c.system,
            receiver: c.receiver,
            phase_step: c.phase_step,
            warnings: c.warning().into_iter().collect(),
        })
    }
}
