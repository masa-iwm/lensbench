//! 品ページを開くアプリ内のブラウザ（Windows の WebView2）。GUI とは別のプロセス
//! （この exe を `--webview` で起こしたもの）で動かし、ページの文字・落としたファイルを 1 行 1 つの JSON で
//! 標準出力に書く（[`Child`] が読む）。
//!
//! 開くのはユーザーが選んだ品の 1 ページだけ。ページの文字はページの中で読むだけで、裏でほかのページを
//! 取りに行かない。ボットの判定・captcha はそのままユーザーに見せる（回避しない）。

use std::io::{BufRead, Write};
use std::path::PathBuf;

use lensbench_gui_model::catalog::auto_fill::{Page, PageMsg};
use lensbench_gui_model::catalog::LensRow;

#[cfg(any(test, all(windows, feature = "webview")))]
mod place;
#[cfg(all(windows, feature = "webview"))]
mod window;
#[cfg(all(windows, feature = "webview"))]
use window::run;

/// この組みにアプリ内のブラウザがあるか（Windows だけ）
pub const AVAILABLE: bool = cfg!(all(windows, feature = "webview"));

/// `--webview` で起こされた子のプロセスなら、窓が閉じるまで動かして終わりの値を返す。exe の `main` の始めに呼ぶ
pub fn child_main() -> Option<std::process::ExitCode> {
    #[cfg(all(windows, feature = "webview"))]
    {
        let a: Vec<String> = std::env::args().collect();
        (a.get(1).map(String::as_str) == Some("--webview")).then(|| run(&a))
    }
    #[cfg(not(all(windows, feature = "webview")))]
    None
}

/// 品 `r` のページを開く（`hidden` は見せずに）。落とすファイルは品ごとの一時フォルダへ
pub fn open_part(r: &LensRow, hidden: bool) -> Result<Box<dyn Page>, String> {
    let ok = |c: char| c.is_alphanumeric() || c == '-';
    let safe = r.part.replace(|c| !ok(c), "_");
    let dl = std::env::temp_dir().join("lensbench-gui").join("downloads");
    let title = format!("{} {} — lensbench", r.vendor, r.part);
    Ok(Box::new(Child::spawn(
        r.url(),
        &title,
        &dl.join(safe),
        hidden,
    )?))
}

/// 開いている品ページの窓（子のプロセス）。落とすと窓も閉じる
pub struct Child {
    proc: std::process::Child,
    rx: std::sync::mpsc::Receiver<PageMsg>,
}

impl Child {
    /// この exe を `--webview` で起こす
    pub fn spawn(
        url: &str,
        title: &str,
        download_dir: &std::path::Path,
        hidden: bool,
    ) -> Result<Child, String> {
        use std::process::{Command, Stdio};
        if !AVAILABLE {
            return Err("no in-app browser in this build".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut proc = Command::new(exe)
            .arg("--webview")
            .arg(url)
            .arg("--download-dir")
            .arg(download_dir)
            .arg("--title")
            .arg(title)
            .arg("--beside")
            .arg(std::process::id().to_string())
            .args(hidden.then_some("--hidden"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let out = proc.stdout.take().ok_or("no standard output")?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                let m = match v["type"].as_str() {
                    Some("page") => PageMsg::Text {
                        url: s("url"),
                        text: s("text"),
                    },
                    Some("download") => {
                        let path = v["path"].as_str().filter(|_| v["ok"] == true);
                        PageMsg::Download(path.map(PathBuf::from))
                    }
                    _ => continue,
                };
                if tx.send(m).is_err() {
                    return;
                }
            }
            let _ = tx.send(PageMsg::Closed);
        });
        Ok(Child { proc, rx })
    }
}

impl Page for Child {
    fn show(&mut self) {
        if let Some(i) = self.proc.stdin.as_mut() {
            let _ = writeln!(i, "show");
            let _ = i.flush();
        }
    }

    fn poll(&mut self) -> Vec<PageMsg> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
}
