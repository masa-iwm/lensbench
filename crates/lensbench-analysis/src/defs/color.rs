//! 波長の色で重ねる図: 色つきの点像（color-psf）と、スルーフォーカスの断面（color-focus）。計算は [`crate::color`]

use super::figs::{ceil_125, micro, wave_keys};
use super::{counts, SPOT_POINT};
use super::{fields, figure_fns, keep_vignetted, skip_vignetted, spot_unit, wave};
use crate::color::{sunflower, wave_colors, Beam, GridNotes, Light, Method, WaveColor};
use crate::energy::Spots;
use crate::figure::{
    sig, Axis as PlotAxis, Figure, FigureCx, Image, Panel, Row, Rule, Stroke, Text, Tone, View,
};
use crate::registry::{Analysis, Cx, Meta};
use crate::{analysis, sweep};
use lensbench_core::mem::{size, Load};
use lensbench_core::par;
use lensbench_core::{Error, FieldSel, Result, System, Waves};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 点像の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LightMethod {
    /// 回折 PSF（FFT PSF）
    #[default]
    Fft,
    /// 光線の密度
    Geometric,
}

impl LightMethod {
    fn core(self, rays: usize) -> Method {
        match self {
            LightMethod::Fft => Method::Diffraction,
            LightMethod::Geometric => Method::Geometric(rays),
        }
    }
}

/// 断面の向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Across {
    /// 像面の y（y の視野の子午の向き）
    #[default]
    Y,
    /// 像面の x
    X,
}

/// 波長 1 つの見せ方
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ColorWave {
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 波長 [µm]
    pub wavelength: f64,
    /// 光の取り分（選んだ波長のウェイトの和に対する割合）
    pub share: f64,
    /// 色（直線の sRGB。取り分を掛けて足すと白になるように合わせた値。合わせられないときは波長の色のまま）
    pub color: [f64; 3],
}

/// 選んだ波長（1 始まり、None で全部）の見せ方
pub(super) fn chosen(
    s: &System,
    waves: &Option<Vec<usize>>,
) -> Result<(Vec<WaveColor>, Vec<String>)> {
    let list: Vec<usize> = match waves {
        None => (0..s.wavelengths.len()).collect(),
        Some(v) => {
            let mut out = Vec::new();
            for &w in v {
                let w = wave(s, Some(w))?.unwrap_or(0);
                if !out.contains(&w) {
                    out.push(w);
                }
            }
            out
        }
    };
    wave_colors(s, &list)
}

pub(super) fn listed(s: &System, c: &[WaveColor]) -> Vec<ColorWave> {
    c.iter()
        .map(|c| ColorWave {
            wave: c.wave + 1,
            wavelength: s.wave(c.wave).mm() * 1e3,
            share: c.share,
            color: c.rgb,
        })
        .collect()
}

/// 正の値か
pub(super) fn positive(name: &str, v: Option<f64>) -> Result<()> {
    match v {
        Some(x) if !(x > 0.0 && x.is_finite()) => {
            Err(Error::Invalid(format!("{name} {x}: must be positive")))
        }
        _ => Ok(()),
    }
}

/// 波長ごとの光の割合 light を色で重ね、いちばん明るいチャンネルの値で割る。返り値は (R・G・B の画像, 割った値)
pub(super) fn mix(colors: &[WaveColor], light: &[Vec<f64>]) -> (Vec<Vec<f64>>, f64) {
    let n = light.first().map_or(0, Vec::len);
    let mut img = vec![vec![0.0; n]; 3];
    for (c, l) in colors.iter().zip(light) {
        for (ch, k) in img.iter_mut().zip(c.rgb) {
            for (o, v) in ch.iter_mut().zip(l) {
                *o += c.share * k * v;
            }
        }
    }
    let top = img.iter().flatten().copied().fold(0.0, f64::max);
    if top > 0.0 {
        img.iter_mut().flatten().for_each(|v| *v /= top);
    }
    (img, top)
}

/// 図の画像（表示の明るさ = 値^(1/gamma)）
pub(super) fn shown(
    w: usize,
    h: usize,
    ch: &[Vec<f64>],
    extent: [f64; 4],
    gamma: f64,
) -> Option<Image> {
    if w == 0 || h == 0 || ch.len() != 3 || ch.iter().any(|c| c.len() != w * h) {
        return None;
    }
    let rgb = (0..w * h)
        .map(|k| [0, 1, 2].map(|c: usize| ch[c][k].clamp(0.0, 1.0).powf(1.0 / gamma)))
        .collect();
    Some(Image {
        w,
        h,
        extent,
        rgb,
        range: [0.0, 1.0],
        value: Text::new("Brightness"),
        ..Default::default()
    })
}

/// 視野 f の主波長の像の F ナンバー（遮断周波数から。子午・球欠の小さい方）
pub(super) fn fno(s: &System, f: usize) -> Result<f64> {
    let c = analysis::mtf_cutoff_axes(
        s,
        FieldSel::Index(f),
        s.primary,
        super::MtfDirs::Field.core(),
    )?;
    Ok(1.0 / (s.wave(s.primary).mm() * c.tan.max(c.sag)))
}

/// 像面が角度で測る系では使えない
pub(super) fn focal(s: &System, what: &str) -> Result<()> {
    if s.afocal {
        return Err(Error::Invalid(format!("{what}: the image space is afocal")));
    }
    Ok(())
}

// ----------------------------------------------------------------------------------- color-psf

/// 色つきの点像の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ColorPsfParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength numbers (from 1; all weighted wavelengths if omitted)
    pub waves: Option<Vec<usize>>,
    /// How the point image of each wavelength is computed: fft (default; the diffraction PSF) or geometric (the density of rays)
    pub method: LightMethod,
    /// geometric: number of rays in the pupil per wavelength
    #[schemars(extend("x-min" = 100))]
    pub rays: usize,
    /// Half width of the picture [lens units], the same for all fields (from the spread of the light if omitted)
    pub half: Option<f64>,
    /// Pixels from the center to the edge of the picture (the picture has 2 × cells + 1 pixels on a side)
    #[schemars(extend("x-min" = 4))]
    pub cells: usize,
    /// Gamma of the figure: the shown brightness is the value to the power 1/gamma (2.2 shows the amount of light as it is on a usual display; larger brightens the faint parts)
    pub gamma: f64,
}

impl Default for ColorPsfParams {
    fn default() -> Self {
        ColorPsfParams {
            field: None,
            waves: None,
            method: LightMethod::Fft,
            rays: 50_000,
            half: None,
            cells: 64,
            gamma: 2.2,
        }
    }
}

/// 色つきの点像の 1 視野の波長 1 つ（主波長の主光線の像点から）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PointWave {
    pub wave: usize,
    /// 重心のずれ
    #[serde(deserialize_with = "crate::nan::f")]
    pub dx: f64,
    #[serde(deserialize_with = "crate::nan::f")]
    pub dy: f64,
    /// 重心からの RMS スポット半径（光線）
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms: f64,
}

/// 色つきの点像の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ColorPsfRow {
    /// Field number (from 1)
    pub field: usize,
    /// R・G・B の画像（行優先、行 0 が +y、列 0 が −x。直線の明るさで、いちばん明るい値が 1）
    pub image: Vec<Vec<f64>>,
    /// 画像の 1 に当たる明るさ（画素に入る光の割合。視野どうしの明るさを比べるため）
    #[serde(deserialize_with = "crate::nan::f")]
    pub peak: f64,
    /// 画像に入った光の割合
    #[serde(deserialize_with = "crate::nan::f")]
    pub inside: f64,
    pub waves: Vec<PointWave>,
}

/// 色つきの点像の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ColorPsfOut {
    pub unit: String,
    pub method: LightMethod,
    /// 画素の大きさと、画像の一辺の画素の数
    pub pixel: f64,
    pub size: usize,
    pub gamma: f64,
    pub waves: Vec<ColorWave>,
    pub rows: Vec<ColorPsfRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct ColorPsf;

/// 自動の広さを見る光線の数
const LOOK_RAYS: usize = 2000;

/// 主波長の主光線の像点から、光の 95 % が入る半径（光線、選んだ波長を合わせて）
fn reach(s: &System, f: usize, colors: &[WaveColor]) -> Result<f64> {
    let (px, py) = sunflower(LOOK_RAYS);
    let mut r = Vec::new();
    for c in colors {
        let sp = Spots::pupil(s, FieldSel::Index(f), c.wave, &px, &py)?;
        r.extend(sp.pts.iter().map(|p| {
            let d = (p[0] - sp.chief.0).hypot(p[1] - sp.chief.1);
            (d, c.share * p[2] / sp.total)
        }));
    }
    r.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sum = 0.0;
    for (d, w) in &r {
        sum += w;
        if sum >= 0.95 {
            return Ok(*d);
        }
    }
    Ok(r.last().map_or(0.0, |x| x.0))
}

impl Analysis for ColorPsf {
    type Params = ColorPsfParams;
    type Output = ColorPsfOut;
    figure_fns!(ColorPsfOut, color_psf);
    fn meta(&self) -> Meta {
        Meta {
            name: "color-psf",
            about: "Point images in color: the PSFs of the wavelengths overlaid in their colors",
            help: "Point images in color: the image of a white point at each field, with the point images of the wavelengths overlaid in the color of each wavelength and weighted by the wavelength weights. The colors are balanced so that light with all wavelengths at the same place is white: an image without chromatic aberration is white, and colored fringes show where the wavelengths separate. Lateral color is included (the center is the chief ray of the primary wavelength)",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &ColorPsfParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, None);
        vec![
            Load::new("cells", &[p.cells, p.cells], 9 * nf * size::CELL),
            Load::new("rays", &[p.rays], nf * nw * SPOT_POINT),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ColorPsfParams) -> Result<ColorPsfOut> {
        let s = cx.system;
        focal(s, "color-psf")?;
        positive("half", p.half)?;
        positive("gamma", Some(p.gamma))?;
        let (colors, mut warnings) = chosen(s, &p.waves)?;
        let list = fields(s, p.field)?;
        let half = match p.half {
            Some(h) => h,
            None => {
                let lam = (colors.iter())
                    .map(|c| s.wave(c.wave).mm())
                    .fold(0.0, f64::max);
                let mut top = 0.0f64;
                for &f in &list {
                    // 出せない視野は下の視野の計算で注意にする
                    let one =
                        reach(s, f, &colors).and_then(|r| Ok(1.2 * r + 3.0 * lam * fno(s, f)?));
                    if let (_, Ok(r)) = keep_vignetted(f, one)? {
                        top = top.max(r);
                    }
                }
                if top > 0.0 {
                    ceil_125(top)
                } else {
                    1.0
                }
            }
        };
        let pixel = half / (p.cells as f64 + 0.5);
        let m = p.method.core(p.rays);
        let used: Vec<usize> = colors.iter().map(|c| c.wave).collect();
        let done = par::map(&list, |&f| -> Result<_> {
            par::check_cancel()?;
            let at = FieldSel::Index(f);
            let mut notes = GridNotes::default();
            let light = Light::of_field(s, at, &used, m, half, &mut notes)?;
            let got = par::try_map(&(0..used.len()).collect::<Vec<_>>(), |&c| -> Result<_> {
                let sp = analysis::spot(s, at, Waves::One(used[c]), 6)?;
                let chief = match &light[c] {
                    Light::Rays(r) => r.chief,
                    Light::Psf(p) => p.center,
                };
                let row = PointWave {
                    wave: used[c] + 1,
                    dx: sp.centroid.0 - chief.0,
                    dy: sp.centroid.1 - chief.1,
                    rms: sp.rms_centroid,
                };
                Ok((light[c].pixels(pixel, p.cells), row))
            })?;
            Ok((got, notes))
        });
        let mut notes = GridNotes::default();
        let mut rows = Vec::new();
        for (&f, got) in list.iter().zip(done) {
            let row = got.map(|(v, n)| {
                notes.merge(&n);
                let (light, waves): (Vec<_>, Vec<_>) = v.into_iter().unzip();
                let inside = (colors.iter().zip(&light))
                    .map(|(c, l)| c.share * l.iter().sum::<f64>())
                    .sum();
                let (image, peak) = mix(&colors, &light);
                ColorPsfRow {
                    field: f + 1,
                    image,
                    peak,
                    inside,
                    waves,
                }
            });
            rows.push(keep_vignetted(f, row)?);
        }
        let rows = skip_vignetted(rows, &mut warnings)?;
        warnings.extend(notes.lines());
        Ok(ColorPsfOut {
            unit: spot_unit(s),
            method: p.method,
            pixel,
            size: 2 * p.cells + 1,
            gamma: p.gamma,
            waves: listed(s, &colors),
            rows,
            warnings,
        })
    }
}

/// 色つきの点像の図: 視野ごとに 1 枚（同じ縮尺、明るさは視野ごとにいちばん明るい所が白）
fn color_psf(v: &ColorPsfOut, fx: &FigureCx) -> Option<Figure> {
    let (k, unit) = micro(&v.unit);
    let half = 0.5 * v.size as f64 * v.pixel * k;
    let axis = |n: &str| {
        PlotAxis::new(Text::raw(format!("{n} [{unit}]")))
            .unit(unit.clone())
            .range(-half, half)
    };
    let mut panels = Vec::new();
    for r in &v.rows {
        let im = shown(
            v.size,
            v.size,
            &r.image,
            [-half, half, -half, half],
            v.gamma,
        )?;
        let mut p = Panel::image(axis("x"), axis("y"), im);
        p.equal = true;
        p.title = Some(fx.field_name(r.field));
        p.readings = (r.waves.iter())
            .map(|w| {
                Row::new(
                    fx.wave_name(w.wave),
                    Text::of(
                        "centroid ({}, {}), RMS radius {} {}",
                        vec![
                            sig(w.dx * k, 3).into(),
                            sig(w.dy * k, 3).into(),
                            sig(w.rms * k, 3).into(),
                            unit.clone().into(),
                        ],
                    ),
                )
            })
            .collect();
        panels.push(p);
    }
    let view = View {
        columns: panels.len().min(3),
        panels,
        key: wave_keys(fx, &v.waves.iter().map(|w| w.wave).collect::<Vec<_>>()),
        ..Default::default()
    };
    Some(
        Figure::new(Text::new("Point images in color"), fx, vec![view])
            .warnings(&v.warnings)
            .note(brightness(v.gamma)),
    )
}

/// 明るさの見せ方の注記
pub(super) fn brightness(gamma: f64) -> Text {
    Text::of(
        "The brightest point of each picture is white (gamma {})",
        vec![sig(gamma, 3).into()],
    )
}

// --------------------------------------------------------------------------------- color-focus

/// スルーフォーカスの断面の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ColorFocusParams {
    /// Field number (from 1; all fields if omitted)
    pub field: Option<usize>,
    /// Wavelength numbers (from 1; all weighted wavelengths if omitted)
    pub waves: Option<Vec<usize>>,
    /// Image shift range ±range [lens units] (+ along the light; if omitted, from the depth of focus and the focus of each wavelength)
    pub range: Option<f64>,
    /// Number of shift points (from −range to +range)
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Direction across the light shown in the picture: y (default) or x. The light is summed along the other direction
    pub across: Across,
    /// Half height of the picture [lens units] from the chief ray of the primary wavelength (from the spread of the light at the ends of the range if omitted)
    pub half: Option<f64>,
    /// Number of bands across the height
    #[schemars(extend("x-min" = 2))]
    pub bands: usize,
    /// How the light of each wavelength is computed: geometric (default; the density of rays) or fft (the diffraction PSF at each shift; takes long when the range is much larger than the depth of focus)
    pub method: LightMethod,
    /// geometric: number of rays in the pupil per wavelength
    #[schemars(extend("x-min" = 100))]
    pub rays: usize,
    /// Gamma of the figure: the shown brightness is the value to the power 1/gamma (2.2 shows the amount of light as it is on a usual display; larger brightens the faint parts)
    pub gamma: f64,
}

impl Default for ColorFocusParams {
    fn default() -> Self {
        ColorFocusParams {
            field: None,
            waves: None,
            range: None,
            points: 81,
            across: Across::Y,
            half: None,
            bands: 121,
            method: LightMethod::Geometric,
            rays: 10_000,
            gamma: 2.2,
        }
    }
}

/// スルーフォーカスの断面の 1 視野の波長 1 つ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FocusWave {
    pub wave: usize,
    /// 重心からの RMS スポット半径（光線）が最小になる像面のずらし（求められなければ null）
    #[serde(deserialize_with = "crate::nan::f")]
    pub best_focus: f64,
    /// そこでの RMS スポット半径
    #[serde(deserialize_with = "crate::nan::f")]
    pub rms: f64,
}

/// スルーフォーカスの断面の 1 視野
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ColorFocusRow {
    /// Field number (from 1)
    pub field: usize,
    /// R・G・B の画像（行優先、列が像面のずらし shift の順、行 0 が + の側の端の帯。直線の明るさで、いちばん明るい値が 1）
    pub image: Vec<Vec<f64>>,
    /// 画像の 1 に当たる明るさ（帯に入る光の割合）
    #[serde(deserialize_with = "crate::nan::f")]
    pub peak: f64,
    pub waves: Vec<FocusWave>,
}

/// スルーフォーカスの断面の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ColorFocusOut {
    pub unit: String,
    pub method: LightMethod,
    pub across: Across,
    /// 像面のずらし（光の進む向きに正）
    pub shift: Vec<f64>,
    /// 画像の高さの半分と、帯の数
    pub half: f64,
    pub bands: usize,
    pub gamma: f64,
    pub waves: Vec<ColorWave>,
    pub rows: Vec<ColorFocusRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub(super) struct ColorFocus;

/// 視野 f の波長ごとの最良の像面
fn best(s: &System, f: usize, colors: &[WaveColor]) -> Result<Vec<FocusWave>> {
    (colors.iter())
        .map(|c| {
            // 光の来ない視野はここで分ける（下の最小の探しは理由を分けない）
            let sp = analysis::spot(s, FieldSel::Index(f), Waves::One(c.wave), 6)?;
            if sp.x.is_empty() {
                lensbench_core::invalid!(code = lensbench_core::error::code::ALL_VIGNETTED; "no ray of the field reaches the image");
            }
            let b = sweep::best_spot_focus(s, &[f], Waves::One(c.wave), 6);
            par::check_cancel()?;
            Ok(FocusWave {
                wave: c.wave + 1,
                best_focus: b.as_ref().map_or(f64::NAN, |b| b.shift),
                rms: b.as_ref().map_or(f64::NAN, |b| b.rms),
            })
        })
        .collect()
}

impl Analysis for ColorFocus {
    type Params = ColorFocusParams;
    type Output = ColorFocusOut;
    figure_fns!(ColorFocusOut, color_focus);
    fn meta(&self) -> Meta {
        Meta {
            name: "color-focus",
            about: "Through-focus section in color: the light before and behind the image, overlaid in the colors of the wavelengths",
            help: "Through-focus section in color: the image surface is shifted over ±range (as in mtf-focus), and the light on it, summed along x (across y) or y (across x), becomes one column of the picture. The wavelengths are overlaid in their colors, balanced as in color-psf: a waist at a different shift for each color is axial color, and colors that part up and down are lateral color. Heights are from the chief ray of the primary wavelength at each shift",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &ColorFocusParams) -> Vec<Load> {
        let (nf, nw) = counts(cx, p.field, None);
        vec![
            Load::new("points", &[p.points, p.bands], 3 * nf * size::CELL),
            Load::new("rays", &[p.rays], nf * nw * size::RAY),
        ]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ColorFocusParams) -> Result<ColorFocusOut> {
        let s = cx.system;
        focal(s, "color-focus")?;
        positive("range", p.range)?;
        positive("half", p.half)?;
        positive("gamma", Some(p.gamma))?;
        let (colors, mut warnings) = chosen(s, &p.waves)?;
        let list = fields(s, p.field)?;
        let found = par::map(&list, |&f| {
            best(s, f, &colors).and_then(|b| Ok((f, b, fno(s, f)?)))
        });
        let found = (list.iter().zip(found))
            .map(|(&f, r)| keep_vignetted(f, r))
            .collect::<Result<Vec<_>>>()?;
        let found = skip_vignetted(found, &mut warnings)?;
        let range = match p.range {
            Some(r) => r,
            None => {
                // 最良の像面まで + 焦点深度の数倍（波長の深度 ±2 λN²、最小の RMS の光束がその 2 倍ほどに広がるまで）
                let mut top = 0.0f64;
                for (_, b, n) in &found {
                    for w in b.iter().filter(|w| w.best_focus.is_finite()) {
                        let lam = s.wave(w.wave - 1).mm();
                        top =
                            top.max(w.best_focus.abs() + (6.0 * lam * n * n).max(4.0 * n * w.rms));
                    }
                }
                if !(top > 0.0) {
                    lensbench_core::invalid!(
                        "color-focus: the light has no focus near the image (give range)"
                    );
                }
                ceil_125(1.2 * top)
            }
        };
        let fast = found.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);
        let half = p.half.unwrap_or_else(|| ceil_125(0.55 * range / fast));
        let shift = sweep::steps_sym(range, p.points);
        let edges: Vec<f64> = (0..=p.bands)
            .map(|k| half * (2.0 * k as f64 / p.bands as f64 - 1.0))
            .collect();
        let m = p.method.core(p.rays);
        // 像面のずらしごとの系。光線がまっすぐ進む平らな像面なら、光線の密度は 1 回だけ追って伸ばす
        let base = lensbench_core::focus::FocusBase::new(s);
        let moved = (shift.iter())
            .map(|&z| sweep::defocus_shared(s, z, base.as_ref()))
            .collect::<Result<Vec<_>>>()?;
        let ahead: Option<Vec<f64>> = (p.method == LightMethod::Geometric
            && lensbench_core::focus::straight_to_image(s))
        .then(|| {
            (moved.iter())
                .map(|d| lensbench_core::focus::image_shift(s, d))
                .collect()
        })
        .flatten();
        let used: Vec<usize> = colors.iter().map(|c| c.wave).collect();
        let nc = used.len();
        let pairs: Vec<(usize, usize)> = (found.iter())
            .flat_map(|x| used.iter().map(move |&w| (x.0, w)))
            .collect();
        let beams = match &ahead {
            Some(_) => par::try_map(&pairs, |&(f, w)| {
                par::check_cancel()?;
                Beam::new(s, FieldSel::Index(f), w, p.rays)
            })?,
            None => Vec::new(),
        };
        // 視野 × 像面のずらしごとに、全部の波長の列
        let jobs: Vec<(usize, usize)> = (0..found.len())
            .flat_map(|k| (0..shift.len()).map(move |i| (k, i)))
            .collect();
        let x = p.across == Across::X;
        let done = par::map(&jobs, |&(k, i)| -> Result<_> {
            par::check_cancel()?;
            let mut notes = GridNotes::default();
            if let Some(z) = &ahead {
                let one = |b: &Beam| b.bands(z[i], x, half, p.bands);
                return Ok((beams[k * nc..][..nc].iter().map(one).collect(), notes));
            }
            let f = FieldSel::Index(found[k].0);
            let light = Light::of_field(&moved[i], f, &used, m, 0.0, &mut notes)?;
            let cols = light.iter().map(|l| l.bands(x, &edges));
            Ok((cols.collect::<Result<Vec<_>>>()?, notes))
        });
        let mut done = done.into_iter();
        let mut notes = GridNotes::default();
        let (np, nb) = (shift.len(), p.bands);
        let mut rows = Vec::new();
        for (f, waves, _) in found {
            // 列が像面のずらし、行 0 が + の側
            let mut light = vec![vec![0.0; np * nb]; nc];
            for (i, r) in done.by_ref().take(np).enumerate() {
                let (cols, n) = r.map_err(|e| {
                    let z = shift[i];
                    e.map_message(|e| format!("field {} at shift {z}: {e}", f + 1))
                })?;
                notes.merge(&n);
                for (img, col) in light.iter_mut().zip(&cols) {
                    for (b, v) in col.iter().enumerate() {
                        img[(nb - 1 - b) * np + i] = *v;
                    }
                }
            }
            let (image, peak) = mix(&colors, &light);
            rows.push(ColorFocusRow {
                field: f + 1,
                image,
                peak,
                waves,
            });
        }
        warnings.extend(notes.lines());
        Ok(ColorFocusOut {
            unit: spot_unit(s),
            method: p.method,
            across: p.across,
            shift,
            half,
            bands: nb,
            gamma: p.gamma,
            waves: listed(s, &colors),
            rows,
            warnings,
        })
    }
}

/// スルーフォーカスの断面の図: 視野ごとに 1 枚。波長ごとの最良の像面を、波長の色の縦線で
fn color_focus(v: &ColorFocusOut, fx: &FigureCx) -> Option<Figure> {
    let (k, unit) = micro(&v.unit);
    let (a, b) = (*v.shift.first()?, *v.shift.last()?);
    let step = (b - a) / (v.shift.len().max(2) - 1) as f64;
    let half = v.half * k;
    let across = match v.across {
        Across::Y => "y",
        Across::X => "x",
    };
    let mut panels = Vec::new();
    for r in &v.rows {
        let ext = [a - 0.5 * step, b + 0.5 * step, -half, half];
        let im = shown(v.shift.len(), v.bands, &r.image, ext, v.gamma)?;
        let mut p = Panel::image(
            PlotAxis::new(Text::of("Image shift [{}]", vec![v.unit.clone().into()]))
                .unit(v.unit.clone())
                .range(ext[0], ext[1]),
            PlotAxis::new(Text::raw(format!("{across} [{unit}]")))
                .unit(unit.clone())
                .range(-half, half),
            im,
        );
        // 横は像面のずらし、縦は像の高さで桁が違うので、縦横の縮尺は別にする
        p.equal = false;
        p.title = Some(fx.field_name(r.field));
        for w in r.waves.iter().filter(|w| w.best_focus.is_finite()) {
            if w.best_focus >= a && w.best_focus <= b {
                p.rules.push(Rule {
                    vertical: true,
                    at: w.best_focus,
                    tone: Tone::Wave(w.wave),
                    stroke: Stroke::Dotted,
                });
            }
        }
        p.readings = (r.waves.iter())
            .filter(|w| w.best_focus.is_finite())
            .map(|w| {
                Row::new(
                    fx.wave_name(w.wave),
                    Text::of(
                        "smallest RMS radius {} {} at shift {} {}",
                        vec![
                            sig(w.rms * k, 3).into(),
                            unit.clone().into(),
                            sig(w.best_focus, 4).into(),
                            v.unit.clone().into(),
                        ],
                    ),
                )
            })
            .collect();
        panels.push(p);
    }
    let view = View {
        columns: panels.len().min(2),
        panels,
        key: wave_keys(fx, &v.waves.iter().map(|w| w.wave).collect::<Vec<_>>()),
        ..Default::default()
    };
    Some(
        Figure::new(Text::new("Through-focus section in color"), fx, vec![view])
            .warnings(&v.warnings)
            .note(brightness(v.gamma))
            .note(Text::new(
                "Dotted lines: the image shift with the smallest RMS spot radius of each wavelength",
            )),
    )
}
