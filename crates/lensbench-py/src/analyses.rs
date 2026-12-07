//! The analysis registry from Python: `lensbench.analyses()` and `lensbench.defaults()` (the settings come from the one
//! definition of each analysis, the same as the CLI subcommands, serve's analyze and the GUI).
//! Running one is `System.run(name, **settings)` or the method of the same name ([`run`]); `lensbench.plot_figure` draws its figure description.

use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde_json::{json, Value};

use crate::errors::value_err;
use crate::pyjson;

/// The analyses of the registry: a list of dicts {name, about, help, params}. params lists the settings
/// (name, type, default, unit, doc, and choices, min, len where they apply), the same as the keyword arguments of System.run
#[pyfunction]
fn analyses(py: Python<'_>) -> PyResult<Bound<'_, PyList>> {
    let l = PyList::empty(py);
    for a in lensbench_engine::analyses().iter() {
        let m = a.meta();
        let ps: Vec<Value> = a.params().iter().map(|p| p.to_json()).collect();
        l.append(pyjson::to_py(
            py,
            &json!({"name": m.name, "about": m.about, "help": m.help, "params": ps}),
        )?)?;
    }
    Ok(l)
}

/// The default settings of an analysis of the registry, or of "optimize" or "zoom", as a dict
/// (the defaults of System.optimize, zoom and the analysis methods come from here)
#[pyfunction]
fn defaults<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyAny>> {
    use lensbench_design::dls_spec::{OptimizeParams, ZoomParams};
    let v = match name {
        "optimize" => serde_json::to_value(OptimizeParams::default()),
        "zoom" => serde_json::to_value(ZoomParams::default()),
        _ => {
            let reg = lensbench_engine::analyses();
            let a = reg.get(name).ok_or_else(|| {
                value_err(format!(
                    "no analysis {name} (lensbench.analyses() lists the names)"
                ))
            })?;
            let o: serde_json::Map<String, Value> = a
                .params()
                .into_iter()
                .map(|p| (p.name, p.default))
                .collect();
            Ok(Value::Object(o))
        }
    }
    .map_err(|e| value_err(e.to_string()))?;
    pyjson::to_py(py, &v)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(analyses, m)?)?;
    m.add_function(wrap_pyfunction!(defaults, m)?)?;
    // 図の記述を matplotlib で描く関数（lensbench_plot.py、wheel にも同じファイルを入れる）
    let plot = PyModule::from_code(
        m.py(),
        pyo3::ffi::c_str!(include_str!("../lensbench_plot.py")),
        c"lensbench_plot.py",
        c"lensbench._plot",
    )?;
    m.add("plot_figure", plot.getattr("plot_figure")?)?;
    // 登録簿の解析ごとの System のメソッド（lensbench_methods.py。手書きのメソッドがある名前は足さない）
    let methods = PyModule::from_code(
        m.py(),
        pyo3::ffi::c_str!(include_str!("../lensbench_methods.py")),
        c"lensbench_methods.py",
        c"lensbench._methods",
    )?;
    methods.call_method1("attach", (m.getattr("System")?, analyses(m.py())?))?;
    Ok(())
}

/// `System.run`: 登録簿の解析 name を系 s で（figure なら結果に図の記述を足す）
pub(crate) fn run<'py>(
    py: Python<'py>,
    s: &lensbench_core::System,
    name: &str,
    threads: Option<usize>,
    figure: bool,
    raw: bool,
    settings: Option<&Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyAny>> {
    let reg = lensbench_engine::analyses();
    let a = reg.get(name).cloned().ok_or_else(|| {
        value_err(format!(
            "no analysis {name} (lensbench.analyses() lists the names)"
        ))
    })?;
    let p = match settings {
        Some(d) => pyjson::from_py(d.as_any())?,
        None => Value::Null,
    };
    let v = py
        .detach(|| {
            lensbench_core::with_threads(threads, || {
                let cx = lensbench_analysis::Cx::new(s);
                if figure {
                    lensbench_analysis::run_with_figure(a.as_ref(), &cx, &p)
                } else {
                    a.run_json(&cx, &p)
                }
            })
        })
        .map_err(crate::errors::err)?;
    pyjson::result(py, &v, raw)
}
