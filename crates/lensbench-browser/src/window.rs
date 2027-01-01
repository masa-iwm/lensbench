//! 子のプロセスの側: WebView2 の窓を 1 つ出し、ページの文字と落としたファイルを標準出力に書く

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::window::Window;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, GWL_STYLE, GW_HWNDNEXT, WS_POPUP,
};

use crate::place::{beside, Rect};

/// 窓の中の大きさ（拡大率 100 % のとき）
const SIZE: [f64; 2] = [1100.0, 850.0];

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

/// 子のプロセスの入口: `--webview URL --download-dir DIR [--title T] [--beside PID] [--hidden]`。
/// `--beside` は、そのプロセスの窓の左の端（補う欄がある所）を隠さない所に出す。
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
    let Some(url) = get("--webview").filter(|u| is_page(u)) else {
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
    let gui = get("--beside").and_then(|p| p.parse::<u32>().ok());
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
        .with_visible(false)
        .with_inner_size(LogicalSize::new(SIZE[0], SIZE[1]))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("cannot create the window: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    if !hidden {
        put_beside(&window, gui);
        window.set_visible(true);
        window.set_focus();
    }
    let dl2 = dl.clone();
    let shown = Rc::new(Cell::new(!hidden));
    let seen = shown.clone();
    let mut context = wry::WebContext::new(Some(data_dir()));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_initialization_script(SCRIPT)
        // ページから移る先は Web のページと、ページが作ったファイル（blob:、CAD のダウンロード）だけ。手元のファイルや
        // ほかのアプリの URL へは移らない
        .with_navigation_handler(|u| is_page(&u) || u.starts_with("blob:") || u == "about:blank")
        .with_ipc_handler(move |req: wry::http::Request<String>| {
            // ページのスクリプトも送れる口なので、親が読まない長さの物はここで捨てる
            if req.body().len() > crate::MAX_LINE / 2 {
                return;
            }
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
                if !shown.replace(true) {
                    put_beside(&window, gui);
                }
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

/// Web のページの URL か
fn is_page(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// プロセス `gui` の窓の横に置く（窓が見つからなければ、Windows の決めた所のまま）
fn put_beside(window: &Window, gui: Option<u32>) {
    let Some((area, main, scale)) = gui.and_then(front_window).and_then(room) else {
        return;
    };
    // 枠と題の行の分（画面の拡大率に合わせる）
    let (o, i, own) = (
        window.outer_size(),
        window.inner_size(),
        window.scale_factor(),
    );
    let trim = [
        f64::from(o.width.saturating_sub(i.width)) / own * scale,
        f64::from(o.height.saturating_sub(i.height)) / own * scale,
    ];
    let size = [0, 1].map(|k| SIZE[k] * scale + trim[k]);
    let r = beside(area, main, size, scale);
    // 拡大率の違う画面へ移ると大きさが変わるので、動かしてから大きさを決める
    window.set_outer_position(PhysicalPosition::new(r.left, r.top));
    window.set_inner_size(PhysicalSize::new(
        r.right - r.left - trim[0],
        r.bottom - r.top - trim[1],
    ));
}

/// プロセス `pid` の見えている窓のうち、いちばん前の物（本体より前に出る吹き出し・メニューは除く）
fn front_window(pid: u32) -> Option<HWND> {
    // SAFETY: 引数は null（画面の一番上の窓）でよい。返る値はポインタとして読まない
    let mut w = unsafe { GetTopWindow(std::ptr::null_mut()) };
    // たどる間に窓の順が替わっても終わるように、数を限る
    for _ in 0..10_000 {
        if w.is_null() {
            return None;
        }
        let mut of = 0_u32;
        // SAFETY: `of` は呼び出しの間生きている。w が消えていても、呼び出しは 0 を返すだけ
        let seen = unsafe {
            GetWindowThreadProcessId(w, &mut of);
            let popup = GetWindowLongW(w, GWL_STYLE) as u32 & WS_POPUP != 0;
            of == pid && !popup && IsWindowVisible(w) != 0 && IsIconic(w) == 0
        };
        if seen {
            return Some(w);
        }
        // SAFETY: w が消えていれば null が返る
        w = unsafe { GetWindow(w, GW_HWNDNEXT) };
    }
    None
}

fn rect(r: &RECT) -> Rect {
    Rect {
        left: r.left.into(),
        top: r.top.into(),
        right: r.right.into(),
        bottom: r.bottom.into(),
    }
}

/// 窓の四角
fn outer(w: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: `r` は呼び出しの間生きている。失敗すれば 0 が返る
    (unsafe { GetWindowRect(w, &mut r) } != 0).then(|| rect(&r))
}

/// 窓 `w` のある画面の作業領域（タスクバーを除く）・窓の四角・拡大率
fn room(w: HWND) -> Option<(Rect, Rect, f64)> {
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `m` は大きさを入れてあり、呼び出しの間生きている。失敗すれば 0 が返る
    let (ok, dpi) = unsafe {
        let screen = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        (GetMonitorInfoW(screen, &mut m) != 0, GetDpiForWindow(w))
    };
    let scale = f64::from(dpi.max(96)) / 96.0;
    ok.then_some((rect(&m.rcWork), outer(w)?, scale))
}
