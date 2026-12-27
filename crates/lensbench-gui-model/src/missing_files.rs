//! 参照しているファイルが無いプロジェクトを、場所を選び直して開く

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::{absolutize, map_paths};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// 参照しているファイルが見つからないプロジェクト
#[derive(Debug, Clone, PartialEq)]
pub struct MissingFiles {
    /// 開こうとしたファイル
    pub file: PathBuf,
    /// その中身（パスは絶対。選び直した場所に書き換えていく）
    pub content: Value,
    /// 選び直す前の中身
    pub was: Value,
}

/// 絶対パス p のファイルが無いか（検索フォルダ・変数で書いた名前と相対パスは、ここでは分からない）
fn gone(p: &str) -> bool {
    Path::new(p).is_absolute() && !lensbench_core::vfs::exists(p)
}

impl MissingFiles {
    /// ファイル file の中身 content（プロジェクトの JSON）に、見つからないファイルがあれば。無ければ None
    pub fn of(file: &Path, mut content: Value) -> Option<MissingFiles> {
        content.get("blocks")?;
        let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        absolutize(&mut content, file.parent()?);
        let m = MissingFiles {
            file,
            was: content.clone(),
            content,
        };
        (!m.names().is_empty()).then_some(m)
    }

    /// ファイル file を読んで調べる（読めない・プロジェクトでないなら None）
    pub fn read(file: &Path) -> Option<MissingFiles> {
        let t = lensbench_core::vfs::read(file).ok()?;
        MissingFiles::of(file, serde_json::from_slice(&t).ok()?)
    }

    /// 見つからないファイル（書いてある順、同じ物は 1 つ）
    pub fn names(&self) -> Vec<String> {
        let out = std::cell::RefCell::new(Vec::new());
        let see = |p: &str| {
            let mut l = out.borrow_mut();
            if gone(p) && !l.iter().any(|x| x == p) {
                l.push(p.to_string());
            }
            p.to_string()
        };
        map_paths(&mut self.content.clone(), &see, &|_| true);
        out.into_inner()
    }

    /// 見つからない from を to にする。ほかの見つからないファイルも、同じ名前が to のフォルダにあればそれにする
    /// （まとめて移したときに 1 つずつ聞かない）
    pub fn relink(&mut self, from: &str, to: &Path) {
        let near = |p: &str| {
            let q = to.parent()?.join(Path::new(p).file_name()?);
            lensbench_core::vfs::exists(&q).then(|| q.display().to_string())
        };
        let new = |p: &str| match p {
            _ if p == from => to.display().to_string(),
            _ if gone(p) => near(p).unwrap_or_else(|| p.to_string()),
            _ => p.to_string(),
        };
        map_paths(&mut self.content, &new, &|_| true);
    }

    /// 窓の文
    pub fn text(&self) -> String {
        let name = |p: &Path| {
            p.file_name()
                .map_or_else(String::new, |x| x.to_string_lossy().into_owned())
        };
        let gone: Vec<String> = self.names().iter().map(|p| name(Path::new(p))).collect();
        let (file, gone) = (name(&self.file), gone.join(tr(", ")));
        trf("{} uses files that can't be found: {}", &[&file, &gone])
    }

    /// 窓の説明
    pub fn hint() -> &'static str {
        tr("Choose where the file is now. Files that moved together are found in the same folder. The project itself changes only when you save it.")
    }

    /// 窓の題
    pub fn title() -> &'static str {
        tr("File not found")
    }

    /// ファイル p の場所を選ぶボタンの名前
    pub fn button(p: &str) -> String {
        let name = Path::new(p).file_name().unwrap_or_default();
        trf("Choose the location of {}…", &[&name.to_string_lossy()])
    }

    /// 場所を選ばずに開くボタンの名前と説明
    pub fn as_is() -> [&'static str; 2] {
        [
            tr("Open as is"),
            tr("Opens the project without these files. It can't be computed until they are replaced or removed."),
        ]
    }

    /// p の場所を選ぶ窓に出すファイルの拡張子
    pub fn ext(p: &str) -> String {
        let e = Path::new(p).extension().unwrap_or_default();
        e.to_string_lossy().into_owned()
    }
}
