//! ファイルを選ぶ・確かめる窓。ネイティブは rfd（Linux は zenity を呼ぶ [`zenity`]）の窓を別のスレッドで出し、
//! 選んだパスを後のフレームで返す（画面を描いている途中で OS の窓のメッセージループを回さない）。
//! 呼ぶ側はネイティブもブラウザも同じ: 毎フレーム同じ `id` で [`open`]・[`open_folder`]・[`save`] を呼び、
//! 選び始めるフレームだけ `start` を true にする。
//!
//! ブラウザ（wasm）には同期の窓もファイルシステムも無いので:
//! - **開く**（[`open`]・[`open_folder`]）: ブラウザのファイル選択で選んだファイルを
//!   [`lensbench_core::vfs`] の置き場（`/uploads/...`）に入れ、そのパスを次のフレーム以降に返す。
//!   呼ぶ側は毎フレーム同じ `id` で呼ぶ（選び始めるフレームだけ `start` を true に）。
//!   複数選べるので、プロジェクトと参照する .zmx・カタログを一緒に読み込める（同じフォルダに入る）
//! - **保存**（[`FileDialog::save_file`]）: `/downloads/名前` を返し、そこに書かれたファイルを
//!   [`flush_downloads`]（毎フレーム）がブラウザのダウンロードにして置き場から消す
//! - 窓に落としたファイル（[`dropped`]）も `/uploads/` に入れる

use std::path::PathBuf;

/// ファイルを選ぶ窓の設定（ネイティブは rfd の FileDialog に渡す）
#[derive(Default, Clone, Debug, PartialEq)]
pub(crate) struct FileDialog {
    filters: Vec<(String, Vec<String>)>,
    file_name: Option<String>,
    /// 始めのフォルダ（開いているファイルのフォルダなど。無ければ OS が決める）
    directory: Option<PathBuf>,
    /// 開くファイルをいくつでも選べる（答えは [`picked`]）
    several: bool,
}

impl FileDialog {
    pub(crate) fn new() -> Self {
        Self::default()
    }
    pub(crate) fn add_filter(mut self, name: impl Into<String>, ext: &[impl ToString]) -> Self {
        self.filters
            .push((name.into(), ext.iter().map(|e| e.to_string()).collect()));
        self
    }
    pub(crate) fn several(mut self, on: bool) -> Self {
        self.several = on;
        self
    }
    pub(crate) fn set_file_name(mut self, n: impl Into<String>) -> Self {
        self.file_name = Some(n.into());
        self
    }
    /// 始めのフォルダ（もう決めてあれば変えない）
    pub(crate) fn or_directory(mut self, dir: Option<PathBuf>) -> Self {
        if self.directory.is_none() {
            self.directory = dir.filter(|d| d.is_dir());
        }
        self
    }

    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "linux")))]
    fn rfd(&self) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new();
        for (n, e) in &self.filters {
            d = d.add_filter(n, e);
        }
        if let Some(f) = &self.file_name {
            d = d.set_file_name(f);
        }
        if let Some(dir) = &self.directory {
            d = d.set_directory(dir);
        }
        // 持ち主を本体の窓にする（本体をクリックしても窓が後ろに回らない）
        #[cfg(windows)]
        if let Some(o) = native::owner() {
            d = d.set_parent(&o);
        }
        d
    }

    /// 保存先を選ばせる（ask が窓を 1 回出す）。名前に拡張子が無ければ補い、補った名前のファイルがもうあれば、上書きを
    /// 確かめられるようにその名前で出し直す
    #[cfg(not(target_arch = "wasm32"))]
    fn save_with(&self, ask: impl Fn(&FileDialog) -> Option<PathBuf>) -> Option<PathBuf> {
        let exts: Vec<String> = self.filters.iter().flat_map(|f| f.1.clone()).collect();
        let mut d = self.clone();
        loop {
            let p = ask(&d)?;
            let Some(full) = lensbench_gui_base::save_name::completed(&p, &exts) else {
                return Some(p);
            };
            if !full.exists() {
                return Some(full);
            }
            d.file_name = full.file_name().map(|n| n.to_string_lossy().into_owned());
            d.directory = full.parent().map(PathBuf::from);
        }
    }

    /// 開くファイルを選ぶ（1 つか、いくつでも）
    #[cfg(not(target_arch = "wasm32"))]
    fn pick(&self) -> Vec<PathBuf> {
        if self.several {
            self.rfd().pick_files().unwrap_or_default()
        } else {
            self.rfd().pick_file().into_iter().collect()
        }
    }

    #[cfg(target_os = "linux")]
    fn rfd(&self) -> zenity::FileDialog<'_> {
        zenity::FileDialog(self)
    }

    /// 保存先（wasm）: `/downloads/名前`。書かれたら [`flush_downloads`] がダウンロードにする
    #[cfg(target_arch = "wasm32")]
    fn save_file(self) -> Option<PathBuf> {
        let name = self.file_name.clone().unwrap_or_else(|| {
            let ext = self
                .filters
                .first()
                .and_then(|f| f.1.first().cloned())
                .unwrap_or_else(|| "txt".into());
            format!("lensbench.{ext}")
        });
        // メニューの「… に保存」の後なら、その置き場の新しいファイル（web_cloud.rs）
        if let Some(p) = crate::web_cloud::take_save_path(&file_name_only(&name)) {
            return p;
        }
        Some(PathBuf::from(DOWNLOADS).join(file_name_only(&name)))
    }
}

/// 名前のファイル名の部分（パスの区切りを取る）
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn file_name_only(n: &str) -> String {
    n.rsplit(['/', '\\']).next().unwrap_or(n).to_string()
}

/// wasm: ダウンロードにするファイルを書く場所
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) const DOWNLOADS: &str = "/downloads";
/// wasm: 読み込んだファイルを置く場所
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) const UPLOADS: &str = "/uploads";

/// ファイルを開く。`start` のフレームで選び始め、選んだファイルを返す（ネイティブはその場で返す。
/// wasm は選び終わった後のフレームで、同じ `id` の呼び出しが返す）
pub(crate) fn open(id: &str, start: bool, dialog: impl FnOnce() -> FileDialog) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if start {
            native::spawn(id, dialog(), FileDialog::pick);
        }
        native::take(id)?.pop()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if start {
            web::pick(id, dialog(), false);
        }
        web::take(id).pop()
    }
}

/// 出しておいた「開く」の窓で選んだファイルの全部（[`FileDialog::several`]）。まだなら None、やめたら空（wasm は
/// やめても None のまま）
pub(crate) fn picked(id: &str) -> Option<Vec<PathBuf>> {
    #[cfg(not(target_arch = "wasm32"))]
    return native::take(id);
    #[cfg(target_arch = "wasm32")]
    Some(web::take(id)).filter(|v| !v.is_empty())
}

/// フォルダを選ぶ（wasm は複数のファイルを選んで 1 つのフォルダに入れ、そのフォルダを返す）
pub(crate) fn open_folder(
    id: &str,
    start: bool,
    dialog: impl FnOnce() -> FileDialog,
) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if start {
            native::spawn(id, dialog(), |d| {
                d.rfd().pick_folder().into_iter().collect()
            });
        }
        native::take(id)?.pop()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if start {
            web::pick(id, dialog(), true);
        }
        web::take(id).pop()
    }
}

/// 保存先を選ぶ。`start` のフレームで選び始め、選んだパスを返す（ネイティブは選び終わった後のフレームで、同じ `id` の
/// 呼び出しが返す。wasm はその場で `/downloads/名前` を返し、書かれたら [`flush_downloads`] がダウンロードにする）
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn save(id: &str, start: bool, dialog: impl FnOnce() -> FileDialog) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if start {
            native::spawn(id, dialog(), |d| {
                d.save_with(|d| d.rfd().save_file()).into_iter().collect()
            });
        }
        native::take(id)?.pop()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = id;
        start.then(|| dialog().save_file()).flatten()
    }
}

/// ファイルの窓の種類
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogKind {
    /// ファイルを開く（答えは同じ id の [`open`] が返す）
    Open,
    /// 保存先を選ぶ（答えは [`finished`] で受ける）
    Save,
}

/// ファイルの窓を出し始める（答えは [`DialogKind`] の所で受ける）
pub(crate) fn start(id: &str, kind: DialogKind, d: FileDialog) {
    match kind {
        DialogKind::Save => start_save(id, d),
        DialogKind::Open => {
            #[cfg(not(target_arch = "wasm32"))]
            native::spawn(id, d, FileDialog::pick);
            #[cfg(target_arch = "wasm32")]
            web::pick(id, d, false);
        }
    }
}

/// 保存先を選び始める（答えは [`finished`] で受ける。毎フレーム同じ所で呼べない所から使う）
pub(crate) fn start_save(id: &str, d: FileDialog) {
    #[cfg(not(target_arch = "wasm32"))]
    native::spawn(id, d, |d| {
        d.save_with(|d| d.rfd().save_file()).into_iter().collect()
    });
    #[cfg(target_arch = "wasm32")]
    SAVED.with(|m| m.borrow_mut().insert(id.to_string(), d.save_file()));
}

/// [`start_save`] の答え: 選び終わっていなければ None、選んだら Some(パス)、やめたら Some(None)
pub(crate) fn finished(id: &str) -> Option<Option<PathBuf>> {
    #[cfg(not(target_arch = "wasm32"))]
    return native::take(id).map(|mut v| v.pop());
    #[cfg(target_arch = "wasm32")]
    SAVED.with(|m| m.borrow_mut().remove(id))
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// wasm: [`start_save`] の答え（その場で決まる）
    static SAVED: std::cell::RefCell<std::collections::HashMap<String, Option<PathBuf>>> =
        Default::default();
}

/// ネイティブ: 窓を別のスレッドで出し、選んだパスを id ごとに置く
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::FileDialog;
    use lensbench_core::LockExt;
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// 選び終わった窓の答え（id → 選んだパス、やめたら空）と、窓を出している id
    static DONE: Mutex<Option<HashMap<String, Vec<PathBuf>>>> = Mutex::new(None);
    static OPEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);

    pub(super) fn set_ctx(ctx: &egui::Context) {
        *CTX.lock_ok() = Some(ctx.clone());
    }

    /// Windows: 本体の窓（HWND）。ファイルの窓の持ち主にする
    #[cfg(windows)]
    static OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    /// 本体の窓を覚える（Windows だけ。ほかは何もしない）
    pub(crate) fn set_owner(cc: &eframe::CreationContext<'_>) {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    OWNER.store(w.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        #[cfg(not(windows))]
        let _ = cc;
    }

    #[cfg(windows)]
    pub(crate) fn owner() -> Option<Owner> {
        std::num::NonZeroIsize::new(OWNER.load(std::sync::atomic::Ordering::Relaxed)).map(Owner)
    }

    /// rfd の set_parent に渡す本体の窓
    #[cfg(windows)]
    pub(crate) struct Owner(std::num::NonZeroIsize);

    #[cfg(windows)]
    impl raw_window_handle::HasWindowHandle for Owner {
        fn window_handle(
            &self,
        ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            let h = raw_window_handle::Win32WindowHandle::new(self.0);
            // 本体の窓はアプリが終わるまで生きている
            Ok(unsafe {
                raw_window_handle::WindowHandle::borrow_raw(
                    raw_window_handle::RawWindowHandle::Win32(h),
                )
            })
        }
    }

    #[cfg(windows)]
    impl raw_window_handle::HasDisplayHandle for Owner {
        fn display_handle(
            &self,
        ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
            Ok(raw_window_handle::DisplayHandle::windows())
        }
    }

    /// 窓を出す（同じ id の窓が出ている間は出さない）
    pub(super) fn spawn(
        id: &str,
        d: FileDialog,
        f: impl FnOnce(&FileDialog) -> Vec<PathBuf> + Send + 'static,
    ) {
        if !OPEN
            .lock_ok()
            .get_or_insert_with(HashSet::new)
            .insert(id.to_string())
        {
            return;
        }
        let id = id.to_string();
        // 試験: 答えが置いてあれば窓を出さずにそれを返す（[`super::answer_next`]）
        #[cfg(test)]
        if let Some((p, late)) = super::ANSWER.lock_ok().take() {
            if !late.is_zero() {
                std::thread::spawn(move || {
                    std::thread::sleep(late);
                    DONE.lock_ok()
                        .get_or_insert_with(HashMap::new)
                        .insert(id.clone(), p);
                    if let Some(o) = OPEN.lock_ok().as_mut() {
                        o.remove(&id);
                    }
                });
                return;
            }
            DONE.lock_ok()
                .get_or_insert_with(HashMap::new)
                .insert(id.clone(), p);
            if let Some(o) = OPEN.lock_ok().as_mut() {
                o.remove(&id);
            }
            return;
        }
        std::thread::spawn(move || {
            let p = f(&d);
            DONE.lock_ok()
                .get_or_insert_with(HashMap::new)
                .insert(id.clone(), p);
            if let Some(o) = OPEN.lock_ok().as_mut() {
                o.remove(&id);
            }
            if let Some(c) = &*CTX.lock_ok() {
                c.request_repaint();
            }
        });
    }

    /// 選び終わっていれば Some（やめたら空）
    pub(super) fn take(id: &str) -> Option<Vec<PathBuf>> {
        DONE.lock_ok().as_mut().and_then(|d| d.remove(id))
    }
}

/// 試験: 次に出すファイルの窓の答え（選んだパス、空はやめた）と、答えるまでの時間
#[cfg(all(test, not(target_arch = "wasm32")))]
static ANSWER: std::sync::Mutex<Option<(Vec<PathBuf>, std::time::Duration)>> =
    std::sync::Mutex::new(None);

/// 試験: 次に出すファイルの窓（開く・保存・フォルダ）を出さずに、答え p を返させる
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn answer_next(p: Option<PathBuf>) {
    answer_after(p, std::time::Duration::ZERO);
}

/// 試験: [`answer_next`] と同じ。答えは窓を頼んでから late の後に届く（本物の窓と同じく、頼んだフレームの後）
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn answer_after(p: Option<PathBuf>, late: std::time::Duration) {
    use lensbench_core::LockExt;
    *ANSWER.lock_ok() = Some((p.into_iter().collect(), late));
}

/// 試験: [`answer_next`] と同じ。いくつも選んだ答え
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn answer_several(p: Vec<PathBuf>) {
    use lensbench_core::LockExt;
    *ANSWER.lock_ok() = Some((p, std::time::Duration::ZERO));
}

/// ファイルを選ぶ窓が出せなかった（やめたのとは別）。[`take_failed`] で読んで戻す
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 前に呼んでから、ファイルを選ぶ窓が出せなかったことがあったか（読むと戻る）
pub(crate) fn take_failed() -> bool {
    FAILED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// 窓に落としたファイル `now` のパス。wasm はブラウザが中身を後から渡すので、ここでは読み始めるだけで、前に落としたうち
/// `/uploads/` に書けたもの（と、Google Drive・OneDrive から開いたもの）を返す
pub(crate) fn dropped(now: Vec<egui::DroppedFileHandle>) -> Vec<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        now.iter().map(|f| f.path().to_path_buf()).collect()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if !now.is_empty() {
            web::read_dropped(now);
        }
        let mut v = web::take(web::DROPPED);
        v.extend(crate::web_cloud::take_opened());
        v
    }
}

/// 保存（Ctrl+S）でそのパスに書き戻せるか。ネイティブは常に。wasm は Google Drive・OneDrive から開いて結び付いた
/// ファイルだけ（ほかはダウンロードにする）
pub(crate) fn writes_back(p: &std::path::Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::web_cloud::linked(p);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = p;
        true
    }
}

/// wasm: `/downloads/` に書かれたファイルをブラウザのダウンロードにする（毎フレーム呼ぶ）。ネイティブは何もしない
pub(crate) fn flush_downloads() {
    #[cfg(target_arch = "wasm32")]
    web::flush_downloads();
}

/// 結果が出たときに画面を描き直させる（選び終わったときに使う）
pub(crate) fn set_ctx(ctx: &egui::Context) {
    #[cfg(target_arch = "wasm32")]
    web::set_ctx(ctx);
    #[cfg(not(target_arch = "wasm32"))]
    native::set_ctx(ctx);
}

/// 本体の窓を覚える（Windows はファイルの窓の持ち主にする）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::set_owner;

/// 人の答えを待たない運転（画面の通し確認 `--tour`）。確かめる窓は出さずに「いいえ」（CI の Linux で
/// zenity の無いときと同じ答え。巡回の段はこの答えで組んである）、エラーの窓は出さない
static UNATTENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 人の答えを待たない運転にする（確かめ（`Core::ask`）は「いいえ」、[`error_box`] は出さない）
pub(crate) fn set_unattended(on: bool) {
    UNATTENDED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn unattended() -> bool {
    UNATTENDED.load(std::sync::atomic::Ordering::Relaxed)
}

/// エラーを窓で知らせる（Linux は zenity、無ければ何もしない）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn error_box(title: &str, text: &str) {
    if unattended() {
        return;
    }
    #[cfg(target_os = "linux")]
    zenity::error(title, text);
    #[cfg(not(target_os = "linux"))]
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(text)
        .show();
}

/// Linux: rfd の代わりに zenity（GTK の窓）を呼ぶ。zenity が無ければ何も選ばない（「いいえ」）。
/// rfd の xdg-portal（zbus など）をビルドに乗せないため（Linux の GUI は CI 用）
#[cfg(target_os = "linux")]
mod zenity {
    use std::path::PathBuf;
    use std::process::Command;

    fn run(args: &[String]) -> Option<String> {
        match Command::new("zenity").args(args).output() {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout)
                    .trim_end_matches('\n')
                    .to_string();
                (!s.is_empty()).then_some(s)
            }
            // 1 はやめた（キャンセル）。それ以外は窓が出せなかった（画面が無いなど）
            Ok(o) => {
                if o.status.code() != Some(1) {
                    super::FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                None
            }
            Err(e) => {
                eprintln!("lensbench-gui: cannot start zenity ({e}); drop files on the window to open them");
                super::FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                None
            }
        }
    }

    pub(super) struct FileDialog<'a>(pub &'a super::FileDialog);

    impl FileDialog<'_> {
        fn args(&self, extra: &[&str]) -> Vec<String> {
            let mut a: Vec<String> = vec!["--file-selection".into()];
            a.extend(extra.iter().map(|s| s.to_string()));
            for (n, e) in &self.0.filters {
                let pats: Vec<String> = e.iter().map(|x| format!("*.{x}")).collect();
                a.push(format!("--file-filter={n} | {}", pats.join(" ")));
            }
            let dir = self
                .0
                .directory
                .as_ref()
                .map(|d| format!("{}/", d.display()));
            if let Some(f) = &self.0.file_name {
                a.push(format!("--filename={}{f}", dir.unwrap_or_default()));
            } else if let Some(d) = dir {
                a.push(format!("--filename={d}"));
            }
            a
        }
        pub(super) fn pick_file(self) -> Option<PathBuf> {
            run(&self.args(&[])).map(PathBuf::from)
        }
        pub(super) fn pick_files(self) -> Option<Vec<PathBuf>> {
            let s = run(&self.args(&["--multiple", "--separator=\n"]))?;
            Some(s.lines().map(PathBuf::from).collect())
        }
        pub(super) fn pick_folder(self) -> Option<PathBuf> {
            run(&self.args(&["--directory"])).map(PathBuf::from)
        }
        pub(super) fn save_file(self) -> Option<PathBuf> {
            run(&self.args(&["--save", "--confirm-overwrite"])).map(PathBuf::from)
        }
    }

    pub(super) fn error(title: &str, text: &str) {
        let _ = Command::new("zenity")
            .args([
                "--error",
                "--no-markup",
                &format!("--title={title}"),
                &format!("--text={text}"),
            ])
            .status();
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use wasm_bindgen::JsCast;

    thread_local! {
        /// 選び終わったファイル（id → パス）
        static DONE: RefCell<HashMap<String, Vec<PathBuf>>> = RefCell::new(HashMap::new());
        static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    }

    pub(super) fn set_ctx(ctx: &egui::Context) {
        CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    }

    /// 選び終わったファイル（まだなら空）
    pub(super) fn take(id: &str) -> Vec<PathBuf> {
        DONE.with(|d| d.borrow_mut().remove(id)).unwrap_or_default()
    }

    /// 選び終わったファイルを置いて、描き直させる
    fn done(id: &str, files: Vec<PathBuf>) {
        DONE.with(|d| {
            let mut d = d.borrow_mut();
            d.entry(id.to_string()).or_default().extend(files);
        });
        CTX.with(|c| {
            if let Some(c) = &*c.borrow() {
                c.request_repaint();
            }
        });
    }

    /// 読み込むたびに別のフォルダにする（同じ名前のファイルを読み直しても前のものと混ざらない。
    /// ブラウザに残した前のフォルダとも重ねない）
    fn next_dir() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(1);
        loop {
            let d = PathBuf::from(UPLOADS).join(N.fetch_add(1, Ordering::Relaxed).to_string());
            if !lensbench_core::vfs::exists(&d) {
                return d;
            }
        }
    }

    pub(super) fn pick(id: &str, d: FileDialog, folder: bool) {
        let id = id.to_string();
        let mut a = rfd::AsyncFileDialog::new();
        // フォルダ（カタログなど）は形式を限らない
        if !folder {
            for (n, e) in &d.filters {
                a = a.add_filter(n, e);
            }
        }
        let exts: Vec<String> = d.filters.iter().flat_map(|f| f.1.clone()).collect();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(files) = a.pick_files().await else {
                return;
            };
            let dir = next_dir();
            // 形式の並びの番号（どれでもなければ最後）とパス
            let mut got: Vec<(usize, PathBuf)> = Vec::new();
            for f in files {
                let name = file_name_only(&f.file_name());
                let p = dir.join(&name);
                if lensbench_core::vfs::write(&p, f.read().await).is_err() {
                    continue;
                }
                let low = name.to_ascii_lowercase();
                let of = |e: &String| low.ends_with(&format!(".{}", e.to_ascii_lowercase()));
                got.push((exts.iter().position(of).unwrap_or(exts.len()), p));
            }
            let known = |g: &(usize, PathBuf)| g.0 < exts.len();
            let out = if folder {
                vec![dir]
            } else if d.several && got.iter().any(known) {
                got.into_iter().filter(known).map(|g| g.1).collect()
            } else {
                // 1 つだけ開くなら、形式の並びで先に来る拡張子のファイル（無ければ最初のファイル）
                let first = got.into_iter().min_by_key(|g| g.0);
                first.map(|g| g.1).into_iter().collect()
            };
            done(&id, out);
        });
    }

    /// 落としたファイルを選び終わったファイルと同じ表に入れるときの id
    pub(super) const DROPPED: &str = "lensbench-dropped";

    /// 一緒に落としたファイルは同じフォルダに置く（系のファイルが隣のファイルを読める）
    pub(super) fn read_dropped(files: Vec<egui::DroppedFileHandle>) {
        wasm_bindgen_futures::spawn_local(async move {
            let dir = next_dir();
            let mut out = Vec::new();
            for f in files {
                let Ok(bytes) = f.bytes_async().await else {
                    continue;
                };
                let p = dir.join(file_name_only(&f.path().to_string_lossy()));
                if lensbench_core::vfs::write(&p, bytes).is_ok() {
                    out.push(p);
                }
            }
            done(DROPPED, out);
        });
    }

    pub(super) fn flush_downloads() {
        let Ok(files) = lensbench_core::vfs::read_dir(DOWNLOADS) else {
            return;
        };
        for p in files {
            // 書きかけ（別の名前に書いてから置き換える）は待つ
            if p.extension().is_some_and(|e| e == "tmp") || !lensbench_core::vfs::is_file(&p) {
                continue;
            }
            let Ok(b) = lensbench_core::vfs::read(&p) else {
                continue;
            };
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "lensbench".into());
            download(&name, &b);
            let _ = lensbench_core::vfs::remove_file(&p);
        }
    }

    /// バイト列をブラウザのダウンロードにする（Blob の URL を a 要素で開く）
    fn download(name: &str, b: &[u8]) {
        let run = || -> Option<()> {
            let arr = js_sys::Uint8Array::from(b);
            let parts = js_sys::Array::of1(&arr);
            let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).ok()?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
            let doc = web_sys::window()?.document()?;
            let a: web_sys::HtmlAnchorElement = doc.create_element("a").ok()?.dyn_into().ok()?;
            a.set_href(&url);
            a.set_download(name);
            a.click();
            // URL はすぐ消すとダウンロードが始まらないブラウザがあるので残す（ページを閉じれば消える）
            Some(())
        };
        let _ = run();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// 拡張子の無い名前は補う。補った名前のファイルがもうあれば、その名前で窓を出し直し、断れば保存しない
    #[test]
    fn saving_without_an_extension_adds_it() {
        let dir = std::env::temp_dir().join(format!("lb-save-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = FileDialog::new().add_filter("Project", &["json"]);
        let new = d.save_with(|_| Some(dir.join("new")));
        assert_eq!(new, Some(dir.join("new.json")));
        std::fs::write(dir.join("old.json"), "{}").unwrap();
        for ok in [true, false] {
            let asked = RefCell::new(Vec::new());
            let got = d.save_with(|d| {
                asked.borrow_mut().push(d.file_name.clone());
                match &d.file_name {
                    None => Some(dir.join("old")),
                    Some(n) => ok.then(|| d.directory.clone().unwrap().join(n)),
                }
            });
            assert_eq!(got, ok.then(|| dir.join("old.json")));
            assert_eq!(asked.into_inner(), [None, Some("old.json".to_string())]);
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
