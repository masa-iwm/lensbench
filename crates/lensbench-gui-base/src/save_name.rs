//! 保存の窓で打った名前に、拡張子が無いときに補う

use std::path::{Path, PathBuf};

/// 選んだ保存先 `p` の名前が、選べる拡張子 `exts` のどれでも終わっていなければ、最初の拡張子を付けた場所（`lens.v2` は
/// `lens.v2.json`）。付けなくてよければ None。付けた名前のファイルがもうあれば、OS の窓は上書きを確かめていないので、
/// 呼ぶ側はその名前で窓を出し直す
pub fn completed(p: &Path, exts: &[String]) -> Option<PathBuf> {
    let first = exts.first().filter(|e| !e.is_empty() && !e.contains('*'))?;
    let name = p.file_name()?.to_string_lossy();
    let ends = |e: &String| {
        let end = format!(".{}", e.to_lowercase());
        let low = name.to_lowercase();
        low.len() > end.len() && low.ends_with(&end)
    };
    (!exts.iter().any(ends)).then(|| p.with_file_name(format!("{name}.{first}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_extension_is_added() {
        let of = |p: &str, e: &[&str]| {
            let e: Vec<String> = e.iter().map(|x| x.to_string()).collect();
            completed(Path::new(p), &e)
        };
        assert_eq!(
            of("/a/lens", &["json"]).as_deref(),
            Some(Path::new("/a/lens.json"))
        );
        // 点のある名前（型番・版）の後ろは拡張子でない
        assert_eq!(
            of("/a/f50.8", &["json"]).as_deref(),
            Some(Path::new("/a/f50.8.json"))
        );
        assert_eq!(of("/a/lens.JSON", &["json"]), None);
        assert_eq!(of("/a/lens.stp", &["step", "stp"]), None);
        assert_eq!(
            of("/a/.json", &["json"]).as_deref(),
            Some(Path::new("/a/.json.json"))
        );
        assert_eq!(of("/a/lens", &[]), None);
        assert_eq!(of("/a/lens", &["*"]), None);
    }
}
