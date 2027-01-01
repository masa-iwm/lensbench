//! 面を番号か名前（ブロックの面 `L1:0:back`・面のコメント）で受ける引数

use super::*;

/// A surface by number or name (a block surface such as `L1:0:back`, or a comment)
#[derive(FromPyObject, Clone)]
pub enum SurfArg {
    Index(usize),
    Name(String),
}

/// The surface number of a surface given by number or name in system s
pub fn surf_of(s: &System, a: SurfArg) -> PyResult<usize> {
    match a {
        SurfArg::Index(j) => s.find_surface(&j.to_string()).map_err(err),
        SurfArg::Name(n) => s.find_surface(&n).map_err(err),
    }
}

/// record: True (all surfaces) or a list of surfaces (numbers from 1, or names)
#[derive(FromPyObject, Clone)]
pub(crate) enum RecArg {
    Flag(bool),
    Surfs(Vec<SurfArg>),
}

impl RecArg {
    pub(crate) fn surfs(self, s: &System) -> PyResult<(bool, Option<Vec<usize>>)> {
        Ok(match self {
            RecArg::Flag(b) => (b, None),
            RecArg::Surfs(v) => (
                true,
                Some(
                    // 番号は範囲の外も渡す（記録しない面として除く）、名前は系で引く
                    v.into_iter()
                        .map(|a| match a {
                            SurfArg::Index(j) => Ok(j),
                            a => surf_of(s, a),
                        })
                        .collect::<PyResult<_>>()?,
                ),
            ),
        })
    }
}

/// 光線の条件の組 `("position", surface, (x, y))`・`("dirsum", surface1, surface2)`・`("dirdiff", surface1, surface2)`
/// （面は番号か名前）を系 s の条件に。what は誤りの文の引数の名前
pub fn residual_of(t: &Bound<'_, PyTuple>, s: &System, what: &str) -> PyResult<Residual> {
    let kind: String = t.get_item(0)?.extract()?;
    let at = |k: usize| -> PyResult<usize> { surf_of(s, t.get_item(k)?.extract()?) };
    Ok(match (kind.to_ascii_lowercase().as_str(), t.len()) {
        ("position", 3) => {
            let (x, y): (f64, f64) = t.get_item(2)?.extract()?;
            Residual::Position {
                surf: at(1)?,
                target: [x, y],
            }
        }
        ("dirsum", 3) => Residual::DirSum {
            s1: at(1)?,
            s2: at(2)?,
        },
        ("dirdiff", 3) => Residual::DirDiff {
            s1: at(1)?,
            s2: at(2)?,
        },
        _ => {
            return Err(value_err(format!(
                "{what} must be (\"position\", surface, (x, y)), (\"dirsum\", surface1, surface2) or (\"dirdiff\", surface1, surface2)"
            )))
        }
    })
}

/// 途中の面を像面にする設定（System.image_at の引数）
pub(crate) fn image_at_of(
    s: &System,
    surface: SurfArg,
    offset: Option<&Bound<'_, PyAny>>,
    afocal: Option<bool>,
) -> PyResult<lensbench_core::system::ImageAt> {
    let offset = match offset {
        None => Default::default(),
        Some(v) => serde_json::from_value(pyjson::from_py(v)?)
            .map_err(|e| value_err(format!("offset: {e}")))?,
    };
    Ok(lensbench_core::system::ImageAt {
        surface: surf_of(s, surface)?.into(),
        offset,
        afocal,
    })
}

/// レンズ・群の dict の一覧（System.units）
pub(crate) fn unit_dicts<'py>(
    gil: Python<'py>,
    s: &lensbench_core::System,
) -> PyResult<Vec<Bound<'py, PyDict>>> {
    (0..s.units.len()).map(|i| unit_dict(gil, s, i)).collect()
}

/// レンズ・群 i の dict
fn unit_dict<'py>(
    gil: Python<'py>,
    s: &lensbench_core::System,
    i: usize,
) -> PyResult<Bound<'py, PyDict>> {
    let u = &s.units[i];
    let d = PyDict::new(gil);
    d.set_item("name", &u.name)?;
    d.set_item(
        "spans",
        u.spans.iter().map(|x| (x[0], x[1])).collect::<Vec<_>>(),
    )?;
    d.set_item("pivot", u.pivot.to_vec())?;
    d.set_item("motion", u.motion.to_vec())?;
    d.set_item("shift", s.unit_shift(i))?;
    d.set_item("auto", u.auto)?;
    Ok(d)
}
