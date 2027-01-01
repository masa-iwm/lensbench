//! lensbench の GUI。インストール不要の単一 exe。計算は serve と同じ API（[`lensbench_engine::call`]）を
//! 同じプロセスの中で呼ぶ。
//!
//! ライブラリとしても使える: 別の exe（カタログの形式・プラグインを足した版）は、起動の最初に
//! `lensbench_engine::Extensions` の install（拡張の表 [`lensbench_core::ext`] の既定に足す）をしてから [`main`] を呼ぶ。
#![allow(clippy::unwrap_used, clippy::panic)] // 入口の exe（計算の中身のクレートは検査の内）

mod app;
mod argform;
#[cfg(not(target_arch = "wasm32"))]
mod builtin_glass;
mod cad_fetch;
#[cfg(not(target_arch = "wasm32"))]
mod cad_store;
mod catalog;
mod catsave;
mod chrome;
mod coat_defs;
mod combo;
/// 組合せの取り込み・分け方・組み直し・群（画面に依らない所は lensbench-docedit）
use lensbench_docedit::group_edit;
/// 画面が持つ文書（画面に依らない）
use lensbench_gui_model::combo_doc;
/// 計算の回し方と、Web 版の置き場（画面に依らない）
#[cfg(target_arch = "wasm32")]
use lensbench_gui_run::{remote_plan, web_remote, web_store};
use lensbench_gui_run::{work_fs, worker};
mod areas;
mod card_memo;
mod combo_tree;
#[cfg(not(target_arch = "wasm32"))]
mod crash;
mod double_click;
mod draw_egui;
#[cfg(test)]
mod expect;
mod figure_view;
mod figures;
mod files;
mod fill;
mod focus_panel;
mod glass_edit;
mod i18n;
mod json_view;
mod layout;
mod layout_rays;
mod lens_data;
mod mem_setting;
mod nsc_view;
mod optim_panel;
#[cfg(test)]
mod panel_ui_tests;
mod param_pick;
mod plots;
mod portable;
mod print;
mod pst_view;
#[cfg(windows)]
mod raw_mouse;
mod rows_ui;
mod run_data;
mod run_out_ui;
#[cfg(not(target_arch = "wasm32"))]
mod samples;
#[cfg(not(target_arch = "wasm32"))]
mod scripts;
mod split;
mod state_table;
mod surf_edit;
mod swap_panel;
mod sysset;
/// 試験用の口（非公開側の CI が tests/argform_titles.rs から呼ぶ。利用者向けの API ではない）
#[doc(hidden)]
pub mod testing;
// tests/argform_titles.rs を lib の試験として回す（ファイルの中の `lensbench_gui::` をこのクレートとして読む）
#[cfg(test)]
extern crate self as lensbench_gui;
#[cfg(test)]
#[path = "../tests/argform_titles.rs"]
mod argform_titles;
#[cfg(test)]
mod compute_calls_tests;
mod thermal_panel;
mod tol_catalog;
mod tol_panel;
mod tour;
mod view3d;
mod view3d_gl;
#[cfg(target_arch = "wasm32")]
mod web_bg;
#[cfg(target_arch = "wasm32")]
mod web_cloud;
#[cfg(target_arch = "wasm32")]
mod web_tabs;
mod zoom_panel;

pub use lensbench_gui_kit::fonts::WEB_FONT;
pub use tour::Args;
/// 窓に入らなければ縦に送れるメニュー・右クリックの欄（拡張・非公開のクレートの GUI も `egui::Ui::menu_button`・
/// `egui::Response::context_menu` を直に呼ばずにこれを使う。clippy の disallowed-methods で止める）
pub mod menu {
    pub use lensbench_gui_kit::widgets::menu::{context_menu, menu_button, scroll};
}

/// 拡張を入れてから GUI を起動する（外のクレートの exe の入口。見せ方は [`lensbench_gui_run::ext::GuiExtensions`] で同じ値に足す）
#[cfg(not(target_arch = "wasm32"))]
pub fn main_with(ext: lensbench_engine::Extensions) -> std::process::ExitCode {
    lensbench_lang::register();
    if let Err(e) = ext.install() {
        eprintln!(
            "lensbench-gui: {}",
            lensbench_core::i18n::translate(&e.to_string())
        );
        return std::process::ExitCode::FAILURE;
    }
    main()
}

/// serve --gui で serve がプロセスを終える前の片付け（窓を閉じて終えるときの [`main`] の終わりと同じもの）
#[cfg(not(target_arch = "wasm32"))]
fn serve_exit_cleanup() {
    lensbench_gui_run::nsc_ghosts::finish();
    lensbench_engine::session::global().remove_work_files();
}

/// GUI を起動する（引数はプロセスの引数から読む）
#[cfg(not(target_arch = "wasm32"))]
pub fn main() -> std::process::ExitCode {
    let _ = tour::STARTED.set(web_time::Instant::now());
    // mimalloc 3.7 は使い終えた領域を OS に返すまでの時間の倍率の既定が 4 で、常駐中のメモリが多く残るので 1 にする
    // SAFETY: 整数の設定を書くだけで、ポインタを渡さない
    unsafe { libmimalloc_sys::mi_option_set(libmimalloc_sys::mi_option_arena_purge_mult, 1) };
    // 品ページを開くアプリ内のブラウザ（未完のカタログ品を補う窓が、この exe を --webview で起こす）
    if let Some(end) = lensbench_browser::child_main() {
        return end;
    }
    // 既定のスレッド数（LENSBENCH_THREADS）など、環境変数から決める既定
    lensbench_core::init_from_env();
    // 計算側の誤りの文の訳の表
    lensbench_lang::register();
    // 引数: 系のファイル（エクスプローラーで .zmx をこの exe に落としたときも）、--glass-dir・--lens-catalog、
    // 画面の通し確認 --tour DIR（tour.rs）
    // serve --gui: CLI の exe が `--serve-json 設定` で起こす。serve を別のスレッドで回し、同じ系を開く。
    // serve が誤りで終われば窓も閉じる
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let parsed = if argv.first().map(String::as_str) == Some("--serve-json") {
        let g = match argv.get(1).map(|j| serde_json::from_str(j)) {
            Some(Ok(g)) => g,
            _ => {
                eprintln!("lensbench-gui: --serve-json needs the settings of serve (started by lensbench serve --gui)");
                return std::process::ExitCode::FAILURE;
            }
        };
        let h = match lensbench_engine::serve::gui::host(g) {
            Ok(h) => h,
            Err(c) => return std::process::ExitCode::from(u8::try_from(c).unwrap_or(1)),
        };
        let dirs = |v: &[std::path::PathBuf]| v.iter().map(|d| d.display().to_string()).collect();
        let a = tour::Args {
            open: h.file.clone(),
            glass_dirs: dirs(&h.glass_dirs),
            lens_dirs: dirs(&h.lens_catalogs),
            serve: true,
            ..Default::default()
        };
        // serve がプロセスを終える（shutdown・起こした CLI が終わった・誤り）ときも、窓を閉じたときと同じ一時の
        // フォルダを消す（前は process::exit で片付けを通らず、ゴーストの一時フォルダが次の起動まで残った）
        lensbench_engine::serve::gui::on_exit(serve_exit_cleanup);
        std::thread::spawn(move || lensbench_engine::serve::gui::exit(h.done.join().unwrap_or(1)));
        Ok(a)
    } else {
        tour::Args::parse(argv)
    };
    let args = match parsed {
        Ok(a) => a,
        Err(e) => {
            eprintln!("lensbench-gui: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    if args.help {
        println!("{}", tour::USAGE);
        return std::process::ExitCode::SUCCESS;
    }
    // 設定の保存先
    let mut args = args;
    let store = portable::choose(args.settings.clone(), portable::exe_dir().as_deref());
    portable::set(&store);
    args.notice = store.notice.clone();
    // 通し確認は利用者の設定・データのフォルダ（窓の大きさ・配置・残した状態、カタログの一覧の控え、補ったカタログ品、
    // 取った CAD、見本）を読まず、書き換えもしない。一時フォルダを作ってそこへ向け、終わったら消す（eframe は
    // persistence_path が None だと OS の場所の設定を使うので、None にはできない。前は設定だけを一時ファイルに
    // していて、カタログの一覧の控え lens-list-cache.json は利用者のフォルダに書いていた）
    // 速さの計測（--perf）も同じ（どの PC でも同じ既定の画面で測る）
    let tour_dir = args
        .unattended()
        .then(|| tour::scratch_dir(std::process::id()));
    if let Some(d) = &tour_dir {
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::create_dir_all(d);
    }
    let tour_store = tour_dir.as_ref().map(|d| d.join("app.ron"));
    // カタログの一覧を設定の隣に覚えておく（次の起動で読み直さない）。補ったカタログ品も設定の隣に
    let settings_dir: Option<std::path::PathBuf> = tour_dir.clone().or_else(|| {
        store
            .file
            .clone()
            .or_else(portable::os_file)
            .and_then(|f| f.parent().map(Into::into))
    });
    crash::install(settings_dir.clone());
    fill::set_fill_dir(settings_dir.clone());
    cad_fetch::set_cad_dir(settings_dir.clone());
    samples::install(settings_dir.clone());
    lensbench_cad::coat_remote::install();
    lensbench_engine::set_lens_list_cache_dir(settings_dir);
    let options = eframe::NativeOptions {
        persistence_path: tour_store.clone().or_else(|| store.file.clone()),
        viewport: egui::ViewportBuilder::default()
            .with_title("lensbench")
            .with_icon(app::icon())
            .with_inner_size(if args.unattended() {
                tour::window_size()
            } else {
                [1280.0, 820.0]
            })
            .with_min_inner_size([640.0, 400.0])
            .with_drag_and_drop(true),
        // 速さの計測は画面の更新の周期を待たずに描く（1 フレームの時間が周期で頭打ちにならない）
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: args.perf.is_none(),
            ..Default::default()
        },
        ..Default::default()
    };
    // 非順次の追跡がゴーストの系を書く一時フォルダ（落ちて残った前のものを消す。終わったら自分のものも消す）
    lensbench_gui_run::nsc_ghosts::start();
    let r = eframe::run_native(
        "lensbench",
        options,
        Box::new(move |cc| {
            app::frame::remember_normal_size(cc);
            #[cfg(windows)]
            raw_mouse::off();
            double_click::follow_os(&cc.egui_ctx);
            view3d_gl::install(cc);
            Ok(Box::new(app::App::new(cc, args)))
        }),
    );
    let failed = tour::FAILED.load(std::sync::atomic::Ordering::SeqCst);
    if let Some(d) = tour_dir {
        // 失敗したときは落ちた記録（crash.log）を見られるように残す
        if failed || r.is_err() {
            eprintln!("lensbench-gui: tour scratch folder kept: {}", d.display());
        } else {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    // tour の一時フォルダを消した後に（同じ親のフォルダが空になれば親も消す）
    lensbench_gui_run::nsc_ghosts::finish();
    scripts::cleanup();
    // serve の文書の作業のファイル（serve --gui で外から doc_set・doc_edit したとき）
    lensbench_engine::session::global().remove_work_files();
    if let Err(e) = r {
        eprintln!("lensbench-gui: {e}");
        return std::process::ExitCode::FAILURE;
    }
    if failed {
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

/// ブラウザで GUI を起動する（Web 版）。系・ガラス・カタログのファイルは先に
/// [`lensbench_core::vfs::insert`] で置き場に入れておき、そのパスを args に書く。
/// 前に読み込んだファイル・ユーザーカタログ（ブラウザの IndexedDB に残したもの）はここで置き場に戻し、
/// ユーザーカタログのフォルダ（`/user/catalogs`）があればレンズのフォルダに足す
#[cfg(target_arch = "wasm32")]
pub async fn start_web(
    canvas: web_sys::HtmlCanvasElement,
    mut args: Args,
) -> Result<(), wasm_bindgen::JsValue> {
    lensbench_gui_run::panics::install();
    // ここまでに入れた見本は計算の Web Worker も持っている。戻したファイルは最初の要求と一緒に渡す
    worker::set_sync_base(lensbench_core::vfs::sync::seq());
    web_store::restore().await;
    // フォルダはファイルがあるときだけ（無いフォルダは読めないカタログになる。最初に保存したときに足す）
    let d = web_store::USER_CATALOGS.to_string();
    if lensbench_core::vfs::is_dir(&d) && !args.lens_dirs.contains(&d) {
        args.lens_dirs.push(d);
    }
    run_web(canvas, args).await
}

/// Web 版: 計算の Web Worker だけが持つフォルダ（別の入口が束で配り、Worker の置き場にだけ入れるメーカーのデータ。
/// `lensbench-web` の `Extra::glass_dirs`・`Extra::lens_dirs`）。起動の前に決める。画面の置き場には無いが、
/// 系・カタログを読む要求ではそのまま Worker へ渡す
#[cfg(target_arch = "wasm32")]
pub fn set_web_worker_dirs(dirs: Vec<String>) {
    web_store::set_worker_dirs(dirs);
}

/// Web 版: 前もって作ったカタログの一覧（行を分けた形の JSON、`.gz` も）の URL と、そのフォルダの並び。別の入口
/// （`lensbench-web` の `Extra::lens_index`）が起動の前に決める。同じ並びの一覧は、計算の Web Worker の起動を待たずに
/// 画面が取る
#[cfg(target_arch = "wasm32")]
pub fn set_web_lens_list(url: &str, lens_dirs: &[String], glass_dirs: &[String]) {
    worker::page_list::set(url.into(), lens_dirs, glass_dirs);
}

/// Web 版: 品の STEP の共有の置き場の URL（例 `/cad`）。別の入口（`lensbench-web` の `Extra::cad_store`）が起動の前に決める。
/// 決めてあれば、カタログの詳細の「詳しい形（STEP）を取る」で置き場から取る
#[cfg(target_arch = "wasm32")]
pub fn set_web_cad_store(url: Option<String>) {
    cad_fetch::set_web_store(url);
}

/// Web 版: 端末をまたいで合わせる置き場の URL（例 `/store`）。別の入口（`lensbench-web` の `Extra::file_store`）が
/// 起動の前に決める。決めてあれば、ブラウザに残すファイル（読み込んだファイル・ユーザーカタログ）をその置き場と合わせる
/// （約束は lensbench-gui-run の web_remote.rs）
#[cfg(target_arch = "wasm32")]
pub fn set_web_file_store(url: Option<String>) {
    web_remote::set_url(url.filter(|u| !u.trim().is_empty()));
}

/// Web 版: Google Drive・OneDrive のクライアント ID など。別の入口か組み立ての設定が起動の前に決める。
/// Google は 3 つ（OAuth のクライアント ID・API キー・プロジェクトの番号）、OneDrive は Entra のアプリの ID。
/// 空なら、その置き場を開く・保存の先に出さない（登録の手順は docs/web.md）
#[cfg(target_arch = "wasm32")]
pub fn set_web_cloud(
    google_client_id: &str,
    google_api_key: &str,
    google_app_id: &str,
    onedrive_client_id: &str,
) {
    web_cloud::set_config(web_cloud::Config {
        google_client_id: google_client_id.trim().into(),
        google_api_key: google_api_key.trim().into(),
        google_app_id: google_app_id.trim().into(),
        onedrive_client_id: onedrive_client_id.trim().into(),
    });
}

/// Web 版の試験用の口: Google Drive・OneDrive から開く（`gdrive`・`onedrive`。使えなければ false）。
/// 試験では web_cloud.js の偽物（`globalThis.lbCloudFake`）を置いてから呼ぶ（scripts/web_cloud.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_cloud_open(p: &str) -> bool {
    web_cloud::provider(p).map(web_cloud::open).is_some()
}

/// Web 版の試験用の口: 次の保存の窓の答えを、その置き場の新しいファイル `name` にし、そのパスを返す
#[cfg(target_arch = "wasm32")]
pub fn web_test_cloud_save_path(p: &str, name: &str) -> Option<String> {
    let p = web_cloud::provider(p)?;
    web_cloud::set_save_target(p);
    web_cloud::take_save_path(name)
        .flatten()
        .map(|x| x.to_string_lossy().into_owned())
}

/// Web 版の試験用の口: Google Drive・OneDrive と結び付いたファイルの JSON
#[cfg(target_arch = "wasm32")]
pub fn web_test_cloud_links() -> String {
    web_cloud::test_links()
}

#[cfg(target_arch = "wasm32")]
async fn run_web(
    canvas: web_sys::HtmlCanvasElement,
    args: Args,
) -> Result<(), wasm_bindgen::JsValue> {
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                let panel = web_tabs::panel_of_location().is_some();
                double_click::follow_os(&cc.egui_ctx);
                view3d_gl::install(cc);
                let a = std::rc::Rc::new(std::cell::RefCell::new(app::App::new(cc, args)));
                TEST_APP.with(|t| *t.borrow_mut() = std::rc::Rc::downgrade(&a));
                // 元のタブ: 裏に回っている間も別の窓のパネルを動かす
                if !panel {
                    web_bg::install(std::rc::Rc::downgrade(&a), cc.egui_ctx.clone());
                }
                Ok(Box::new(Shell(a)))
            }),
        )
        .await
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// 試験用の口 [`web_test_state`] が見る画面（起動した後）
    static TEST_APP: std::cell::RefCell<std::rc::Weak<std::cell::RefCell<app::App>>> =
        Default::default();
}

/// Web 版の試験用の口: 画面の今の様子の JSON（待っている要求の数・開いている系・解析パネルの結果の有無）。
/// 起動前は `{"started": false}`、画面を描いている最中は `{"busy": true}`（scripts/web_smoke.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_state() -> String {
    let v = TEST_APP.with(|t| match t.borrow().upgrade() {
        None => serde_json::json!({ "started": false }),
        Some(a) => match a.try_borrow() {
            Ok(a) => {
                let mut v = a.test_state();
                v["started"] = true.into();
                v
            }
            Err(_) => serde_json::json!({ "started": true, "busy": true }),
        },
    });
    v.to_string()
}

/// Web 版の試験用の口: ドックの最初の解析のパネルを別の窓に出す（出したら true。scripts/web_smoke.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_detach_analysis() -> bool {
    TEST_APP.with(|t| {
        t.borrow()
            .upgrade()
            .and_then(|a| {
                a.try_borrow_mut()
                    .ok()
                    .map(|mut a| a.test_detach_analysis())
            })
            .unwrap_or(false)
    })
}

/// Web 版の試験用の口: 種類 kind（`"LensData"` など）のパネルを別の窓に出す（scripts/web_smoke.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_detach_panel(kind: &str) -> bool {
    with_test_app(|a| a.test_detach_panel(kind))
}

/// Web 版の試験用の口: 操作（別の窓から元のタブへ送る形の JSON）をパネルから出したように入れる（scripts/web_smoke.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_send(op: &str) -> bool {
    with_test_app(|a| a.test_send(op))
}

/// Web 版の試験用の口: 次のフレームで、端末をまたいで合わせる置き場と合わせ始める（scripts/web_sync.mjs）
#[cfg(target_arch = "wasm32")]
pub fn web_test_sync_now() {
    web_remote::sync_now();
}

/// Web 版の試験用の口: ブラウザに残すファイル（`/uploads/`・`/user/`）のパスと中身（文字）の JSON
#[cfg(target_arch = "wasm32")]
pub fn web_test_kept_files() -> String {
    let v: Vec<(String, String)> = lensbench_core::vfs::files()
        .into_iter()
        .map(|(p, _)| p.to_string_lossy().into_owned())
        .filter(|p| web_store::KEEP.iter().any(|k| p.starts_with(k)))
        .map(|p| {
            let b = lensbench_core::vfs::read(&p).unwrap_or_default();
            (p, String::from_utf8_lossy(&b).into_owned())
        })
        .collect();
    serde_json::to_string(&v).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn with_test_app(f: impl FnOnce(&mut app::App) -> bool) -> bool {
    TEST_APP.with(|t| {
        t.borrow()
            .upgrade()
            .and_then(|a| a.try_borrow_mut().ok().map(|mut a| f(&mut a)))
            .unwrap_or(false)
    })
}

/// eframe に渡す画面。中身は [`web_bg`] とも分け合う（裏に回ったタブで別の窓の分を描く）
#[cfg(target_arch = "wasm32")]
struct Shell(std::rc::Rc<std::cell::RefCell<app::App>>);

#[cfg(target_arch = "wasm32")]
impl eframe::App for Shell {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.0.borrow().clear_color(visuals)
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        eframe::App::ui(&mut *self.0.borrow_mut(), ui, frame);
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        self.0.borrow().auto_save_interval()
    }

    fn persist_egui_memory(&self) -> bool {
        self.0.borrow().persist_egui_memory()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.0.borrow_mut().save(storage);
    }
}

/// serve の系（lensbench_engine::session::global）はプロセスで 1 つなので、load で系を差し替えるテスト
/// （App を回す画面のテスト・serve を直に呼ぶテスト）はこの鍵を持って 1 つずつ回す（cargo test は 1 プロセスで並行）
#[cfg(test)]
pub(crate) fn serve_lock() -> std::sync::MutexGuard<'static, ()> {
    static M: std::sync::Mutex<()> = std::sync::Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}

/// 訳した文を比べるテストの始め: 英語にして、ほかのテストが言語を替えている間は回さない（言語はプロセスで 1 つ）
#[cfg(test)]
pub(crate) fn english() -> std::sync::MutexGuard<'static, ()> {
    let g = serve_lock();
    i18n::set(i18n::Lang::En);
    g
}
