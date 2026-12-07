//! Python の値 ⇄ serde の JSON の値の直接の変換（json モジュールを往復しない）。numpy の配列・
//! スカラー（`np.int64`・`np.float32` など）も、`tolist()` で Python の数・並びにして受ける

use crate::errors::{type_err, value_err};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use serde_json::{Map, Number, Value};

/// Python value → JSON value. dict keys must be strings. NaN and inf can't be written in JSON, so they are errors (setting values)
pub(crate) fn from_py(v: &Bound<'_, PyAny>) -> PyResult<Value> {
    conv(v, false)
}

/// [`from_py`] turning NaN and inf into null (for keeping failed values, such as batch results)
pub(crate) fn from_py_nan_null(v: &Bound<'_, PyAny>) -> PyResult<Value> {
    conv(v, true)
}

fn conv(v: &Bound<'_, PyAny>, nan_null: bool) -> PyResult<Value> {
    if v.is_none() {
        return Ok(Value::Null);
    }
    if let Ok(b) = v.cast::<PyBool>() {
        return Ok(Value::Bool(b.is_true()));
    }
    if v.is_instance_of::<PyInt>() {
        if let Ok(i) = v.extract::<i64>() {
            return Ok(Value::from(i));
        }
        if let Ok(u) = v.extract::<u64>() {
            return Ok(Value::from(u));
        }
        return Err(value_err(format!("integer {v} doesn't fit in 64 bits")));
    }
    if v.is_instance_of::<PyFloat>() {
        let x: f64 = v.extract()?;
        return match Number::from_f64(x) {
            Some(n) => Ok(Value::Number(n)),
            None if nan_null => Ok(Value::Null),
            None => Err(value_err(format!(
                "{x} can't be written to JSON (NaN, inf)"
            ))),
        };
    }
    if let Ok(s) = v.cast::<PyString>() {
        return Ok(Value::String(s.to_string()));
    }
    if let Ok(d) = v.cast::<PyDict>() {
        let mut m = Map::new();
        for (k, x) in d.iter() {
            m.insert(key(&k)?, conv(&x, nan_null)?);
        }
        return Ok(Value::Object(m));
    }
    if v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>() {
        return v
            .try_iter()?
            .map(|x| conv(&x?, nan_null))
            .collect::<PyResult<Vec<_>>>()
            .map(Value::Array);
    }
    // numpy の配列・スカラー（tolist で Python の並び・数になる）
    if v.hasattr("tolist")? {
        return conv(&v.call_method0("tolist")?, nan_null);
    }
    Err(type_err(format!(
        "{} can't be made JSON (None, bool, number, string, list, tuple, dict, numpy array)",
        v.get_type().name()?
    )))
}

/// The string of a dict key (as json.dumps: strings as they are, bool true and false, None null, integers in decimal,
/// floats as repr (NaN, Infinity, -Infinity); numpy scalars become Python numbers with tolist first)
fn key(k: &Bound<'_, PyAny>) -> PyResult<String> {
    if let Ok(s) = k.cast::<PyString>() {
        return Ok(s.to_string());
    }
    if k.is_none() {
        return Ok("null".into());
    }
    if let Ok(b) = k.cast::<PyBool>() {
        return Ok(if b.is_true() { "true" } else { "false" }.into());
    }
    if k.is_instance_of::<PyInt>() {
        return Ok(k.str()?.to_string());
    }
    if k.is_instance_of::<PyFloat>() {
        let x: f64 = k.extract()?;
        return Ok(if x.is_nan() {
            "NaN".into()
        } else if x.is_infinite() {
            if x > 0.0 { "Infinity" } else { "-Infinity" }.into()
        } else {
            k.repr()?.to_string()
        });
    }
    if k.hasattr("tolist")? {
        let v = k.call_method0("tolist")?;
        if !v.is(k) && !v.is_instance_of::<PyList>() {
            return key(&v);
        }
    }
    Err(type_err(format!(
        "dict key {k} must be a string, number, bool or None"
    )))
}

/// A JSON string (written to a file) → Python value. To also read the NaN and Infinity (not JSON) written by older versions,
/// read with json.loads when serde can't
pub(crate) fn loads<'py>(py: Python<'py>, t: &str) -> PyResult<Bound<'py, PyAny>> {
    match serde_json::from_str::<Value>(t) {
        Ok(v) => to_py(py, &v),
        Err(_) => py.import("json")?.call_method1("loads", (t,)),
    }
}

/// JSON value → Python value (numbers int or float, objects dict)
pub(crate) fn to_py<'py>(py: Python<'py>, v: &Value) -> PyResult<Bound<'py, PyAny>> {
    Ok(match v {
        Value::Null => py.None().into_bound(py),
        Value::Bool(b) => PyBool::new(py, *b).to_owned().into_any(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_pyobject(py)?.into_any()
            } else if let Some(u) = n.as_u64() {
                u.into_pyobject(py)?.into_any()
            } else {
                n.as_f64().unwrap_or(f64::NAN).into_pyobject(py)?.into_any()
            }
        }
        Value::String(s) => PyString::new(py, s).into_any(),
        Value::Array(a) => {
            let l = PyList::empty(py);
            for x in a {
                l.append(to_py(py, x)?)?;
            }
            l.into_any()
        }
        Value::Object(o) => {
            let d = PyDict::new(py);
            for (k, x) in o {
                d.set_item(k, to_py(py, x)?)?;
            }
            d.into_any()
        }
    })
}

/// Sort the keys of objects by name (the same as sort_keys of json.dumps; the same order even with serde_json's preserve_order
/// on)
pub(crate) fn sorted(v: Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut kv: Vec<(String, Value)> = o.into_iter().collect();
            kv.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(kv.into_iter().map(|(k, x)| (k, sorted(x))).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
        x => x,
    }
}

/// An analysis result: as it is ([`to_py`]) with raw, otherwise [`to_py_arrays`] (but the figure description as it is)
pub(crate) fn result<'py>(py: Python<'py>, v: &Value, raw: bool) -> PyResult<Bound<'py, PyAny>> {
    match v {
        _ if raw => to_py(py, v),
        // 図の記述（figure=True）は serve・GUI と同じ形のまま（lensbench.plot_figure が読む）
        Value::Object(o) if o.contains_key("figure") => {
            let d = PyDict::new(py);
            for (k, x) in o {
                let x = if k == "figure" {
                    to_py(py, x)?
                } else {
                    to_py_arrays(py, x)?
                };
                d.set_item(k, x)?;
            }
            Ok(d.into_any())
        }
        _ => to_py_arrays(py, v),
    }
}

/// JSON value → Python value for analysis results ([`to_py`] with arrays): a list of numbers (or of equal-length lists of
/// numbers, any depth) becomes a NumPy array (int64 when every number is an integer, otherwise float64 with null as NaN),
/// and a list of objects with the same keys whose values are all scalars (number, bool, string, null), such as the points of
/// psf or spot, becomes a dict of columns (each converted the same way). Other values are as [`to_py`]
pub(crate) fn to_py_arrays<'py>(py: Python<'py>, v: &Value) -> PyResult<Bound<'py, PyAny>> {
    match v {
        Value::Array(a) if !a.is_empty() => {
            if let Some(arr) = numeric_array(py, a)? {
                return Ok(arr);
            }
            if let Some(cols) = columns(a) {
                let d = PyDict::new(py);
                for (k, c) in cols {
                    d.set_item(k, to_py_arrays(py, &Value::Array(c))?)?;
                }
                return Ok(d.into_any());
            }
            let l = PyList::empty(py);
            for x in a {
                l.append(to_py_arrays(py, x)?)?;
            }
            Ok(l.into_any())
        }
        Value::Object(o) => {
            let d = PyDict::new(py);
            for (k, x) in o {
                d.set_item(k, to_py_arrays(py, x)?)?;
            }
            Ok(d.into_any())
        }
        x => to_py(py, x),
    }
}

/// Collect the numbers of a rectangular nested list of numbers (and nulls) into out and its shape into shape (false if it is
/// not one: mixed lists and numbers, ragged lengths, other values)
fn flatten<'a>(
    a: &'a [Value],
    depth: usize,
    shape: &mut Vec<usize>,
    leaf: &mut Option<usize>,
    out: &mut Vec<&'a Value>,
) -> bool {
    if shape.len() == depth {
        shape.push(a.len());
    } else if shape[depth] != a.len() {
        return false;
    }
    for x in a {
        match x {
            Value::Array(b) => {
                if !flatten(b, depth + 1, shape, leaf, out) {
                    return false;
                }
            }
            Value::Number(_) | Value::Null => {
                if leaf.is_some_and(|d| d != depth) {
                    return false;
                }
                *leaf = Some(depth);
                out.push(x);
            }
            _ => return false,
        }
    }
    true
}

fn numeric_array<'py>(py: Python<'py>, a: &[Value]) -> PyResult<Option<Bound<'py, PyAny>>> {
    use numpy::{IntoPyArray, PyArrayMethods};
    let (mut shape, mut leaf, mut xs) = (Vec::new(), None, Vec::new());
    if !flatten(a, 0, &mut shape, &mut leaf, &mut xs)
        || xs.is_empty()
        || xs.iter().all(|x| x.is_null())
    {
        return Ok(None);
    }
    if leaf != Some(shape.len() - 1) || shape.iter().product::<usize>() != xs.len() {
        return Ok(None);
    }
    let ints: Option<Vec<i64>> = xs.iter().map(|x| x.as_i64()).collect();
    let arr = match ints {
        Some(v) => v.into_pyarray(py).reshape(shape)?.into_any(),
        None => xs
            .iter()
            .map(|x| x.as_f64().unwrap_or(f64::NAN))
            .collect::<Vec<f64>>()
            .into_pyarray(py)
            .reshape(shape)?
            .into_any(),
    };
    Ok(Some(arr))
}

/// The columns of a list of objects with the same keys and only scalar values, or None
fn columns(a: &[Value]) -> Option<Vec<(String, Vec<Value>)>> {
    let first = a[0].as_object()?;
    let scalar = |x: &Value| !matches!(x, Value::Array(_) | Value::Object(_));
    let mut cols: Vec<(String, Vec<Value>)> = first
        .iter()
        .map(|(k, _)| (k.clone(), Vec::with_capacity(a.len())))
        .collect();
    for r in a {
        let o = r.as_object()?;
        if o.len() != cols.len() {
            return None;
        }
        for (k, c) in cols.iter_mut() {
            let x = o.get(k)?;
            if !scalar(x) {
                return None;
            }
            c.push(x.clone());
        }
    }
    Some(cols)
}
