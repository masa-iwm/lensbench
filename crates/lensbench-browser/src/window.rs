//! 子のプロセスの側: WebView2 の窓を 1 つ出し、ページの文字と落としたファイルを標準出力に書く

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// ページの文字を GUI へ送るスクリプト（読み込み時と、表が後から描かれるページのため 2 秒ごと。変わったときだけ）
const SCRIPT: &str = r#"(function () {
  var last = '';
  function send() {
    try {
      var t = document.body ? document.body.innerText : '';
      if (t && t !== last) {
        last = t;
        window.ipc.postMessage(JSON.stringify({ url: location.href, text: t.slice(0, 4000000) }));
      }
    } catch (e) {}
  }
  window.addEventListener('load', send);
  setInterval(send, 2000);
})();"#;

/// 標準入力から窓へ
enum Order {
    /// 窓を見せる（`show`）
    Show,
    /// 終わる（標準入力が閉じた: 親が終わった・落ちた）
    Quit,
}

/// WebView2 がデータ（クッキー・キャッシュ）を置くフォルダ。決めないと exe の隣になり、書けない所（Program Files など）に
/// 置いた exe では窓を作れない
fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("lensbench")
        .join("webview")
}

/// 子のプロセスの入口: `--webview URL --download-dir DIR [--title T] [--hidden]`。
/// `--hidden` は窓を見せずに開き、標準入力に `show` が来たら見せる（行を選んだときの裏の読み取り）。
/// 見せるまでは、ページが始めたダウンロードを断る
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    use std::io::Write;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;
    let get = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let Some(url) =
        get("--webview").filter(|u| u.starts_with("https://") || u.starts_with("http://"))
    else {
        eprintln!("--webview needs an http(s) URL");
        return std::process::ExitCode::FAILURE;
    };
    let dl = get("--download-dir")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let title = get("--title").unwrap_or_else(|| "lensbench".into());
    let out = |v: serde_json::Value| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    let hidden = args.iter().any(|a| a == "--hidden");
    let event_loop = EventLoopBuilder::<Order>::with_user_event().build();
    // 標準入力の `show` で窓を見せる（親が閉じたら終わる）
    let proxy = event_loop.create_proxy();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim() == "show" && proxy.send_event(Order::Show).is_err() {
                return;
            }
        }
        let _ = proxy.send_event(Order::Quit);
    });
    let window = match WindowBuilder::new()
        .with_title(title)
        .with_visible(!hidden)
        .with_inner_size(tao::dpi::LogicalSize::new(1100.0, 850.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("cannot create the window: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let dl2 = dl.clone();
    let shown = Rc::new(Cell::new(!hidden));
    let seen = shown.clone();
    let mut context = wry::WebContext::new(Some(data_dir()));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_initialization_script(SCRIPT)
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(req.body()) {
                out(serde_json::json!({ "type": "page", "url": v["url"], "text": v["text"] }));
            }
        })
        .with_download_started_handler(move |_url: String, path: &mut PathBuf| {
            if !seen.get() {
                return false;
            }
            // 落とすファイルは決めたフォルダへ（名前はブラウザの決めたもの）
            let name = path
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_else(|| "download".into());
            let _ = std::fs::create_dir_all(&dl2);
            *path = dl2.join(name);
            true
        })
        .with_download_completed_handler(move |url: String, path: Option<PathBuf>, ok: bool| {
            out(serde_json::json!({
                "type": "download", "url": url, "ok": ok,
                "path": path.map(|p| p.display().to_string()),
            }));
        })
        .build(&window);
    let webview = match webview {
        Ok(w) => w,
        Err(e) => {
            eprintln!("cannot create the WebView (WebView2 Runtime is required): {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    event_loop.run(move |event, _, flow| {
        let _ = &webview;
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Order::Show) => {
                shown.set(true);
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(Order::Quit)
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}
