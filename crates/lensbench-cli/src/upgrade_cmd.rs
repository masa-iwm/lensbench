//! `lensbench project upgrade`: 古い版のプロジェクト・ユーザーカタログ・システムファイルを今の版に書き直す

use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::error::AppError;

#[derive(Args)]
pub(crate) struct ProjectArgs {
    #[command(subcommand)]
    pub cmd: ProjectCmd,
}

#[derive(Subcommand)]
pub(crate) enum ProjectCmd {
    /// Rewrite project files, user catalogs and system files of an older format version in the current one (once; files already current are left as they are)
    Upgrade {
        /// Files to rewrite in place
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
}

pub(crate) fn run(a: ProjectArgs) -> Result<(), AppError> {
    let ProjectCmd::Upgrade { files } = a.cmd;
    for f in &files {
        let txt = lensbench_core::vfs::read_to_string(f).map_err(AppError::io_at(f))?;
        let mut v: serde_json::Value =
            serde_json::from_str(&txt).map_err(|e| format!("{}: {e}", f.display()))?;
        let (done, notes) = lensbench_project::upgrade::upgrade_at(&mut v, f.parent())
            .map_err(|e| format!("{}: {e}", f.display()))?;
        for n in notes {
            eprintln!("{}: {n}", f.display());
        }
        if done {
            let mut out = write_like(&v, &txt);
            out.push('\n');
            lensbench_core::vfs::write(f, out).map_err(AppError::io_at(f))?;
            println!("{}: upgraded", f.display());
        } else {
            println!("{}: already current", f.display());
        }
    }
    Ok(())
}

/// 元のファイルと同じ字下げ（2 行目の頭の空白。1 行なら詰めた形）で書く
fn write_like(v: &serde_json::Value, orig: &str) -> String {
    use serde::Serialize;
    let Some(second) = orig.lines().nth(1) else {
        return v.to_string();
    };
    let n = second.len() - second.trim_start().len();
    let indent = " ".repeat(n.max(1));
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    v.serialize(&mut ser).expect("JSON of plain data");
    String::from_utf8(buf).expect("JSON is UTF-8")
}
