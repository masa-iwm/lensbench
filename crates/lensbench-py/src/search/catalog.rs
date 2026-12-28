//! カタログの検索（`catalog_search`）と、カメラの品からプロジェクトのセンサの形（`camera_sensor`）

use std::path::PathBuf;

use pyo3::prelude::*;

use crate::errors::{err, value_err};
use crate::pyjson::to_py;

/// Search catalog items (as the CLI catalog-search): lens_catalogs are lens catalogs (files or folders), kinds are item kinds
/// ("lens", "mirror", …, "camera", "source", "stage"; all if omitted), vendor is contained in the maker (case, spaces and symbols are ignored),
/// text are words that must all be in the part number, description, tags or specs, and specs are spec conditions such as
/// "wavelength_nm=633" or, for cameras, "qe@633>0.5". glass_dirs are where to find the glasses (for lens focal lengths).
/// Returns the list of item dicts (vendor, part, category, specs, url, and for cameras camera, sensor and qe, for light sources light)
#[pyfunction]
#[pyo3(signature = (lens_catalogs, kinds=None, vendor="", text="", specs=None, glass_dirs=None))]
fn catalog_search<'py>(
    py: Python<'py>,
    lens_catalogs: Vec<PathBuf>,
    kinds: Option<Vec<String>>,
    vendor: &str,
    text: &str,
    specs: Option<Vec<String>>,
    glass_dirs: Option<Vec<PathBuf>>,
) -> PyResult<Bound<'py, PyAny>> {
    use lensbench_catalog::spec::{CatalogQuery, ItemKind, SpecFilter};
    let kinds = kinds
        .unwrap_or_default()
        .iter()
        .map(|k| ItemKind::parse(k).ok_or_else(|| value_err(format!("unknown item kind {k}"))))
        .collect::<PyResult<Vec<_>>>()?;
    let specs = specs
        .unwrap_or_default()
        .iter()
        .map(|s| SpecFilter::parse(s).map_err(value_err))
        .collect::<PyResult<Vec<_>>>()?;
    let q = CatalogQuery {
        kinds,
        vendor: vendor.to_string(),
        text: text.to_string(),
        specs,
        fits: None,
    };
    let glass_dirs = glass_dirs.unwrap_or_default();
    let v = py
        .detach(|| lensbench_engine::browse::search(&lens_catalogs, &glass_dirs, &q))
        .map_err(err)?;
    to_py(py, &v["lenses"])
}

/// The sensor of a camera item in a lensbench catalog file (.json), in the form of a project's sensor (pixel_um, pixels, qe,
/// full_well, read_noise, bits, filter) for the mode (the item's default mode if omitted). For a color sensor, channel ("r",
/// "g" or "b") gives the sensor of that color; without it the sensor keeps the color grid (filter bayer or xtrans, qe per color).
/// Returns a dict of sensor and notes (where the QE curve comes from, a QE that differs from the EMVA 1288 value)
#[pyfunction]
#[pyo3(signature = (catalog, part, mode=None, channel=None))]
fn camera_sensor<'py>(
    py: Python<'py>,
    catalog: PathBuf,
    part: &str,
    mode: Option<&str>,
    channel: Option<&str>,
) -> PyResult<Bound<'py, PyAny>> {
    let channel = channel
        .map(|c| {
            lensbench_project::light::Channel::parse(c)
                .ok_or_else(|| value_err(format!("channel {c} (r, g or b)")))
        })
        .transpose()?;
    let cat = lensbench_project::UserCatalog::load(&catalog).map_err(err)?;
    let (s, notes) = cat.camera_sensor(part, mode, channel).map_err(err)?;
    to_py(py, &serde_json::json!({ "sensor": s, "notes": notes }))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(catalog_search, m)?)?;
    m.add_function(wrap_pyfunction!(camera_sensor, m)?)?;
    Ok(())
}
