//! serve --gui: serve と同じプロセスに GUI の窓を出す（同じ場を見る。`gui_open` で前に出す）。
//!
//! CLI の exe は GUI を持たないので、隣の `lensbench-gui` を `--serve-json 設定` で起こして待つ（CLI の側）。GUI の exe は
//! その設定で serve を別のスレッドに回し（[`host`]）、場ができたら窓を出して同じ系を開く。serve は GUI が同じ系を
//! 組合せとして読み直すのを待ってから、準備ができた知らせを出して受け付ける（[`gate`]）

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::ServeOpts;
use crate::Session;

/// GUI が系を読み直すのを待つ上限（読めなくても、ここで受け付けを始める）
const GUI_LOAD_WAIT: Duration = Duration::from_secs(30);

/// この環境変数があれば、GUI の exe は標準入力が閉じたら（起こした CLI の exe が終わったら）終わる。CLI は標準入力を
/// 自分の持つパイプにして起こす（CLI が止められても GUI が残って待ち受けを持ち続けないように）
pub const PARENT_PIPE: &str = "LENSBENCH_SERVE_GUI_PARENT";

/// GUI の exe に渡す設定（`lensbench-gui --serve-json` の値）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GuiServe {
    pub opts: ServeOpts,
    /// `--threads`
    pub threads: Option<usize>,
}

/// プロセスを終える前に呼ぶ片付け（[`on_exit`]）
static ON_EXIT: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// serve がプロセスを終える（`shutdown`・起こした CLI の exe が終わった）前に呼ぶ片付けを登録する。GUI の exe が
/// 自分の一時フォルダ（非順次のゴーストの系など）を消すのに使う。2 度目からは無視する
pub fn on_exit(f: fn()) {
    let _ = ON_EXIT.set(f);
}

/// [`on_exit`] の片付けを呼んでからプロセスを終える
pub fn exit(code: i32) -> ! {
    if let Some(f) = ON_EXIT.get() {
        f();
    }
    std::process::exit(code)
}

/// [`host`] で始めた serve
pub struct HostedServe {
    /// serve が読んだ系のファイル（GUI も開く）
    pub file: Option<PathBuf>,
    pub glass_dirs: Vec<PathBuf>,
    pub lens_catalogs: Vec<PathBuf>,
    /// serve のスレッド（受け付けを始めた後に終わるのは誤りのとき。終了コードを返す）
    pub done: std::thread::JoinHandle<i32>,
}

/// GUI の exe から: serve を別のスレッドで始め、共通の場ができて待ち受けを作ったら返す（GUI はその後に窓を出し、
/// 同じ系を開く）。誤り（系・待ち受け）は標準エラーに出してから終了コードを返す
pub fn host(g: GuiServe) -> Result<HostedServe, i32> {
    let (tx, rx) = mpsc::channel();
    let GuiServe { opts, threads } = g;
    let file = opts.file.clone();
    let glass_dirs = opts.glass_dir.clone();
    let lens_catalogs = opts.lens_catalog.clone();
    if std::env::var_os(PARENT_PIPE).is_some() {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            exit(0);
        });
    }
    let done = std::thread::spawn(move || {
        match lensbench_core::with_threads(threads, || super::serve(opts, threads, Some(tx))) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!(
                    "lensbench serve: {}",
                    lensbench_core::i18n::translate(&e.to_string())
                );
                exit_code(&e)
            }
        }
    });
    match rx.recv() {
        Ok(()) => Ok(HostedServe {
            file,
            glass_dirs,
            lens_catalogs,
            done,
        }),
        // 知らせる前に終わった（誤りは出してある）
        Err(_) => Err(done.join().unwrap_or(1)),
    }
}

/// CLI と同じ終了コード（入出力 3・未実装 4・中断 130・ほか 1）
fn exit_code(e: &lensbench_core::Error) -> i32 {
    use lensbench_core::Error as E;
    match e.base() {
        E::Io(_) => 3,
        E::NotImplemented(_) => 4,
        E::Cancelled => 130,
        _ => 1,
    }
}

/// serve が受け付けを始める直前（待ち受けを作った後）: GUI に窓を出させ、系を与えていれば GUI がそれを読み直す
/// （場の版が進む）のを待つ。GUI の中でないときは何もしない
pub(super) fn gate(sess: &Session, tx: Option<&mpsc::Sender<()>>, has_file: bool) {
    let Some(tx) = tx else { return };
    let r0 = sess.rev();
    if tx.send(()).is_err() || !has_file {
        return;
    }
    let t0 = std::time::Instant::now();
    while sess.rev() == r0 && t0.elapsed() < GUI_LOAD_WAIT {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// GUI が流すスクリプトに渡すパイプの名前の環境変数（`lensbench_client.Client.from_env()` が読む）
pub const SCRIPT_PIPE: &str = "LENSBENCH_GUI";

/// [`host_scripts`] で始めた待ち受けのパイプ（プロセスで 1 つ）
static SCRIPT_HOST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// ふつうに起こした GUI の exe から: GUI が流すスクリプト向けに、場 sess（GUI の 1 つ目の文書の共通の場）でパイプの serve を
/// 別のスレッドで始め、そのパスを返す（serve --gui と同じ場、親子が逆）。プロセスで 1 度だけ始め、2 度目からは同じパス。
/// スクリプトからの `shutdown` は受けない
pub fn host_scripts(
    sess: std::sync::Arc<Session>,
    threads: Option<usize>,
) -> lensbench_core::Result<String> {
    let mut held = SCRIPT_HOST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = held.as_ref() {
        return Ok(p.clone());
    }
    let path = super::ipc::pipe_path(&script_pipe_name());
    let docs = super::docs::install(sess);
    let _ = super::SHM_OK.set(true);
    let (tx, rx) = mpsc::channel::<lensbench_core::Result<()>>();
    let p = path.clone();
    let tx2 = tx.clone();
    std::thread::spawn(move || {
        let ready = move || {
            let _ = tx.send(Ok(()));
            Ok(())
        };
        if let Err(e) = super::pipe_loop(docs, &p, threads, 2 << 30, true, ready) {
            let _ = tx2.send(Err(e));
        }
    });
    match rx.recv() {
        Ok(Ok(())) => {
            *held = Some(path.clone());
            Ok(path)
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("the script pipe stopped before it was ready".into()),
    }
}

/// [`host_scripts`] のパイプ（始めていなければ None）。窓を閉じるときに Unix のソケットのファイルを消すのに使う
pub fn script_pipe() -> Option<String> {
    SCRIPT_HOST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// プロセスごとのパイプの名前（Windows は名前付きパイプの名前、ほかは一時フォルダの Unix ドメインソケットのパス）
fn script_pipe_name() -> String {
    let name = format!("lensbench-gui-{}", std::process::id());
    if cfg!(windows) {
        name
    } else {
        std::env::temp_dir()
            .join(format!("{name}.sock"))
            .display()
            .to_string()
    }
}
