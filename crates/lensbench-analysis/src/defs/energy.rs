//! 包囲エネルギーの曲線（encircled）と線像・縁像（line-spread）

use super::counts;
use crate::energy::{lambda_f, AiryEnergy, EnergyCenter, EnergyShape, Spots};
use crate::huygens::{self, HuygensDevice, HuygensOpts};
use crate::psf::{self, PsfOpts, PsfPlane};
use lensbench_core::mem::{size, Load};
use lensbench_core::pupil::PupilAmp;
use lensbench_core::{Error, FieldSel, Result, System, Waves};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    coat_notes, fields, heavy_note, keep_vignetted, pol_amp, skip_vignetted, spot_unit, wave,
};
use super::{figs, figure_fns};
use crate::registry::{Analysis, Cx, Meta};

/// 光量の分布の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum EnergyMethod {
    /// FFT の回折 PSF（像面の上の格子）
    #[default]
    Fft,
    /// Huygens PSF
    Huygens,
    /// 瞳の格子の光線の像面の点
    Geometric,
}

/// 光量を数える形
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// 円（半径）
    #[default]
    Circle,
    /// x の帯 |dx| ≤ r（半幅）
    X,
    /// y の帯 |dy| ≤ r（半幅）
    Y,
    /// 正方形（半幅）
    Square,
}

impl Shape {
    fn core(self) -> EnergyShape {
        match self {
            Shape::Circle => EnergyShape::Circle,
            Shape::X => EnergyShape::X,
            Shape::Y => EnergyShape::Y,
            Shape::Square => EnergyShape::Square,
        }
    }
}

/// 形の中心
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Center {
    /// 主波長の主光線の像点
    #[default]
    Chief,
    /// 光量の重心
    Centroid,
    /// 像面の局所座標の原点
    Vertex,
}

impl Center {
    fn core(self) -> EnergyCenter {
        match self {
            Center::Chief => EnergyCenter::Chief,
            Center::Centroid => EnergyCenter::Centroid,
            Center::Vertex => EnergyCenter::Vertex,
        }
    }
}

/// 包囲エネルギーの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct EncircledParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Light distribution: fft (FFT diffraction PSF on the image surface), huygens (Huygens PSF) or geometric (image points of a pupil grid of rays)
    pub method: EnergyMethod,
    /// Region: circle (encircled; size is the radius), x or y (a strip |dx| or |dy| ≤ size, as OpticStudio's X Only and Y Only) or square (ensquared; size is the half width)
    pub shape: Shape,
    /// Center of the region: chief (the chief ray at the primary wavelength), centroid (of the light) or vertex (origin of the image surface)
    pub center: Center,
    /// Largest size [lens units; angle units in afocal image space]. If omitted: geometric, the farthest ray; fft and huygens, twice the size holding 90 % of the light, within the PSF grid
    pub max: Option<f64>,
    /// Number of sizes from 0 to max
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// fft and huygens: pupil grid side (automatic if omitted, as in psf)
    pub pupil: Option<usize>,
    /// fft and huygens: image grid side. If image and pixel are both omitted, the grid is chosen: first the default PSF (128, spacing 1 / (2 × cutoff)) to see the extent, then a grid 4 times finer (2 for huygens) that covers max (or twice the radius holding 95 % of the light; for the x and y strips and the line spread, also the extent of the PSF, since a strip runs across the whole grid), 128 to 1024 points (256 for huygens). If the default grid holds less than 98 % of the light (large aberrations), the extent comes from the geometric spot (1.2 times the radius holding 99 % plus the diffraction tail) and the grid keeps the default spacing (if that grid would need a pupil grid above 256 for huygens or 2048 for fft, the spot is far wider than the diffraction and that field counts the geometric spot instead, with a warning)
    #[schemars(extend("x-min" = 2))]
    pub image: Option<usize>,
    /// fft and huygens: image grid spacing [lens units] (1 / (2 × cutoff) if omitted and image is given)
    pub pixel: Option<f64>,
    /// geometric: side of the square pupil grid of rays (the cells inside the pupil; about 0.79 n² rays per wavelength)
    #[schemars(extend("x-min" = 4))]
    pub n: usize,
    /// geometric: multiply by the diffraction limit (for each wavelength, the fraction of an Airy pattern in the same region, as OpticStudio's Multiply by Diffraction Limit)
    pub airy: bool,
    /// Add the diffraction-limited curve as diff_limit: the FFT PSF of the same pupil without aberrations (the field's own pupil shape, vignetting, apodization and obscuration kept, OPD set to 0), centered on its chief ray
    pub diff_limit: bool,
    /// fft and huygens: include coating transmission and Fresnel losses in the pupil amplitude (as in psf)
    pub polarization: bool,
}

impl Default for EncircledParams {
    fn default() -> Self {
        EncircledParams {
            field: None,
            wave: None,
            method: EnergyMethod::Fft,
            shape: Shape::Circle,
            center: Center::Chief,
            max: None,
            points: 101,
            pupil: None,
            image: None,
            pixel: None,
            n: 128,
            airy: false,
            diff_limit: false,
            polarization: false,
        }
    }
}

/// 包囲エネルギーの 1 視野の曲線
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EnergyCurve {
    pub field: usize,
    /// 形の中心（像面の局所座標）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub center: [f64; 2],
    /// 大きさ（円は半径、帯・正方形は半幅）
    #[serde(deserialize_with = "crate::nan::v")]
    pub size: Vec<f64>,
    /// 形の中の光量の割合（全光量に対する。PSF の格子の外の光も全光量に入る）
    #[serde(deserialize_with = "crate::nan::v")]
    pub fraction: Vec<f64>,
    /// 回折限界の割合（diff_limit のとき）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_limit: Option<Vec<f64>>,
}

/// 包囲エネルギーの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EncircledOut {
    pub unit: String,
    pub method: EnergyMethod,
    pub shape: Shape,
    pub center: Center,
    pub curves: Vec<EnergyCurve>,
    pub warnings: Vec<String>,
}

pub(super) struct Encircled;

impl Analysis for Encircled {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "size",
            rerun: crate::compare::Rerun::Max("max"),
        }]
    }
    type Params = EncircledParams;
    type Output = EncircledOut;
    figure_fns!(EncircledOut, figs::encircled);
    fn meta(&self) -> Meta {
        Meta {
            name: "encircled",
            about: "Encircled energy: fraction of the light within a circle, strip or square against its size (diffraction or geometric). Polychromatic if wave is omitted",
            help: "Encircled energy: fraction of the light within a circle, strip or square against its size. Polychromatic if wave is omitted. method fft and huygens count the diffraction PSF on the image surface (each grid cell spread evenly over its area; the light outside the grid counts in the total), geometric the image points of a pupil grid of rays (wavelengths by weight). Sizes are from the center chosen by center",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &EncircledParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, p.wave);
        let n = if p.method == EnergyMethod::Geometric {
            p.n
        } else {
            0
        };
        vec![
            Load::new("points", &[p.points], 3 * nf * size::CELL),
            Load::new("pupil grid", &[n, n], nw * size::RAY),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &EncircledParams) -> Result<EncircledOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        Waves::all_or(w).weighted(s)?;
        let geo = p.method == EnergyMethod::Geometric;
        if p.points < 2 {
            return Err(Error::Invalid("points must be 2 or more".into()));
        }
        if let Some(m) = p.max {
            if !(m.is_finite() && m > 0.0) {
                return Err(Error::Invalid(format!("max must be positive ({m})")));
            }
        }
        if p.airy && !geo {
            return Err(Error::Invalid("airy is for method geometric".into()));
        }
        if geo && (p.polarization || p.pupil.is_some() || p.image.is_some() || p.pixel.is_some()) {
            return Err(Error::Invalid(
                "polarization, pupil, image and pixel are for methods fft and huygens".into(),
            ));
        }
        let (shape, center) = (p.shape.core(), p.center.core());
        let mut warn = Vec::new();
        // 視野は互いに独立なので、メモリの予算に収まる数ずつ並べて求める（値は視野ごとに同じ）
        let fl = fields(s, p.field)?;
        let rows = lensbench_core::par::try_map_within(&fl, FIELD_BYTES, |&i| {
            keep_vignetted(i, curve(s, i, w, p, shape, center).map(|c| (i, c)))
        })?;
        let mut curves = Vec::new();
        let mut used = Vec::new();
        for (i, (mut c, notes, pupil)) in skip_vignetted(rows, &mut warn)? {
            used.extend(pupil.map(|n| (i, n)));
            if p.diff_limit {
                let max = c.size.last().copied().unwrap_or(0.0);
                let d = diff_spots(s, FieldSel::Index(i), w, max)?;
                c.diff_limit = Some(
                    c.size
                        .iter()
                        .map(|&r| {
                            lensbench_core::par::check_cancel()?;
                            Ok(diff_fraction(&d, shape, r))
                        })
                        .collect::<Result<_>>()?,
                );
            }
            warn.extend(notes.iter().map(|m| format!("field {}: {m}", i + 1)));
            curves.push(c);
        }
        warn.extend(dist_heavy_note(p.method, p.pupil, &used));
        warn.extend(coat_notes(s, p.polarization)?);
        Ok(EncircledOut {
            unit: spot_unit(s),
            method: p.method,
            shape: p.shape,
            center: p.center,
            curves,
            warnings: warn,
        })
    }
}

/// 回折限界の光量の分布: 収差のない同じ瞳の FFT PSF（[`psf::psf_unaberrated`]、像面の上）と、数える縁までの距離。
/// 格子は既定の間隔の 1/4 で、中心から縁までが max（ただし既定の間隔の [`DL_REACH`] 倍まで）に届く大きさ（128〜1024）
fn diff_spots(s: &System, f: FieldSel, w: Option<usize>, max: f64) -> Result<(Spots, f64)> {
    let ws = Waves::all_or(w);
    let o = PsfOpts {
        pupil: Some(128),
        image: 32,
        pixel: None,
        plane: PsfPlane::Image,
    };
    let d0 = psf::psf_unaberrated(s, f, ws, o)?;
    let d0 = d0.pixel.0.min(d0.pixel.1);
    // 回折限界の PSF は狭い: 格子の縁は既定の間隔の DL_REACH 倍（エアリー半径の約 20 倍）まで（瞳 128 の標本の周期の中）
    let (ni, d) = fine_grid(d0 / 4.0, max.min(DL_REACH * d0), 1024);
    let o = PsfOpts {
        pupil: Some(128),
        image: ni,
        pixel: Some(d),
        plane: PsfPlane::Image,
    };
    let sp = Spots::psf(&psf::psf_unaberrated(s, f, ws, o)?)?;
    // 縁から 1 升内側までを格子で数える
    let edge = ((ni / 2) as f64 - 1.0) * d;
    Ok((sp, edge))
}

/// 回折限界の割合: 格子の縁 edge までは数え、外はエアリー像の裾（1 から欠ける分が大きさに反比例）で延ばす
fn diff_fraction(d: &(Spots, f64), shape: EnergyShape, r: f64) -> f64 {
    let (sp, edge) = (&d.0, d.1);
    let at = sp.center(EnergyCenter::Chief);
    if r <= edge {
        return sp.fraction(at, shape, r);
    }
    let fe = sp.fraction(at, shape, edge);
    1.0 - (1.0 - fe) * edge / r
}

/// 回折限界の PSF の格子の中心から縁までの上限（既定の間隔の倍数）
const DL_REACH: f64 = 48.0;

/// 自動の格子で瞳の格子が上限（Huygens 256、FFT 2048）を超えるため、幾何のスポットで数えたときの注意。m は "Huygens" か "FFT"
fn too_wide(m: &str, need: usize, cap: usize, n: usize) -> String {
    format!(
        "the spot is far wider than the diffraction: the {m} PSF would need a pupil grid of {need} (limit {cap}), so this field counts the geometric spot (pupil grid of rays {n}) instead; give image and pixel to compute the {m} PSF"
    )
}

/// 既定の PSF の格子がこれ以上の光を含めば、広がりをその格子で測る
const COVERED: f64 = 0.98;

/// 幾何のスポット（瞳 32 × 32）で 99 % の光を含む半径の 1.2 倍に、回折の裾の分（既定の間隔 d0 の 10 倍、
/// エアリー半径の約 4 倍）を足した距離。スポットが作れなければ 0
fn geo_reach(s: &System, f: FieldSel, ws: Waves, d0: f64) -> f64 {
    Spots::geometric(s, f, ws, 32)
        .and_then(|sp| {
            let at = sp.center(EnergyCenter::Chief);
            sp.size(at, EnergyShape::Circle, 0.99)
        })
        .map_or(0.0, |r| 1.2 * r + 10.0 * d0)
}

/// 間隔 d で中心から縁が reach に届く格子の一辺（偶数、128〜cap）と間隔（cap で届かなければ広げる）
fn fine_grid(d: f64, reach: f64, cap: usize) -> (usize, f64) {
    let need = (2.0 * reach / d).ceil() as usize + 2;
    if need <= cap {
        (need.next_multiple_of(2).max(128), d)
    } else {
        (cap, 2.0 * reach / (cap - 2) as f64)
    }
}

/// 0 から max までの points 点
fn sizes(max: f64, points: usize) -> Vec<f64> {
    (0..points)
        .map(|k| max * k as f64 / (points - 1) as f64)
        .collect()
}

/// 1 視野の曲線と注意
fn curve(
    s: &System,
    i: usize,
    w: Option<usize>,
    p: &EncircledParams,
    shape: EnergyShape,
    center: EnergyCenter,
) -> Result<(EnergyCurve, Vec<String>, Option<usize>)> {
    let f = FieldSel::Index(i);
    let ws = Waves::all_or(w);
    let o = Dist {
        method: p.method,
        pupil: p.pupil,
        image: p.image,
        pixel: p.pixel,
        n: p.n,
        polarization: p.polarization,
    };
    let strip = matches!(shape, EnergyShape::X | EnergyShape::Y);
    let (sp, notes, grid) = o.spots(s, i, w, p.max, strip)?;
    let half = grid.map(|g| g.0);
    let at = sp.center(center);
    let airy = if p.airy {
        Some(AiryEnergy::with_shape(s, f, ws, p.n, center, shape)?)
    } else {
        None
    };
    let mut notes = notes;
    let max = match (p.max, half) {
        (Some(m), _) => m,
        // 幾何: いちばん遠い光線（曲線の最後）。収差の無い系では光線が 1 点に集まり、範囲が 1e-17 ほどにつぶれる。
        // 回折の大きさ λF の 1/100 より小さければ、範囲を 3 λF にする（airy なしなら回折を勧める注意も）
        (None, None) => {
            let far = sp.curve(at, shape).last_size();
            match lambda_f(s, f, w.unwrap_or(s.primary)) {
                Ok(lf) if lf.is_finite() && far < 0.01 * lf => {
                    if !p.airy {
                        notes.push(
                            "the rays meet at a point (the geometric spot is far smaller than the diffraction): the sizes go to 3 λF; set airy or use method fft or huygens"
                                .into(),
                        );
                    }
                    3.0 * lf
                }
                _ => far,
            }
        }
        (None, Some(h)) => {
            // h は PSF の格子の中心（主光線）から縁まで。中心を主光線から離した（vertex・centroid）ぶん縁は近い
            let c = sp.center(EnergyCenter::Chief);
            let (dx, dy) = ((at.0 - c.0).abs(), (at.1 - c.1).abs());
            let off = match shape {
                EnergyShape::Circle => dx.hypot(dy),
                EnergyShape::X => dx,
                EnergyShape::Y => dy,
                EnergyShape::Square => dx.max(dy),
            };
            let h = if off < h {
                h - off
            } else {
                notes.push("the center is outside the PSF grid (give max, or center chief)".into());
                h
            };
            match sp.size(at, shape, 0.9) {
                Ok(r) => (2.0 * r).min(h),
                Err(_) => h,
            }
        }
    };
    if !(max > 0.0 && max.is_finite()) {
        lensbench_core::invalid!("the light has no extent to plot (give max)");
    }
    let size = sizes(max, p.points);
    let fraction = match (&airy, p.method) {
        (Some(a), _) => size.iter().map(|&r| a.fraction(r)).collect(),
        // 幾何（Huygens で幾何のスポットに替えた視野も。PSF の格子が無い）
        (None, _) if grid.is_none() => {
            let cv = sp.curve(at, shape);
            size.iter().map(|&r| cv.fraction(r)).collect()
        }
        (None, _) => size
            .iter()
            .map(|&r| {
                lensbench_core::par::check_cancel()?;
                Ok(sp.fraction(at, shape, r))
            })
            .collect::<Result<_>>()?,
    };
    Ok((
        EnergyCurve {
            field: i + 1,
            center: [at.0, at.1],
            size,
            fraction,
            diff_limit: None,
        },
        notes,
        grid.map(|g| g.1),
    ))
}

// ---------------------------------------------------------------------------------- line-spread

/// 線像・縁像の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct LineSpreadParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength number (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
    /// Light distribution: fft (FFT diffraction PSF on the image surface), huygens (Huygens PSF) or geometric (image points of a pupil grid of rays)
    pub method: EnergyMethod,
    /// Origin of the positions: chief (the chief ray at the primary wavelength), centroid (of the light) or vertex (origin of the image surface)
    pub center: Center,
    /// Positions from −max to +max [lens units; angle units in afocal image space]. If omitted: geometric, the farthest ray; fft and huygens, twice the half width of the strip holding 90 % of the light (the larger of x and y), within the PSF grid
    pub max: Option<f64>,
    /// Number of positions from −max to +max
    #[schemars(extend("x-min" = 3))]
    pub points: usize,
    /// fft and huygens: pupil grid side (automatic if omitted, as in psf)
    pub pupil: Option<usize>,
    /// fft and huygens: image grid side. If image and pixel are both omitted, the grid is chosen: first the default PSF (128, spacing 1 / (2 × cutoff)) to see the extent, then a grid 4 times finer (2 for huygens) that covers max (or twice the radius holding 95 % of the light; for the x and y strips and the line spread, also the extent of the PSF, since a strip runs across the whole grid), 128 to 1024 points (256 for huygens). If the default grid holds less than 98 % of the light (large aberrations), the extent comes from the geometric spot (1.2 times the radius holding 99 % plus the diffraction tail) and the grid keeps the default spacing (if that grid would need a pupil grid above 256 for huygens or 2048 for fft, the spot is far wider than the diffraction and that field counts the geometric spot instead, with a warning)
    #[schemars(extend("x-min" = 2))]
    pub image: Option<usize>,
    /// fft and huygens: image grid spacing [lens units] (1 / (2 × cutoff) if omitted and image is given)
    pub pixel: Option<f64>,
    /// geometric: side of the square pupil grid of rays (the cells inside the pupil; about 0.79 n² rays per wavelength)
    #[schemars(extend("x-min" = 4))]
    pub n: usize,
    /// fft and huygens: include coating transmission and Fresnel losses in the pupil amplitude (as in psf)
    pub polarization: bool,
}

impl Default for LineSpreadParams {
    fn default() -> Self {
        LineSpreadParams {
            field: None,
            wave: None,
            method: EnergyMethod::Fft,
            center: Center::Chief,
            max: None,
            points: 101,
            pupil: None,
            image: None,
            pixel: None,
            n: 128,
            polarization: false,
        }
    }
}

/// 線像・縁像の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LineSpreadRow {
    pub field: usize,
    /// 位置の原点（像面の局所座標）
    #[serde(deserialize_with = "crate::nan::a2")]
    pub center: [f64; 2],
    /// 原点からの位置
    #[serde(deserialize_with = "crate::nan::v")]
    pub position: Vec<f64>,
    /// x の向きの線像（y に沿う線の像: 光量を y で積分した x の分布の密度、全光量で ∫ = 1）[1/長さ]
    #[serde(deserialize_with = "crate::nan::v")]
    pub lsf_x: Vec<f64>,
    /// y の向きの線像
    #[serde(deserialize_with = "crate::nan::v")]
    pub lsf_y: Vec<f64>,
    /// x の向きの縁像（位置より −x の側の光量の割合）
    #[serde(deserialize_with = "crate::nan::v")]
    pub esf_x: Vec<f64>,
    /// y の向きの縁像
    #[serde(deserialize_with = "crate::nan::v")]
    pub esf_y: Vec<f64>,
}

/// 線像・縁像の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LineSpreadOut {
    pub unit: String,
    pub method: EnergyMethod,
    pub center: Center,
    pub rows: Vec<LineSpreadRow>,
    pub warnings: Vec<String>,
}

pub(super) struct LineSpread;

impl Analysis for LineSpread {
    fn axes(&self) -> &'static [crate::compare::AxisKey] {
        &[crate::compare::AxisKey {
            key: "position",
            rerun: crate::compare::Rerun::Max("max"),
        }]
    }
    type Params = LineSpreadParams;
    type Output = LineSpreadOut;
    figure_fns!(LineSpreadOut, figs::line_spread);
    fn meta(&self) -> Meta {
        Meta {
            name: "line-spread",
            about: "Line spread and edge spread functions in x and y (diffraction or geometric). Polychromatic if wave is omitted",
            help: "Line spread and edge spread functions in x and y. Polychromatic if wave is omitted. The line spread in x is the light integrated over y as a density in x (integral 1 over the total light); the edge spread is the fraction of the light on the −x side of each position. method fft and huygens use the diffraction PSF on the image surface (the light outside the grid counts half on each side of the edge spread), geometric the image points of a pupil grid of rays (the line spread counts rays in bins between the positions)",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &LineSpreadParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, p.wave);
        let n = if p.method == EnergyMethod::Geometric {
            p.n
        } else {
            0
        };
        vec![
            Load::new("points", &[p.points], 4 * nf * size::CELL),
            Load::new("pupil grid", &[n, n], nw * size::RAY),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &LineSpreadParams) -> Result<LineSpreadOut> {
        let s = cx.system;
        let w = wave(s, p.wave)?;
        Waves::all_or(w).weighted(s)?;
        if p.points < 3 {
            return Err(Error::Invalid("points must be 3 or more".into()));
        }
        if let Some(m) = p.max {
            if !(m.is_finite() && m > 0.0) {
                return Err(Error::Invalid(format!("max must be positive ({m})")));
            }
        }
        let geo = p.method == EnergyMethod::Geometric;
        if geo && (p.polarization || p.pupil.is_some() || p.image.is_some() || p.pixel.is_some()) {
            return Err(Error::Invalid(
                "polarization, pupil, image and pixel are for methods fft and huygens".into(),
            ));
        }
        let o = Dist {
            method: p.method,
            pupil: p.pupil,
            image: p.image,
            pixel: p.pixel,
            n: p.n,
            polarization: p.polarization,
        };
        let mut warn = Vec::new();
        let fl = fields(s, p.field)?;
        let rows = lensbench_core::par::try_map_within(&fl, FIELD_BYTES, |&i| {
            let r = (|| {
                let (sp, notes, grid) = o.spots(s, i, w, p.max, true)?;
                let half = grid.map(|g| g.0);
                let at = sp.center(p.center.core());
                let max = match (p.max, half) {
                    (Some(m), _) => m,
                    (None, None) => sp
                        .curve(at, EnergyShape::X)
                        .last_size()
                        .max(sp.curve(at, EnergyShape::Y).last_size()),
                    (None, Some(h)) => {
                        let rx = sp.size(at, EnergyShape::X, 0.9);
                        let ry = sp.size(at, EnergyShape::Y, 0.9);
                        match (rx, ry) {
                            (Ok(a), Ok(b)) => (2.0 * a.max(b)).min(h),
                            _ => h,
                        }
                    }
                };
                if !(max > 0.0 && max.is_finite()) {
                    lensbench_core::invalid!("the light has no extent to plot (give max)");
                }
                let n = p.points;
                let pos: Vec<f64> = (0..n)
                    .map(|k| max * (2.0 * k as f64 / (n - 1) as f64 - 1.0))
                    .collect();
                let (lsf_x, esf_x) = sp.line_spread(at, true, &pos);
                lensbench_core::par::check_cancel()?;
                let (lsf_y, esf_y) = sp.line_spread(at, false, &pos);
                Ok((
                    LineSpreadRow {
                        field: i + 1,
                        center: [at.0, at.1],
                        position: pos,
                        lsf_x,
                        lsf_y,
                        esf_x,
                        esf_y,
                    },
                    notes,
                    grid.map(|g| g.1),
                ))
            })();
            keep_vignetted(i, r.map(|r| (i, r)))
        })?;
        let mut out = Vec::new();
        let mut used = Vec::new();
        for (i, (r, notes, pupil)) in skip_vignetted(rows, &mut warn)? {
            used.extend(pupil.map(|n| (i, n)));
            warn.extend(notes.iter().map(|m| format!("field {}: {m}", i + 1)));
            out.push(r);
        }
        warn.extend(dist_heavy_note(p.method, p.pupil, &used));
        warn.extend(coat_notes(s, p.polarization)?);
        Ok(LineSpreadOut {
            unit: spot_unit(s),
            method: p.method,
            center: p.center,
            rows: out,
            warnings: warn,
        })
    }
}

/// PSF の格子の中心から縁までの距離と、使った瞳の格子の一辺
type PsfGrid = (f64, usize);

/// 光量の分布の作り方（encircled・line-spread の共通の設定）
struct Dist {
    method: EnergyMethod,
    pupil: Option<usize>,
    image: Option<usize>,
    pixel: Option<f64>,
    n: usize,
    polarization: bool,
}

impl Dist {
    /// 視野 i の光量の分布、PSF の注意、PSF の格子の中心から縁までの距離と使った瞳の格子の一辺（幾何は None）。
    /// `cover`: max を与えても格子を PSF の広がりまで広げる（x・y の帯と線像・縁像。帯はもう一方の向きに無限に
    /// 延びるので、格子が max までしか無いと帯の中の光を格子の外で落とす）
    fn spots(
        &self,
        s: &System,
        i: usize,
        w: Option<usize>,
        max: Option<f64>,
        cover: bool,
    ) -> Result<(Spots, Vec<String>, Option<PsfGrid>)> {
        let f = FieldSel::Index(i);
        let ws = Waves::all_or(w);
        if self.method == EnergyMethod::Geometric {
            return Ok((Spots::geometric(s, f, ws, self.n)?, Vec::new(), None));
        }
        let pa = pol_amp(s, i, w, self.polarization)?;
        let pa = pa.as_ref().map(|a| a as &dyn PupilAmp);
        let huy = self.method == EnergyMethod::Huygens;
        let run = |image: usize, pixel: Option<f64>| {
            if huy {
                let o = HuygensOpts {
                    pupil: self.pupil,
                    image,
                    pixel,
                    exact: false,
                    device: HuygensDevice::Auto,
                };
                huygens::huygens_psf_with(s, f, ws, o, pa)
            } else {
                let o = PsfOpts {
                    pupil: self.pupil,
                    image,
                    pixel,
                    plane: PsfPlane::Image,
                };
                psf::psf_with(s, f, ws, o, pa)
            }
        };
        let r = match (self.image, self.pixel) {
            (None, None) => {
                // 既定の格子で広がりを見て、細かい格子で求め直す
                let r0 = run(128, None)?;
                let d0 = r0.pixel.0.min(r0.pixel.1);
                let half0 = (r0.i.nx().min(r0.i.ny()) / 2) as f64 * d0;
                let extent = || -> Result<f64> {
                    Ok(if r0.enclosed >= COVERED {
                        // 既定の格子に光がほぼ入っていれば、その中で 95 % を含む半径の 2 倍
                        let sp = Spots::psf(&r0)?;
                        let at = sp.center(EnergyCenter::Chief);
                        sp.size(at, EnergyShape::Circle, 0.95)
                            .map_or(half0, |r| (2.0 * r).min(half0))
                    } else {
                        // 収差が大きく既定の格子からはみ出す: 幾何のスポットの広がりで決める
                        geo_reach(s, f, ws, d0).max(1.5 * half0)
                    })
                };
                let reach = match max {
                    Some(m) if cover => m.max(extent()?),
                    Some(m) => m,
                    None => extent()?,
                };
                // PSF が既定の格子からはみ出すときは既定の間隔（強度の帯域の標本化の間隔 1 / (2 × 遮断周波数)）のまま広げる。
                // 細かくするのは升の中を一様とみなす誤りを小さい半径で減らすため（広い PSF では効かず、FFT が重くなるだけ）
                let fine = if r0.enclosed < COVERED {
                    1.0
                } else if huy {
                    2.0
                } else {
                    4.0
                };
                let (ni, d) = fine_grid(d0 / fine, reach, if huy { 256 } else { 1024 });
                // 像の格子の幅が瞳の標本の周期に収まる瞳の格子（一辺 ≥ 像の格子 × 間隔 × 遮断周波数、
                // 既定の間隔 d0 = 1 / (2 × 遮断周波数)）が上限を超えるなら、スポットが回折の大きさよりずっと広い。
                // Huygens は計算量 瞳² × 像² で 1 視野に何分もかかり（例えば瞳 1150 で 9 分）、FFT は瞳² の配列で
                // メモリを使い切る（例えば射出瞳が像面のすぐ近くで焦点の大きくずれた系で瞳 1 万超）ので、その視野は
                // 幾何のスポットで数える（回折の寄与は小さい。像の格子を与えれば PSF で求める）
                let need = (ni as f64 * d * 0.5 / d0).ceil() as usize;
                let (m, cap, bytes): (_, _, fn(usize, usize) -> u64) = if huy {
                    (
                        "Huygens",
                        huygens::HUYGENS_PUPIL_CAP,
                        huygens::huygens_bytes,
                    )
                } else {
                    ("FFT", psf::PSF_PUPIL_CAP, psf::psf_bytes)
                };
                // 上限はメモリの予算（[`lensbench_core::mem`]）に収まる大きさまで
                let cap = lensbench_core::mem::largest(64, cap, |n| bytes(n, ni)).unwrap_or(0);
                if need > cap {
                    let sp = Spots::geometric(s, f, ws, self.n)?;
                    return Ok((sp, vec![too_wide(m, need, cap, self.n)], None));
                }
                run(ni, Some(d))?
            }
            (image, pixel) => run(image.unwrap_or(128), pixel)?,
        };
        // 格子の中心（主光線の像点）から縁までの距離
        let half = (r.i.nx().min(r.i.ny()) / 2) as f64 * r.pixel.0.min(r.pixel.1);
        Ok((Spots::psf(&r)?, r.warnings.clone(), Some((half, r.pupil))))
    }
}

/// 包囲エネルギー・線像の 1 視野が使うメモリの見積もりの上限（瞳の格子 2048・像の格子 1024 の FFT の PSF と光量の点。
/// 視野を並べる数を予算で抑えるため）
const FIELD_BYTES: u64 = 768 * lensbench_core::mem::MIB;

/// 自動の瞳の格子が重いときの注意（psf と同じ形: FFT は 1024 以上、Huygens は上限に当たったとき）。
/// pupil は設定の瞳の格子（与えていれば注意しない）、used は（視野の番号 0 始まり、使った瞳の格子の一辺）
#[doc(hidden)]
pub fn dist_heavy_note(
    method: EnergyMethod,
    pupil: Option<usize>,
    used: &[(usize, usize)],
) -> Option<String> {
    let limit = match method {
        EnergyMethod::Geometric => return None,
        EnergyMethod::Huygens => huygens::HUYGENS_PUPIL_CAP,
        EnergyMethod::Fft => super::image::HEAVY_PSF_PUPIL,
    };
    heavy_note(pupil.is_none(), used, limit, "pupil")
}
