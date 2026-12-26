//! 印刷のページを開く（中身は `lensbench_gui_model::print`。アプリ版は既定のブラウザで、Web 版は新しいタブで）

/// Web 版の印刷の blob URL を放すまでの時間 [ms]
#[cfg(target_arch = "wasm32")]
const REVOKE_MS: i32 = 60_000;

/// 印刷の HTML をブラウザで開く（アプリ版は一時フォルダに書く）。開いたファイル（Web 版は None）
pub(crate) fn open(
    ctx: &egui::Context,
    cmd: &str,
    html: String,
) -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let p = lensbench_gui_model::print::write(cmd, &html)?;
        ctx.open_url(egui::OpenUrl::new_tab(
            lensbench_gui_model::print::file_url(&p),
        ));
        Ok(Some(p))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (ctx, cmd);
        let run = || -> Option<()> {
            let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(&html));
            let opts = web_sys::BlobPropertyBag::new();
            opts.set_type("text/html");
            let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).ok()?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
            let Some(win) = web_sys::window() else {
                let _ = web_sys::Url::revoke_object_url(&url);
                return None;
            };
            let opened = win.open_with_url_and_target(&url, "_blank").ok().flatten();
            if opened.is_none() {
                let _ = web_sys::Url::revoke_object_url(&url);
                return None;
            }
            // 開いた窓が読み終えた後に URL を放す（すぐ放すと読み込みが間に合わないことがある）
            use wasm_bindgen::JsCast;
            let u = url.clone();
            let f = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::Url::revoke_object_url(&u);
            });
            let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                f.unchecked_ref(),
                REVOKE_MS,
            );
            Some(())
        };
        run().map(|_| None).ok_or_else(|| {
            lensbench_gui_base::i18n::tr(
                "The browser did not open the print page (pop-ups blocked?)",
            )
            .to_string()
        })
    }
}
