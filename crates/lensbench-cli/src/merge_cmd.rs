//! 位置ごとに分かれた複数のファイルを 1 つのプロジェクトの状態にまとめるコマンド（merge-states、
//! [`lensbench_docedit::merge_states`]）

use super::*;
use lensbench_docedit::board::Board;
use lensbench_docedit::doc::Doc;
use lensbench_docedit::merge_states::{merge, Dirs, Part};

/// Merge files that hold one system each into the states of one project
///
/// For the same lens at several positions saved as separate files (zoom positions, focus positions). The first file is the base, and only the values that differ go into the states: spaces, surface values, glasses, the aperture, fields and wavelengths. States are named after the part of the file names that differs. Each state is checked to give the same system as its file. Files with a different number of elements or surfaces, or other differences a state can't hold, are refused with the reason
#[derive(clap::Args)]
pub(crate) struct MergeStatesArgs {
    /// Files to merge (.zmx or .json, two or more; the first is the base). A file with configurations or states gives one state for each
    #[arg(required = true, num_args = 2..)]
    files: Vec<PathBuf>,
    /// Folders to search for glass catalogs (more than one allowed; LENSBENCH_GLASSCAT is also used)
    #[arg(long = "glass-dir")]
    glass_dir: Vec<PathBuf>,
    /// Lens catalogs for the catalog lenses ("vendor", "part") of a project file (.zmx files, or folders of .zmx; the folder name is the maker and the file name is the part number; more than one allowed)
    #[arg(long = "lens-catalog")]
    lens_catalog: Vec<PathBuf>,
    /// Project file to write (.json)
    #[arg(long, short)]
    out: PathBuf,
    /// Output JSON
    #[arg(long)]
    pub(crate) json: bool,
}

/// ファイルを読んでまとめ、--out に書く
pub(crate) fn merge_states(a: &MergeStatesArgs) -> Result<Value, AppError> {
    // まとめた文書は絶対パスで持つ
    let files: Vec<PathBuf> = a
        .files
        .iter()
        .map(|f| lensbench_docedit::doc_from::absolute(f))
        .collect();
    let docs = files
        .iter()
        .map(|f| Doc::open_file(f, &a.glass_dir, &a.lens_catalog))
        .collect::<Result<Vec<_>, _>>()?;
    let parts: Vec<Part> = files
        .iter()
        .zip(&docs)
        .map(|(file, (d, _))| Part {
            file,
            project: &d.project,
        })
        .collect();
    let dirs = Dirs {
        glass: &a.glass_dir,
        lenses: &a.lens_catalog,
    };
    let m = merge(&parts[0], &parts[1..], dirs)?;
    let (first, design) = &docs[0];
    let mut d = first.clone();
    d.project = std::sync::Arc::new(m.project);
    let out = lensbench_docedit::doc_from::absolute(&a.out);
    let v = lensbench_docedit::doc_save::content(&d, design, Board::default(), out.parent());
    let txt = lensbench_project::schema::pretty_with_schema(&v, "project");
    std::fs::write(&a.out, txt).map_err(AppError::io_at(&a.out))?;
    Ok(json!({ "written": a.out.display().to_string(), "states": m.states }))
}
