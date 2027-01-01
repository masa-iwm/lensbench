//! 状態から動き（プロジェクトの `motions`）の表を作るコマンド（motion、[`lensbench_engine::motion`]）と、
//! フォーカスカーブを解くコマンド（focus-curve、[`lensbench_engine::focus_curve`]）

use super::*;
use crate::search_cmd::Given;
use lensbench_design::dls_spec::{ImageMerit, Reference, VarSpec};
use lensbench_engine::focus_curve::{focus_curve as focus_curve_core, FocusParams, Linked};
use lensbench_engine::motion::{motion_from_states, MotionParams};
use lensbench_project::open::Source;

/// 既定の値（[`MotionParams`] から）
static MOTION: std::sync::LazyLock<MotionParams> = std::sync::LazyLock::new(MotionParams::default);

/// Make a motion table (zoom or focus) from the states of a project
///
/// The states are the positions. Points are added between them (--steps), the moved groups (or gaps) are solved there so that the image stays sharp, and the other values that differ are interpolated. The values of the states are kept as they are. --write puts the table into motions of the project.
#[derive(clap::Args)]
pub(crate) struct MotionArgs {
    /// Project file (.json) with 2 or more states
    pub file: PathBuf,
    /// Folders to search for glass catalogs (more than one allowed; LENSBENCH_GLASSCAT is also used)
    #[arg(long = "glass-dir")]
    pub glass_dir: Vec<PathBuf>,
    /// Lens catalogs for the catalog lenses ("vendor", "part") of a project file (.zmx files, or folders of .zmx; the folder name is the maker and the file name is the part number; more than one allowed)
    #[arg(long = "lens-catalog")]
    pub lens_catalog: Vec<PathBuf>,
    /// States to use, comma-separated. All if omitted
    #[arg(long, value_delimiter = ',')]
    pub states: Vec<String>,
    /// Name of the motion (the role if omitted). A motion of the same name is replaced
    #[arg(long)]
    pub name: Option<String>,
    /// Role: zoom or focus. If omitted, focus when every state has its own object distance, otherwise zoom
    #[arg(long, value_parser = ["zoom", "focus"])]
    pub role: Option<String>,
    /// What the position is: efl, pmag, object_distance or free. If omitted, object_distance for focus, and pmag (finite object) or efl for zoom
    #[arg(long, value_parser = ["efl", "pmag", "object_distance", "free"])]
    pub axis: Option<String>,
    /// Values to solve between the states ("G2.shift", "A3.t"; a range is "G2.shift=-5:20"). More than one allowed. If omitted, the group shifts that differ between the states, or the gaps if no shift differs
    #[arg(long = "var")]
    pub vars: Vec<String>,
    /// Number of points between neighboring states
    #[arg(long, default_value_t = MOTION.steps)]
    pub steps: usize,
    /// Only interpolate the values of the states, without solving between them
    #[arg(long)]
    pub no_solve: bool,
    /// Smallest allowed gap [mm] between the elements that the solved values move against each other, out to the edge. Where the states themselves have less, the gap is kept between the values of the states
    #[arg(long, default_value_t = MOTION.min_gap)]
    pub min_gap: f64,
    /// Image merit: spot or wavefront
    #[arg(long, default_value_t = MOTION.merit)]
    pub merit: ImageMerit,
    /// Reference: centroid or chief
    #[arg(long, default_value_t = MOTION.reference)]
    pub reference: Reference,
    /// Number of rings of the Gaussian pupil quadrature
    #[arg(long, default_value_t = MOTION.rings)]
    pub rings: usize,
    /// Leave out stopped rays (total reflection, missed surface) as if vignetted
    #[arg(long)]
    pub stopped_as_vignetted: bool,
    /// Project file to write with the motion added (may be the input file)
    #[arg(long)]
    pub write: Option<PathBuf>,
    /// Output JSON
    #[arg(long)]
    pub json: bool,
}

/// 選びの名前（引数の値の一覧で確かめてある）を型に
fn chosen<T: serde::de::DeserializeOwned>(v: &Option<String>) -> Result<Option<T>, AppError> {
    v.as_ref()
        .map(|x| serde_json::from_value(json!(x)).map_err(|e| AppError::usage(e.to_string())))
        .transpose()
}

pub(crate) fn motion(a: &MotionArgs) -> Result<Value, AppError> {
    let src = Source::read(&a.file)?;
    let spec = lensbench_engine::load::SysSpec {
        file: a.file.clone(),
        glass_dir: a.glass_dir.clone(),
        lens_catalog: a.lens_catalog.clone(),
        cfg: 1,
        ..Default::default()
    };
    let p = MotionParams {
        name: a.name.clone(),
        role: chosen(&a.role)?,
        axis: chosen(&a.axis)?,
        states: a.states.iter().map(|s| s.trim().to_string()).collect(),
        vars: VarSpec::parse_all(&a.vars)?,
        steps: a.steps,
        solve: !a.no_solve,
        min_gap: a.min_gap,
        merit: a.merit,
        reference: a.reference,
        rings: a.rings,
        stopped_as_vignetted: a.stopped_as_vignetted,
    };
    let made = crate::progress::with(a.json, || motion_from_states(&src, &spec, &p))?;
    let mut out = serde_json::to_value(&made).map_err(|e| e.to_string())?;
    if let Some(path) = &a.write {
        put_motion(&src, &out["motion"], path)?;
        out["written"] = json!(path.display().to_string());
    }
    Ok(out)
}

/// 動き motion を入れた（同じ名前は置き換えた）プロジェクトを path に書く
fn put_motion(src: &Source, motion: &Value, path: &std::path::Path) -> Result<(), AppError> {
    let txt = src.project_text().unwrap_or_default();
    let mut v: Value = serde_json::from_str(txt).map_err(|e| e.to_string())?;
    let list = v["motions"].take();
    let mut list = list.as_array().cloned().unwrap_or_default();
    match list.iter_mut().find(|m| m["name"] == motion["name"]) {
        Some(m) => *m = motion.clone(),
        None => list.push(motion.clone()),
    }
    v["motions"] = Value::Array(list);
    let txt = lensbench_project::schema::pretty_with_schema(&v, "project");
    lensbench_core::vfs::write(path, txt.as_bytes()).map_err(AppError::io_at(path))
}

/// 既定の値（[`FocusParams`] から）
static FOCUS: std::sync::LazyLock<FocusParams> = std::sync::LazyLock::new(FocusParams::default);

/// Solve a focus curve: how the focusing groups move with the object distance
///
/// The moved values (--var) are solved at each object distance so that the image is sharpest, from far to near at equal steps of the reciprocal of the distance. The result is a motion table (motions of the project) and a table of the magnification, breathing, total track, effective F-number and corner illumination at each point. If the project has a zoom motion, it is solved at each zoom position. --write puts the table into motions of the project. The settings start from design.focus_curve of the project (what the GUI saves); the options given override them (--var and --linked replace the moving values)
#[derive(clap::Args)]
pub(crate) struct FocusCurveArgs {
    /// Project file (.json)
    pub file: PathBuf,
    /// Folders to search for glass catalogs (more than one allowed; LENSBENCH_GLASSCAT is also used)
    #[arg(long = "glass-dir")]
    pub glass_dir: Vec<PathBuf>,
    /// Lens catalogs for the catalog lenses ("vendor", "part") of a project file (.zmx files, or folders of .zmx; the folder name is the maker and the file name is the part number; more than one allowed)
    #[arg(long = "lens-catalog")]
    pub lens_catalog: Vec<PathBuf>,
    /// State to start from. The base if omitted
    #[arg(long)]
    pub state: Option<String>,
    /// Name of the motion (if omitted, that of the focus motion in the project, or focus). A motion of the same name is replaced
    #[arg(long)]
    pub name: Option<String>,
    /// Values that move for focusing ("G2.shift", "A3.t"; a range is "G2.shift=-5:20"). With more than one, each is solved separately (floating focus)
    #[arg(long = "var")]
    pub vars: Vec<String>,
    /// Values that move with the first --var at a fixed ratio ("G3.shift=0.5"). More than one allowed
    #[arg(long = "linked")]
    pub linked: Vec<String>,
    /// Nearest object distance [mm]
    #[arg(long)]
    pub near: Option<f64>,
    /// Farthest object distance [mm]. Infinity if omitted
    #[arg(long)]
    pub far: Option<f64>,
    /// Number of object distances, both ends included
    #[arg(long, default_value_t = FOCUS.points)]
    pub points: usize,
    /// Object distances [mm] to solve, comma-separated ("inf,2000,500"). --near, --far and --points are not used then
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["near", "far"])]
    pub distances: Vec<f64>,
    /// Zoom positions to solve, comma-separated (both ends of the zoom motion are always solved). All the positions in its table if omitted
    #[arg(long, value_delimiter = ',')]
    pub zoom: Vec<f64>,
    /// With two or more --var, keep the gaps between the elements that move at this value [mm] or more, out to the edge. Gaps already narrower are not made narrower
    #[arg(long, default_value_t = FOCUS.min_gap)]
    pub min_gap: f64,
    /// What to focus by: image (the image merit is smallest) or paraxial (the paraxial image is on the image plane)
    #[arg(long, value_parser = ["image", "paraxial"], default_value = "image")]
    pub focus: String,
    /// Image merit: spot or wavefront
    #[arg(long, default_value_t = FOCUS.merit)]
    pub merit: ImageMerit,
    /// Reference: centroid or chief
    #[arg(long, default_value_t = FOCUS.reference)]
    pub reference: Reference,
    /// Number of rings of the Gaussian pupil quadrature
    #[arg(long, default_value_t = FOCUS.rings)]
    pub rings: usize,
    /// Leave out stopped rays (total reflection, missed surface) as if vignetted
    #[arg(long)]
    pub stopped_as_vignetted: bool,
    /// Project file to write with the motion added (may be the input file)
    #[arg(long)]
    pub write: Option<PathBuf>,
    /// Output JSON
    #[arg(long)]
    pub json: bool,
    #[arg(skip)]
    pub given: Given,
}

/// プロジェクトの `design.focus_curve`（GUI のフォーカスカーブのパネルの保存の形）を設定にする（無ければ既定）
fn focus_base(file: &std::path::Path) -> Result<FocusParams, AppError> {
    let Some(v) = crate::zmx_merit::design_of(file, "focus_curve")? else {
        return Ok(FocusParams::default());
    };
    let at = format!("{}: design.focus_curve", file.display());
    let bad = |e: String| AppError::usage(format!("{at}: {e}"));
    let s: lensbench_project::FocusSaved =
        serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
    let p = s
        .params()
        .map_err(|e| bad(format!("value of {} is not a number: {}", e.what, e.text)))?;
    serde_json::from_value(p).map_err(|e| bad(e.to_string()))
}

/// "G3.shift=0.5" を読む
fn linked(t: &str) -> Result<Linked, AppError> {
    let (name, ratio) = t
        .split_once('=')
        .and_then(|(n, r)| Some((n.trim(), r.trim().parse().ok()?)))
        .ok_or_else(|| AppError::usage(format!("--linked {t}: write NAME=RATIO")))?;
    let name = name.to_string();
    Ok(Linked { name, ratio })
}

pub(crate) fn focus_curve(a: &FocusCurveArgs) -> Result<Value, AppError> {
    let src = Source::read(&a.file)?;
    let spec = lensbench_engine::load::SysSpec {
        file: a.file.clone(),
        glass_dir: a.glass_dir.clone(),
        lens_catalog: a.lens_catalog.clone(),
        cfg: 1,
        ..Default::default()
    };
    let far = |x: f64| (x != f64::INFINITY).then_some(x);
    // 土台の設定に、明示した引数を上書きする
    let mut p = focus_base(&a.file)?;
    let g = &a.given;
    if g.has("name") {
        p.name = a.name.clone();
    }
    if g.has("state") {
        p.state = a.state.clone();
    }
    // 動かす量は組で決まるので、どちらかを書けば両方を替える
    if g.has("vars") || g.has("linked") {
        p.vars = VarSpec::parse_all(&a.vars)?;
        p.linked = (a.linked.iter().map(|t| linked(t))).collect::<Result<_, _>>()?;
    }
    if g.has("distances") {
        p.distances = a.distances.iter().map(|x| far(*x)).collect();
    } else if g.has("near") || g.has("far") || g.has("points") {
        p.distances.clear();
    }
    if g.has("near") {
        p.near = a.near;
    }
    if g.has("far") {
        p.far = a.far.and_then(far);
    }
    if g.has("points") {
        p.points = a.points;
    }
    if g.has("zoom") {
        p.zoom = a.zoom.clone();
    }
    if g.has("min_gap") {
        p.min_gap = a.min_gap;
    }
    if g.has("focus") {
        p.focus = chosen(&Some(a.focus.clone()))?.unwrap_or_default();
    }
    if g.has("merit") {
        p.merit = a.merit;
    }
    if g.has("reference") {
        p.reference = a.reference;
    }
    if g.has("rings") {
        p.rings = a.rings;
    }
    p.stopped_as_vignetted |= a.stopped_as_vignetted;
    let made = crate::progress::with(a.json, || focus_curve_core(&src, &spec, &p))?;
    let mut out = serde_json::to_value(&made).map_err(|e| e.to_string())?;
    if let Some(path) = &a.write {
        put_motion(&src, &out["motion"], path)?;
        out["written"] = json!(path.display().to_string());
    }
    Ok(out)
}
