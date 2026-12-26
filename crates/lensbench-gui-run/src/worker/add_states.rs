//! 下書きの Worker の、複数のファイルを 1 つの文書の状態にまとめる要求（[`lensbench_docedit::merge_states`]）

use std::path::{Path, PathBuf};

use lensbench_docedit::doc::Doc;
use lensbench_docedit::merge_states::{add_files, merge_files, sort_by_number, Dirs};
use serde_json::{json, Value};

fn paths(v: &Value) -> Vec<PathBuf> {
    let l = v.as_array().into_iter().flatten();
    l.filter_map(Value::as_str).map(Into::into).collect()
}

/// `doc_peek` {file, also}: 1 つ目 file を基本に、also を状態にまとめた開く文書（`doc`・`design`・`states`）。まとめられなければ
/// 理由 `refused`
pub(super) fn open_merged(p: &Value) -> Value {
    let (glass, lenses) = (paths(&p["glass_dirs"]), paths(&p["lens_catalogs"]));
    let mut files = paths(&json!([p["file"]]));
    files.extend(paths(&p["also"]));
    sort_by_number(&mut files);
    let dirs = Dirs {
        glass: &glass,
        lenses: &lenses,
    };
    match merge_files(&files, dirs) {
        Ok((d, design, states)) => {
            let mut v = json!({ "blocks": true, "doc": d.file(), "states": states });
            if !design.is_null() {
                v["design"] = design;
            }
            v
        }
        Err(e) => json!({ "refused": e }),
    }
}

/// `add_states` {doc, at, files}: 文書 doc（保存の形）に files を状態として足す操作 `ops` と、足した状態の名前 `states`
pub(super) fn add_states(p: &Value) -> Result<Value, String> {
    let (glass, lenses) = (paths(&p["glass_dirs"]), paths(&p["lens_catalogs"]));
    let d = Doc::of_file(&p["doc"])?;
    let dirs = Dirs {
        glass: &glass,
        lenses: &lenses,
    };
    let at = Path::new(p["at"].as_str().unwrap_or_default());
    let mut files = paths(&p["files"]);
    sort_by_number(&mut files);
    let (ops, states) = add_files(&d, at, &files, dirs)?;
    Ok(json!({ "ops": ops, "states": states }))
}
