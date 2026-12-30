//! イメージシミュレーション（OpticStudio の Image Simulation 相当）: PNG を読んで写し、PNG・JSON に書く

use lensbench_core::mem::{size, Load};
use std::path::{Path, PathBuf};

use lensbench_analysis::charts::Chart;
use lensbench_analysis::correction::ImageFix;
use lensbench_analysis::imagesim::{image_sim, Aberrations, Flip, ImageSimOpts, Rotate, SimImage};
use lensbench_analysis::{Analysis, Cx, Meta, Saved};
use lensbench_core::projection::Projection;
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 収差のかけ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Aber {
    /// 歪曲と相対照度だけ
    None,
    /// 回折 PSF
    #[default]
    Diffraction,
    /// 幾何 PSF
    Geometric,
    /// Huygens PSF
    Huygens,
}

/// 画像の反転
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum FlipP {
    /// 反転しない
    #[default]
    None,
    /// 上下
    TopBottom,
    /// 左右
    LeftRight,
    /// 上下と左右
    Both,
}

impl From<FlipP> for Flip {
    fn from(f: FlipP) -> Flip {
        match f {
            FlipP::None => Flip::None,
            FlipP::TopBottom => Flip::TopBottom,
            FlipP::LeftRight => Flip::LeftRight,
            FlipP::Both => Flip::Both,
        }
    }
}

/// 元画像のサンプル（[`Chart`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ChartP {
    /// White grid lines and dots on black
    #[default]
    Grid,
    /// The grid in RGB: white lines, and dots in red, green, blue and white (lateral color)
    ColorGrid,
    /// White points on black in RGB (the shape and color of the point image)
    Points,
    /// Checkerboard
    Checker,
    /// Three-bar targets with the spacing of the USAF 1951 target
    #[serde(rename = "usaf-1951")]
    Usaf1951,
    /// Steps of brightness from 0 to 1
    GraySteps,
    /// Resolution chart (16:9) modeled on the ISO 12233:2000 chart: wedges, slanted edges and bars of 100 to 2000 LW/PH (not a chart that conforms to the standard)
    #[serde(rename = "iso-12233-style")]
    Iso12233Style,
    /// Resolution chart (3:2) drawn from the dimensions of the CIPA resolution chart in ISO 12233:2024 Annex A: wedges and sweeps of 200 to 2500 LW/PH, slanted squares (not a chart that conforms to the standard)
    CipaStyle,
    /// Sine wave star of 144 cycles (29:27) drawn from the dimensions in ISO 12233:2024 Annex E, with 16 gray patches (not a chart that conforms to the standard)
    SineStar,
    /// Nine slanted stars of 20 % and 5 % reflectance (3:2) drawn from the dimensions in ISO 12233:2024 Annex C, without the gray patches (not a chart that conforms to the standard)
    SlantedStar,
}

impl From<ChartP> for Chart {
    fn from(c: ChartP) -> Chart {
        match c {
            ChartP::Grid => Chart::Grid,
            ChartP::ColorGrid => Chart::ColorGrid,
            ChartP::Points => Chart::Points,
            ChartP::Checker => Chart::Checker,
            ChartP::Usaf1951 => Chart::Usaf1951,
            ChartP::GraySteps => Chart::GraySteps,
            ChartP::Iso12233Style => Chart::Iso12233Style,
            ChartP::CipaStyle => Chart::CipaStyle,
            ChartP::SineStar => Chart::SineStar,
            ChartP::SlantedStar => Chart::SlantedStar,
        }
    }
}

/// 図と PNG で白にする明るさ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum White {
    /// Brightness 1 (the on-axis value of an unaberrated uniform source of 1)
    #[default]
    One,
    /// The largest value of the image
    Max,
}

/// イメージシミュレーションの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ImageSimParams {
    /// Source image (PNG, gray or RGB; the built-in chart if omitted)
    #[schemars(extend("x-kind" = "path"))]
    pub input: Option<PathBuf>,
    /// Built-in chart used as the source image when no file is given
    pub chart: ChartP,
    /// Height of the built-in chart [pixels] (if omitted, 1280 for usaf-1951, 1080 for iso-12233-style, cipa-style, sine-star and slanted-star, 512 for the others). Lines finer than this many LW/PH turn gray (the finest of iso-12233-style need 2000, those of cipa-style and sine-star 2500)
    #[schemars(extend("x-min" = 16))]
    pub chart_height: Option<usize>,
    /// Full height of the source image in field units (if omitted, the corners reach the largest field: √2 × the largest field for a square image, as in OpticStudio). The image is centered on the axis (or on the field given by field); row 0 (top) is +y
    pub field_height: Option<f64>,
    /// PSF grid points across the image in x (the PSF is interpolated between them)
    #[schemars(extend("x-min" = 1))]
    pub psf_x: usize,
    /// PSF grid points across the image in y
    #[schemars(extend("x-min" = 1))]
    pub psf_y: usize,
    /// Distortion and relative illumination grid points on a side
    #[schemars(extend("x-min" = 2))]
    pub map_grid: usize,
    /// Aberrations: diffraction (FFT PSF at each PSF grid point), geometric (ray density of a pupil grid at each PSF grid point), huygens (Huygens PSF on the image surface at each PSF grid point; on the GPU if there is one) or none (distortion and relative illumination only)
    pub aberrations: Aber,
    /// Pupil grid side of the PSF (automatic if omitted; 64 for the geometric PSF)
    pub pupil: Option<usize>,
    /// Image grid side of the PSF before it is binned to detector pixels (if omitted, 64 to 512 from the spread of the PSF at each PSF grid point; 64 for the Huygens PSF)
    #[schemars(extend("x-min" = 8))]
    pub psf_points: Option<usize>,
    /// Detector pixel size [lens units] (if omitted, the pixel of the sensor of the project's detector at the image surface, else the on-axis image of one source pixel)
    pub pixel: Option<f64>,
    /// Detector width [pixels] (if both width and height are omitted, the pixel count of the project's detector sensor, else the same as the source)
    pub width: Option<usize>,
    /// Detector height [pixels] (as width)
    pub height: Option<usize>,
    /// Include relative illumination
    pub relative_illumination: bool,
    /// Gray only: wavelength number (from 1; all weighted wavelengths if omitted)
    pub wave: Option<usize>,
    /// RGB only: wavelength numbers for R, G and B (from 1; the system's wavelengths 1 to 3, shortest as B, if omitted)
    pub rgb_waves: Option<Vec<usize>>,
    /// Field number (from 1) at the center of the source image; the detector is centered on its chief ray image (the axis if omitted)
    pub field: Option<usize>,
    /// Flip the source image: none, top-bottom, left-right or both (before the rotation)
    pub flip_source: FlipP,
    /// Rotate the source image counterclockwise by 0, 90, 180 or 270 degrees (after the flip)
    pub rotate: u32,
    /// Flip the detector image: none, top-bottom, left-right or both
    pub flip_image: FlipP,
    /// Also give the image after correcting the distortion in camera, beside the one before it. The three corrections undo what is computed for the system, as in camera-correction; the pixels are read by cubic interpolation, and --save writes the corrected image
    pub correct_distortion: bool,
    /// Correct the lateral color in the image, with one magnification curve per channel (RGB images only)
    pub correct_lateral_color: bool,
    /// Correct the light falloff in the image (the brightness of the corners is raised to that of the axis)
    pub correct_vignetting: bool,
    /// How far to correct, from 0 (not at all) to 1 (completely)
    pub correct_amount: f64,
    /// Brightness shown as white in the figure and the PNG (the values of the result do not change): one or max
    pub white: White,
    /// Gamma of the figure and the PNG: the shown brightness is the value to the power 1/gamma (above 1 brightens the dark parts; the values of the result do not change)
    pub gamma: f64,
    /// Include the detector image in the result (always in .json output)
    pub grid: bool,
    /// Projection of the image after correcting the distortion: tan (f tan θ), theta (f θ), sin (f sin θ), equisolid (2f sin(θ/2)) or stereographic (2f tan(θ/2)). The projection of the system if omitted
    pub correct_projection: Option<Projection>,
}

impl Default for ImageSimParams {
    fn default() -> Self {
        ImageSimParams {
            input: None,
            chart: ChartP::Grid,
            chart_height: None,
            field_height: None,
            psf_x: 5,
            psf_y: 5,
            map_grid: 17,
            aberrations: Aber::Diffraction,
            pupil: None,
            psf_points: None,
            pixel: None,
            width: None,
            height: None,
            relative_illumination: true,
            wave: None,
            rgb_waves: None,
            field: None,
            flip_source: FlipP::None,
            rotate: 0,
            flip_image: FlipP::None,
            correct_distortion: false,
            correct_lateral_color: false,
            correct_vignetting: false,
            correct_amount: 1.0,
            white: White::One,
            gamma: 1.0,
            grid: false,
            correct_projection: None,
        }
    }
}

/// 元の画像と、その細かさの像面での値
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub(super) struct SourceImage {
    /// 組み込みの図の名前（ファイルの画像なら省く）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<String>,
    pub width: usize,
    pub height: usize,
    /// 1 画素の軸上の像の大きさ [レンズ単位]
    pub pixel: f64,
    /// 元の画像で 100 LW/PH（画像の高さに白と黒の線が合わせて 100 本）の線が、軸上の像で何本/mm の組か（歪曲は入れない。
    /// アフォーカル像空間では省く）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lp_mm_at_100_lw_ph: Option<f64>,
    /// 元の画像の画素で表せる限り（1 画素の幅の線）の細かさ [本/mm]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_lp_mm: Option<f64>,
    /// 組み込みの図のいちばん細かい線 [LW/PH]（線の無い図・ファイルの画像では省く）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finest_lw_ph: Option<f64>,
    /// 同じ線の軸上の像での細かさ [本/mm]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finest_lp_mm: Option<f64>,
}

/// 値から見せる明るさ（0〜1）への変え方（図と PNG だけ）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub(super) struct Display {
    /// 白にする値
    pub white: f64,
    pub gamma: f64,
}

impl Display {
    /// 結果の JSON の `display` から（無ければそのまま見せる）
    pub(super) fn of(v: &Value) -> Display {
        let get = |k: &str| v[k].as_f64().filter(|x| *x > 0.0).unwrap_or(1.0);
        Display {
            white: get("white"),
            gamma: get("gamma"),
        }
    }

    fn plain(self) -> bool {
        self.white == 1.0 && self.gamma == 1.0
    }

    pub(super) fn show(self, v: f64) -> f64 {
        (v / self.white).clamp(0.0, 1.0).powf(1.0 / self.gamma)
    }
}

/// イメージシミュレーションの結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub(super) struct ImageSimResult {
    pub width: usize,
    pub height: usize,
    /// チャンネルの数（1: グレー、3: R・G・B）
    pub channels: usize,
    /// 検出器の画素の大きさ [レンズ単位]
    pub pixel: f64,
    /// 検出器の中心（中心の視野の主光線の像点。既定は軸上）
    pub center: [f64; 2],
    /// 画素の大きさか数をセンサから取ったプロジェクトの検出器の id（pixel・width・height を全部与えたか検出器が無ければ省く）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detector: Option<String>,
    /// 元の画像の高さ（全体）[視野の単位]
    pub field_height: f64,
    pub source: SourceImage,
    /// 像の最大値（1 = 収差なしで一様な元の画像の軸上の明るさ）
    pub max: f64,
    /// 図と PNG の見せ方（`max`・`image` の値には掛けていない）
    pub display: Display,
    /// 検出器の像（チャンネルごとに行優先、行 0 が上 = 像面の +y。grid または .json のときだけ）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<Vec<Vec<f64>>>,
    /// カメラ内補正の後の像（correct_… のどれかを選んで、image を出すときだけ。画素の数と大きさは image と同じ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrected: Option<Vec<Vec<f64>>>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    #[serde(skip)]
    #[schemars(skip)]
    full: Vec<Vec<f64>>,
    #[serde(skip)]
    #[schemars(skip)]
    full_corrected: Option<Vec<Vec<f64>>>,
}

pub(super) struct ImageSim;

impl Analysis for ImageSim {
    type Params = ImageSimParams;
    type Output = ImageSimResult;
    fn figure(
        &self,
        o: &ImageSimResult,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::image_sim(
            (o.width, o.height),
            o.pixel,
            o.center,
            (&o.full, o.full_corrected.as_deref()),
            (json!(o.display), json!(o.source)),
            &o.warnings,
            fx,
        )
    }
    fn figure_json(
        &self,
        v: &Value,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::image_sim_json(v, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn figure_params(&self, p: &mut serde_json::Map<String, Value>) {
        p.entry("grid").or_insert(Value::Bool(true));
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "image-sim",
            about: "Image simulation: a source image through the system's diffraction PSF, distortion and relative illumination",
            help: "Places the source image (PNG; gray uses all weighted wavelengths, RGB one wavelength per channel) in the object field and images it onto a detector, as OpticStudio's Image Simulation: chief ray image positions (distortion and lateral color), relative illumination, and the FFT PSF on a grid of fields (interpolated between the grid points; FFT convolution). Brightness 1 is the on-axis value of an unaberrated uniform source of 1; --white max and --gamma change only how the figure and the PNG show it. --save writes the detector image as PNG (16 bit) or JSON",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, p: &ImageSimParams) -> Vec<Load> {
        // 画像と核の大きさは、元の画像と像の倍率が決まってから計算の中で見積もる
        let pupil = match p.aberrations {
            Aber::Geometric => p.pupil.unwrap_or(0),
            _ => 0,
        };
        vec![
            Load::new("map grid", &[p.map_grid, p.map_grid], 1100),
            Load::new("PSF grid", &[p.psf_x, p.psf_y], 200),
            Load::new("pupil grid", &[pupil, pupil], size::RAY),
        ]
    }
    fn field_sizes(&self) -> &'static [&'static str] {
        &["field_height"]
    }
    fn at_image(&self) -> bool {
        true
    }
    fn run(&self, cx: &Cx<'_>, p: &ImageSimParams) -> Result<ImageSimResult> {
        let s = cx.system;
        let src = match &p.input {
            Some(f) => {
                let (w, h, ch) = lensbench_export::image::read_png(f)
                    .map_err(|e| Error::Io(format!("{}: {e}", f.display())))?;
                SimImage {
                    width: w,
                    height: h,
                    channels: ch,
                }
            }
            None => {
                let c = Chart::from(p.chart);
                c.draw(p.chart_height.unwrap_or(c.default_height()))?
            }
        };
        if !(p.gamma > 0.0 && p.gamma.is_finite()) {
            let gamma = p.gamma;
            return Err(Error::Invalid(format!("gamma {gamma}: must be positive")));
        }
        let channel_waves = match &p.rgb_waves {
            None => None,
            Some(v) if v.len() == 3 && v.iter().all(|&w| w >= 1) => {
                Some([v[0] - 1, v[1] - 1, v[2] - 1])
            }
            Some(v) => {
                return Err(Error::Invalid(format!(
                    "rgb_waves {v:?}: give 3 wavelength numbers from 1"
                )))
            }
        };
        let rotate = match p.rotate {
            0 => Rotate::R0,
            90 => Rotate::R90,
            180 => Rotate::R180,
            270 => Rotate::R270,
            r => {
                return Err(Error::Invalid(format!(
                    "rotate {r}: give 0, 90, 180 or 270 degrees"
                )))
            }
        };
        let center_field = match p.field {
            None => (0.0, 0.0),
            Some(n) if n >= 1 && n <= s.fields.len() => (s.fields[n - 1].x, s.fields[n - 1].y),
            Some(n) => {
                let nf = s.fields.len();
                return Err(Error::Invalid(format!(
                    "field {n}: field numbers are from 1 ({nf} in all)"
                )));
            }
        };
        // 回した後の元の画像の大きさ（視野での高さと検出器の画素の数の既定）
        let (sw, sh) = if matches!(rotate, Rotate::R90 | Rotate::R270) {
            (src.height, src.width)
        } else {
            (src.width, src.height)
        };
        let fh = p
            .field_height
            .unwrap_or_else(|| lensbench_analysis::imagesim::default_field_height(s, sw, sh));
        // 省いた画素の大きさ・数は、像面の検出器のセンサから
        let mut warnings = Vec::new();
        if lensbench_core::seidel::field_by_ray(s) {
            warnings.push("the fields are real image heights or other conditions on the real chief ray, so the image does not show the distortion of the system (use angle, object height or paraxial image height fields)".into());
        }
        let det = if s.afocal || (p.pixel.is_some() && (p.width.is_some() || p.height.is_some())) {
            None
        } else {
            lensbench_analysis::detector::DetectorPixels::of(cx, &mut warnings)
        };
        let mut from_detector = false;
        let pixel = match (p.pixel, &det) {
            (Some(x), _) => Some(x),
            (None, Some(d)) => {
                from_detector = true;
                if d.pixel_um[0] != d.pixel_um[1] {
                    warnings.push(format!(
                        "detector {}: the pixels are {} × {} µm; the image simulation uses square pixels of {} µm",
                        d.id, d.pixel_um[0], d.pixel_um[1], d.pixel_um[0]
                    ));
                }
                Some(d.pixel_mm()[0])
            }
            (None, None) => None,
        };
        let size = match (p.width, p.height, &det) {
            (None, None, Some(d)) => {
                from_detector = true;
                Some((d.pixels[0] as usize, d.pixels[1] as usize))
            }
            (None, None, None) => None,
            (w, h, _) => Some((w.unwrap_or(sw), h.unwrap_or(sh))),
        };
        let o = ImageSimOpts {
            field_height: fh,
            psf_grid: (p.psf_x, p.psf_y),
            map_grid: p.map_grid,
            pupil: p.pupil,
            psf_points: p.psf_points,
            pixel,
            size,
            aberrations: match p.aberrations {
                Aber::None => Aberrations::None,
                Aber::Diffraction => Aberrations::Diffraction,
                Aber::Geometric => Aberrations::Geometric,
                Aber::Huygens => Aberrations::Huygens,
            },
            relative_illumination: p.relative_illumination,
            channel_waves,
            wave: match p.wave {
                Some(0) => {
                    return Err(Error::Invalid("wave: wavelength numbers are from 1".into()))
                }
                w => w.map(|w| w - 1),
            },
            center_field,
            flip_source: p.flip_source.into(),
            rotate,
            flip_image: p.flip_image.into(),
            correct: (p.correct_distortion || p.correct_lateral_color || p.correct_vignetting)
                .then_some(ImageFix {
                    distortion: p.correct_distortion,
                    lateral: p.correct_lateral_color,
                    vignetting: p.correct_vignetting,
                    amount: p.correct_amount,
                    projection: p.correct_projection.clone(),
                }),
        };
        let mut r = image_sim(s, &src, &o)?;
        warnings.append(&mut r.warnings);
        let im = r.image;
        let corrected = r.corrected.map(|c| c.channels);
        let max = im.channels.iter().flatten().copied().fold(0.0, f64::max);
        // LW/PH の画像の高さは、回す前の元の画像の高さ。1 mm の線の組の数は afocal では決まらない
        let lp_mm =
            |lw_ph: f64| (!s.afocal).then(|| lw_ph / (2.0 * src.height as f64 * r.source_pixel));
        let chart = p.input.is_none().then(|| Chart::from(p.chart));
        let finest = chart.and_then(Chart::finest);
        let source = SourceImage {
            chart: chart.map(|c| c.name().to_string()),
            width: src.width,
            height: src.height,
            pixel: r.source_pixel,
            lp_mm_at_100_lw_ph: lp_mm(100.0),
            limit_lp_mm: lp_mm(src.height as f64),
            finest_lw_ph: finest,
            finest_lp_mm: finest.and_then(lp_mm),
        };
        let display = Display {
            white: match p.white {
                White::Max if max > 0.0 => max,
                _ => 1.0,
            },
            gamma: p.gamma,
        };
        Ok(ImageSimResult {
            width: im.width,
            height: im.height,
            channels: im.channels.len(),
            pixel: r.pixel,
            center: [r.center.0, r.center.1],
            detector: det.filter(|_| from_detector).map(|d| d.id),
            field_height: fh,
            source,
            max,
            display,
            image: p.grid.then(|| im.channels.clone()),
            corrected: p.grid.then(|| corrected.clone()).flatten(),
            warnings,
            written: None,
            full: im.channels,
            full_corrected: corrected,
        })
    }
    fn save(&self, out: &ImageSimResult, path: &Path) -> Option<Result<Saved>> {
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("json") => {
                let mut v = json!(out);
                v["image"] = json!(out.full);
                if let Some(c) = &out.full_corrected {
                    v["corrected"] = json!(c);
                }
                Some(Ok(Saved::Json(v)))
            }
            Some("png") => {
                let shown: Vec<Vec<f64>>;
                let raw = out.full_corrected.as_ref().unwrap_or(&out.full);
                let full = if out.display.plain() {
                    raw
                } else {
                    shown = (raw.iter())
                        .map(|c| c.iter().map(|&v| out.display.show(v)).collect())
                        .collect();
                    &shown
                };
                Some(
                    lensbench_export::image::write_png16_channels(
                        path, out.width, out.height, full,
                    )
                    .map_err(|e| Error::Io(format!("{}: {e}", path.display())))
                    .map(|_| {
                        let mut v = json!(out);
                        v["written"] = json!(path.display().to_string());
                        Saved::Written(v)
                    }),
                )
            }
            _ => Some(Err(Error::Invalid(format!(
                "{}: the extension must be png or json",
                path.display()
            )))),
        }
    }
}
