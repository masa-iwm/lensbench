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
