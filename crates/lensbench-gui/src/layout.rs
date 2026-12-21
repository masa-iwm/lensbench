//! パネルと並び（レイアウト）。パネルは種類ごとに役割の決まった区画（[`Area`]、[`crate::areas`]）に入り、区画の
//! 中では egui_dock でタブ・分割でき、別の OS の窓（別モニター）にも出せる。初期の並びをいくつか用意する。
//!
//! 保存するのはパネルの種類と設定（解析の種類・視野・波長など）だけで、計算結果は保存しない。

use std::collections::BTreeMap;

use egui_dock::{DockState, NodeIndex};

pub(crate) use crate::areas::Areas;
pub(crate) use lensbench_gui_kit::frame::Area;
use serde::{Deserialize, Serialize};

use lensbench_gui_kit::i18n::{n_, tr};

pub(crate) use lensbench_docedit::conditions::Conds;

/// 解析の種類（serve の analyze の cmd）、表示名、視野・波長を選べるか
pub(crate) const ANALYSES: &[(&str, &str, bool)] = &[
    ("spot", n_("Spot"), true),
    ("mtf", n_("Diffraction MTF"), true),
    ("wavefront", n_("Wavefront Map"), true),
    ("zernike", n_("Zernike coefficients"), true),
    ("zernike-field", n_("Zernike coefficients vs field"), false),
    ("full-field-aberration", n_("Full-field aberration"), false),
    ("rms", "RMS", true),
    ("rms-map", n_("RMS field map"), false),
    ("psf", n_("Diffraction PSF"), true),
    ("geo-mtf", n_("Geometric MTF"), true),
    ("huygens-mtf", "Huygens MTF", true),
    ("mtf-field", n_("MTF vs field"), false),
    ("mtf-focus", n_("Through-focus MTF"), true),
    ("encircled", n_("Encircled energy"), true),
    ("line-spread", n_("Line / edge spread"), true),
    ("mtf-map", n_("MTF map"), false),
    ("surface-mtf", n_("Surface MTF"), false),
    ("interference", n_("Two-beam fringes"), true),
    ("pop", n_("Simple POP"), true),
    ("pop-beam", n_("POP through the system"), false),
    ("image-sim", n_("Image simulation"), false),
    ("rays", n_("Ray table"), false),
    ("coatings", n_("Coating interfaces"), false),
    ("info", n_("System data"), false),
    ("elements", n_("Element mode"), false),
    ("ghost", n_("Ghosts"), false),
    ("nsc", n_("Non-sequential trace"), false),
    ("pst", n_("Stray light PST"), false),
    ("mech-check", n_("Mechanical vignetting"), false),
    ("bom", n_("Parts list"), false),
    ("power-budget", n_("Power budget"), false),
    ("ray-fan", n_("Ray fan"), true),
    ("opd-fan", n_("OPD fan"), true),
    ("pupil-fan", n_("Pupil aberration fan"), true),
    ("field-curvature", n_("Field curvature / distortion"), false),
    ("longitudinal", n_("Longitudinal aberration"), false),
    ("lateral-color", n_("Lateral color"), false),
    ("focal-shift", n_("Chromatic focal shift"), false),
    ("grid-distortion", n_("Grid distortion"), false),
    ("seidel", n_("Seidel coefficients"), false),
    ("footprint", n_("Footprint diagram"), true),
    ("relative-illumination", n_("Relative illumination"), false),
    ("vignetting", n_("Vignetting plot"), false),
    ("gaussian-beam", n_("Paraxial Gaussian beam"), false),
    ("fiber-coupling", n_("Single-mode fiber coupling"), false),
    ("coating-curve", n_("Coating curves"), false),
    ("surface-map", n_("Surface map"), false),
    ("surface-section", n_("Surface cross section"), false),
    ("sag-table", n_("Sag table"), false),
    ("pol-pupil-map", n_("Polarization pupil map"), false),
    ("transmission", n_("Transmission"), false),
    ("transmission-fan", n_("Transmission fan"), false),
    ("pol-phase", n_("Polarization phase aberration"), false),
    ("pol-ray-trace", n_("Polarization ray trace"), false),
    ("cardinal", n_("Cardinal points"), false),
    (
        "dispersion",
        n_("Dispersion (group delay, GDD, TOD)"),
        false,
    ),
    (
        "curvature-centers",
        n_("Apparent centres of curvature"),
        false,
    ),
    ("prescription", n_("Prescription data"), false),
    ("surface-data", n_("Surface data"), false),
    ("universal-plot", n_("Universal plot"), false),
    ("system-summary", n_("System summary"), false),
];

/// 解析の一覧（同梱の [`ANALYSES`] と拡張の解析 [`crate::ext`]）: (cmd, 表示名（日本語）, 視野・波長を選べるか)
pub(crate) fn analyses() -> Vec<(&'static str, &'static str, bool)> {
    let mut v = ANALYSES.to_vec();
    v.extend(
        crate::ext::list()
            .iter()
            .map(|a| (a.cmd, a.label, a.select)),
    );
    v
}

/// 解析の説明（ツールチップ、日本語。表示は tr で）。無ければ None
pub(crate) fn analysis_help(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "spot" => "Spot diagram: ray positions on the image and RMS/GEO radius",
        "mtf" => "Diffraction MTF: modulation per frequency (tangential/sagittal), from the pupil autocorrelation",
        "wavefront" => "Wavefront: OPD map referenced to the chief ray, with P-V and RMS [waves]",
        "zernike" => "Zernike coefficients [waves] (fit of the wavefront)",
        "zernike-field" => "Zernike coefficients versus field: the wavefront fit at field points along an axis",
        "curvature-centers" => "Apparent centres of curvature and vertices of each surface seen from the front and from the back",
        "dispersion" => "Dispersion of one ray: phase and group path, group delay, GDD and TOD, by segment and against another beam",
        "cardinal" => "Cardinal points: focal, principal and nodal planes and focal lengths of the paraxial system",
        "prescription" => "Prescription data: system data, surface table, edge thicknesses, indices, global coordinates, element masses, F-numbers and cardinal points",
        "surface-data" => "Surface data: thickness, edge thickness, index, and surface and element powers of one surface",
        "rms" => "RMS (spot radius, wavefront, approximate Strehl) versus field, focus or wavelength",
        "psf" => "Diffraction PSF: DFT of the pupil function, normalized to the aberration-free peak",
        "geo-mtf" => "Geometric MTF: MTF from the ray position distribution",
        "huygens-mtf" => "Huygens MTF: Fourier transform of the Huygens PSF (frequencies on the image surface)",
        "mtf-field" => "Field MTF: MTF versus normalized field 0–1 (per frequency)",
        "mtf-focus" => "Through-focus MTF: MTF as the image plane shifts",
        "encircled" => "Encircled energy: fraction of the light within a circle, strip or square versus its size (diffraction or geometric)",
        "line-spread" => "Line and edge spread: the light integrated along one direction, in x and y (diffraction or geometric)",
        "mtf-map" => "MTF map: MTF on a grid of fields in x and y (diffraction, Huygens or geometric)",
        "surface-mtf" => "Surface MTF: the two-dimensional OTF against the frequencies in x and y (from the FFT or Huygens PSF)",
        "rms-map" => "RMS field map: RMS spot radius, wavefront and Strehl ratio on a grid of fields in x and y",
        "full-field-aberration" => "Full-field aberration: Zernike defocus, astigmatism, coma or one term on a grid of fields in x and y",
        "interference" => "Two-beam fringes: overlap of two configurations or states",
        "pop" => "Simple POP: irradiance of a field built from rays and propagated",
        "pop-beam" => "POP through the system: a beam propagated surface by surface (Gaussian, top hat or from rays)",
        "image-sim" => "Image simulation: a source image through the diffraction PSF, distortion and relative illumination",
        "rays" => "Ray table: intersections, directions and optical path per surface",
        "coatings" => "Coating boundaries: every boundary (coating, media) and how it is handled",
        "info" => "System data: focal length, F-number, pupils, image height, etc.",
        "elements" => "Lens mode: the system split into lenses, mirrors, coordinate breaks and air gaps",
        "ghost" => "Ghosts: paraxial focus, blur at the image and intensity ratio of double bounces",
        "nsc" => "Non-sequential trace: detector irradiance and power by ray path (reflections, ghosts) with the energy budget",
        "pst" => "Stray light: point source transmittance (PST) by source angle, with the paths that bring the light",
        "mech-check" => "Mechanical vignetting: share of rays outside the mechanical apertures",
        "bom" => "Parts list: the parts placed in the project with their makers, part numbers, counts and places",
        "power-budget" => "Power budget: the power of the project's light sources through each beam, block by block, to the sensor",
        "ray-fan" => "Ray fan: transverse ray error versus pupil coordinate (tangential and sagittal) per field and wavelength",
        "opd-fan" => "OPD fan: optical path difference [waves] versus pupil coordinate (tangential and sagittal)",
        "pupil-fan" => "Pupil aberration fan: where real rays aimed at the paraxial entrance pupil cross the stop, against the paraxial point [% of the stop radius]",
        "field-curvature" => "Field curvature and distortion: tangential and sagittal focus and distortion % versus field",
        "longitudinal" => "Longitudinal aberration: where on-axis rays cross the axis versus pupil height",
        "lateral-color" => "Lateral color: chief ray height of each wavelength minus the primary wavelength versus field",
        "focal-shift" => "Chromatic focal shift: paraxial focus versus wavelength relative to the primary wavelength",
        "grid-distortion" => "Grid distortion: real chief ray points of a field grid against the paraxial ideal grid",
        "seidel" => "Seidel coefficients: third-order aberration sums and first-order color per surface",
        "footprint" => "Footprint diagram: where the beam of each field crosses a surface, against its aperture",
        "relative-illumination" => "Relative illumination: image irradiance versus field relative to the axis",
        "vignetting" => "Vignetting plot: fraction of unvignetted rays versus field",
        "gaussian-beam" => "Paraxial Gaussian beam: beam size, waist, divergence and Rayleigh range after each surface",
        "fiber-coupling" => "Single-mode fiber coupling: efficiency from a source fiber at an object point into a receiver fiber at an image point",
        "coating-curve" => "Coating curves: reflectance, transmittance, absorption, diattenuation, phase and retardance of a surface versus angle or wavelength",
        "surface-map" => "Surface map: sag, curvature, slope, phase or phase slope of a surface on a grid across its clear aperture",
        "surface-section" => "Surface cross section: sag, curvature, slope, phase or phase slope of a surface along a line through the vertex",
        "sag-table" => "Sag table: sag, best-fit sphere, depth to remove and slopes of a surface along y",
        "universal-plot" => "Universal plot: a merit function term against one or two system parameters",
        "system-summary" => "System summary graphic: the key numbers of the system and the layout in one figure",
        "pol-pupil-map" => "Polarization pupil map: the polarization ellipse of the field after a surface across the pupil",
        "transmission" => "Transmission: integrated transmission of each field and wavelength, and the chief ray's surface by surface",
        "transmission-fan" => "Transmission fans: transmitted intensity across the tangential and sagittal pupil fans",
        "pol-phase" => "Polarization phase aberration: phase of Ex and Ey at the image across the pupil fans, relative to the chief ray",
        "pol-ray-trace" => "Polarization ray trace: the field, s and p vectors and coating coefficients of one ray at each surface",
        _ => return None,
    })
}

/// 解析の群の並び
pub(crate) const ANALYSIS_GROUPS: &[&str] = &[
    n_("Image quality"),
    n_("MTF / PSF"),
    n_("Aberrations"),
    n_("Interference / propagation"),
    n_("Tables / system"),
    n_("Extra analyses"),
];

/// 解析の群（一覧の見出し、日本語。表示は tr で）。拡張の解析は「追加の解析」
pub(crate) fn analysis_group(cmd: &str) -> &'static str {
    match cmd {
        "spot"
        | "wavefront"
        | "zernike"
        | "zernike-field"
        | "full-field-aberration"
        | "rms"
        | "rms-map"
        | "footprint"
        | "relative-illumination"
        | "vignetting" => "Image quality",
        "mtf" | "geo-mtf" | "huygens-mtf" | "mtf-field" | "mtf-focus" | "mtf-map"
        | "surface-mtf" | "psf" | "image-sim" | "encircled" | "line-spread" => "MTF / PSF",
        "interference" | "pop" | "pop-beam" | "gaussian-beam" | "fiber-coupling" | "nsc"
        | "pst" => "Interference / propagation",
        "ray-fan" | "opd-fan" | "pupil-fan" | "field-curvature" | "longitudinal"
        | "lateral-color" | "focal-shift" | "grid-distortion" | "seidel" => "Aberrations",
        "rays" | "coatings" | "coating-curve" | "info" | "elements" | "cardinal" | "dispersion"
        | "curvature-centers" | "prescription" | "surface-data" | "ghost" | "mech-check"
        | "bom" | "power-budget" | "surface-map" | "surface-section" | "sag-table"
        | "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace"
        | "universal-plot" | "system-summary" => "Tables / system",
        _ => "Extra analyses",
    }
}

/// 名前のパネルの種類（解析でないパネルの英語の名前 [`Tool::name`]（大文字小文字を問わない）か、解析のサブコマンドの名前。
/// 拡張の解析も）。serve の `gui_open` の `panel`
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn panel_kind(name: &str) -> Option<Kind> {
    if let Some(t) = TOOLS.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
        return Some(t.kind.clone());
    }
    find_analysis(name).map(|_| Kind::Analysis(AnaCfg::new(name)))
}

/// cmd の解析（同梱、無ければ拡張）。一覧を作らずに引く（タブの名前などで毎フレーム呼ぶ）
fn find_analysis(cmd: &str) -> Option<(&'static str, &'static str, bool)> {
    ANALYSES
        .iter()
        .find(|a| a.0 == cmd)
        .copied()
        .or_else(|| crate::ext::get(cmd).map(|a| (a.cmd, a.label, a.select)))
}

/// 解析の表示名（今の言語）
pub(crate) fn analysis_label(cmd: &str) -> String {
    find_analysis(cmd)
        .map(|a| tr(a.1).to_string())
        .unwrap_or_else(|| cmd.to_string())
}

pub(crate) fn takes_sel(cmd: &str) -> bool {
    find_analysis(cmd).is_some_and(|a| a.2)
}

/// 解析の結果の見せ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) enum View {
    /// 図（figures::has_figure の解析）。図の無い解析は表
    #[default]
    Figure,
    Table,
    Json,
}

/// 解析パネルの設定
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AnaCfg {
    pub cmd: String,
    /// 留めた視野・波長（None は条件の帯に従う、[`lensbench_docedit::conditions::effective`]）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<Conds>,
    /// 追加の引数（JSON のオブジェクト。欄の値より後に当てる、上級者向け）
    pub extra: String,
    /// 引数の欄の値（名前 → 文字列。空の欄は持たない）
    pub args: BTreeMap<String, String>,
    /// 設定のオブジェクトの欄の値（拡張の解析の [`crate::ext::ObjectArg`]。入れ子を「.」でつないだ名前）
    pub sensor: BTreeMap<String, String>,
    /// 引数の欄を開いているか
    pub args_open: bool,
    pub view: View,
    /// 系の値が変わったら計算し直す
    pub live: bool,
    /// 図の見せ方（干渉縞・対数・選んだ視野・拡大など。大きいので箱に）
    pub fig: Box<crate::figures::FigState>,
    /// 比べる相手の文書（GUI の文書の番号。開いている間だけの選び。保存しない）
    #[serde(skip)]
    pub compare: Option<u64>,
}

impl Default for AnaCfg {
    fn default() -> Self {
        AnaCfg {
            cmd: "spot".into(),
            pin: None,
            extra: String::new(),
            args: BTreeMap::new(),
            sensor: BTreeMap::new(),
            args_open: false,
            view: View::Figure,
            live: true,
            fig: Default::default(),
            compare: None,
        }
    }
}

impl AnaCfg {
    pub(crate) fn new(cmd: &str) -> AnaCfg {
        AnaCfg {
            cmd: cmd.into(),
            ..Default::default()
        }
    }
}

/// 解析のパネルの設定を JSON の引数（serve の `analyze` と同じ名前）で置き換える: 欄のある引数は欄に、視野・波長は選びに、
/// 残り（欄の無い引数・入れ子の値）は追加の引数の JSON に。serve の `gui_open` の `params`
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn set_params(cfg: &mut AnaCfg, m: &serde_json::Map<String, serde_json::Value>) {
    use serde_json::Value;
    let specs = crate::argform::analysis_specs(&cfg.cmd);
    let sel = takes_sel(&cfg.cmd);
    cfg.args.clear();
    cfg.sensor.clear();
    cfg.pin = None;
    let mut extra = serde_json::Map::new();
    for (k, v) in m {
        let n = |v: &Value| v.as_u64().map(|x| x as usize);
        // 視野・波長を与えたら留める（与えなければ帯に従う）
        match (k.as_str(), v) {
            ("field", v) if sel && n(v).is_some() => {
                cfg.pin.get_or_insert_with(Conds::default).field = n(v).unwrap_or(0)
            }
            ("wave", v) if sel && n(v).is_some() => {
                cfg.pin.get_or_insert_with(Conds::default).wave = n(v).unwrap_or(0)
            }
            (_, Value::Object(_)) => {
                extra.insert(k.clone(), v.clone());
            }
            (_, Value::Array(a)) if a.iter().any(|x| x.is_array() || x.is_object()) => {
                extra.insert(k.clone(), v.clone());
            }
            _ if specs.iter().any(|s| s.name == *k) => {
                cfg.args.insert(k.clone(), crate::argform::value_text(v));
            }
            _ => {
                extra.insert(k.clone(), v.clone());
            }
        }
    }
    cfg.extra = if extra.is_empty() {
        String::new()
    } else {
        Value::Object(extra).to_string()
    };
}

/// 名前を付けて保存した解析の窓の設定（解析の窓の ☰ メニュー。好み [`crate::app::Settings`] に持つ）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct AnaPreset {
    pub name: String,
    pub cfg: AnaCfg,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Kind {
    /// 系の要約とパラメータ
    System,
    /// カタログ（レンズ・ガラス）と組合せ
    Catalog,
    /// 組合せのレイアウト図と要素の操作
    Layout,
    /// 組合せの系の設定（開口・視野・波長など）
    SysSettings,
    Analysis(AnaCfg),
    /// 面の表（Lens Data 風）
    LensData,
    /// マルチコンフィグの表（Multi-Configuration Editor 風）
    MultiConfig,
    /// 最適化
    Optimize,
    /// カタログレンズの差し替え探索
    Swap,
    /// モンテカルロ公差
    Tolerance,
    /// ズーム軌跡
    Zoom,
    /// 操作の履歴（元に戻す・やり直す段の一覧）
    History,
    /// Python のスクリプトを流す（アプリ版だけ）
    Scripts,
}

impl Kind {
    /// 1 枚だけ置くパネル（解析のほかは全部）。足す操作は、あれば表に出す
    pub(crate) fn single(&self) -> bool {
        !matches!(self, Kind::Analysis(_))
    }

    /// 入る区画（区画の役割は固定）
    pub(crate) fn area(&self) -> Area {
        match self {
            Kind::Catalog => Area::Structure,
            Kind::Layout => Area::Figure,
            Kind::System | Kind::SysSettings => Area::Settings,
            Kind::Analysis(_) => Area::Results,
            Kind::LensData
            | Kind::MultiConfig
            | Kind::Optimize
            | Kind::Swap
            | Kind::Tolerance
            | Kind::Zoom
            | Kind::History
            | Kind::Scripts => Area::Table,
        }
    }

    /// 解析でないパネルの定義（解析は None）
    pub(crate) fn tool(&self) -> Option<&'static Tool> {
        TOOLS.iter().find(|t| t.kind == *self)
    }
}

/// 解析でないパネル（1 枚だけ）の定義。メニュー・パレット・タブの名前はここから作る
pub(crate) struct Tool {
    pub kind: Kind,
    /// 名前（tr の鍵）
    pub title: &'static str,
    /// パレットで引く英語の語（パネルを出す）
    pub keywords: &'static str,
    /// パレットで引く英語の名前（開いているパネルへ移る）
    pub name: &'static str,
}

/// 解析でないパネルの一覧（メニューの順）
pub(crate) const TOOLS: &[Tool] = &[
    Tool {
        kind: Kind::System,
        title: n_("System"),
        keywords: "system",
        name: "system",
    },
    Tool {
        kind: Kind::Catalog,
        title: n_("Catalog"),
        keywords: "catalog",
        name: "catalog",
    },
    Tool {
        kind: Kind::Layout,
        title: n_("Layout"),
        keywords: "layout combo",
        name: "layout",
    },
    Tool {
        kind: Kind::SysSettings,
        title: n_("System settings"),
        keywords: "system settings aperture field wavelength aiming",
        name: "settings",
    },
    Tool {
        kind: Kind::LensData,
        title: n_("Lens Data"),
        keywords: "lens data surfaces table",
        name: "lens data",
    },
    Tool {
        kind: Kind::MultiConfig,
        title: n_("Multi-Config"),
        keywords: "multi configuration editor mce",
        name: "multi configuration",
    },
    Tool {
        kind: Kind::Optimize,
        title: n_("Optimize"),
        keywords: "optimize optimization merit function dls",
        name: "optimize",
    },
    Tool {
        kind: Kind::Swap,
        title: n_("Swap search"),
        keywords: "swap search catalog lens replace",
        name: "swap",
    },
    Tool {
        kind: Kind::Tolerance,
        title: n_("Tolerance"),
        keywords: "tolerance monte carlo sensitivity",
        name: "tolerance",
    },
    Tool {
        kind: Kind::Zoom,
        title: n_("Zoom track"),
        keywords: "zoom cam track states focal length",
        name: "zoom",
    },
    Tool {
        kind: Kind::History,
        title: n_("History"),
        keywords: "history undo redo steps",
        name: "history",
    },
    #[cfg(not(target_arch = "wasm32"))]
    Tool {
        kind: Kind::Scripts,
        title: n_("Scripts"),
        keywords: "scripts python run macro",
        name: "scripts",
    },
];

/// 1 つのパネル。id で見分ける
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Pane {
    pub id: u64,
    pub kind: Kind,
}

impl PartialEq for Pane {
    fn eq(&self, o: &Pane) -> bool {
        self.id == o.id
    }
}

impl Pane {
    pub(crate) fn title(&self) -> String {
        match &self.kind {
            Kind::Analysis(a) => analysis_label(&a.cmd),
            k => k
                .tool()
                .map(|t| tr(t.title).to_string())
                .unwrap_or_default(),
        }
    }
}

/// 別の OS の窓に出したパネル
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OsWin {
    pub pane: Pane,
    /// 画面上の位置（論理座標。None は OS に任せる）
    pub pos: Option<[f32; 2]>,
    pub size: [f32; 2],
    /// ドックのどこから出したか（戻すときに同じ所へ）
    #[serde(default)]
    pub home: Option<Home>,
}

/// 別の窓に出す前のドックの位置。ドックの番号は並べ替えで変わるので、近くのタブの id で覚える
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) enum Home {
    /// 同じタブの並びに残ったタブと、その並びの何番目にあったか
    With { tab: u64, index: usize },
    /// 並びに 1 つだけだったとき: 隣の側のタブ、そのタブから何段上が隣の側の根か、分け方（0 左・1 右・2 上・3 下）と割合
    Beside {
        tab: u64,
        up: usize,
        side: u8,
        fraction: f32,
    },
}

fn node_at(t: &egui_dock::Tree<Pane>, k: NodeIndex) -> Option<&egui_dock::Node<Pane>> {
    (k.0 < t.len()).then(|| &t[k])
}

pub(crate) fn probe(id: u64) -> Pane {
    Pane {
        id,
        kind: Kind::System,
    }
}

/// ドックの (面, ノード, タブ) にあるパネルの、戻す先を覚える（取り出す前に呼ぶ）
pub(crate) fn home_of(
    dock: &DockState<Pane>,
    egui_dock::TabPath {
        surface: s,
        node: n,
        tab: t,
    }: egui_dock::TabPath,
) -> Option<Home> {
    let tree = dock.get_surface(s)?.node_tree()?;
    let tabs = node_at(tree, n)?.tabs()?;
    if let Some(other) = tabs.iter().enumerate().find(|(k, _)| *k != t.0) {
        return Some(Home::With {
            tab: other.1.id,
            index: t.0,
        });
    }
    let parent = n.parent()?;
    let (horizontal, fraction) = match node_at(tree, parent)? {
        egui_dock::Node::Horizontal(sp) => (true, sp.fraction),
        egui_dock::Node::Vertical(sp) => (false, sp.fraction),
        _ => return None,
    };
    let sib = if n.is_left() {
        parent.right()
    } else {
        parent.left()
    };
    // 隣の側の一番浅いタブ
    let mut stack = vec![(sib, 0usize)];
    let mut best: Option<(u64, usize)> = None;
    while let Some((k, d)) = stack.pop() {
        match node_at(tree, k) {
            Some(node) if node.is_leaf() => {
                if let Some(p) = node.tabs().and_then(|t| t.first()) {
                    if !best.is_some_and(|b| b.1 <= d) {
                        best = Some((p.id, d));
                    }
                }
            }
            Some(node) if node.is_parent() => {
                stack.push((k.left(), d + 1));
                stack.push((k.right(), d + 1));
            }
            _ => {}
        }
    }
    let (tab, up) = best?;
    let side = match (horizontal, n.is_left()) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
    };
    Some(Home::Beside {
        tab,
        up,
        side,
        fraction,
    })
}

/// 別の窓から戻したパネルを、覚えた所（無ければ選んでいる所）に入れる
pub(crate) fn redock(dock: &mut DockState<Pane>, pane: Pane, home: Option<&Home>) {
    match home {
        Some(Home::With { tab, index }) => {
            if let Some(egui_dock::TabPath {
                surface: s,
                node: n,
                ..
            }) = dock.find_tab(&probe(*tab))
            {
                if let Some(node) = dock
                    .get_surface_mut(s)
                    .and_then(|x| x.node_tree_mut())
                    .filter(|t| n.0 < t.len())
                    .map(|t| &mut t[n])
                {
                    let i = (*index).min(node.tabs_count());
                    node.insert_tab(egui_dock::TabIndex(i), pane);
                    dock.set_focused_node_and_surface(egui_dock::NodePath {
                        surface: s,
                        node: n,
                    });
                    return;
                }
            }
        }
        Some(Home::Beside {
            tab,
            up,
            side,
            fraction,
        }) => {
            if let Some(egui_dock::TabPath {
                surface: s,
                node: mut n,
                ..
            }) = dock.find_tab(&probe(*tab))
            {
                for _ in 0..*up {
                    n = n.parent().unwrap_or(n);
                }
                let (split, f) = match side {
                    0 => (egui_dock::Split::Left, *fraction),
                    1 => (egui_dock::Split::Right, *fraction),
                    2 => (egui_dock::Split::Above, *fraction),
                    _ => (egui_dock::Split::Below, *fraction),
                };
                let [_, new] = dock.split(
                    egui_dock::NodePath {
                        surface: s,
                        node: n,
                    },
                    split,
                    f.clamp(0.05, 0.95),
                    egui_dock::Node::leaf(pane),
                );
                dock.set_focused_node_and_surface(egui_dock::NodePath {
                    surface: s,
                    node: new,
                });
                return;
            }
        }
        None => {}
    }
    dock.push_to_focused_leaf(pane);
}

/// 文書のパネルの並び: 区画ごとのドックと、別の OS の窓に出したパネル
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Layout {
    pub areas: Areas,
    pub windows: Vec<OsWin>,
}

impl Layout {
    /// パネルの id の最大
    pub(crate) fn max_id(&self) -> u64 {
        self.ids().into_iter().max().unwrap_or(0)
    }

    /// パネルの id の一覧
    pub(crate) fn ids(&self) -> Vec<u64> {
        self.areas
            .tabs()
            .map(|p| p.id)
            .chain(self.windows.iter().map(|w| w.pane.id))
            .collect()
    }

    /// パネルの id を `by` だけずらす（ほかの文書のパネルと id が重ならないように）
    pub(crate) fn shift_ids(&mut self, by: u64) {
        for p in self.areas.tabs_mut() {
            p.id += by;
        }
        for w in &mut self.windows {
            w.pane.id += by;
        }
    }
}

/// 初期の並び
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Preset {
    /// 結果にスポット・MTF・波面
    Analysis,
    /// 結果にスポットと MTF のタブ（図を広く）
    Catalog,
    /// 2 画面: 解析は別の窓
    TwoScreens,
}

impl Preset {
    pub(crate) const ALL: [Preset; 3] = [Preset::Analysis, Preset::Catalog, Preset::TwoScreens];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Preset::Analysis => tr("Analysis-focused"),
            Preset::Catalog => tr("Catalog and combination"),
            Preset::TwoScreens => tr("Two screens (analyses in separate windows)"),
        }
    }

    /// 区画は固定なので、違うのは結果の区画の解析だけ。ほかの区画は同じパネル
    pub(crate) fn build(self) -> Layout {
        let mut id = 0;
        let mut pane = |kind: Kind| {
            id += 1;
            Pane { id, kind }
        };
        let ana = |c: &str| Kind::Analysis(AnaCfg::new(c));
        let mut areas = Areas::default();
        areas.set(Area::Figure, vec![pane(Kind::Layout)]);
        areas.set(Area::Structure, vec![pane(Kind::Catalog)]);
        areas.set(
            Area::Table,
            vec![pane(Kind::LensData), pane(Kind::MultiConfig)],
        );
        areas.set(
            Area::Settings,
            vec![pane(Kind::System), pane(Kind::SysSettings)],
        );
        let mut windows = Vec::new();
        match self {
            Preset::Analysis => {
                areas.set(Area::Results, vec![pane(ana("spot"))]);
                let mtf = vec![pane(ana("mtf")), pane(ana("wavefront"))];
                areas
                    .dock_mut(Area::Results)
                    .main_surface_mut()
                    .split_below(NodeIndex::root(), 0.5, mtf);
            }
            Preset::Catalog => {
                areas.set(Area::Results, vec![pane(ana("spot")), pane(ana("mtf"))]);
            }
            Preset::TwoScreens => {
                for (c, h) in [("spot", 560.0), ("mtf", 480.0)] {
                    windows.push(OsWin {
                        pane: pane(ana(c)),
                        pos: None,
                        size: [720.0, h],
                        home: None,
                    });
                }
            }
        }
        Layout { areas, windows }
    }
}

#[cfg(test)]
mod tests {

    /// 並べる解析はどれも設定の項目が引ける（欄が消えない。serve の analysis_args と同じ）
    #[test]
    fn every_listed_analysis_has_args() {
        for (cmd, _, _) in ANALYSES {
            assert!(
                lensbench_engine::params::analysis_args(cmd).is_some(),
                "{cmd}"
            );
        }
    }

    use super::*;

    /// 別の窓から戻したパネルは、出す前と同じ所（並びの何番目・分けた側と割合）に戻る
    #[test]
    fn redock_returns_to_the_same_place() {
        let mut d = DockState::new(vec![probe(1), probe(2), probe(3)]);
        let [_, r] = d
            .main_surface_mut()
            .split_right(NodeIndex::root(), 0.3, vec![probe(4)]);
        d.main_surface_mut().split_below(r, 0.6, vec![probe(5)]);
        let shape = |d: &DockState<Pane>| -> Vec<Vec<u64>> {
            d.main_surface()
                .iter()
                .filter_map(|n| n.tabs().map(|t| t.iter().map(|p| p.id).collect()))
                .collect()
        };
        let before = shape(&d);
        for id in [2, 1, 3, 4, 5] {
            let at = d.find_tab(&probe(id)).unwrap();
            let home = home_of(&d, at);
            let p = d.remove_tab(at).unwrap();
            assert_ne!(shape(&d), before);
            redock(&mut d, p, home.as_ref());
            assert_eq!(shape(&d), before, "{id}");
        }
        // 4 は上 0.6 の側
        let at = d.find_tab(&probe(4)).unwrap();
        assert!(matches!(
            home_of(&d, at),
            Some(Home::Beside {
                tab: 5,
                side: 2,
                ..
            })
        ));
    }

    /// 初期の並びはパネルの id が重ならず、どのパネルも自分の種類の区画にあり、保存して読み直せる
    #[test]
    fn presets_have_unique_ids_and_roundtrip() {
        for p in Preset::ALL {
            let l = p.build();
            let mut ids = l.ids();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{p:?}");
            assert!(n >= 3);
            assert_eq!(l.max_id(), n as u64);
            for a in Area::ALL {
                for (_, t) in l.areas.dock(a).iter_all_tabs() {
                    assert_eq!(t.kind.area(), a, "{p:?} {}", t.title());
                }
            }
            // 保存して読み直せる（eframe の保存と同じ RON）
            let s = ron::to_string(&l).unwrap();
            let back: Layout = ron::from_str(&s).unwrap();
            assert_eq!(back.ids(), l.ids());
            assert_eq!(back.windows.len(), l.windows.len());
        }
    }
}
