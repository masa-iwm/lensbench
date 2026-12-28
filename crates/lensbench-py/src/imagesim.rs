//! イメージシミュレーション（NumPy の配列を受けて返す）

use lensbench_analysis::charts::Chart;
use lensbench_analysis::imagesim::{
    self as core, Aberrations, Flip, ImageSimOpts, Rotate, SimImage,
};
use lensbench_core::{with_threads, System};
use numpy::ndarray::{Array2, Array3};
use numpy::{AllowTypeChange, IntoPyArray, PyArrayLikeDyn};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::err;
use crate::errors::value_err;

/// 設定（Python の引数をまとめたもの）
pub(crate) struct Args {
    pub field_height: Option<f64>,
    pub psf_grid: (usize, usize),
    pub aberrations: String,
    pub pixel: Option<f64>,
    pub size: Option<(usize, usize)>,
    pub relative_illumination: bool,
    pub rgb_waves: Option<[usize; 3]>,
    pub wave: Option<usize>,
    pub pupil: Option<usize>,
    pub psf_points: Option<usize>,
    pub map_grid: usize,
    pub field: Option<usize>,
    pub flip_source: String,
    pub rotate: u32,
    pub flip_image: String,
    pub threads: Option<usize>,
}

fn flip_of(name: &str, x: &str) -> PyResult<Flip> {
    Ok(match x {
        "none" => Flip::None,
        "top-bottom" => Flip::TopBottom,
        "left-right" => Flip::LeftRight,
        "both" => Flip::Both,
        _ => {
            return Err(value_err(format!(
                "{name} {x:?}: none, top-bottom, left-right or both"
            )))
        }
    })
}

/// Built-in chart of the image simulation as an array: name is "grid" ((height, width), white lines on black), "color-grid" (RGB), "points" (RGB, white points on black),
/// "checker", "usaf-1951" (three-bar targets with the spacing of the USAF 1951 target), "gray-steps"
/// "iso-12233-style" (resolution chart, 16:9, modeled on the ISO 12233:2000 chart), "cipa-style" (3:2), "sine-star" (29:27) or "slanted-star" (3:2) (drawn from the dimensions in ISO 12233:2024 Annexes A, E and C). None of them conforms to the standard. height is the number of rows (if omitted, 1280 for
/// usaf-1951, 1080 for the four above and 512 for the others; lines finer than this many LW/PH turn gray). Values are 0 to 1, row 0 at the top; pass the array to System.image_sim
#[pyfunction]
#[pyo3(signature = (name, height=None))]
fn chart_image<'py>(
    py: Python<'py>,
    name: &str,
    height: Option<usize>,
) -> PyResult<Bound<'py, PyAny>> {
    let c = Chart::from_name(name).ok_or_else(|| {
        let all = Chart::ALL.map(Chart::name).join(", ");
        value_err(format!("chart {name:?}: one of {all}"))
    })?;
    let im = c.draw(height.unwrap_or(c.default_height())).map_err(err)?;
    to_array(py, im)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(chart_image, m)?)
}

/// 画像を NumPy の配列に（グレーは (高さ, 幅)、RGB は (高さ, 幅, 3)）
fn to_array(py: Python<'_>, im: SimImage) -> PyResult<Bound<'_, PyAny>> {
    let (w, h) = (im.width, im.height);
    if im.channels.len() == 1 {
        let one = im.channels.into_iter().next().unwrap_or_default();
        let a = Array2::from_shape_vec((h, w), one).map_err(|e| value_err(e.to_string()))?;
        Ok(a.into_pyarray(py).into_any())
    } else {
        let a = Array3::from_shape_fn((h, w, 3), |(y, x, c)| im.channels[c][y * w + x]);
        Ok(a.into_pyarray(py).into_any())
    }
}

pub(crate) fn run<'py>(
    py: Python<'py>,
    s: &System,
    image: PyArrayLikeDyn<'py, f64, AllowTypeChange>,
    a: Args,
) -> PyResult<Bound<'py, PyDict>> {
    let v = image.as_array();
    let sh = v.shape().to_vec();
    let (h, w, nc) = match sh.as_slice() {
        [h, w] => (*h, *w, 1),
        [h, w, 3] => (*h, *w, 3),
        _ => {
            return Err(value_err(format!(
                "image: shape {sh:?} must be (height, width) or (height, width, 3)"
            )))
        }
    };
    let channels = (0..nc)
        .map(|c| {
            (0..h * w)
                .map(|k| {
                    if nc == 1 {
                        v[[k / w, k % w]]
                    } else {
                        v[[k / w, k % w, c]]
                    }
                })
                .collect()
        })
        .collect();
    let src = SimImage {
        width: w,
        height: h,
        channels,
    };
    let aberrations = match a.aberrations.as_str() {
        "diffraction" => Aberrations::Diffraction,
        "geometric" => Aberrations::Geometric,
        "huygens" => Aberrations::Huygens,
        "none" => Aberrations::None,
        x => {
            return Err(value_err(format!(
                "aberrations {x:?}: diffraction, geometric, huygens or none"
            )))
        }
    };
    let channel_waves = match a.rgb_waves {
        Some(r) if r.iter().all(|&x| x >= 1) => Some(r.map(|x| x - 1)),
        Some(r) => {
            return Err(value_err(format!(
                "rgb_waves {r:?}: wavelength numbers from 1"
            )))
        }
        None => None,
    };
    let rotate = match a.rotate {
        0 => Rotate::R0,
        90 => Rotate::R90,
        180 => Rotate::R180,
        270 => Rotate::R270,
        r => return Err(value_err(format!("rotate {r}: 0, 90, 180 or 270"))),
    };
    let center_field = match a.field {
        None => (0.0, 0.0),
        Some(n) if n >= 1 && n <= s.fields.len() => (s.fields[n - 1].x, s.fields[n - 1].y),
        Some(n) => {
            let nf = s.fields.len();
            return Err(value_err(format!(
                "field {n}: field numbers are from 1 ({nf} in all)"
            )));
        }
    };
    let (sw, sh) = if a.rotate % 180 == 90 { (h, w) } else { (w, h) };
    let o = ImageSimOpts {
        field_height: a
            .field_height
            .unwrap_or_else(|| core::default_field_height(s, sw, sh)),
        psf_grid: a.psf_grid,
        map_grid: a.map_grid,
        pupil: a.pupil,
        psf_points: a.psf_points,
        pixel: a.pixel,
        size: a.size,
        aberrations,
        relative_illumination: a.relative_illumination,
        channel_waves,
        wave: match a.wave {
            Some(0) => return Err(value_err("wave: wavelength numbers are from 1")),
            w => w.map(|w| w - 1),
        },
        center_field,
        flip_source: flip_of("flip_source", &a.flip_source)?,
        rotate,
        flip_image: flip_of("flip_image", &a.flip_image)?,
        // 配列で受ける口では補正しない（System.run("image-sim", correct_distortion=True, ...) にある）
        correct: None,
    };
    let fh = o.field_height;
    let r = crate::interruptible(py, || {
        with_threads(a.threads, || core::image_sim(s, &src, &o))
    })?
    .map_err(err)?;
    let d = PyDict::new(py);
    d.set_item("image", to_array(py, r.image)?)?;
    d.set_item("pixel", r.pixel)?;
    d.set_item("source_pixel", r.source_pixel)?;
    d.set_item("center", r.center)?;
    d.set_item("field_height", fh)?;
    d.set_item("warnings", r.warnings)?;
    Ok(d)
}
