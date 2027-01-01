//! システムのレポートを書くコマンド（report、[`lensbench_engine::report`]）

use super::*;

// `report` の引数と説明（main.rs を大きくしないようここに置く）
/// Write a system report (HTML or Excel): prescription, lenses, catalog parts, cardinal points, layout and the main analyses
///
/// An .html file is one self-contained page (figures are SVG inside it, and the values of every state or configuration stand side by side when there are two or more) that prints to PDF from a browser (A4 portrait). An .xlsx file is an Excel workbook with one sheet per section, the values at full precision: the summary (system data, fields, wavelengths and the layout picture), the values of every state or configuration side by side when there are two or more, surfaces, lenses, parts list, cardinal points and one sheet per analysis (its figure as Excel charts over the table of their values; color maps as pictures). The analyses are the spot diagram, the polychromatic MTF and the field curvature and distortion with their default settings, or those given with --analyses
#[derive(clap::Args)]
pub(crate) struct ReportArgs {
    #[command(flatten)]
    pub(crate) c: Common,
    /// File to write (.html or .xlsx)
    #[arg(long, short, required = true)]
    pub(crate) out: PathBuf,
    /// Title (if omitted, the system name, otherwise the file name)
    #[arg(long)]
    title: Option<String>,
    /// Date written on the report (if omitted, today in the local time zone)
    #[arg(long)]
    date: Option<String>,
    /// Leave out the analysis figures
    #[arg(long, conflicts_with = "analyses")]
    no_analyses: bool,
    /// Analysis figures to put in, in this order (analysis names with a figure, e.g. spot,mtf,wavefront,psf; default spot,mtf,field-curvature)
    #[arg(long, value_delimiter = ',')]
    analyses: Vec<String>,
    /// Order of the sections (sheets in .xlsx): a JSON file of items (summary, states, layout, surfaces, lenses, parts, cardinal, and analysis with its name, params and title). If omitted, design.report of the project, otherwise the default order with --analyses
    #[arg(long, conflicts_with = "analyses")]
    layout: Option<PathBuf>,
    /// Add a section drawing with notes: labels (part labels with leader lines), dims (air spaces and total track), comma-separated, or all (the same as layout --notes)
    #[arg(long)]
    layout_notes: Option<lensbench_engine::layout::NoteSel>,
}

/// システムを読み、レポートを --out に書く。プロジェクトならカタログの玉の表も
pub(crate) fn report(a: ReportArgs) -> Result<Value, AppError> {
    let c = &a.c;
    let r = lensbench_engine::load::read_file_notes(&c.spec())?;
    for w in &r.notes {
        eprintln!("{}", lensbench_core::i18n::warning(w));
    }
    let spec = c.spec();
    let src = lensbench_engine::source::FileSource::new(&spec, None);
    let placed = lensbench_engine::defs::bom::placements(&src)?;
    let layout = match &a.layout {
        Some(p) => {
            let t = std::fs::read_to_string(p).map_err(AppError::io_at(p))?;
            let v: Value = serde_json::from_str(&t)
                .map_err(|e| format!("{} JSON can't be read: {e}", p.display()))?;
            let l = lensbench_engine::report::ReportLayout::from_value(&v)
                .map_err(|e| format!("{}: {e}", p.display()))?;
            Some(l)
        }
        None if a.analyses.is_empty() => lensbench_engine::report::project_layout(r.src.project())?,
        None => None,
    };
    let o = lensbench_engine::report::Options {
        title: a.title.unwrap_or_default(),
        source: c.file.display().to_string(),
        date: a.date.unwrap_or_else(lensbench_engine::report::today),
        no_analyses: a.no_analyses,
        analyses: a.analyses,
        layout,
        layout_notes: a.layout_notes.unwrap_or_default(),
        state: lensbench_engine::report::state_label(&r.sys, &spec, &spec.at),
    };
    let states = lensbench_engine::report::states_of(&spec);
    let cx = lensbench_analysis::Cx {
        system: &r.sys,
        source: Some(&src),
    };
    let (bytes, notes) = if lensbench_engine::report::is_xlsx(&a.out) {
        let b = lensbench_engine::report::xlsx(&cx, &placed, &o, &states)?;
        (b.bytes, b.notes)
    } else {
        let rep = lensbench_engine::report::html(&cx, &placed, &o, &states)?;
        (rep.html.into_bytes(), rep.notes)
    };
    lensbench_core::vfs::write(&a.out, &bytes).map_err(AppError::io_at(&a.out))?;
    if !c.json {
        for n in &notes {
            eprintln!("{}", lensbench_core::i18n::warning(n));
        }
    }
    Ok(json!({
        "written": a.out.display().to_string(),
        "parts": placed.len(),
        "notes": notes,
    }))
}

// `drawing` の引数と説明
/// Write ISO 10110 drawings of the elements (custom elements by default): section with dimensions, the surface and material table, equation, coefficients and sag table of the surfaces that aren't spherical, title block
///
/// One sheet (A4 landscape) per glass element (the pieces of a cemented lens get a, b, …), and more sheets when the shape of a surface doesn't fit. An .html file holds every sheet (prints to PDF); an .svg file holds one sheet, or one file per sheet named <name>-<element>.svg (<name>-<element>-sheet2.svg, …). Tolerance fields are filled from a tolerance setting (--tolerance, the JSON of tolerance) and left blank otherwise
#[derive(clap::Args)]
pub(crate) struct DrawingArgs {
    #[command(flatten)]
    pub(crate) c: Common,
    /// File to write (.html for every sheet, .svg)
    #[arg(long, short, required = true)]
    pub(crate) out: PathBuf,
    /// Tolerance setting (the JSON file of tolerance) for the tolerance fields
    #[arg(long)]
    tolerance: Option<PathBuf>,
    /// Draw catalog elements too
    #[arg(long)]
    catalog: bool,
    /// Elements to draw (names such as lens1 or a block id; more than one allowed; all if omitted)
    #[arg(long)]
    element: Vec<String>,
    /// Title in the title block (if omitted, the system name)
    #[arg(long)]
    title: Option<String>,
    /// Date in the title block (if omitted, today in the local time zone)
    #[arg(long)]
    date: Option<String>,
}

/// システムを読み、要素の図面を --out に書く
pub(crate) fn drawing(a: DrawingArgs) -> Result<Value, AppError> {
    use lensbench_engine::report::drawing as dr;
    let c = &a.c;
    let r = lensbench_engine::load::read_file_notes(&c.spec())?;
    for w in &r.notes {
        eprintln!("{}", lensbench_core::i18n::warning(w));
    }
    let parts = r
        .src
        .project()
        .map(|p| lensbench_engine::report::catalog_parts(p, &r.blocks))
        .unwrap_or_default();
    let tolerance = match &a.tolerance {
        Some(p) => {
            let t = std::fs::read_to_string(p).map_err(AppError::io_at(p))?;
            Some(
                serde_json::from_str::<Value>(&t)
                    .map_err(|e| format!("{} JSON can't be read: {e}", p.display()))?,
            )
        }
        None => None,
    };
    let (vendors, reversed) = lensbench_engine::load::tolerance_vendors_in(&r.src);
    let o = dr::DrawingOptions {
        title: a.title.unwrap_or_default(),
        date: a.date.unwrap_or_else(lensbench_engine::report::today),
        tolerance,
        vendors,
        reversed,
        catalog: a.catalog,
        only: a.element,
    };
    let (v, notes) = dr::drawings(&r.sys, &parts, &o)?;
    if v.is_empty() {
        let none = "no elements to draw (catalog elements are drawn with --catalog)";
        return Err(dr::nothing_drawn(&notes, none).into());
    }
    let title = if o.title.is_empty() {
        r.sys.name.clone()
    } else {
        o.title.clone()
    };
    let written = dr::write_drawings(&a.out, &title, &v)?;
    if !c.json {
        for n in &notes {
            eprintln!("{}", lensbench_core::i18n::warning(n));
        }
    }
    Ok(json!({
        "written": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "elements": v.iter().map(|d| json!({ "name": d.name, "surfaces": [d.first, d.last], "part": d.part })).collect::<Vec<_>>(),
        "notes": notes,
    }))
}
