//! 特許などの処方の表の文字を、状態つきのプロジェクトにするコマンド（from-table、[`lensbench_docedit::lens_table`]）

use super::*;
use lensbench_docedit::lens_table::{build, read, ConicMeaning, Options};

/// Make a project from the text of a lens prescription table (a patent, or an Optical Bench text file)
///
/// The text holds the surfaces (number, radius, thickness, nd, vd, diameter), the aspheric coefficients, and the values of each position: variable spaces (d5, d12, …), object distance (d0), focal length, F-number, image height. Copy the tables from a PDF or a spreadsheet one after another. Each position becomes a state. The glasses are model glasses. The paraxial values of the new system are compared with the values written in the table
#[derive(clap::Args)]
pub(crate) struct FromTableArgs {
    /// Text file of the tables (- reads the standard input)
    pub(crate) file: PathBuf,
    /// Project file to write (.json)
    #[arg(long, short)]
    pub(crate) out: PathBuf,
    /// Leave out the diameters of the table (by default they are the apertures of the surfaces)
    #[arg(long)]
    no_apertures: bool,
    /// Meaning of the conic column: k (0 is a sphere), one-plus-k (1 is a sphere), or auto (k, unless every value is 1)
    #[arg(long, default_value = "auto", value_parser = ["auto", "k", "one-plus-k"])]
    conic: String,
    /// Output JSON
    #[arg(long)]
    pub(crate) json: bool,
}

/// 文字を読んで文書を作り、--out に書く
pub(crate) fn from_table(a: &FromTableArgs) -> Result<Value, AppError> {
    let bytes = if a.file.as_os_str() == "-" {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut b)
            .map_err(AppError::io_at(&a.file))?;
        b
    } else {
        std::fs::read(&a.file).map_err(AppError::io_at(&a.file))?
    };
    let table = read(&lensbench_core::glass::decode_text(&bytes))?;
    let name = a.file.file_stem().unwrap_or_default().to_string_lossy();
    let conic = match a.conic.as_str() {
        "k" => ConicMeaning::K,
        "one-plus-k" => ConicMeaning::OnePlusK,
        _ => ConicMeaning::Auto,
    };
    let o = Options {
        apertures: !a.no_apertures,
        conic,
    };
    let b = build(&table, &name, o)?;
    let v = serde_json::to_value(&b.project).map_err(|e| e.to_string())?;
    let txt = lensbench_project::schema::pretty_with_schema(&v, "project");
    std::fs::write(&a.out, txt).map_err(AppError::io_at(&a.out))?;
    for n in &b.notes {
        eprintln!("{}", lensbench_core::i18n::warning(n));
    }
    for (line, text) in &table.unread {
        let n = format!("line {line} was not read: {text}");
        eprintln!("{}", lensbench_core::i18n::warning(&n));
    }
    let unread: Vec<Value> = (table.unread.iter())
        .map(|(line, text)| json!({ "line": line, "text": text }))
        .collect();
    Ok(json!({
        "written": a.out.display().to_string(),
        "surfaces": table.rows.len(),
        "states": b.states,
        "checks": b.checks,
        "notes": b.notes,
        "unread": unread,
    }))
}
