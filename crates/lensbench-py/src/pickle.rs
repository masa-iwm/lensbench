//! 系の pickle（[`PySystem::__reduce__`](crate::PySystem) の値と、それから系を作り直す関数）

use crate::{value_err, PySystem};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::path::PathBuf;

/// The value returned by `__reduce__`: (function to rebuild, (system bytes, coating files, glass catalog folders))
pub(crate) type Reduced<'py> = (
    Bound<'py, PyAny>,
    (Bound<'py, PyBytes>, Vec<PathBuf>, Vec<PathBuf>),
);

/// Rebuild a system from a pickle (the values of [`PySystem::__reduce__`])
#[pyfunction]
pub(crate) fn _system_from_state(
    state: &[u8],
    coatings: Vec<PathBuf>,
    glass_dirs: Vec<PathBuf>,
) -> PyResult<PySystem> {
    let txt =
        std::str::from_utf8(state).map_err(|e| value_err(format!("reloading the system: {e}")))?;
    // 長さと系の約束は sysfile::check で確かめる（壊れたバイト列で追跡が panic しないよう）
    let (sys, _, _) = lensbench_project::sysfile::from_str_with(txt, &glass_dirs)
        .map_err(|e| value_err(format!("reloading the system: {e}")))?;
    Ok(PySystem::new(sys, coatings, Default::default()))
}

/// [`PySystem::__reduce__`] の値: 系のファイルの文字・膜のファイル・ガラスカタログのフォルダ（相対）
pub(crate) fn reduce<'py>(p: &PySystem, py: Python<'py>) -> PyResult<Reduced<'py>> {
    let s = p.sys();
    let b = lensbench_project::sysfile::to_string(&s, &p.coat_files).map_err(crate::err)?;
    let dirs: Vec<PathBuf> = lensbench_project::sysfile::catalog_files(&s)
        .iter()
        .filter_map(|p| p.parent().map(|d| std::path::Path::new(".").join(d)))
        .collect();
    let f = py.import("lensbench")?.getattr("_system_from_state")?;
    let state = (PyBytes::new(py, b.as_bytes()), p.coat_files.clone(), dirs);
    Ok((f, state))
}
