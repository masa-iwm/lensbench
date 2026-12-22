//! 引数・設定の一覧（名前・型・既定・説明）から作る入力欄。
//!
//! 一覧は serve の `analysis_args`（CLI の解析の引数、clap の定義から）か、プラグインの設定の項目
//! （`plugins` の `params`、[`lensbench_core::plugin::ParamSpec`]）と同じ形の JSON。欄の値は文字列で持ち
//! （並びの保存に入る）、空なら省く（解析・プラグインの既定）。計算のときに型に合わせて JSON の値にする。

use lensbench_core::LockExt;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use egui::{RichText, Ui};
use serde_json::{json, Map, Value};

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;

pub(crate) mod schema;

/// 1 つの引数・設定の項目
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ArgSpec {
    pub name: String,
    /// num・count・int・flag・str・choice・nums・path・json・surface
    pub ty: String,
    pub default: Value,
    pub unit: String,
    pub doc: String,
    pub choices: Vec<String>,
    /// nums の個数の上限（2 なら 1 個で x・y 共通）
    pub len: Option<usize>,
    /// 旗を繰り返して複数渡す（値はカンマ区切り）
    pub repeat: bool,
    /// 省けない引数
    pub required: bool,
    /// 一緒に使えない引数の名前
    pub conflicts: Vec<String>,
    /// 欄の短い名前（日本語の鍵、表示は tr で）。無ければ説明の頭か名前
    pub label: Option<&'static str>,
    /// 数の下限（リング数 0 などを欄で止める）
    pub min: Option<f64>,
    /// 下限そのものは入らない（刻みなど 0 より大きい数）
    pub min_excl: bool,
    /// 数の上限
    pub max: Option<f64>,
    /// 空の欄に薄く出す字（訳の鍵。無ければ既定値か「自動」）
    pub hint: Option<&'static str>,
    /// 選択肢の表示（訳の鍵、choices と同じ順。無ければ値のまま）
    pub choice_labels: Vec<&'static str>,
    /// 説明の訳の鍵（設計系のパネル。描くときに訳す。あれば doc より先）
    pub tip: Option<&'static str>,
}

impl ArgSpec {
    pub(crate) fn parse(v: &Value) -> Option<ArgSpec> {
        let doc = v["doc"].as_str().unwrap_or_default();
        Some(ArgSpec {
            name: v["name"].as_str()?.to_string(),
            ty: v["type"].as_str().unwrap_or("str").to_string(),
            default: v["default"].clone(),
            unit: v["unit"].as_str().unwrap_or_default().to_string(),
            // 解析の設定の説明は英語が元。表示の言語に訳す
            doc: lensbench_core::i18n::tr_doc(doc),
            choices: v["choices"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            len: v["len"].as_u64().map(|n| n as usize),
            repeat: v["repeat"].as_bool().unwrap_or(false),
            required: v["required"].as_bool().unwrap_or(false),
            conflicts: v["conflicts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            min: v["min"].as_f64(),
            max: v["max"].as_f64(),
            ..Default::default()
        })
    }

    /// 欄に出す名前: 決めた短い名前、日本語なら説明の頭（短いとき）、ほかは引数の名前
    pub(crate) fn title(&self) -> String {
        if let Some(l) = self.label {
            return tr(l).to_string();
        }
        if lensbench_gui_base::i18n::is_ja() {
            if let Some(h) = doc_head(&self.doc) {
                return h;
            }
        }
        // 設定のオブジェクトの項目は組の中で最後の部分だけ
        self.name
            .rsplit('.')
            .next()
            .unwrap_or(&self.name)
            .to_string()
    }

    /// 単位: 項目の単位か、説明の最初の [ ] の中（「、」の前）。英語で日本語の単位は出さない
    pub(crate) fn unit_text(&self) -> String {
        let u = if !self.unit.is_empty() {
            self.unit.clone()
        } else {
            doc_unit(&self.doc).unwrap_or_default()
        };
        match u.as_str() {
            "レンズ単位" => tr("lens units").to_string(),
            _ if !u.is_ascii() && !u.contains('µ') && !lensbench_gui_base::i18n::is_ja() => {
                String::new()
            }
            _ => u,
        }
    }

    pub(crate) fn parse_list(v: &Value) -> Vec<ArgSpec> {
        v.as_array()
            .map(|a| a.iter().filter_map(ArgSpec::parse).collect())
            .unwrap_or_default()
    }

    /// 説明（訳の鍵があれば今の言語に訳す）
    pub(crate) fn doc_text(&self) -> &str {
        match self.tip {
            Some(k) => tr(k),
            None => &self.doc,
        }
    }

    /// 選択肢の表示（choice_labels の訳、無ければ値のまま）
    pub(crate) fn choice_text(&self, v: &str) -> String {
        self.choices
            .iter()
            .position(|c| c == v)
            .and_then(|i| self.choice_labels.get(i))
            .map_or_else(|| v.to_string(), |l| tr(l).to_string())
    }

    /// 既定値を欄に書く形で（無ければ空）
    pub(crate) fn default_text(&self) -> String {
        value_text(&self.default)
    }

    /// 欄の文字列を JSON の値に（空なら None）
    pub(crate) fn value(&self, t: &str) -> Result<Option<Value>, String> {
        let t = t.trim();
        if t.is_empty() {
            return Ok(None);
        }
        let bad = || trf("{}: cannot read the value {}", &[&self.name, &t]);
        let num = |s: &str| -> Result<f64, String> {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(bad)
        };
        let v = self.value_raw(t, bad, num)?;
        if v.is_null() {
            return Ok(None);
        }
        // 並び（面の番号など）は要素ごとに
        let xs: Vec<f64> = match &v {
            Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
            x => x.as_f64().into_iter().collect(),
        };
        for x in xs {
            if let Some(m) = self.min {
                if self.min_excl && x <= m {
                    return Err(trf("{} must be greater than {}", &[&self.name, &m]));
                }
                if x < m {
                    return Err(trf("{} must be at least {}", &[&self.name, &m]));
                }
            }
            if let Some(m) = self.max.filter(|&m| x > m) {
                return Err(trf("{} must be at most {}", &[&self.name, &m]));
            }
        }
        Ok(Some(v))
    }

    fn value_raw(
        &self,
        t: &str,
        bad: impl Fn() -> String,
        num: impl Fn(&str) -> Result<f64, String>,
    ) -> Result<Value, String> {
        Ok(match self.ty.as_str() {
            "flag" => match t {
                "true" => json!(true),
                "false" => json!(false),
                // プラグインの設定の旗は 0 か 1
                _ => match t.parse::<f64>() {
                    Ok(1.0) => json!(true),
                    Ok(0.0) => json!(false),
                    _ => return Err(bad()),
                },
            },
            "num" => json!(num(t)?),
            // 整数のまま読む（大きな乱数の種が f64 で丸まらない）
            "count" if t.parse::<u64>().is_ok() => json!(t.parse::<u64>().unwrap_or_default()),
            "count" => {
                let x = num(t)?;
                if x < 0.0 || x.fract() != 0.0 {
                    return Err(trf("{} must be a non-negative integer", &[&self.name]));
                }
                json!(x as u64)
            }
            "int" => {
                let x = num(t)?;
                if x.fract() != 0.0 {
                    return Err(trf("{} must be an integer", &[&self.name]));
                }
                json!(x as i64)
            }
            "nums" => {
                let v: Vec<f64> = split(t).map(num).collect::<Result<_, _>>()?;
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                match self.len {
                    Some(n) if v.len() > n => {
                        return Err(trf("{} takes at most {} values", &[&self.name, &n]))
                    }
                    // x・y 共通（設定の JSON は 2 個が要る）
                    Some(2) if v.len() == 1 => Value::Array(vec![num_json(v[0]); 2]),
                    _ => Value::Array(v.into_iter().map(num_json).collect()),
                }
            }
            // 0 以上の整数の並び（面の番号など）
            "counts" => {
                let mut v = Vec::new();
                for x in split(t) {
                    let n = num(x)?;
                    if n < 0.0 || n.fract() != 0.0 {
                        return Err(trf("{} must be a non-negative integer", &[&self.name]));
                    }
                    v.push(json!(n as u64));
                }
                Value::Array(v)
            }
            // 名前の並び（公差の名前など、名前に空白があるのでカンマだけで区切る）
            "names" => {
                let v: Vec<Value> = t
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| json!(x))
                    .collect();
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                Value::Array(v)
            }
            // 番号か名前の並び（構成の番号か状態の名前。名前に空白があるのでカンマだけで区切る）
            "keys" => Value::Array(
                t.split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| match x.parse::<u64>() {
                        Ok(n) => json!(n),
                        Err(_) => json!(x),
                    })
                    .collect(),
            ),
            // 選択肢のいくつか（チェックボックス）。知らない名前は誤り
            "set" => {
                let mut v = Vec::new();
                for x in split(t) {
                    // 大文字小文字は問わず、選択肢の綴りに
                    let Some(c) = self.choices.iter().find(|c| c.eq_ignore_ascii_case(x)) else {
                        return Err(bad());
                    };
                    v.push(json!(c));
                }
                if v.is_empty() {
                    return Ok(Value::Null);
                }
                Value::Array(v)
            }
            // 面: 数字だけなら番号、ほかは名前（ブロックの面 `L1:0` など）
            "surface" => match t.parse::<u64>() {
                Ok(j) => json!(j),
                Err(_) => json!(t),
            },
            // JSON の設定（センサなど）は値にして渡す（serve は文字列の JSON を読み替えない）
            "json" => serde_json::from_str(t).map_err(|_| bad())?,
            _ if self.repeat => json!(split(t).map(str::to_string).collect::<Vec<_>>()),
            _ => json!(t),
        })
    }
}

/// 説明の頭（最初の「（」「[」「。」「、」「:」の前）。短い（16 文字以下）ときだけ
fn doc_head(doc: &str) -> Option<String> {
    let end = doc
        .find(['（', '[', '。', '、', ':', '：', '('])
        .unwrap_or(doc.len());
    let h = doc[..end].trim();
    (!h.is_empty() && h.chars().count() <= 16).then(|| h.to_string())
}

/// 説明の最初の [ ] の中（「、」の前）
fn doc_unit(doc: &str) -> Option<String> {
    let a = doc.find('[')?;
    let rest = &doc[a + 1..];
    let b = rest.find(']')?;
    let u = rest[..b].split('、').next()?.trim();
    (!u.is_empty() && u.chars().count() <= 12).then(|| u.to_string())
}

/// 解析の引数の短い名前（日本語の鍵）。`cmd` ごとに違うものを先に
fn analysis_label(cmd: &str, name: &str) -> Option<&'static str> {
    Some(match (cmd, name) {
        ("mtf" | "mtf-focus" | "mtf-field" | "mtf-map" | "geo-mtf", "n") => "Quadrature points",
        ("mtf", "n_max") => "Max automatic points",
        ("wavefront" | "zernike" | "zernike-field" | "full-field-aberration", "n") => "Grid size",
        ("zernike" | "zernike-field" | "full-field-aberration", "vertex") => "Reference to vertex",
        ("zernike" | "zernike-field" | "full-field-aberration", "subaperture") => "Subaperture",
        ("zernike" | "zernike-field" | "full-field-aberration", "surface") => "Surface",
        ("full-field-aberration", "term") => "Term",
        ("full-field-aberration", "display") => "Display",
        ("full-field-aberration", "half_x") => "Half width x",
        ("full-field-aberration", "half_y") => "Half width y",
        ("zernike-field", "points") => "Field points",
        ("zernike-field", "coefs") => "Terms shown",
        (_, "obscuration") => "Obscuration ratio",
        ("cardinal", "first") => "First surface",
        ("power-budget", "bins") => "Irradiance bins",
        ("power-budget", "all") => "All beams",
        ("cardinal", "last") => "Last surface",
        ("surface-data", "surf") => "Surface",
        ("mtf-map" | "rms-map" | "full-field-aberration", "nx") => "Field points x",
        ("mtf-map" | "rms-map" | "full-field-aberration", "ny") => "Field points y",
        ("mtf-map" | "rms-map", "width_x") => "Field width x",
        ("mtf-map" | "rms-map", "width_y") => "Field width y",
        ("interference", "n") => "Pupil grid",
        ("pop", "n") => "Input samples",
        ("pop-beam", "n") => "Grid samples",
        ("pop-beam", "start") => "Start surface",
        ("pop-beam", "end") => "End surface",
        ("pop-beam", "waist") => "Beam size",
        ("pop-beam", "decenter") => "Decenter",
        ("pop-beam", "field") => "Field",
        ("pop-beam", "wave") => "Wavelength",
        ("pop-beam", "power") => "Power",
        ("pop-beam", "half") => "Grid half width",
        ("pop-beam", "method") => "Free-space method",
        ("pop-beam", "rays") => "Pupil rays",
        ("pop-beam", "grid") => "Irradiance and phase grids",
        ("pop-beam", "zernike") => "Zernike fit",
        ("pop-beam", "zernike_circle") => "Zernike circle",
        ("pop-beam", "zernike_sphere") => "Zernike reference sphere",
        ("pop-beam", "beam") => "Initial beam",
        ("pop-beam", "waist_z") => "Waist position",
        ("pop-beam", "stop_clip") => "Clip at the stop",
        ("pop-beam", "end_plane") => "End plane",
        ("pop-beam", "thin") => "Thin surfaces",
        ("pop-beam", "beam_file") => "Beam file",
        ("mtf-field", "points") => "Field points",
        ("rms", "points") => "Points",
        ("interference", "pupil") => "Pupil ray grid",
        ("rays", "pupil") => "Pupil coordinates",
        (_, "all_waves") => "All wavelengths",
        ("pop", "rays") => "Pupil rays",
        ("rays", "rays") => "Rays",
        ("interference", "center") => "Area center",
        ("pop", "center") => "Output center",
        ("interference", "width") => "Area width",
        ("mech-check", "grid") => "Pupil grid",
        ("ray-fan" | "opd-fan" | "pupil-fan", "rays") => "Rays per side",
        ("field-curvature" | "lateral-color", "points") => "Field points",
        ("longitudinal", "points") => "Pupil zones",
        ("focal-shift", "points") => "Wavelength points",
        ("focal-shift", "min") => "Min wavelength",
        ("focal-shift", "max") => "Max wavelength",
        ("grid-distortion", "grid") => "Grid size",
        ("field-curvature", "distortion") => "Distortion",
        ("footprint", "surface") => "Surface",
        ("footprint" | "vignetting", "rays") => "Pupil ray grid",
        ("relative-illumination" | "vignetting", "points") => "Field points",
        ("relative-illumination", "rim") => "Rim points",
        (_, "no_vignetting_factors") => "Ignore vignetting factors",
        (_, "remove_vignetting_factors") => "Replace vignetting factors with apertures",
        ("coating-curve", "surface") => "Surface",
        ("coating-curve", "wavelength") => "Wavelength",
        ("coating-curve", "angle") => "Incidence angle",
        ("coating-curve", "min_angle") => "Min angle",
        ("coating-curve", "max_angle") => "Max angle",
        ("coating-curve", "min_wavelength") => "Min wavelength",
        ("coating-curve", "max_wavelength") => "Max wavelength",
        ("coating-curve", "points") => "Points",
        ("coating-curve", "reverse") => "Light from the back",
        (
            "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace",
            "jx",
        ) => "Input Jx",
        (
            "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace",
            "jy",
        ) => "Input Jy",
        (
            "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace",
            "phase_x",
        ) => "X phase",
        (
            "pol-pupil-map" | "transmission" | "transmission-fan" | "pol-phase" | "pol-ray-trace",
            "phase_y",
        ) => "Y phase",
        ("transmission" | "transmission-fan", "unpolarized") => "Unpolarized",
        ("pol-ray-trace" | "dispersion", "hx") => "Hx",
        ("pol-ray-trace" | "dispersion", "hy") => "Hy",
        ("pol-ray-trace" | "dispersion", "px") => "Px",
        ("pol-ray-trace" | "dispersion", "py") => "Py",
        ("dispersion", "other") => "Compare with beam",
        ("pol-ray-trace", "global") => "Global coordinates",
        ("pol-pupil-map", "surface") => "Surface",
        ("pol-pupil-map" | "transmission", "sampling") => "Sampling",
        ("transmission-fan" | "pol-phase", "points") => "Points per side",
        ("surface-map" | "surface-section" | "sag-table", "surface") => "Surface",
        ("surface-map" | "surface-section", "data") => "Quantity",
        ("surface-map" | "surface-section", "dir") => "Direction",
        ("surface-map" | "surface-section", "remove") => "Remove",
        ("surface-map" | "surface-section" | "sag-table", "bfs") => "Best-fit sphere",
        ("surface-map" | "surface-section" | "sag-table", "reverse") => "Sphere on the other side",
        ("surface-map" | "surface-section", "remove_piston") => "Remove piston",
        ("surface-map" | "surface-section", "remove_tilt_x") => "Remove x tilt",
        ("surface-map" | "surface-section", "remove_tilt_y") => "Remove y tilt",
        ("surface-map" | "surface-section", "remove_power") => "Remove power",
        ("surface-map" | "surface-section", "sampling") => "Sampling",
        ("surface-section", "angle") => "Angle",
        ("sag-table", "step") => "Step",
        ("sag-table", "max_y") => "Max y",
        ("universal-plot", "term") => "Quantity (term or operand)",
        ("universal-plot", "x") => "X variable",
        ("universal-plot", "x_min") => "X start",
        ("universal-plot", "x_max") => "X end",
        ("universal-plot", "x_steps") => "X steps",
        ("universal-plot", "y") => "Y variable (2-D)",
        ("universal-plot", "y_min") => "Y start",
        ("universal-plot", "y_max") => "Y end",
        ("universal-plot", "y_steps") => "Y steps",
        ("gaussian-beam", "waist") => "Waist radius",
        ("gaussian-beam", "surf1_to_waist") => "Surface 1 to waist",
        ("gaussian-beam", "m2") => "M²",
        ("gaussian-beam", "orientation") => "Orientation",
        ("fiber-coupling", "na_source") => "Source NA",
        ("fiber-coupling", "na_receiver") => "Receiver NA",
        ("fiber-coupling", "source") => "Source point",
        ("fiber-coupling", "receiver") => "Receiver point",
        ("fiber-coupling", "grid") => "Direction grid",
        ("fiber-coupling", "na_max") => "Largest sin θ",
        ("fiber-coupling", "clip_stop") => "Clip at the stop",
        ("fiber-coupling", "wave") => "Wavelength",
        ("pop-beam", "fiber") => "Fiber mode radius",
        ("pop-beam", "fiber_decenter") => "Fiber decenter",
        ("pop-beam", "fiber_tilt") => "Fiber tilt",
        ("elements", "out") => "Write rebuilt system",
        ("ghost", "out") => "Output folder",
        ("ghost", "within") => "Within group path difference [mm]",
        ("nsc", "field") => "Source field",
        ("nsc", "wave") => "Wavelength",
        ("nsc", "grid") => "Pupil ray grid",
        ("nsc", "power") => "Source power",
        ("nsc" | "pst", "polarization") => "Source polarization",
        ("nsc" | "pst", "split") => "Ray splitting",
        ("nsc" | "pst", "seed") => "Random seed",
        ("nsc" | "pst", "threshold") => "Power threshold",
        ("nsc" | "pst", "max_events") => "Max events",
        ("nsc" | "pst", "half") => "Detector half width",
        ("nsc", "pixels") => "Detector pixels",
        ("nsc", "reflections") => "Reflections counted",
        ("nsc", "paths") => "Path table rows",
        ("nsc" | "pst", "scatter_rays") => "Scatter rays",
        ("pst", "angles") => "Source angles",
        ("pst", "azimuth") => "Source azimuth",
        ("pst", "radius") => "Source radius",
        ("pst", "grid") => "Source ray grid",
        ("pst", "paths") => "Paths per angle",
        (_, "finishes") => "Finishes file",
        ("nsc", "layout_rays") => "Rays on the layout",
        ("nsc", "sequential") => "Sequential systems of the paths",
        ("nsc", "out") => "Ghost system folder",
        ("encircled" | "line-spread", "method") => "Method",
        ("encircled", "shape") => "Region",
        ("encircled" | "line-spread", "center") => "Center",
        ("encircled", "max") => "Max size",
        ("line-spread", "max") => "Max position",
        ("encircled", "points") => "Sizes",
        ("line-spread", "points") => "Positions",
        ("encircled" | "line-spread", "n") => "Pupil ray grid",
        ("encircled", "airy") => "Multiply by diffraction limit",
        ("encircled", "diff_limit") => "Show diffraction limit",
        ("image-sim", "input") => "Source image",
        ("image-sim", "field_height") => "Field height",
        ("image-sim", "psf_x") => "PSF grid x",
        ("image-sim", "psf_y") => "PSF grid y",
        ("image-sim", "map_grid") => "Distortion grid",
        ("image-sim", "aberrations") => "Aberrations",
        ("image-sim", "psf_points") => "PSF grid size",
        ("image-sim", "pixel") => "Detector pixel",
        ("image-sim", "width") => "Detector width",
        ("image-sim", "height") => "Detector height",
        ("curvature-centers", "height") => "Real ray height",
        ("image-sim", "relative_illumination") => "Relative illumination",
        ("image-sim", "rgb_waves") => "RGB wavelengths",
        ("image-sim", "field") => "Center field",
        ("image-sim", "flip_source") => "Flip source",
        ("image-sim", "rotate") => "Rotate source",
        ("image-sim", "flip_image") => "Flip image",
        (_, "field" | "fields") => "Fields",
        (_, "wave" | "waves") => "Wavelengths",
        (_, "freqs") => "Frequencies",
        (_, "max_freq") => "Max frequency",
        (_, "freq_steps") => "Frequency steps",
        (_, "rings") => "Rings",
        ("spot", "points") => "Include spot diagram points",
        ("wavefront", "map") => "Include wavefront grid",
        (_, "kind") => "Type",
        (_, "terms") => "Terms",
        (_, "direct") => "Direct trace",
        (_, "fft") => "FFT",
        (_, "interp") => "Interpolated",
        (_, "each_wave") => "Also per wavelength",
        (_, "range") => "Defocus range ±",
        ("mtf-focus", "points") => "Defocus steps",
        (_, "axis") => "Field direction",
        (_, "vs") => "X axis",
        (_, "reference") => "Reference",
        (_, "field_wave") => "Solve field at analysis wavelength",
        (_, "huygens") => "Huygens PSF",
        (_, "pupil") => "Pupil grid",
        (_, "image") => "Image grid",
        (_, "pixel") => "Image grid spacing",
        (_, "exact") => "Exact sum (slow)",
        (_, "device") => "Compute on",
        ("psf" | "surface-mtf", "plane") => "Grid plane",
        ("surface-mtf" | "mtf" | "mtf-focus" | "mtf-field" | "huygens-mtf", "part") => "OTF value",
        ("surface-mtf" | "mtf" | "mtf-focus" | "mtf-field" | "huygens-mtf", "phase_unit") => {
            "Phase unit"
        }
        ("mtf", "show_diff_limit") => "Show diffraction limit",
        (_, "pixel_mtf") => "Pixel MTF",
        (_, "diff_limit") => "Apply diffraction limit",
        (_, "beam1") => "Beam 1 (sample)",
        (_, "beam2") => "Beam 2 (reference)",
        ("interference", "mode") => "Where to overlap",
        (_, "scale") => "OPD difference scale",
        (_, "xtilt") => "x tilt fringes",
        (_, "ytilt") => "y tilt fringes",
        (_, "npx") => "Pixels",
        (_, "sample_power") => "Sample power",
        (_, "reference_power") => "Reference power",
        (_, "delay") => "Reference delay",
        (_, "polarized") => "Polarized overlap",
        (_, "polarization") => "Use polarization",
        (_, "axes") => "Tangential direction",
        (_, "sample_input") => "Sample input polarization",
        (_, "reference_input") => "Reference input polarization",
        (_, "quantity") => "Quantity",
        (_, "out") => "Output file",
        (_, "float") => "Float tif",
        (_, "grid") => "Include grid",
        (_, "surf") => "Field surface",
        (_, "dist") => "Distance",
        (_, "to") => "To surface",
        (_, "method") => "Method",
        (_, "half") => "Input half width",
        (_, "no_aperture") => "No aperture",
        (_, "out_n") => "Output samples",
        (_, "out_half") => "Output half width",
        (_, "fan") => "Ray pattern",
        (_, "surface") => "Output surfaces",
        (_, "first") => "First surface",
        (_, "last") => "Last surface",
        (_, "coatings") => "Coating files",
        (_, "reverse") => "Elements to reverse",
        (_, "table") => "Measured coating tables",
        _ => return None,
    })
}

/// 同梱の解析の引数で、短い名前も短い説明の頭も無いもの（「解析 引数: 説明」の一覧。空が正しい。結合試験 tests/argform_titles.rs）
pub(crate) fn args_without_titles() -> Vec<String> {
    let mut v = Vec::new();
    for (cmd, _, _) in crate::layout::ANALYSES {
        for s in analysis_specs(cmd).iter() {
            if s.name != "save" && s.label.is_none() && doc_head(&s.doc).is_none() {
                v.push(format!("{cmd} {}: {}", s.name, s.doc));
            }
        }
    }
    v
}

/// 一緒に使えない旗の組（2 つ以上。並びは一覧の順）。組は 1 つの選択で見せる
pub(crate) fn exclusive_groups(specs: &[&ArgSpec]) -> Vec<Vec<usize>> {
    let flag = |i: usize| specs[i].ty == "flag";
    let clash = |i: usize, j: usize| {
        specs[i].conflicts.contains(&specs[j].name) || specs[j].conflicts.contains(&specs[i].name)
    };
    let mut seen = vec![false; specs.len()];
    let mut out = Vec::new();
    for i in 0..specs.len() {
        if seen[i] || !flag(i) {
            continue;
        }
        // どの 2 つも一緒に使えない旗だけを集める
        let mut g = vec![i];
        let rest: Vec<usize> = (i + 1..specs.len())
            .filter(|&j| !seen[j] && flag(j))
            .collect();
        for j in rest {
            if g.iter().all(|&k| clash(k, j)) {
                g.push(j);
            }
        }
        if g.len() >= 2 {
            for &k in &g {
                seen[k] = true;
            }
            out.push(g);
        }
    }
    out
}

/// 解析 `cmd` の引数の一覧（CLI の定義から。プロセスの中で 1 度だけ作る）
pub(crate) fn analysis_specs(cmd: &str) -> std::sync::Arc<[ArgSpec]> {
    static CACHE: OnceLock<Mutex<HashMap<String, std::sync::Arc<[ArgSpec]>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock_ok();
    c.entry(cmd.to_string())
        .or_insert_with(|| {
            let mut v = lensbench_engine::params::analysis_args(cmd)
                .map(|v| ArgSpec::parse_list(&Value::Array(v)))
                .unwrap_or_default();
            // 膜の境界の table_rows は系の設定の「系の表の膜を写す」が使う（膜の境界の欄には出さない）
            v.retain(|s| !(cmd == "coatings" && s.name == "table_rows"));
            for s in &mut v {
                s.label = analysis_label(cmd, &s.name);
            }
            v.into()
        })
        .clone()
}

/// 設定のオブジェクトの欄の項目（拡張の解析の [`crate::ext::ObjectArg`]。`chosen` は specs_from で選んだプラグイン）
pub(crate) fn object_specs(o: &crate::ext::ObjectArg, chosen: Option<&str>) -> Vec<ArgSpec> {
    ArgSpec::parse_list(&Value::Array(o.specs_for(chosen)))
}

/// 数を JSON に。整数の値は整数で（設定の JSON の整数の項目、画素の数など、が読めるように）
fn num_json(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9.0e15 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// カンマ・空白で区切る
fn split(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
}

/// JSON の値を欄の文字列に
pub(crate) fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        // 入れ子の並び（量子効率の表など）は JSON のまま（"json" の欄が読み戻せる）
        Value::Array(a) if a.iter().any(|x| x.is_array() || x.is_object()) => v.to_string(),
        Value::Array(a) => a.iter().map(value_text).collect::<Vec<_>>().join(", "),
        Value::Bool(b) => b.to_string(),
        x => x.to_string(),
    }
}

/// 欄の値を名前 → JSON の値に（空の欄は省く）
pub(crate) fn to_map(
    specs: &[ArgSpec],
    vals: &BTreeMap<String, String>,
) -> Result<Map<String, Value>, String> {
    let mut m = Map::new();
    for (k, t) in vals {
        // 一覧に無い名前（解析の種類を変えた前の欄など）は渡さない
        let Some(s) = specs.iter().find(|s| &s.name == k) else {
            continue;
        };
        if let Some(v) = s.value(t)? {
            // 既定が false の旗の false は省くのと同じ（CLI の旗は false を受けない）
            let def_true = s.default == json!(true) || s.default.as_f64() == Some(1.0);
            if v != json!(false) || s.ty != "flag" || def_true {
                m.insert(k.clone(), v);
            }
        }
    }
    Ok(m)
}

/// 「.」でつないだ名前を入れ子のオブジェクトに（`mla.pitch` → {"mla": {"pitch": …}}）
pub(crate) use lensbench_docedit::elem::nest;

/// 入れ子のオブジェクトを「.」でつないだ名前 → 欄の文字列に（[`nest`] の逆）
pub(crate) fn flatten(v: &Value) -> BTreeMap<String, String> {
    fn walk(prefix: &str, v: &Value, out: &mut BTreeMap<String, String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let name = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(&name, x, out);
                }
            }
            Value::Null => {}
            x => {
                out.insert(prefix.to_string(), value_text(x));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk("", v, &mut out);
    out
}

/// 数の欄を d だけ動かす（刻みはほかの数の欄と同じ [`lensbench_gui_kit::widgets::num::key_step`]、整数は丸める）。空なら既定から。
/// 動かせなければ None
pub(crate) fn step_text(t: &str, default: &Value, ty: &str, d: f64) -> Option<String> {
    let base = if t.trim().is_empty() {
        value_text(default)
    } else {
        t.trim().to_string()
    };
    let x: f64 = base.parse().ok().filter(|x: &f64| x.is_finite())?;
    match ty {
        "count" | "int" | "surface" => {
            let y = (x + d).round();
            (ty == "int" || y >= 0.0).then(|| format!("{}", y as i64))
        }
        "num" => Some(format!(
            "{}",
            lensbench_gui_kit::widgets::num::nudge(x, d, false)
        )),
        _ => None,
    }
}

/// 欄を並べる（名前・入力・単位・既定に戻す）。一緒に使えない旗は 1 つの選択に。値を変えたら true
/// （文字の欄は入力を終えたとき・Enter・数の欄の ↑↓）
pub(crate) fn form(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    specs: &[&ArgSpec],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let mut changed = false;
    let groups = exclusive_groups(specs);
    let in_group = |i: usize| groups.iter().find(|g| g.contains(&i));
    egui::Grid::new(("argform", salt))
        .num_columns(3)
        .spacing([8.0, 3.0])
        .striped(true)
        .show(ui, |ui| {
            for (i, s) in specs.iter().enumerate() {
                if let Some(g) = in_group(i) {
                    if g[0] == i {
                        changed |= choice_group(ui, salt, specs, g, vals);
                    }
                    continue;
                }
                let set = vals.get(&s.name).is_some_and(|t| !t.trim().is_empty());
                let unit = s.unit_text();
                let mut label = RichText::new(s.title());
                if set {
                    label = label.strong();
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let r = ui.label(label);
                    if s.required {
                        ui.label(RichText::new("*").color(ui.visuals().warn_fg_color))
                            .on_hover_text(tr("Required value"));
                    }
                    r.on_hover_ui(|ui| tip(ui, s));
                });
                ui.horizontal(|ui| {
                    let t = vals.entry(s.name.clone()).or_default();
                    match s.ty.as_str() {
                        "flag" => {
                            let def = s.default == json!(true) || s.default.as_f64() == Some(1.0);
                            let mut b = match s.value(t) {
                                Ok(Some(v)) => v == json!(true),
                                _ => def,
                            };
                            if ui.checkbox(&mut b, "").accessible_name(s.title()).changed() {
                                *t = if b == def {
                                    String::new()
                                } else {
                                    b.to_string()
                                };
                                changed = true;
                            }
                        }
                        "choice" => {
                            let def = s.default_text();
                            let shown = if t.trim().is_empty() {
                                if def.is_empty() {
                                    tr("(default)").to_string()
                                } else {
                                    trf("{} (default)", &[&s.choice_text(&def)])
                                }
                            } else {
                                s.choice_text(t)
                            };
                            egui::ComboBox::from_id_salt(("argchoice", salt, &s.name))
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(t.is_empty(), tr("(default)")).clicked()
                                    {
                                        t.clear();
                                        changed = true;
                                    }
                                    for c in &s.choices {
                                        if ui.selectable_label(t == c, s.choice_text(c)).clicked() {
                                            *t = if *c == def { String::new() } else { c.clone() };
                                            changed = true;
                                        }
                                    }
                                }).response.accessible_name(s.title());
                        }
                        "set" => {
                                    // 選ばなければすべて（空の欄）
                                    let mut on: Vec<String> =
                                        split(t).map(str::to_string).collect();
                                    for c in &s.choices {
                                        let mut b = on.contains(c);
                                        if ui.checkbox(&mut b, s.choice_text(c)).changed() {
                                            if b {
                                                on.push(c.clone());
                                            } else {
                                                on.retain(|x| x != c);
                                            }
                                            // 選択肢の順にそろえる
                                            *t = s
                                                .choices
                                                .iter()
                                                .filter(|x| on.contains(x))
                                                .cloned()
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            changed = true;
                                        }
                                    }
                                }
                        _ => {
                            let hint = match (s.default_text(), s.ty.as_str()) {
                                _ if s.hint.is_some() => tr(s.hint.unwrap_or_default()).to_string(),
                                (d, _) if !d.is_empty() => d,
                                (_, "nums") if s.required => tr("a, b, … (required)").to_string(),
                                (_, "nums") => tr("Auto (a, b, …)").to_string(),
                                _ if s.required => tr("required").to_string(),
                                _ => tr("Auto").to_string(),
                            };
                            let w = if matches!(
                                s.ty.as_str(),
                                "path" | "str" | "nums" | "surface" | "counts" | "keys" | "names"
                            ) {
                                180.0
                            } else {
                                90.0
                            };
                            let r = ui.add(
                                egui::TextEdit::singleline(t)
                                    .hint_text(hint)
                                    .desired_width(w),
                            );
                            let num = matches!(s.ty.as_str(), "num" | "count" | "int" | "surface");
                            if num && r.has_focus() {
                                // ほかの数の欄と同じ刻み（素の ↑↓・Alt+↑↓ は 0.1、Shift で 1、Ctrl で 0.01、整数は 1・Shift 10。
                                // PageUp/PageDown は 10 倍）
                                let int = s.ty != "num";
                                let mut key = lensbench_gui_kit::widgets::num::take_alt_arrows(ui);
                                if key.is_none() {
                                    // 素の ↑↓（Shift・Ctrl つきも）。単一行の欄では ↑↓ に使い道が無い
                                    key = ui.input_mut(|i| {
                                        // 余分な Shift を無視して合わせるので、Shift つきを先に
                                        [
                                            egui::Modifiers::SHIFT,
                                            egui::Modifiers::COMMAND,
                                            egui::Modifiers::NONE,
                                        ]
                                        .into_iter()
                                        .find_map(|m| {
                                            let up = i.consume_key(m, egui::Key::ArrowUp);
                                            let down = i.consume_key(m, egui::Key::ArrowDown);
                                            (up != down).then_some((if up { 1.0 } else { -1.0 }, m))
                                        })
                                    });
                                }
                                if let Some((n, m)) = key {
                                    let d = lensbench_gui_kit::widgets::num::key_step(m, int) * n;
                                    if let Some(n) = step_text(t, &s.default, &s.ty, d)
                                        .filter(|n| s.value(n).is_ok())
                                    {
                                        *t = n;
                                        changed = true;
                                    }
                                }
                            }
                            let r = if num {
                                r.on_hover_text(tr(
                                    "↑↓ steps the value by 0.1 (Shift 1, Ctrl 0.01; integers by 1, Shift 10). PageUp/PageDown steps 10 times as much",
                                ))
                            } else {
                                r
                            }
                            // 読み上げ・操作の通し確認で欄を名前で探せるように（見出しは左の列の別の部品）
                            .accessible_name(s.title());
                            let bad = s.value(t).is_err();
                            if bad {
                                ui.colored_label(ui.visuals().error_fg_color, "⚠")
                                    .on_hover_text(s.value(t).err().unwrap_or_default());
                            }
                            if r.lost_focus() && !bad {
                                changed = true;
                            }
                            if s.ty == "path" {
                                let start = ui
                                    .small_button("…")
                                    .on_hover_text(tr("Choose a file"))
                                    .clicked();
                                // 欄ごとに区別する（ui.id() は兄弟の Ui で同じになる）
                                let key = format!(
                                    "arg-path-{:?}",
                                    egui::Id::unique(("argpath", salt, &s.name))
                                );
                                if let Some(p) =
                                    crate::files::open(&key, start, crate::files::FileDialog::new)
                                {
                                    *t = p.display().to_string();
                                    changed = true;
                                }
                            }
                        }
                    }
                    if !unit.is_empty() {
                        ui.label(RichText::new(&unit).small().color(weak));
                    }
                });
                if reset_button(ui, set) {
                    vals.remove(&s.name);
                    changed = true;
                }
                ui.end_row();
            }
        });
    // 空の欄は持たない（並びの保存を小さく）
    vals.retain(|_, t| !t.trim().is_empty());
    changed
}

/// 欄の名前に乗せたときの説明（引数の名前・説明・単位・既定）
fn tip(ui: &mut Ui, s: &ArgSpec) {
    ui.label(RichText::new(&s.name).monospace().strong());
    if !s.doc_text().is_empty() {
        ui.label(s.doc_text());
    }
    if !s.unit.is_empty() {
        ui.label(format!("[{}]", s.unit));
    }
    let d = s.default_text();
    if !d.is_empty() {
        ui.label(trf("Default: {}", &[&d]));
    }
}

fn reset_button(ui: &mut Ui, set: bool) -> bool {
    ui.add_enabled(
        set,
        egui::Button::new(RichText::new("↺").small()).frame(false),
    )
    .on_hover_text(tr("Reset to default"))
    .clicked()
}

/// 一緒に使えない旗の組を 1 つの選択（既定・旗のどれか）で
fn choice_group(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    specs: &[&ArgSpec],
    g: &[usize],
    vals: &mut BTreeMap<String, String>,
) -> bool {
    let mut changed = false;
    let on = g.iter().copied().find(|&k| {
        vals.get(&specs[k].name)
            .is_some_and(|t| t == "true" || t == "1")
    });
    let r = ui.label(if on.is_some() {
        RichText::new(tr("Method")).strong()
    } else {
        RichText::new(tr("Method"))
    });
    r.on_hover_ui(|ui| {
        ui.label(tr("Pick one (they can't be combined)"));
        for &k in g {
            ui.separator();
            tip(ui, specs[k]);
        }
    });
    let shown = on.map_or_else(|| tr("Auto (default)").to_string(), |k| specs[k].title());
    egui::ComboBox::from_id_salt(("argexcl", salt, &specs[g[0]].name))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(on.is_none(), tr("Auto (default)"))
                .clicked()
            {
                for &k in g {
                    vals.remove(&specs[k].name);
                }
                changed = true;
            }
            for &k in g {
                let r = ui.selectable_label(on == Some(k), specs[k].title());
                let r = r.on_hover_text(specs[k].doc_text());
                if r.clicked() {
                    for &j in g {
                        vals.remove(&specs[j].name);
                    }
                    vals.insert(specs[k].name.clone(), "true".into());
                    changed = true;
                }
            }
        })
        .response
        .accessible_name(specs[g[0]].title());
    if reset_button(ui, on.is_some()) {
        for &k in g {
            vals.remove(&specs[k].name);
        }
        changed = true;
    }
    ui.end_row();
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 入れ子の並び（量子効率の表）は JSON の文字にし、"json" の欄で読み戻せる。数の並びは「, 」でつなぐ
    #[test]
    fn nested_arrays_round_trip_as_json() {
        let t = json!([[0.5, 0.6], [0.7, 0.8]]);
        assert_eq!(value_text(&t), "[[0.5,0.6],[0.7,0.8]]");
        assert_eq!(value_text(&json!([1, 2])), "1, 2");
        let s = ArgSpec::parse(&json!({"name": "qe", "type": "json"})).unwrap_or_else(|| panic!());
        assert_eq!(s.value(&value_text(&t)), Ok(Some(t)));
    }

    fn spec(name: &str, ty: &str, len: Option<usize>) -> ArgSpec {
        ArgSpec {
            name: name.into(),
            ty: ty.into(),
            len,
            ..Default::default()
        }
    }

    /// 下限のある数（リング数 0 など）は欄で止める
    #[test]
    fn min_refuses_below() {
        let mut s = spec("rings", "count", None);
        s.min = Some(1.0);
        assert!(s.value("0").is_err());
        assert_eq!(s.value("1").unwrap(), Some(json!(1)));
        assert_eq!(s.value("").unwrap(), None);
    }

    /// JSON の設定は値にして渡す（読めなければ欄の誤り）
    #[test]
    fn json_value() {
        let s = spec("sensor", "json", None);
        assert_eq!(
            s.value(r#"{"pitch": 0.15}"#).unwrap(),
            Some(json!({"pitch": 0.15}))
        );
        assert!(s.value("{pitch").is_err());
    }

    #[test]
    fn step_numbers() {
        assert_eq!(
            step_text("3", &Value::Null, "count", 1.0).as_deref(),
            Some("4")
        );
        assert_eq!(step_text("0", &Value::Null, "count", -1.0), None);
        assert_eq!(
            step_text("", &json!(64), "count", -10.0).as_deref(),
            Some("54")
        );
        // 小数はほかの数の欄と同じ刻み（打った桁によらない）
        assert_eq!(
            step_text("0.25", &Value::Null, "num", 0.1).as_deref(),
            Some("0.35")
        );
        assert_eq!(
            step_text("2", &Value::Null, "num", -0.01).as_deref(),
            Some("1.99")
        );
        assert_eq!(
            step_text("1e-3", &Value::Null, "num", 1.0).as_deref(),
            Some("1.001")
        );
        assert_eq!(
            step_text("-1", &Value::Null, "int", -1.0).as_deref(),
            Some("-2")
        );
        assert_eq!(step_text("", &Value::Null, "num", 0.1), None);
        assert_eq!(step_text("a", &Value::Null, "nums", 0.1), None);
    }

    /// ⚙ 設定の数の欄の ↑↓ はほかの数の欄と同じ刻み（↑↓ 0.1・Shift 1・Ctrl 0.01、整数は 1・Shift 10、PageUp/PageDown は 10 倍）
    #[test]
    fn arrow_keys_step_like_other_number_fields() {
        use egui_kittest::kittest::{by, Queryable};
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let mut w = spec("wave", "num", None);
        w.default = json!(0.5);
        let mut r = spec("rings", "count", None);
        r.default = json!(3);
        let specs = [w, r];
        let mut h = egui_kittest::Harness::builder()
            // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
            .allow_missing_glyphs()
            .with_size(egui::vec2(600.0, 300.0))
            .build_ui_state(
                move |ui, vals: &mut BTreeMap<String, String>| {
                    let refs: Vec<&ArgSpec> = specs.iter().collect();
                    form(ui, "t", &refs, vals);
                },
                BTreeMap::new(),
            );
        let key = |h: &mut egui_kittest::Harness<'_, BTreeMap<String, String>>,
                   m: egui::Modifiers,
                   k: egui::Key| {
            h.key_press_modifiers(m, k);
            h.run_steps(2);
        };
        let field = |h: &egui_kittest::Harness<'_, BTreeMap<String, String>>, k: usize| {
            h.get_all(by().role(egui::accesskit::Role::TextInput))
                .nth(k)
                .expect("text field")
                .focus();
        };
        field(&h, 0);
        h.run_steps(2);
        let m = egui::Modifiers::NONE;
        key(&mut h, m, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "0.6");
        key(&mut h, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "1.6");
        key(&mut h, egui::Modifiers::COMMAND, egui::Key::ArrowDown);
        assert_eq!(h.state()["wave"], "1.59");
        key(&mut h, egui::Modifiers::ALT, egui::Key::ArrowUp);
        assert_eq!(h.state()["wave"], "1.69");
        key(&mut h, m, egui::Key::PageDown);
        assert_eq!(h.state()["wave"], "0.69");
        field(&h, 1);
        h.run_steps(2);
        key(&mut h, m, egui::Key::ArrowUp);
        assert_eq!(h.state()["rings"], "4");
        key(&mut h, egui::Modifiers::SHIFT, egui::Key::ArrowUp);
        assert_eq!(h.state()["rings"], "14");
    }

    #[test]
    fn exclusive_flags_group() {
        let mut d = spec("direct", "flag", None);
        d.conflicts = vec!["fft".into(), "interp".into()];
        let mut f = spec("fft", "flag", None);
        f.conflicts = vec!["interp".into()];
        let i = spec("interp", "flag", None);
        let e = spec("each_wave", "flag", None);
        let n = spec("n", "count", None);
        let v = [&n, &d, &f, &i, &e];
        assert_eq!(exclusive_groups(&v), vec![vec![1, 2, 3]]);
    }

    #[test]
    fn heads_and_units() {
        assert_eq!(
            doc_head("ガウス求積のリング数").as_deref(),
            Some("ガウス求積のリング数")
        );
        assert_eq!(
            doc_head("周波数 [cycles/mm、アフォーカル像空間では…]").as_deref(),
            Some("周波数")
        );
        assert_eq!(
            doc_head("瞳の重なりの求積の点の数の目安を長く書いた説明の文"),
            None
        );
        assert_eq!(
            doc_unit("周波数 [cycles/mm、アフォーカル像空間では…]").as_deref(),
            Some("cycles/mm")
        );
        assert_eq!(
            doc_unit("範囲 ±range [レンズ単位]").as_deref(),
            Some("レンズ単位")
        );
        assert_eq!(doc_unit("説明"), None);
    }

    #[test]
    fn values_by_type() {
        assert_eq!(
            spec("a", "num", None).value(" 2.5 ").unwrap(),
            Some(json!(2.5))
        );
        assert_eq!(spec("a", "count", None).value("3").unwrap(), Some(json!(3)));
        assert!(spec("a", "count", None).value("-1").is_err());
        // 面: 数字だけなら番号の数、ほかは名前（ブロックの面）
        assert_eq!(
            spec("s", "surface", None).value("3").unwrap(),
            Some(json!(3))
        );
        assert_eq!(
            spec("s", "surface", None).value(" T/L2:1:back ").unwrap(),
            Some(json!("T/L2:1:back"))
        );
        assert!(spec("a", "num", None).value("x").is_err());
        assert_eq!(spec("a", "num", None).value("").unwrap(), None);
        assert_eq!(
            spec("a", "nums", None).value("10, 20.5 40").unwrap(),
            Some(json!([10, 20.5, 40]))
        );
        // 2 個の並びは 1 個で x・y 共通
        assert_eq!(
            spec("a", "nums", Some(2)).value("0.2").unwrap(),
            Some(json!([0.2, 0.2]))
        );
        assert!(spec("a", "nums", Some(2)).value("1,2,3").is_err());
        assert_eq!(
            spec("a", "flag", None).value("true").unwrap(),
            Some(json!(true))
        );
        assert_eq!(spec("a", "str", None).value("x").unwrap(), Some(json!("x")));
    }

    #[test]
    fn map_skips_unknown_and_false() {
        let specs = vec![spec("n", "count", None), spec("f", "flag", None)];
        let vals: BTreeMap<String, String> = [("n", "4"), ("f", "false"), ("old", "1")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let m = to_map(&specs, &vals).unwrap();
        assert_eq!(Value::Object(m), json!({ "n": 4 }));
    }

    #[test]
    fn nest_and_flatten_round_trip() {
        let mut m = Map::new();
        m.insert("mla.pitch".into(), json!([0.2, 0.2]));
        m.insert("detector.noise.shot".into(), json!(true));
        m.insert("reference".into(), json!("lenslet"));
        let v = nest(&m);
        assert_eq!(
            v,
            json!({ "mla": { "pitch": [0.2, 0.2] }, "detector": { "noise": { "shot": true } }, "reference": "lenslet" })
        );
        let f = flatten(&v);
        assert_eq!(f["mla.pitch"], "0.2, 0.2");
        assert_eq!(f["detector.noise.shot"], "true");
        assert_eq!(f["reference"], "lenslet");
    }
}
