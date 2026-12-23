//! panic の文と、Web 版の panic の記録（画面のページと計算の Web Worker で同じ物を使う）

use std::panic::PanicHookInfo;

/// panic の文と場所（`文（file:line）`）
pub fn text(info: &PanicHookInfo<'_>) -> String {
    let msg = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".into());
    match info.location() {
        Some(l) => format!("{msg}（{}:{}）", l.file(), l.line()),
        None => msg,
    }
}

/// Web 版: panic をブラウザのコンソールに出す（場所つき）。起動時に一度呼ぶ
#[cfg(target_arch = "wasm32")]
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        let t = text(info);
        lensbench_engine::note_panic(&t);
        web_sys::console::error_1(&format!("lensbench panic: {t}").into());
    }));
}
