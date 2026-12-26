//! ブラウザ（Web 版）でのファイルの置き場。ブラウザにはパスの窓もファイルシステムも無いので、選んだ・落としたファイルは
//! [`lensbench_core::vfs`] の置き場に写してからパスで扱い、渡すファイルは [`Places::downloads`] に書く（入口がダウンロードにする）

use std::path::{Path, PathBuf};

use lensbench_core::vfs;

/// 読み込んだファイルを置く場所
const UPLOADS: &str = "uploads";
/// ダウンロードにするファイルを書く場所
const DOWNLOADS: &str = "downloads";
/// 利用者の物を置く場所
const USER: &str = "user";
/// ページを閉じても残す場所
const KEPT: [&str; 2] = [UPLOADS, USER];

/// 置き場の場所。根は Web 版では `/`（試験は一時フォルダ）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    root: PathBuf,
}

impl Default for Places {
    fn default() -> Places {
        Places::new("/")
    }
}

impl Places {
    pub fn new(root: impl Into<PathBuf>) -> Places {
        Places { root: root.into() }
    }

    /// ここに書いたファイルは、ブラウザのダウンロードになって消える
    pub fn downloads(&self) -> PathBuf {
        self.root.join(DOWNLOADS)
    }

    /// `name`（パスならその名前の部分）をダウンロードにするときに書く所
    pub fn download(&self, name: &str) -> PathBuf {
        let d = self.downloads();
        let _ = vfs::create_dir_all(&d);
        d.join(name_only(name))
    }

    /// ユーザーカタログを置くフォルダ
    pub fn user_catalogs(&self) -> PathBuf {
        self.root.join(USER).join("catalogs")
    }

    /// ページを閉じても残すファイルか（読み込んだファイルと、利用者の物）
    pub fn keeps(&self, p: &Path) -> bool {
        KEPT.iter().any(|d| p.starts_with(self.root.join(d)))
    }

    /// 残しているファイルの数と、大きさの合計 [バイト]
    pub fn usage(&self) -> (usize, u64) {
        let sizes = self.kept().into_iter().filter_map(|p| vfs::stamp(p).ok());
        sizes.fold((0, 0), |(n, s), (_, b)| (n + 1, s + b))
    }

    /// 残しているファイルを全部消す
    pub fn clear(&self) {
        for p in self.kept() {
            let _ = vfs::remove_file(&p);
        }
    }

    /// 残しているファイル
    fn kept(&self) -> Vec<PathBuf> {
        let mut dirs = KEPT.map(|d| self.root.join(d)).to_vec();
        let mut files = Vec::new();
        while let Some(d) = dirs.pop() {
            for p in vfs::read_dir(d).into_iter().flatten() {
                match vfs::is_dir(&p) {
                    true => dirs.push(p),
                    false => files.push(p),
                }
            }
        }
        files
    }

    /// 読み込むたびに別のフォルダにする（同じ名前のファイルを読み直しても前のものと混ざらない。
    /// ブラウザに残した前のフォルダとも重ねない）
    pub fn fresh(&self) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(1);
        loop {
            let n = N.fetch_add(1, Ordering::Relaxed).to_string();
            let d = self.root.join(UPLOADS).join(n);
            if !vfs::exists(&d) {
                let _ = vfs::create_dir_all(&d);
                return d;
            }
        }
    }

    /// 開いている文書 `now` を `name` で保存するときに、ブラウザに残す写しの場所（読み込んだファイルなら同じフォルダ。
    /// 参照する隣のファイルが、そのまま見つかる）
    pub fn saved_as(&self, now: Option<&Path>, name: &str) -> PathBuf {
        let up = self.root.join(UPLOADS);
        let dir = now.filter(|p| p.starts_with(&up)).and_then(Path::parent);
        let dir = dir.map_or_else(|| self.fresh(), Path::to_owned);
        dir.join(name_only(name))
    }
}

/// 名前のファイル名の部分（パスの区切りを取る）
pub fn name_only(n: &str) -> String {
    n.rsplit(['/', '\\']).next().unwrap_or(n).to_string()
}

/// 選んだファイル `got` のうち、開く物。`exts` の形式の物があればそれだけ。`several` でなければ、形式の並びで先に来る
/// 拡張子の 1 つ（無ければ最初のファイル。一緒に選んだほかのファイルは、置いた所で参照される）
pub fn wanted(got: Vec<PathBuf>, exts: &[String], several: bool) -> Vec<PathBuf> {
    let rank = |p: &PathBuf| {
        let low = p.to_string_lossy().to_ascii_lowercase();
        let of = |e: &String| low.ends_with(&format!(".{}", e.to_ascii_lowercase()));
        exts.iter().position(of).unwrap_or(exts.len())
    };
    if several {
        let known = |p: &PathBuf| rank(p) < exts.len();
        return match got.iter().any(known) {
            true => got.into_iter().filter(known).collect(),
            false => got,
        };
    }
    got.into_iter().min_by_key(rank).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(l: &[&str]) -> Vec<PathBuf> {
        l.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_system_is_opened_before_the_files_it_refers_to() {
        let exts = ["zmx".to_owned(), "json".to_owned()];
        let got = paths(&["/u/a.agf", "/u/p.json", "/u/B.ZMX"]);
        assert_eq!(wanted(got.clone(), &exts, false), paths(&["/u/B.ZMX"]));
        assert_eq!(wanted(got, &exts, true), paths(&["/u/p.json", "/u/B.ZMX"]));
        // 知らない形式だけなら、そのまま渡して、開く所に断らせる
        let other = paths(&["/u/a.txt", "/u/b.txt"]);
        assert_eq!(wanted(other.clone(), &exts, true), other);
        assert_eq!(wanted(other, &exts, false), paths(&["/u/a.txt"]));
    }

    #[test]
    fn a_loaded_file_is_saved_beside_what_it_refers_to() {
        let root = std::env::temp_dir().join(format!("lb-places-{}", std::process::id()));
        let p = Places::new(&root);
        let up = p.fresh().join("a.zmx");
        assert_eq!(
            p.saved_as(Some(&up), "x\\a.json"),
            up.with_file_name("a.json")
        );
        // 見本と新しい文書は、新しいフォルダに
        let sample = root.join("samples/t/a.json");
        for now in [None, Some(&*sample)] {
            let to = p.saved_as(now, "a.json");
            assert!(p.keeps(&to) && to.parent() != up.parent(), "{to:?}");
            vfs::write(&to, "{}").unwrap();
        }
        let sent = p.download("a.json");
        vfs::write(&sent, "{}").unwrap();
        assert!(!p.keeps(&sent));
        assert!(p.keeps(&p.user_catalogs().join("c.json")));
        assert_eq!(p.usage(), (2, 4));
        p.clear();
        assert_eq!(p.usage(), (0, 0));
        assert!(vfs::exists(&sent));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
