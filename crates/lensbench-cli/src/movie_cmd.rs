//! `layout --motion`（動きに沿ったレイアウトの動画）

use std::path::PathBuf;

use lensbench_engine::layout::{self, RaySel, View};
use lensbench_export::{d2, scene};
use serde_json::{json, Value};

use crate::{AppError, Common};

/// `layout --motion`: 動きに沿って位置を変えた断面図の動画を out に書く
pub(crate) fn movie(
    c: &Common,
    m: &layout::Movie,
    rays: &RaySel,
    plane: d2::Plane,
    out: &[PathBuf],
    o: &d2::Options2D,
) -> Result<Value, AppError> {
    let mut spec = c.spec();
    let project = lensbench_project::open::Source::read(&spec.file)?;
    let at = m.positions(project.project(), &spec.at)?;
    let mut said: Vec<String> = Vec::new();
    let mut systems = Vec::with_capacity(at.len());
    for (at, text) in at {
        spec.at = at;
        let r = lensbench_engine::load::read_file_notes(&spec)?;
        let sensor = layout::sensor(r.detector.as_ref(), &spec.lens_catalog, &mut said);
        said.extend(r.notes);
        systems.push((r.sys, sensor, text));
    }
    let mut seen = std::collections::HashSet::new();
    for w in said.iter().filter(|w| seen.insert(*w)) {
        eprintln!("{}", lensbench_core::i18n::warning(w));
    }
    // 描き始める所をコマの間でそろえる
    let far = systems.iter().any(|x| scene::auto_first(&x.0) != 0);
    let view = match plane {
        d2::Plane::XZ => View::XZ,
        d2::Plane::YZ => View::YZ,
    };
    let frames = (systems.into_iter())
        .map(|(s, sensor, text)| {
            let mut so = rays.options(&s, view)?;
            so.far = far;
            so.sensor = sensor;
            Ok((scene::build(&s, &so)?, text))
        })
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let mut written = Vec::new();
    for p in out {
        let files = lensbench_export::movie::write(p, &frames, o, m.fps)?;
        written.extend(files.iter().map(|p| p.display().to_string()));
    }
    Ok(json!({ "written": written, "frames": frames.len() }))
}
