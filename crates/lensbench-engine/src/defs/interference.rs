//! 単色の干渉縞（core の `interference`）・系の一覧（info）。2 つの光束・状態の一覧は系の読み方（[`lensbench_analysis::Source`]）から

use lensbench_core::mem::Load;
use std::path::{Path, PathBuf};

use lensbench_analysis::interference::{self, DetectorOpts, Polarized, PupilOpts};
use lensbench_analysis::raygrid::InputPol;
use lensbench_core::coating::Coatings;
use lensbench_core::{report, Error, FieldSel, Result, System};
use lensbench_export::image::{self, ImageFormat};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::defs::wave;
use lensbench_analysis::{Analysis, Cx, Meta};

// ---------------------------------------------------------------------------------------- info

/// 系の一覧の設定（無し）
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct InfoParams {}

pub(super) struct Info;

/// 像面から主波長の近軸の焦点（軸上の物点の像）まで [mm]。光の進む向きに正（像面より後ろ）。出る光が平行なら None
fn defocus(s: &lensbench_core::system::System) -> Option<f64> {
    let z = lensbench_core::report::image_of_object(s, s.primary, s.image());
    // 鏡が奇数枚なら、光は面の局所の z と逆に進む
    z.is_finite().then_some(z * s.light_into(s.image()))
}

/// 物体空間の傾き（tan）1 の近軸主光線の、物体の高さと近軸の像高 [mm]。視野の種類・射影方式を変えるときの値の換算に使う。
/// 近軸の像高は射影方式の f で、射影方式によらない。無限遠の物体の高さと、有限にならない値は None
fn heights_per_slope(s: &lensbench_core::system::System) -> Value {
    let slope = s.angle_chief_scale(45.0);
    let of = |x: f64| x.is_finite().then_some(x);
    json!({
        "object": of(slope).filter(|_| !s.infinite()),
        "image": of(s.image_height_per_slope()),
    })
}

impl Analysis for Info {
    type Params = InfoParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "info",
            about: "System data (EFL, F-number, pupils, etc.)",
            help: "",
        }
    }
    fn run(&self, cx: &Cx<'_>, _: &InfoParams) -> Result<Value> {
        let s = cx.system;
        let d = report::system_data(s);
        let src = cx.source;
        let mut v = json!({
            "paraxial_defocus": defocus(s), "heights_per_slope": heights_per_slope(s),
            "projection": s.projection,
            "name": s.name, "wavelengths_um": s.wavelengths, "primary": s.primary + 1,
            "fields": s.fields.iter().map(|f| [f.x, f.y]).collect::<Vec<_>>(),
            "field_type": lensbench_core::system::FieldKind::of(s.field_type).0,
            "field_values": s.fields.iter().map(|f| s.field_in_kinds(f.x, f.y)).collect::<Vec<_>>(),
            "effl": d.effl, "epd": d.epdi, "enpp": d.enpp, "exp_diameter": d.expd,
            "expp": d.expp, "wfno": d.wfno, "paraxial_wfno": d.pwfn, "image_fno": d.isfn,
            "paraxial_image_height": d.pimh, "paraxial_mag": d.pmag,
            "total_track": d.totr, "object_to_image": d.object_to_image, // 無限遠の物体には物体側の NA が無い（OBSN は大きな距離で代えた値）
            "object_na": (!s.infinite()).then_some(d.obsn), "image_na": d.isna,
            "states": src.map(|x| x.states()).transpose()?.unwrap_or_default(),
            "beams": src.map(|x| x.beams()).transpose()?.unwrap_or_default(),
            "state": src.and_then(|x| x.state()),
            "paths": src.map(|x| x.paths()).transpose()?.unwrap_or_default(),
            "path": src.and_then(|x| x.path()),
            "lensbench": lensbench_core::VERSION,
            "system_hash": src.map(|x| x.system_hash(s)).transpose()?,
        });
        // 円筒・アナモルフィックの系（effl は YZ 面）
        if let Some(f) = report::effl_x(s) {
            v["effl_x"] = json!(f);
        }
        Ok(v)
    }
}

// -------------------------------------------------------------------------------------- interference

/// 干渉縞を求める所
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum InterferenceMode {
    /// 瞳上（OpticStudio の Interferogram に当たる）
    #[default]
    Pupil,
    /// 像面上（光線を画素へ補間して場を足す）
    Detector,
}

/// 書き出す量
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Quantity {
    /// 強度
    #[default]
    Intensity,
    /// 瞳上: 縞の位相の差 Δ [波]
    Delta,
    /// 像面上: 光路差
    Opd,
    /// 像面上: 可視度
    Visibility,
    /// 像面上: 試料の強度
    Sample,
    /// 像面上: 参照の強度
    Reference,
}

impl Quantity {
    fn name(self) -> &'static str {
        match self {
            Quantity::Intensity => "intensity",
            Quantity::Delta => "delta",
            Quantity::Opd => "opd",
            Quantity::Visibility => "visibility",
            Quantity::Sample => "sample",
            Quantity::Reference => "reference",
        }
    }
}

/// 干渉縞の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct InterferenceParams {
    /// Beam 1 (sample): a configuration number (from 1) for .zmx, a state or beam name for a project file. If omitted, 1 for .zmx; for a project file, the beam with the role sample, or the first of its two beams or two states. With the reference sphere as beam 2, a project without beams uses the system as it is (with the state chosen for the analysis)
    pub beam1: Option<String>,
    /// Beam 2 (reference): the same; 0 or ref for the reference sphere (mode pupil only). If omitted, 2 for .zmx; for a project file, the beam with the role reference, or the second of its two beams or two states
    pub beam2: Option<String>,
    /// On the pupil (each beam relative to its own chief ray, so a tilt or path difference between the beams gives no fringes) or on the image surface
    pub mode: InterferenceMode,
    /// Field number (from 1)
    #[schemars(extend("x-min" = 1))]
    pub field: usize,
    /// Wavelength number (from 1; the primary wavelength if omitted)
    pub wave: Option<usize>,
    /// Pupil: grid side (an even number 4 or more)
    #[schemars(extend("x-min" = 4))]
    pub n: usize,
    /// Pupil: factor on the OPD difference (2 for a double pass)
    pub scale: f64,
    /// Pupil: number of x tilt fringes (per pupil diameter)
    pub xtilt: f64,
    /// Pupil: number of y tilt fringes (per pupil diameter)
    pub ytilt: f64,
    /// Image: side of the pupil ray grid
    #[schemars(extend("x-min" = 2))]
    pub pupil: usize,
    /// Image: number of pixels (on a side)
    #[schemars(extend("x-min" = 1))]
    pub npx: usize,
    /// Image: center x,y of the area (the center of the area reached by both beams if omitted)
    #[schemars(length(min = 2, max = 2), extend("x-unit" = "mm"))]
    pub center: Option<Vec<f64>>,
    /// Image: side of the area (covers the area reached by both beams if omitted)
    #[schemars(extend("x-unit" = "mm"))]
    pub width: Option<f64>,
    /// Image: factor on the sample intensity
    pub sample_power: f64,
    /// Image: factor on the reference intensity
    pub reference_power: f64,
    /// Image: optical path added to the reference path
    #[schemars(extend("x-unit" = "mm"))]
    pub delay: f64,
    /// Image: without it, the intensity leaves out coatings, Fresnel losses and the splitting ratio. With it, overlay the fields of a polarization trace (input polarizations sample_input and reference_input; coatings from the system's coating files)
    pub polarized: bool,
    /// Image: input polarization of the sample (x, y, 45, rcp, lcp, etc.)
    pub sample_input: String,
    /// Image: input polarization of the reference
    pub reference_input: String,
    /// Quantity to write: intensity or delta on the pupil; intensity, opd, visibility, sample or reference on the image
    pub quantity: Quantity,
    /// File to write (csv, json, tif or png)
    #[schemars(extend("x-kind" = "path", "x-write" = true))]
    pub out: Option<PathBuf>,
    /// Write tif as 32-bit float
    pub float: bool,
    /// Also include the grid in the result (grid, index j·nx + i, row j along +y (j = 0 at the bottom), null for pixels without data)
    pub grid: bool,
    /// Image: overlay these beams of a project instead of beam1 and beam2 (names separated by commas, or all for the beams not marked analyze: false). Each beam has power 1; polarized uses sample_input for all
    pub beams: Option<String>,
}

impl Default for InterferenceParams {
    fn default() -> Self {
        InterferenceParams {
            beam1: None,
            beam2: None,
            mode: InterferenceMode::Pupil,
            field: 1,
            wave: None,
            n: 64,
            scale: 1.0,
            xtilt: 0.0,
            ytilt: 0.0,
            pupil: 65,
            npx: 256,
            center: None,
            width: None,
            sample_power: 1.0,
            reference_power: 1.0,
            delay: 0.0,
            polarized: false,
            sample_input: "x".into(),
            reference_input: "x".into(),
            quantity: Quantity::Intensity,
            out: None,
            float: false,
            grid: false,
            beams: None,
        }
    }
}

fn reference_sphere(b: &str) -> bool {
    matches!(
        b.trim().to_ascii_lowercase().as_str(),
        "0" | "ref" | "reference"
    )
}

/// 瞳の上の縞に出ない傾きの差を注意にする下限 [°]（光束の幅 10 mm・波長 0.5 µm で縞 0.03 本）
const TILT: f64 = 1e-4;

/// 重ねる 2 つの光束の名前。省いた側は、.zmx なら 1・2、プロジェクトなら役割（試料光・参照光）の光束、2 本だけの光束、
/// 2 つだけの状態の順に選ぶ（迷光の光束は数えない）。決まらなければ、選べる名前を挙げた誤り。光束 2 が参照球なら
/// 光束は 1 本で足りるので、光束の無いプロジェクトは解析のシステムそのもの（光束 1 が None）、1 本ならその光束
fn arms(
    src: &dyn lensbench_analysis::Source,
    a: &InterferenceParams,
) -> Result<(Option<String>, String)> {
    let given = |b: &Option<String>| b.clone().filter(|b| !b.trim().is_empty());
    let (one, two) = (given(&a.beam1), given(&a.beam2));
    if let (Some(one), Some(two)) = (&one, &two) {
        return Ok((Some(one.clone()), two.clone()));
    }
    let project = match src.project_text()? {
        None => None,
        Some(text) => Some(lensbench_project::Project::from_json(&text)?),
    };
    if let (None, Some(two), Some(p)) =
        (&one, two.as_ref().filter(|b| reference_sphere(b)), &project)
    {
        match measured(p).as_slice() {
            [] => return Ok((None, two.clone())),
            [b] => return Ok((Some(b.name.clone()), two.clone())),
            _ => {}
        }
    }
    let auto = match &project {
        None => Some(["1".to_string(), "2".to_string()]),
        Some(p) => project_arms(p),
    };
    match (one, two, auto) {
        (one, two, Some([x, y])) => {
            // 1 つだけ選んだ光束が、もう一方の自動の光束と同じなら、残りの光束と重ねる
            let (dx, dy) = match (&one, &two) {
                (Some(n), None) if *n == y => (y, x),
                (None, Some(n)) if *n == x => (y, x),
                _ => (x, y),
            };
            Ok((Some(one.unwrap_or(dx)), two.unwrap_or(dy)))
        }
        _ => {
            let names = [src.states()?, src.beams()?].concat();
            if names.len() < 2 {
                return Err(Error::Invalid(
                    "interference overlaps two beams or states, but the project doesn't have two (for the wavefront of one beam, choose the reference sphere: beam2 ref)"
                        .into(),
                ));
            }
            Err(Error::Invalid(format!(
                "choose the two beams to overlay, beam1 and beam2 (from {})",
                names.join(", ")
            )))
        }
    }
}

/// 迷光でない光束
fn measured(p: &lensbench_project::Project) -> Vec<&lensbench_project::Beam> {
    (p.beams.iter())
        .filter(|b| b.role != Some(lensbench_project::BeamRole::Stray))
        .collect()
}

/// プロジェクトの試料光と参照光（[`arms`] の決まり）
fn project_arms(p: &lensbench_project::Project) -> Option<[String; 2]> {
    use lensbench_project::BeamRole;
    let beams = measured(p);
    let role = |r| beams.iter().find(|b| b.role == Some(r));
    let pair = match (role(BeamRole::Sample), role(BeamRole::Reference)) {
        (Some(s), Some(r)) => Some([&s.name, &r.name]),
        // 参照光だけ決まっている 2 本なら、残りが試料光
        (None, Some(r)) if beams.len() == 2 => {
            let s = beams.iter().find(|b| b.name != r.name)?;
            Some([&s.name, &r.name])
        }
        _ => match (beams.as_slice(), p.states.as_slice()) {
            ([x, y], _) => Some([&x.name, &y.name]),
            ([], [x, y]) => Some([&x.name, &y.name]),
            _ => None,
        },
    };
    pair.map(|v| v.map(Clone::clone))
}

pub(super) struct Interference;

impl Analysis for Interference {
    type Params = InterferenceParams;
    type Output = Value;
    fn figure(
        &self,
        v: &Value,
        fx: &lensbench_analysis::figure::FigureCx,
    ) -> Option<lensbench_analysis::figure::Figure> {
        super::figs::interference(v, fx)
    }
    fn read_output(&self, v: &Value) -> Option<Value> {
        Some(v.clone())
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn figure_params(&self, p: &mut serde_json::Map<String, Value>) {
        p.entry("grid").or_insert(Value::Bool(true));
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "interference",
            about: "Monochromatic interferogram: overlay the light of two configurations or states",
            help: "Monochromatic interferogram: overlay the light of two configurations (.zmx) or states (project file). mode pupil is on the pupil (like OpticStudio's Interferogram: Δ = scale·(W1 − W2) + (xtilt·px + ytilt·py)/2, I = (1 + cos 2πΔ)/2), detector is on the image surface (rays interpolated to pixels and fields summed). The out extension gives csv (grid, row = +y), json (summary and grid), tif (16 bit; 32-bit float with float) or png (16 bit)",
        }
    }
    fn memory(&self, _cx: &Cx<'_>, a: &InterferenceParams) -> Vec<Load> {
        vec![
            Load::new("pupil grid", &[a.n, a.n], 360),
            Load::new("image ray grid", &[a.pupil, a.pupil], 560),
            Load::new("image pixels", &[a.npx, a.npx], 190),
        ]
    }
    fn run(&self, cx: &Cx<'_>, a: &InterferenceParams) -> Result<Value> {
        if let Some(b) = &a.beams {
            return run_beams(cx, a, b);
        }
        let src = cx.source()?;
        let (beam1, beam2) = arms(src, a)?;
        let mut notes = Vec::new();
        // 注意: 2 本が同じ系、膜の注意（polarized のときの系の膜の注意、Coatings::notes）
        let mut warnings: Vec<String> = Vec::new();
        let s1 = match &beam1 {
            Some(b) => std::borrow::Cow::Owned(src.variant(b, &mut notes)?),
            None => std::borrow::Cow::Borrowed(cx.system),
        };
        let s1: &System = &s1;
        let s2 = if reference_sphere(&beam2) {
            None
        } else {
            Some(src.variant(&beam2, &mut notes)?)
        };
        if let (Some(s2), Some(beam1)) = (&s2, &beam1) {
            if src.system_hash(s1)? == src.system_hash(s2)? {
                warnings.push(format!(
                    "beam 1 ({}) and beam 2 ({}) are the same light (same BS path and values), so the fringes can't show a difference between them",
                    beam1, beam2
                ));
            }
        }
        if a.field == 0 || a.field > s1.fields.len() {
            return Err(Error::Invalid(format!(
                "no field {} (1 to {})",
                a.field,
                s1.fields.len()
            )));
        }
        let field = FieldSel::Index(a.field - 1);
        let w = wave(s1, a.wave)?;
        let q = a.quantity.name();
        let gap = match &s2 {
            Some(s2) => interference::chief_gap(s1, s2, field, w)?,
            None => None,
        };
        if let Some(g) = gap.filter(|g| a.mode == InterferenceMode::Pupil && g.tilt_size() > TILT) {
            warnings.push(format!(
                "the beams meet at an angle of {} deg, but fringes on the pupil don't show it (each beam is measured from its own chief ray): overlap them on the image surface to see the tilt fringes",
                lensbench_analysis::figure::sig(g.tilt_size(), 3)
            ));
        }
        let (grid, n, mut summary) = match a.mode {
            InterferenceMode::Pupil => {
                let o = PupilOpts {
                    n: a.n,
                    scale: a.scale,
                    xtilt: a.xtilt,
                    ytilt: a.ytilt,
                };
                let r = interference::interferogram(s1, s2.as_ref(), field, w, &o)?;
                let p = r.delta.x().to_vec();
                let n = p.len();
                let grid: Vec<f64> = match a.quantity {
                    Quantity::Intensity => r.intensity.data().to_vec(),
                    Quantity::Delta => r.delta.data().to_vec(),
                    _ => {
                        return Err(Error::Invalid(format!(
                            "quantity {q} (on the pupil: intensity, delta)"
                        )))
                    }
                };
                let summary = json!({
                    "mode": "pupil", "quantity": q, "nx": n, "ny": n,
                    "pupil_min": p[0], "pupil_step": p[1] - p[0],
                    "beam1": beam1, "beam2": s2.as_ref().map(|_| beam2.clone()),
                    "scale": a.scale, "xtilt": a.xtilt, "ytilt": a.ytilt,
                    "pv_waves": r.pv, "rms_waves": r.rms,
                });
                (grid, n, summary)
            }
            InterferenceMode::Detector => {
                let Some(s2) = s2 else {
                    return Err(Error::Invalid(
                        "mode detector needs a configuration or state for beam2".into(),
                    ));
                };
                let o = DetectorOpts {
                    pupil: a.pupil,
                    npx: a.npx,
                    center: a.center.as_ref().map(|c| (c[0], c[1])),
                    width: a.width,
                    sample_power: a.sample_power,
                    reference_power: a.reference_power,
                    delay: a.delay,
                };
                let coat;
                let pol = if a.polarized {
                    coat = Coatings::for_system(s1)?;
                    warnings.extend(coat.notes.iter().cloned());
                    Some(Polarized {
                        sample: InputPol::parse(&a.sample_input)?,
                        reference: InputPol::parse(&a.reference_input)?,
                        coat: &coat,
                    })
                } else {
                    None
                };
                let r = interference::detector(s1, &s2, field, w, &o, pol)?;
                let grid: Vec<f64> = match a.quantity {
                    Quantity::Intensity => r.intensity.data().to_vec(),
                    Quantity::Opd => r.opd.data().to_vec(),
                    Quantity::Visibility => r.visibility.data().to_vec(),
                    Quantity::Sample => r.i_sample.data().to_vec(),
                    Quantity::Reference => r.i_reference.data().to_vec(),
                    Quantity::Delta => {
                        return Err(Error::Invalid(format!(
                            "quantity {q} (on the image: intensity, opd, visibility, sample, reference)"
                        )))
                    }
                };
                let both = (r.ok_sample.data().iter().zip(r.ok_reference.data()))
                    .filter(|&(a, b)| *a && *b)
                    .count();
                let vis: Vec<f64> = r
                    .visibility
                    .data()
                    .iter()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .collect();
                let (n, xs, ys) = (r.n(), r.intensity.x(), r.intensity.y());
                let summary = json!({
                    "mode": "detector", "quantity": q, "nx": n, "ny": n,
                    "pixel_mm": r.dx, "first_pixel_center_mm": [xs[0], ys[0]],
                    "top_left_pixel_center_mm": [xs[0], ys[n - 1]],
                    "wavelength_um": r.wavelength, "beam1": beam1, "beam2": beam2,
                    "overlap_pixels": both,
                    "visibility_mean": if vis.is_empty() { f64::NAN } else { vis.iter().sum::<f64>() / vis.len() as f64 },
                    "fold_sample": r.fold.0, "fold_reference": r.fold.1,
                    "polarized": a.polarized, "delay_mm": a.delay,
                });
                (grid, n, summary)
            }
        };
        summary["path_difference_mm"] = json!(gap.map(|g| g.path));
        summary["tilt_difference_deg"] = json!(gap.map(|g| g.tilt));
        if let Some(p) = &a.out {
            write_grid(p, a.float, &grid, n, n, &summary)?;
        }
        if a.grid {
            summary["grid"] = json!(grid);
        }
        summary["notes"] = json!(notes);
        if !warnings.is_empty() {
            summary["warnings"] = json!(warnings);
        }
        Ok(summary)
    }
}

/// 光束の名前の並び（"all" なら OFF でない光束）
fn beam_list(src: &dyn lensbench_analysis::Source, spec: &str) -> Result<Vec<String>> {
    let Some(text) = src.project_text()? else {
        return Err(Error::Invalid(
            "beams are only for project files (.json)".into(),
        ));
    };
    let p = lensbench_project::Project::from_json(&text)?;
    let names: Vec<String> = if spec.trim().eq_ignore_ascii_case("all") {
        p.beams
            .iter()
            .filter(|b| b.analyze)
            .map(|b| b.name.clone())
            .collect()
    } else {
        spec.split(',')
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect()
    };
    for n in &names {
        if p.beam(n).is_none() {
            return Err(Error::Invalid(format!(
                "no beam {n} ({})",
                p.beam_names().join(", ")
            )));
        }
    }
    if names.len() < 2 {
        return Err(Error::Invalid(
            "beams: give two or more beams to overlay".into(),
        ));
    }
    Ok(names)
}

/// N 本の光束を検出面で重ねる（[`interference::detector_sum`]）
fn run_beams(cx: &Cx<'_>, a: &InterferenceParams, spec: &str) -> Result<Value> {
    if a.mode != InterferenceMode::Detector {
        return Err(Error::Invalid("beams needs mode detector".into()));
    }
    if !matches!(a.quantity, Quantity::Intensity) {
        return Err(Error::Invalid(format!(
            "quantity {} (with beams: intensity)",
            a.quantity.name()
        )));
    }
    let src = cx.source()?;
    let names = beam_list(src, spec)?;
    let mut notes = Vec::new();
    let systems = names
        .iter()
        .map(|n| src.variant(n, &mut notes))
        .collect::<Result<Vec<_>>>()?;
    let s0 = &systems[0];
    if a.field == 0 || a.field > s0.fields.len() {
        return Err(Error::Invalid(format!(
            "no field {} (1 to {})",
            a.field,
            s0.fields.len()
        )));
    }
    let w = wave(s0, a.wave)?;
    let input = InputPol::parse(&a.sample_input)?;
    // 偏光なしの追跡は膜・フレネル・分岐比を含まないので、光束ごとの瞳の平均の透過率（解析 beams と同じ）を強さにかける。
    // 偏光の追跡では電場に入るので 1
    let weights: Vec<f64> = if a.polarized {
        vec![1.0; systems.len()]
    } else {
        systems
            .iter()
            .map(|sys| {
                lensbench_analysis::defs::mean_transmission(
                    sys,
                    FieldSel::Index(a.field - 1),
                    w.unwrap_or(sys.primary),
                )
            })
            .collect::<lensbench_core::Result<_>>()?
    };
    let ins: Vec<interference::BeamIn> = systems
        .iter()
        .zip(&weights)
        .map(|(sys, &power)| interference::BeamIn {
            sys,
            power,
            delay: 0.0,
            input,
        })
        .collect();
    let o = DetectorOpts {
        pupil: a.pupil,
        npx: a.npx,
        center: a.center.as_ref().map(|c| (c[0], c[1])),
        width: a.width,
        ..Default::default()
    };
    let coat = if a.polarized {
        let c = Coatings::for_system(s0)?;
        for n in &c.notes {
            if !notes.contains(n) {
                notes.push(n.clone());
            }
        }
        Some(c)
    } else {
        None
    };
    let r = interference::detector_sum(&ins, FieldSel::Index(a.field - 1), w, &o, coat.as_ref())?;
    let grid = r.intensity.data().to_vec();
    let n = r.intensity.nx();
    let (xs, ys) = (r.intensity.x(), r.intensity.y());
    let all = r.count.data().iter().filter(|&&c| c == names.len()).count();
    let mut summary = json!({
        "mode": "detector", "quantity": "intensity", "nx": n, "ny": n,
        "pixel_mm": r.dx, "first_pixel_center_mm": [xs[0], ys[0]],
        "top_left_pixel_center_mm": [xs[0], ys[n - 1]],
        "wavelength_um": r.wavelength, "beams": names,
        "overlap_pixels": all, "polarized": a.polarized,
        "beam_weight": weights,
        "beam_power": r.each.iter().map(|g| g.data().iter().sum::<f64>() * r.dx * r.dx).collect::<Vec<f64>>(),
    });
    if let Some(p) = &a.out {
        write_grid(p, a.float, &grid, n, n, &summary)?;
    }
    if a.grid {
        summary["grid"] = json!(grid);
    }
    summary["notes"] = json!(notes);
    Ok(summary)
}

pub(crate) fn write_grid(
    p: &Path,
    float: bool,
    grid: &[f64],
    nx: usize,
    ny: usize,
    summary: &Value,
) -> Result<()> {
    let io = |x: std::io::Error| Error::Io(format!("{}: {x}", p.display()));
    let ext = p
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "csv" => {
            let mut s = String::new();
            for j in 0..ny {
                let row: Vec<String> = grid[j * nx..(j + 1) * nx]
                    .iter()
                    .map(|v| {
                        if v.is_nan() {
                            "nan".into()
                        } else {
                            format!("{v:?}")
                        }
                    })
                    .collect();
                s += &row.join(",");
                s.push('\n');
            }
            lensbench_core::vfs::write(p, s).map_err(io)
        }
        "json" => {
            let mut v = summary.clone();
            v["grid"] = json!(grid
                .iter()
                .map(|x| if x.is_nan() { None } else { Some(*x) })
                .collect::<Vec<_>>());
            lensbench_core::vfs::write(
                p,
                serde_json::to_string(&v).expect("a JSON value serializes"),
            )
            .map_err(io)
        }
        _ => {
            let fmt = ImageFormat::from_path(p, float).ok_or_else(|| {
                Error::Invalid(format!("out extension {ext} (csv, json, tif, png)"))
            })?;
            let (lo, hi) = image::data_range(grid);
            let mut side = summary.clone();
            side["file"] = json!(p.file_name().map(|x| x.to_string_lossy().to_string()));
            side["values"] = json!(if fmt == ImageFormat::TiffFloat {
                "grid values, NaN = no data".to_string()
            } else {
                format!("linear: 0 = {lo:?}, 65535 = {hi:?}; no data = 0")
            });
            side["rows"] = json!("row 0 = top = largest y; columns -> +x");
            let desc = serde_json::to_string_pretty(&side).expect("a JSON value serializes");
            let soft = format!("lensbench {}", lensbench_core::VERSION);
            match fmt {
                ImageFormat::TiffFloat => {
                    let mut f = vec![0f32; nx * ny];
                    for row in 0..ny {
                        for i in 0..nx {
                            f[row * nx + i] = grid[(ny - 1 - row) * nx + i] as f32;
                        }
                    }
                    image::write_tiff(p, nx, ny, None, Some(&f), &desc, &soft).map_err(io)?;
                }
                _ => {
                    let u = image::to_u16(grid, nx, ny, Some((lo, hi)));
                    if fmt == ImageFormat::Png16 {
                        image::write_png16(p, nx, ny, &u).map_err(io)?;
                    } else {
                        image::write_tiff(p, nx, ny, Some(&u), None, &desc, &soft).map_err(io)?;
                    }
                }
            }
            image::write_sidecar(p, &(desc + "\n")).map_err(io)
        }
    }
}
