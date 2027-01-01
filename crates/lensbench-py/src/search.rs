//! ズーム軌跡とカタログレンズの差し替え探索、カタログの検索（[`catalog`]）の Python 側。

mod catalog;

use crate::errors::{type_err, value_err};
use std::path::PathBuf;

use lensbench_core::with_threads;
use lensbench_design::dls_spec::{Targets, ZoomParams};
use lensbench_design::swap::{SwapSearch, SwapSpec};
use lensbench_engine::focus_curve::{focus_curve as focus_curve_core, FocusParams, Linked};
use lensbench_engine::motion::{motion_from_states as motion_from_states_core, MotionParams};
use lensbench_optim::zoom as zoom_core;
use lensbench_project::{Env, Project};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use crate::{err, interruptible, PySystem, VarArg};

/// 名前の決まった値（"spot" など）を読む
pub(crate) fn pick<T: std::str::FromStr<Err = String>>(what: &str, v: &str) -> PyResult<T> {
    v.parse().map_err(|e| value_err(format!("{what}: {e}")))
}

/// Zoom trajectory: solves vars ("G2.shift" or ("G2.shift", lower, upper)) for each state (systems: a system per zoom position, all of the same form).
/// The merit is the RMS of the image (merit: "spot", "wavefront"; all fields, polychromatic) and
/// the target of efl or pmag (a list of values per state; None for no target). steps is the number of points between neighboring states (continuation).
/// method is how to meet the targets: "penalty" (raise the weight of the target term) or "lagrange" (augmented Lagrangian: shift the target of the term).
/// qr, gtol and active_set are the DLS settings of each point, and stopped_as_vignetted drops stopped rays like vignetted rays (as in System.optimize).
/// The gaps between the elements that vars move stay min_gap [mm] or more, out to the edge.
/// Returned dict: quantity ("efl", "pmag"), names (variable names), path (a list of point dicts: pos, state (state number;
/// None for points in between), target, value (paraxial quantity), x, merit (merit of the image only), stop ("failed" if not solved; the point keeps its start values), error (why), iterations), systems (solved system
/// per state), warnings
#[pyfunction]
#[pyo3(signature = (systems, vars, *, efl=None, pmag=None, steps=0, min_gap=0.0, merit="spot", reference="centroid", rings=3, iters=50, tol=1e-8, threads=None, method="lagrange", qr=false, gtol=0.0, active_set=false, stopped_as_vignetted=false))]
#[allow(clippy::too_many_arguments)]
fn zoom<'py>(
    py: Python<'py>,
    systems: Vec<PyRef<'py, PySystem>>,
    vars: Vec<VarArg>,
    efl: Option<Vec<Option<f64>>>,
    pmag: Option<Vec<Option<f64>>>,
    steps: usize,
    min_gap: f64,
    merit: &str,
    reference: &str,
    rings: usize,
    iters: usize,
    tol: f64,
    threads: Option<usize>,
    method: &str,
    qr: bool,
    gtol: f64,
    active_set: bool,
    stopped_as_vignetted: bool,
) -> PyResult<Bound<'py, PyDict>> {
    if systems.is_empty() {
        return Err(value_err("systems is empty"));
    }
    let cs: Vec<lensbench_core::System> = systems.iter().map(|s| (*s.sys()).clone()).collect();
    if efl.is_some() && pmag.is_some() {
        return Err(value_err("only one of efl and pmag"));
    }
    let zp = ZoomParams {
        vars: vars.iter().map(VarArg::spec).collect(),
        efl: efl.map(Targets::List),
        pmag: pmag.map(Targets::List),
        steps,
        min_gap,
        merit: pick("merit", merit)?,
        reference: pick("reference", reference)?,
        rings,
        iters,
        tol,
        method: pick("method", method)?,
        qr,
        gtol,
        active_set,
        stopped_as_vignetted,
        ..ZoomParams::default()
    };
    let names: Vec<String> = (1..=cs.len()).map(|k| k.to_string()).collect();
    let sp = zp.spec(&cs, &names).map_err(err)?;
    let q = sp.q;
    let r =
        interruptible(py, || with_threads(threads, || zoom_core::solve(&cs, &sp)))?.map_err(err)?;
    let d = PyDict::new(py);
    d.set_item("quantity", q.name())?;
    let names: Vec<String> = sp.moving.iter().map(|&p| cs[0].param_name(p)).collect();
    d.set_item("names", names)?;
    let path = PyList::empty(py);
    for p in &r.path {
        let e = PyDict::new(py);
        e.set_item("pos", p.pos + 1.0)?;
        e.set_item("state", p.state.map(|k| k + 1))?;
        e.set_item("target", p.target)?;
        e.set_item("value", p.value)?;
        e.set_item("x", p.x.clone())?;
        e.set_item("merit", p.merit)?;
        e.set_item("stop", p.stop.as_str())?;
        e.set_item("error", p.stop.error())?;
        e.set_item("iterations", p.iterations)?;
        path.append(e)?;
    }
    d.set_item("path", path)?;
    let sys = PyList::empty(py);
    for s in r.systems {
        sys.append(PySystem::new(s, Default::default()))?;
    }
    d.set_item("systems", sys)?;
    d.set_item("warnings", r.warnings)?;
    Ok(d)
}

/// A JSON string or dict into a string
fn json_text(v: &Bound<'_, PyAny>, what: &str) -> PyResult<String> {
    if let Ok(t) = v.extract::<String>() {
        Ok(t)
    } else if v.cast::<PyDict>().is_ok() {
        Ok(crate::pyjson::from_py(v)?.to_string())
    } else {
        Err(type_err(format!("{what} must be a JSON string or a dict")))
    }
}

/// Makes a motion table (zoom or focus) from the states of project (path of a project file), the same as the CLI's motion. The states (states; all if None) are
/// the positions, and steps points are added between neighboring states. There vars ("G2.shift" or ("G2.shift", lower, upper); if None, the group shifts that differ
/// between the states, or the gaps) are changed as little as possible from the interpolated values so that the focal length (or magnification) and the focus
/// follow the states, and the gaps between the elements that they move stay min_gap [mm] or more, out to the edge. With solve=False the values of the states are only interpolated. role is "zoom" or "focus", and axis is "efl", "pmag", "object_distance" or "free"
/// (chosen from the states if None). Returned dict: motion (the entry for motions of the project; the file is not changed), solved (names of the changed values),
/// points (at, state, in_table, efl, merit, defocus at the points of the table and halfway between them), notes
#[pyfunction]
#[pyo3(signature = (project, *, states=None, vars=None, name=None, role=None, axis=None, steps=10, solve=true, min_gap=0.0, merit="spot", reference="centroid", rings=3, stopped_as_vignetted=false, glass_dirs=None, lens_catalogs=None, threads=None))]
#[allow(clippy::too_many_arguments)]
fn motion_from_states<'py>(
    py: Python<'py>,
    project: PathBuf,
    states: Option<Vec<String>>,
    vars: Option<Vec<VarArg>>,
    name: Option<String>,
    role: Option<&str>,
    axis: Option<&str>,
    steps: usize,
    solve: bool,
    min_gap: f64,
    merit: &str,
    reference: &str,
    rings: usize,
    stopped_as_vignetted: bool,
    glass_dirs: Option<Vec<PathBuf>>,
    lens_catalogs: Option<Vec<PathBuf>>,
    threads: Option<usize>,
) -> PyResult<Bound<'py, PyAny>> {
    let a = MotionParams {
        name,
        role: serde_json::from_value(role.into()).map_err(|e| value_err(format!("role: {e}")))?,
        axis: serde_json::from_value(axis.into()).map_err(|e| value_err(format!("axis: {e}")))?,
        states: states.unwrap_or_default(),
        vars: vars.iter().flatten().map(VarArg::spec).collect(),
        steps,
        solve,
        min_gap,
        merit: pick("merit", merit)?,
        reference: pick("reference", reference)?,
        rings,
        stopped_as_vignetted,
    };
    let spec = lensbench_engine::load::SysSpec {
        file: project,
        glass_dir: glass_dirs.unwrap_or_default(),
        lens_catalog: lens_catalogs.unwrap_or_default(),
        cfg: 1,
        ..Default::default()
    };
    let r = interruptible(py, || {
        with_threads(threads, || {
            let src = lensbench_project::open::Source::read(&spec.file)?;
            motion_from_states_core(&src, &spec, &a)
        })
    })?
    .map_err(err)?;
    let v = serde_json::to_value(r).map_err(|e| value_err(e.to_string()))?;
    crate::pyjson::to_py(py, &v)
}

/// Solves a focus curve of project (path of a project file), the same as the CLI's focus-curve: how vars ("G2.shift" or ("G2.shift", lower, upper)) move with the object
/// distance so that the image is in focus. The object distances are points values from far (None is infinity) to near at equal steps of the reciprocal, or distances
/// (a list; None is infinity). With 2 or more vars each is solved separately so that the image is best (floating focus); linked (a dict of name to ratio) moves with the first var.
/// With 2 or more vars the gaps between the elements that they move stay min_gap [mm] or more, out to the edge.
/// focus is "image" (the image plane with the smallest merit) or "paraxial". If the project has a zoom motion it is solved at each zoom position (zoom; all in its table if None).
/// Returned dict: motion (the entry for motions of the project; the file is not changed), moved (names), zoom (name of the zoom motion or None), curves (a dict per zoom position: zoom,
/// points (at, in_table, values, pmag, efl, half_angle, breathing, total_track, wfno, illumination, merit, defocus)), zoom_spread, notes
#[pyfunction]
#[pyo3(signature = (project, vars, *, near=None, far=None, points=11, distances=None, linked=None, zoom=None, state=None, name=None, min_gap=0.0, focus="image", merit="spot", reference="centroid", rings=3, stopped_as_vignetted=false, glass_dirs=None, lens_catalogs=None, threads=None))]
#[allow(clippy::too_many_arguments)]
fn focus_curve<'py>(
    py: Python<'py>,
    project: PathBuf,
    vars: Vec<VarArg>,
    near: Option<f64>,
    far: Option<f64>,
    points: usize,
    distances: Option<Vec<Option<f64>>>,
    linked: Option<std::collections::BTreeMap<String, f64>>,
    zoom: Option<Vec<f64>>,
    state: Option<String>,
    name: Option<String>,
    min_gap: f64,
    focus: &str,
    merit: &str,
    reference: &str,
    rings: usize,
    stopped_as_vignetted: bool,
    glass_dirs: Option<Vec<PathBuf>>,
    lens_catalogs: Option<Vec<PathBuf>>,
    threads: Option<usize>,
) -> PyResult<Bound<'py, PyAny>> {
    // float("inf") も無限遠
    let far_off = |x: Option<f64>| x.filter(|x| *x != f64::INFINITY);
    let a = FocusParams {
        name,
        state,
        vars: vars.iter().map(VarArg::spec).collect(),
        linked: (linked.into_iter().flatten())
            .map(|(name, ratio)| Linked { name, ratio })
            .collect(),
        near,
        far: far_off(far),
        points,
        distances: (distances.into_iter().flatten()).map(far_off).collect(),
        zoom: zoom.unwrap_or_default(),
        min_gap,
        focus: serde_json::from_value(focus.into())
            .map_err(|e| value_err(format!("focus: {e}")))?,
        merit: pick("merit", merit)?,
        reference: pick("reference", reference)?,
        rings,
        stopped_as_vignetted,
    };
    let spec = lensbench_engine::load::SysSpec {
        file: project,
        glass_dir: glass_dirs.unwrap_or_default(),
        lens_catalog: lens_catalogs.unwrap_or_default(),
        cfg: 1,
        ..Default::default()
    };
    let r = interruptible(py, || {
        with_threads(threads, || {
            let src = lensbench_project::open::Source::read(&spec.file)?;
            focus_curve_core(&src, &spec, &a)
        })
    })?
    .map_err(err)?;
    let v = serde_json::to_value(r).map_err(|e| value_err(e.to_string()))?;
    crate::pyjson::to_py(py, &v)
}

/// Catalog lens swap search: runs in parallel the sets with the lens blocks of project (path of a project file) swapped for the candidates of spec (a dict or JSON
/// string; the same as the CLI's swap --spec: slots, vars, merit, iters, efl, state and so on) and
/// optimizes the variables of each set. Returns a list of result dicts per set (smallest merit first; the first top if top > 0).
/// Each dict is the same as the results of the CLI's swap --json (i, lenses, merit0, merit, image_merit, vars, efl, stop,
/// iterations, total_track; error if it can't be evaluated). With out (JSONL) each set is written as it finishes; with resume
/// it continues from the file of the same search (the batch form). With write the project of the best set is written there
/// (lenses swapped in, ideal lenses and pairs replaced by lens blocks, optimized air gaps id.t and group shifts id.shift)
#[pyfunction]
#[pyo3(signature = (project, spec, glass_dirs=None, lens_catalogs=None, top=0, threads=None, out=None, resume=true, write=None))]
#[allow(clippy::too_many_arguments)]
fn swap_search<'py>(
    py: Python<'py>,
    project: PathBuf,
    spec: &Bound<'py, PyAny>,
    glass_dirs: Option<Vec<PathBuf>>,
    lens_catalogs: Option<Vec<PathBuf>>,
    top: usize,
    threads: Option<usize>,
    out: Option<PathBuf>,
    resume: bool,
    write: Option<PathBuf>,
) -> PyResult<Bound<'py, PyAny>> {
    let st = json_text(spec, "spec")?;
    let glass_dirs = glass_dirs.unwrap_or_default();
    let lens_catalogs = lens_catalogs.unwrap_or_default();
    let out = interruptible(py, || -> Result<serde_json::Value, String> {
        let txt = std::fs::read_to_string(&project)
            .map_err(lensbench_core::Error::io_at(project.display()))?;
        let p = Project::from_json(&txt)?;
        let spec = SwapSpec::from_json(&st)?;
        spec.check_stops()?;
        let cat = lensbench_project::load_lens_catalog(&lens_catalogs)?;
        let base = project
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        // 候補の要約も threads の指定で作る（Env は Sync でないので中で作る）
        let s = with_threads(threads, || {
            let env = Env {
                step_files: None,
                base,
                glass_dirs: glass_dirs.clone(),
                catalog: None,
            };
            SwapSearch::new(&p, &env, &cat, spec)
        })?;
        let mut r = s.run_to(out.as_deref(), resume, threads)?;
        // 止められた探索の途中の組は書かない
        lensbench_core::par::check_cancel().map_err(|e| e.to_string())?;
        if let Some(path) = &write {
            let best = r
                .first()
                .filter(|x| x.fit.is_some())
                .ok_or("swap_search write: no set was evaluated")?;
            let (proj, _) = s.fitted_project(best)?;
            std::fs::write(path, proj.to_json())
                .map_err(lensbench_core::Error::io_at(path.display()))?;
        }
        if top > 0 {
            r.truncate(top);
        }
        serde_json::to_value(&r).map_err(|e| e.to_string())
    })?
    .map_err(err)?;
    crate::pyjson::to_py(py, &out)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(zoom, m)?)?;
    m.add_function(wrap_pyfunction!(motion_from_states, m)?)?;
    m.add_function(wrap_pyfunction!(focus_curve, m)?)?;
    m.add_function(wrap_pyfunction!(swap_search, m)?)?;
    catalog::register(m)
}
