//! `lensbench serve` の引数（待ち受けの中身は lensbench-engine の [`lensbench_engine::serve`]。書式は docs/serve.md）。
//! `--gui` は隣の lensbench-gui に同じ設定を渡して起こし、その中で待ち受ける

use std::path::PathBuf;

use clap::Args;
use lensbench_engine::serve::{gui, ServeOpts};

#[derive(Args)]
pub struct ServeArgs {
    /// System to load first (.zmx or a project file .json; load it with load if omitted)
    file: Option<PathBuf>,
    /// Folders to search for glass catalogs (more than one allowed)
    #[arg(long = "glass-dir")]
    glass_dir: Vec<PathBuf>,
    /// Lens catalogs to search for the catalog lenses of a project file (more than one allowed)
    #[arg(long = "lens-catalog")]
    lens_catalog: Vec<PathBuf>,
    /// Multi-configuration number (from 1)
    #[arg(long, default_value_t = 1)]
    cfg: usize,
    /// State name of a project file
    #[arg(long)]
    state: Option<String>,
    /// Beam splitter path of a project file (a string of T and R)
    #[arg(long = "beam-path")]
    path: Option<String>,
    /// Address to listen on (127.0.0.1 by default; other addresses need --allow-remote)
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// Port to listen on (0 picks a free port). The chosen port is printed on the first line
    #[arg(long, default_value_t = 7010)]
    port: u16,
    /// File to write the chosen port number to (use with --port 0)
    #[arg(long = "port-file")]
    port_file: Option<PathBuf>,
    /// Accept connections from other than localhost (there is no authentication, so only on trusted networks). Requests then don't read or write files (only under --root if given)
    #[arg(long = "allow-remote")]
    allow_remote: bool,
    /// Limit files read and written by requests to this folder (relative paths are from here)
    #[arg(long)]
    root: Option<PathBuf>,
    /// Limit on the total size of the arrays in one request [bytes] (larger requests are refused and the connection closed)
    #[arg(long = "max-request-bytes", default_value_t = 2 << 30)]
    max_request_bytes: u64,
    /// Listen on a pipe instead of TCP: a named pipe on Windows (\\.\pipe\NAME, same PC only), elsewhere a Unix domain socket at the path NAME
    #[arg(long)]
    pipe: Option<String>,
    /// Also serve the web GUI on this port (0 picks a free port) so that other apps can show panels in a browser (gui_url gives the address)
    #[arg(long)]
    http: Option<u16>,
    /// Folder of the web GUI served by --http (the output of scripts/build_web.sh; a web folder next to the executable by default)
    #[arg(long = "web-dir")]
    web_dir: Option<PathBuf>,
    /// Also open the GUI window in the same process (lensbench-gui next to this executable). It shows the served system and follows the requests; gui_open brings it to the front. Not with --allow-remote or --root
    #[arg(long, conflicts_with_all = ["allow_remote", "root"])]
    gui: bool,
}

impl ServeArgs {
    fn opts(self) -> ServeOpts {
        ServeOpts {
            file: self.file,
            glass_dir: self.glass_dir,
            lens_catalog: self.lens_catalog,
            cfg: self.cfg,
            state: self.state,
            path: self.path,
            host: self.host,
            port: self.port,
            port_file: self.port_file,
            allow_remote: self.allow_remote,
            root: self.root,
            max_request_bytes: self.max_request_bytes,
            pipe: self.pipe,
            http: self.http,
            web_dir: self.web_dir,
        }
    }
}

pub fn serve(a: ServeArgs, threads: Option<usize>) -> lensbench_core::Result<()> {
    if a.gui {
        return launch_gui(gui::GuiServe {
            opts: a.opts(),
            threads,
        });
    }
    lensbench_engine::serve::serve(a.opts(), threads, None)
}

/// `serve --gui`: 隣の lensbench-gui を `--serve-json 設定` で起こし、終わるまで待つ（出力はそのまま、終了コードも同じ）
fn launch_gui(g: gui::GuiServe) -> lensbench_core::Result<()> {
    let exe = std::env::current_exe()?;
    let path = exe.with_file_name(format!("lensbench-gui{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        return Err(format!(
            "serve --gui needs lensbench-gui next to {} (it opens the window)",
            exe.display()
        )
        .into());
    }
    let json = serde_json::to_string(&g).map_err(|e| e.to_string())?;
    // 標準入力はこの exe が持つパイプ（この exe が止められたら閉じて GUI も終わる）
    let mut child = std::process::Command::new(&path)
        .arg("--serve-json")
        .arg(json)
        .env(gui::PARENT_PIPE, "1")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(lensbench_core::Error::io_at(path.display()))?;
    let _keep = child.stdin.take();
    let st = child
        .wait()
        .map_err(lensbench_core::Error::io_at(path.display()))?;
    match st.code() {
        Some(0) => Ok(()),
        // GUI の側で誤りを出している（同じ終了コードで終わる）
        c => std::process::exit(c.unwrap_or(1)),
    }
}

#[test]
fn gui_is_only_for_local_unrestricted_serve() {
    let p = |a: &[&str]| crate::parse_cli(std::iter::once("lensbench").chain(a.iter().copied()));
    assert!(p(&["serve", "--gui", "--port", "0"]).is_ok());
    assert!(p(&["serve", "--gui", "--allow-remote"]).is_err());
    assert!(p(&["serve", "--gui", "--root", "."]).is_err());
}
