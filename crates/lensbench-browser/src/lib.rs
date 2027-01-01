//! 品ページを開くアプリ内のブラウザ（Windows の WebView2）。GUI とは別のプロセス
//! （この exe を `--webview` で起こしたもの）で動かし、ページの文字・落としたファイルを 1 行 1 つの JSON で
//! 標準出力に書く（[`Child`] が読む）。
//!
//! 開くのはユーザーが選んだ品の 1 ページだけ。ページの文字はページの中で読むだけで、裏でほかのページを
//! 取りに行かない。ボットの判定・captcha はそのままユーザーに見せる（回避しない）。

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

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

/// 子が書く 1 行の長さの上限 [バイト]（ページの文字は 400 万字まで。ページは、それより長い物も送れる）
const MAX_LINE: usize = 32 << 20;

/// r の次の 1 行（終わりなら None）。[`MAX_LINE`] より長い行は、溜めずに空の行にする
fn next_line(r: &mut impl BufRead, max: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut long = false;
    loop {
        let buf = r.fill_buf()?;
        if buf.is_empty() {
            return Ok((long || !line.is_empty()).then_some(line));
        }
        let end = buf.iter().position(|b| *b == b'\n');
        let part = &buf[..end.unwrap_or(buf.len())];
        long |= line.len() + part.len() > max;
        if long {
            line = Vec::new();
        } else {
            line.extend_from_slice(part);
        }
        let n = part.len() + usize::from(end.is_some());
        r.consume(n);
        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

/// 落としたファイルを残す時間（窓を開くときに、これより古い物を消す）
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

/// 落としたファイルのフォルダ `dir`（`<品>/<ファイル>`）のうち、[`KEEP`] より前に書いた物と、空に
/// なったフォルダを消す（消せない物はそのまま）
fn prune(dir: &Path) {
    let list = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten();
    for part in list(dir) {
        for f in list(&part.path()) {
            let age = (f.metadata().and_then(|m| m.modified()).ok()).and_then(|t| t.elapsed().ok());
            if age.is_some_and(|a| a > KEEP) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        // 中が残っていれば消えない
        let _ = std::fs::remove_dir(part.path());
    }
}

/// 品 `r` のページを開く（`hidden` は見せずに）。落とすファイルは品ごとの一時フォルダへ
pub fn open_part(r: &LensRow, hidden: bool) -> Result<Box<dyn Page>, String> {
    let ok = |c: char| c.is_alphanumeric() || c == '-';
    let safe = r.part.replace(|c| !ok(c), "_");
    let dl = std::env::temp_dir().join("lensbench-gui").join("downloads");
    static PRUNED: std::sync::Once = std::sync::Once::new();
    PRUNED.call_once(|| prune(&dl));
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
    /// 落とすときに取り出す
    proc: Option<std::process::Child>,
    rx: std::sync::mpsc::Receiver<PageMsg>,
}

impl Child {
    /// この exe を `--webview` で起こす
    pub fn spawn(
        url: &str,
        title: &str,
        download_dir: &Path,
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
            let mut out = std::io::BufReader::new(out);
            while let Ok(Some(line)) = next_line(&mut out, MAX_LINE) {
                let Ok(v) = serde_json::from_slice::<serde_json::Value>(&line) else {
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
        Ok(Child {
            proc: Some(proc),
            rx,
        })
    }
}

impl Page for Child {
    fn show(&mut self) {
        if let Some(i) = self.proc.as_mut().and_then(|p| p.stdin.as_mut()) {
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
        // 画面を待たせないように、止まるのは裏で待つ（待つ間にこちらが終わっても、標準入力が閉じて子は終わる）
        if let Some(p) = self.proc.take() {
            std::thread::spawn(move || stop(p));
        }
    }
}

/// 子を止める。標準入力を閉じて子に自分で終わらせ（WebView2 がデータのフォルダを片付けられるように）、終わらなければ止める
fn stop(mut p: std::process::Child) {
    drop(p.stdin.take());
    for _ in 0..30 {
        if !matches!(p.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = p.kill();
    let _ = p.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 長すぎる行は溜めずに飛ばし、次の行から続ける
    #[test]
    fn long_lines_are_skipped() {
        let text = format!("ab\n{}\ncd\n\nef", "x".repeat(100));
        let mut r = std::io::BufReader::with_capacity(7, text.as_bytes());
        let got: Vec<Vec<u8>> = std::iter::from_fn(|| next_line(&mut r, 10).unwrap()).collect();
        assert_eq!(got, [&b"ab"[..], b"", b"cd", b"", b"ef"]);
    }

    /// 古いファイルと、空になった品のフォルダだけが消える
    #[test]
    fn old_downloads_are_removed() {
        let root = std::env::temp_dir().join(format!("lb-browser-dl-{}", std::process::id()));
        let now = std::time::SystemTime::now();
        for (f, days) in [("a/old.stp", 8), ("b/old.stp", 8), ("b/new.stp", 1)] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let t = now - Duration::from_secs(days * 24 * 3600);
            std::fs::File::create(p).unwrap().set_modified(t).unwrap();
        }
        prune(&root);
        assert!(!root.join("a").exists() && !root.join("b/old.stp").exists());
        assert!(root.join("b/new.stp").exists());
        prune(&root.join("none"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 子は、標準入力が閉じれば自分で終わる（止められずに）
    #[cfg(unix)]
    #[test]
    fn a_child_ends_by_itself() {
        use std::process::{Command, Stdio};
        let f = std::env::temp_dir().join(format!("lb-browser-end-{}", std::process::id()));
        let p = Command::new("sh")
            .args(["-c", "cat; echo done > \"$0\""])
            .arg(&f)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        stop(p);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "done\n");
        std::fs::remove_file(f).unwrap();
    }
}
