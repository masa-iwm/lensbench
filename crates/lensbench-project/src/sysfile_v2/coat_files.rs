//! 膜の値を決めるファイル（`coating_files`）: 膜ファイル・そのフォルダの膜の名前のファイル・実測表とモデルの、
//! ファイルの名前と中身の SHA-256（[`lensbench_core::coating::coating_files`] の順）。
//!
//! 系の hash はパス（`coating_file`・`coating_tables`）を入れずにこれを入れる。同じ系を別のフォルダに写しても
//! hash は同じで、膜のファイルの中身だけを替えれば hash が変わる。読むときは今のファイルと比べ、違えば注意を返す。

use super::catalogs::file_hash;
use super::CatalogRef;
use lensbench_core::System;

/// 系 s の膜のファイルの名前と hash。見つからないファイルは hash を空にする
pub(crate) fn refs(s: &System) -> Vec<CatalogRef> {
    lensbench_core::coating::coating_files(s)
        .into_iter()
        .map(|p| CatalogRef {
            name: p
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            hash: file_hash(&p).unwrap_or_default(),
        })
        .collect()
}

/// 書いたときの膜のファイル saved と、読んだ系 s の今のファイルの違いへの注意
pub(crate) fn changed(saved: &[CatalogRef], s: &System) -> Vec<String> {
    let now = refs(s);
    let mut out = Vec::new();
    for r in saved.iter().filter(|r| !r.hash.is_empty()) {
        match now.iter().find(|n| n.name == r.name) {
            Some(n) if n.hash == r.hash => {}
            Some(n) if n.hash.is_empty() => out.push(format!(
                "coating file {} was not found; the system file was saved with it",
                r.name
            )),
            Some(_) => out.push(format!(
                "coating file {} differs from when the system file was saved; the values are computed from the current file",
                r.name
            )),
            None => out.push(format!(
                "coating file {} was saved with the system file, but the system does not read it now",
                r.name
            )),
        }
    }
    out
}
