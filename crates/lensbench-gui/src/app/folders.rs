//! カタログのフォルダの様子（ガラスのフォルダの AGF の名前・見つからないフォルダ）。計算の側（下書きの Worker）で
//! 調べる: Web 版の画面はメーカーのデータを持たない

use super::*;

/// 調べたフォルダの並びと、その答え
#[derive(Default)]
pub(super) struct Folders {
    /// 頼んだフォルダの並び（ガラス、レンズ）。None は頼み直す
    asked: Option<(Vec<String>, Vec<String>)>,
    /// ガラスのフォルダにある AGF の名前（系の設定のガラスカタログの候補）
    pub agf: Vec<String>,
    /// 見つからないフォルダ
    pub missing: Vec<String>,
}

impl Folders {
    /// 次に調べ直す（カタログを読み直したとき）
    pub(super) fn stale(&mut self) {
        self.asked = None;
    }
}

/// 計算の側にあるフォルダか（画面の置き場にあるか、Web 版で計算の側だけが持つフォルダ）
fn on_worker(d: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    if crate::web_store::worker_has(d) {
        return true;
    }
    lensbench_core::vfs::exists(d)
}

/// フォルダのパスを決まった書き方に（区切りを OS のものにそろえ、末尾の区切りと途中の `.` を除く）。Windows では
/// `C:\a/b` と `C:\a\b` のように同じフォルダの書き方がいくつもあり、一覧の控えは並びの文字で引くので、設定には
/// この形で入れる
fn tidy(d: &str) -> String {
    Path::new(d)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

/// フォルダの並びに d を足す（同じフォルダがあれば足さない）。足したか
pub(crate) fn add_dir(dirs: &mut Vec<String>, d: &str) -> bool {
    let d = tidy(d);
    let new = !dirs.iter().any(|x| tidy(x) == d);
    if new {
        dirs.push(d);
    }
    new
}

/// 読んだ設定のフォルダの並びを決まった書き方にし、重なりを除く（順は前のものを残す）
pub(super) fn tidy_dirs(dirs: &mut Vec<String>) {
    for d in std::mem::take(dirs) {
        add_dir(dirs, &d);
    }
}

impl Settings {
    /// 系・カタログを読むとき計算の側（Worker）へ渡すレンズのカタログ（[`Self::lens_dirs`] のうち、あるものだけ）。
    /// 無いフォルダが 1 つあると系もカタログも読めなくなるので外す（無いフォルダはカタログのフォルダの窓に ⚠ で出る）。
    /// Web 版で計算の側だけが持つフォルダ（`web_store::set_worker_dirs`）は画面に無くても渡す
    pub(crate) fn lens_catalogs(&self) -> Vec<String> {
        self.lens_dirs
            .iter()
            .filter(|d| on_worker(d))
            .cloned()
            .collect()
    }

    /// [`Self::lens_catalogs`] のうち、画面の側で読めるものだけ（画面のスレッドでカタログを読むとき）
    pub(crate) fn lens_catalogs_here(&self) -> Vec<String> {
        self.lens_dirs
            .iter()
            .filter(|d| lensbench_core::vfs::exists(d))
            .cloned()
            .collect()
    }
}

impl Core {
    /// フォルダの並びが変わっていたら、下書きの Worker に調べ直しを頼む（使う画面を描くたびに呼ぶ）
    pub(super) fn ask_folders(&mut self) {
        let now = (self.s.glass_dirs.clone(), self.s.lens_dirs.clone());
        if self.folders.asked.as_ref() == Some(&now) {
            return;
        }
        self.draft(
            Tag::Folders,
            json!({ "glass_dirs": now.0, "lens_dirs": now.1 }),
        );
        self.folders.asked = Some(now);
    }

    /// 答えを受け取る（今の並びの分だけ）
    pub(super) fn take_folders(&mut self, params: &Value, v: &Value) {
        let list = |x: &Value| -> Vec<String> {
            x.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        let asked = (list(&params["glass_dirs"]), list(&params["lens_dirs"]));
        if self.folders.asked.as_ref() != Some(&asked) {
            return;
        }
        self.folders.agf = list(&v["agf"]);
        self.folders.missing = list(&v["missing"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 同じフォルダは、書き方が違っても 2 つ足さない
    #[test]
    fn same_folder_is_added_once() {
        let mut v = Vec::new();
        assert!(add_dir(&mut v, "/s/samples/tests/glass"));
        assert!(!add_dir(&mut v, "/s/samples/tests/glass/"));
        assert!(!add_dir(&mut v, "/s/samples/./tests//glass"));
        assert!(add_dir(&mut v, "/s/samples/tests"));
        assert_eq!(v.len(), 2);
    }

    /// ポータブルの設定に書いて戻しても、フォルダの並びの文字は変わらない（変わると一覧の控えが使えない）。
    /// 見本のフォルダは `/` で足すので、Windows では区切りが混ざった形で来る
    #[test]
    fn folders_keep_their_spelling_across_restarts() {
        let base = std::env::temp_dir().join("lb-folders");
        let sample = base.join("samples").join("tests/glass");
        let mut v = Vec::new();
        add_dir(&mut v, &sample.display().to_string());
        let first = v.clone();
        for _ in 0..3 {
            v = v
                .iter()
                .map(|d| crate::portable::to_stored(d, &base))
                .map(|d| crate::portable::from_stored(&d, &base))
                .collect();
            tidy_dirs(&mut v);
            assert!(!add_dir(&mut v, &sample.display().to_string()));
            assert_eq!(v, first);
        }
    }

    /// 重なって保存された設定は、読むときに 1 つにする
    #[test]
    fn repeated_folders_are_dropped_when_settings_are_read() {
        let mut v: Vec<String> = ["/a", "/b", "/a/", "/b"].map(String::from).to_vec();
        tidy_dirs(&mut v);
        assert_eq!(v.len(), 2);
        assert_eq!(v, [tidy("/a"), tidy("/b")]);
    }
}
