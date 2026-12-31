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

pub(crate) use lensbench_gui_model::catalog::{add_dir, tidy_dirs};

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
        let q = json!({ "glass_dirs": now.0, "lens_dirs": now.1 });
        self.draft(Tag::Folders(now.0.clone(), now.1.clone()), q);
        self.folders.asked = Some(now);
    }

    /// 並び（glass・lenses）の答えを受け取る（今の並びの分だけ）
    pub(super) fn take_folders(&mut self, glass: &[String], lenses: &[String], v: &Value) {
        let now = self.folders.asked.as_ref();
        if !now.is_some_and(|(g, l)| g == glass && l == lenses) {
            return;
        }
        let list = |x: &Value| -> Vec<String> {
            x.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        self.folders.agf = list(&v["agf"]);
        self.folders.missing = list(&v["missing"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
