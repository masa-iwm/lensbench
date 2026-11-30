//! システムのレポートを書くコマンド（report、[`lensbench_engine::report`]）

use super::*;

// `report` の引数と説明（main.rs を大きくしないようここに置く）
/// Write a system report (HTML): prescription, lenses, catalog parts, cardinal points, layout and the main analyses
///
/// One self-contained HTML file (figures are SVG inside it) that prints to PDF from a browser (A4 portrait). The analyses are the spot diagram, the polychromatic MTF and the field curvature and distortion with their default settings
#[derive(clap::Args)]
pub(crate) struct ReportArgs {
    #[command(flatten)]
    pub(crate) c: Common,
    /// HTML file to write
    #[arg(long, short, required = true)]
    out: PathBuf,
    /// Title (if omitted, the system name, otherwise the file name)
    #[arg(long)]
    title: Option<String>,
    /// Date written on the report (if omitted, today in UTC)
    #[arg(long)]
    date: Option<String>,
    /// Leave out the analysis figures (spot, MTF, field curvature and distortion)
    #[arg(long)]
    no_analyses: bool,
}

/// システムを読み、レポートを --out に書く。プロジェクトならカタログの玉の表も
pub(crate) fn report(a: ReportArgs) -> Result<Value, AppError> {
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
    let o = lensbench_engine::report::Options {
        title: a.title.unwrap_or_default(),
        source: c.file.display().to_string(),
        date: a.date.unwrap_or_else(lensbench_engine::report::today),
        no_analyses: a.no_analyses,
    };
    let rep = lensbench_engine::report::html(&r.sys, &parts, &o)?;
    lensbench_core::vfs::write(&a.out, rep.html.as_bytes())
        .map_err(|e| format!("{}: {e}", a.out.display()))?;
    if !c.json {
        for n in &rep.notes {
            eprintln!("{}", lensbench_core::i18n::warning(n));
        }
    }
    Ok(json!({
        "written": a.out.display().to_string(),
        "catalog_parts": parts.len(),
        "notes": rep.notes,
    }))
}
