//! カタログの品の詳しい形（公式の STEP）を 1 件だけ取る。
//!
//! 品の一覧で選んだ品に `cad.step` があれば「詳しい形（STEP）を取る」ボタンを出し、押したときにその 1 ファイルだけを
//! 下書きの Worker の serve の `cad_step` で取る（画面は計算・取得のクレートを呼ばない）。キャッシュは設定のフォルダの
//! `cad`。取れたら簡易外形との食い違いを示し、取れなければ品ページのリンクを出す（表示は簡易外形のまま）。
//! Web 版は配布元からは取れない（CORS）。共有の置き場（[`set_web_store`]、同じサイトの口）があればそこから取り、
//! 置き場（vfs）の `/cad` に入れてから `cad_step` で測る（計算の Web Worker にも写り、詳しい形の描画に使う）。

use egui::{RichText, Ui};
#[cfg(target_arch = "wasm32")]
use lensbench_core::LockExt;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_model::catalog::cad;
use lensbench_gui_model::catalog::LensRow;

/// キャッシュのフォルダを設定のフォルダの `cad` に決める（起動時に 1 回。無ければ CLI と同じ既定の場所）。
/// 系を開くとき（詳しい形の描画）と `cad_step` は同じキャッシュを見る
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_cad_dir(settings_dir: Option<std::path::PathBuf>) {
    if let Some(d) = settings_dir {
        lensbench_cad::set_cad_cache_dir(d.join("cad"));
    }
}

/// Web 版の共有の置き場の URL（例 `/cad`。別の入口が [`crate::set_web_cad_store`] で決める）
#[cfg(target_arch = "wasm32")]
static WEB_STORE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(target_arch = "wasm32")]
pub(crate) fn set_web_store(url: Option<String>) {
    *WEB_STORE.lock_ok() = url.filter(|u| !u.trim().is_empty());
}

#[cfg(target_arch = "wasm32")]
fn web_store() -> Option<String> {
    WEB_STORE.lock_ok().clone()
}

/// `AbortSignal.timeout(ms)`（無いブラウザなら None）
#[cfg(target_arch = "wasm32")]
fn abort_after(g: &wasm_bindgen::JsValue, ms: f64) -> Option<wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    let class = js_sys::Reflect::get(g, &"AbortSignal".into()).ok()?;
    let f = js_sys::Reflect::get(&class, &"timeout".into()).ok()?;
    let f: js_sys::Function = f.dyn_into().ok()?;
    f.call1(&class, &ms.into()).ok()
}

/// Web 版: 置き場から品の STEP を取って vfs のキャッシュに入れる（キャッシュにあれば取らない）。簡易外形との照合は、
/// 品の載ったカタログを持つ下書きの Worker の `cad_step` で行う（画面はメーカーのデータを持たない）。
/// 置き場から取ったら true。step は品の `cad.step`（一覧の行にある。キャッシュのファイル名に使う）
#[cfg(target_arch = "wasm32")]
async fn web_fetch(store: String, name: String, step: String) -> Result<bool, String> {
    use js_sys::{Function, Promise, Reflect};
    use lensbench_cad::{cad_cache_dir, cad_cache_find, cad_cache_path};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let found = cad_cache_find(&cad_cache_dir(), &name, &step);
    let cached = found.is_some();
    let path = found.unwrap_or_else(|| cad_cache_path(&cad_cache_dir(), &name, &step));
    if !cached {
        // 置き場の鍵はキャッシュのファイル名から .gz を除いたもの
        let key = path
            .file_name()
            .map(|f| f.to_string_lossy().trim_end_matches(".gz").to_string())
            .unwrap_or_default();
        let url = format!("{}/{}", store.trim_end_matches('/'), key);
        let js = |e: wasm_bindgen::JsValue| {
            trf("Cannot read the store ({}): {}", &[&url, &format!("{e:?}")])
        };
        let g = js_sys::global();
        let f: Function = Reflect::get(&g, &"fetch".into())
            .map_err(js)?
            .dyn_into()
            .map_err(js)?;
        // 黙っている置き場をいつまでも待たない（ネイティブの全体の限りと同じ）
        let init = js_sys::Object::new();
        if let Some(signal) = abort_after(&g, 120_000.0) {
            Reflect::set(&init, &"signal".into(), &signal).map_err(js)?;
        }
        let p: Promise = f
            .call2(&g, &url.as_str().into(), &init)
            .map_err(js)?
            .dyn_into()
            .map_err(js)?;
        let r = JsFuture::from(p).await.map_err(js)?;
        let st = Reflect::get(&r, &"status".into())
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as u32;
        if st == 404 {
            return Err(tr(
                "This item's STEP is not in the store (fetching it in the desktop app uploads it)",
            )
            .to_string());
        }
        if st != 200 {
            return Err(trf("Cannot read the store ({}): {}", &[&st, &url]));
        }
        let ab: Function = Reflect::get(&r, &"arrayBuffer".into())
            .map_err(js)?
            .dyn_into()
            .map_err(js)?;
        let p: Promise = ab.call0(&r).map_err(js)?.dyn_into().map_err(js)?;
        let buf = JsFuture::from(p).await.map_err(js)?;
        // 置き場の STEP は gzip（展開してから STEP か確かめる）
        let b = lensbench_cad::detail::gunzip(js_sys::Uint8Array::new(&buf).to_vec(), 512 << 20)
            .map_err(|e| format!("{e}: {url}"))?;
        let head = String::from_utf8_lossy(&b[..b.len().min(256)]).to_ascii_uppercase();
        if !head
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with("ISO-10303-21")
        {
            return Err(trf("The stored file is not STEP: {}", &[&url]));
        }
        lensbench_core::vfs::write(&path, lensbench_cad::detail::gzip(&b))
            .map_err(|e| e.to_string())?;
    }
    Ok(!cached)
}

/// 品の取得の状態
#[derive(Debug, Clone)]
pub(crate) enum CadState {
    /// 取っている（頼んだときの画面の時計 [s]）
    Pending(f64),
    /// serve の `cad_step` と同じ結果
    Done(Value),
    Failed(String),
}

/// 品ごとの取得の状態（鍵はカタログのファイルと品の名前）
#[derive(Default)]
pub(crate) struct CadFetcher {
    pub state: HashMap<(String, String), CadState>,
    /// 下書きの Worker に頼む `cad_step` の params。[`CadFetcher::take_calls`] で出す
    calls: Vec<Value>,
    /// 置き場から取ってキャッシュに入れた品（Web 版。`cad_step` はキャッシュから測るので、結果の source を直す）
    from_store: HashSet<(String, String)>,
    /// Web 版: 置き場から取り終えた品（取れなければ理由）
    #[cfg(target_arch = "wasm32")]
    fetched: Fetched,
}

#[cfg(target_arch = "wasm32")]
type Fetched = std::sync::Arc<std::sync::Mutex<Vec<((String, String), Result<bool, String>)>>>;

impl CadFetcher {
    /// 下書きの Worker に頼む `cad_step` の params。毎フレーム呼ぶ（Web 版は置き場から取り終えた品の分も）
    pub(crate) fn take_calls(&mut self) -> Vec<Value> {
        #[cfg(target_arch = "wasm32")]
        for (key, r) in std::mem::take(&mut *self.fetched.lock_ok()) {
            match r {
                Ok(stored) => {
                    if stored {
                        self.from_store.insert(key.clone());
                    }
                    self.calls.push(cad::call_of(&key));
                }
                Err(e) => {
                    self.state.insert(key, CadState::Failed(e));
                }
            }
        }
        std::mem::take(&mut self.calls)
    }

    /// `cad_step` の結果（下書きの Worker）を受け取る
    pub(crate) fn answered(&mut self, params: &Value, r: Result<&Value, &str>) {
        let Some(key) = cad::key_in(params) else {
            return;
        };
        let s = match r {
            Ok(v) => {
                let mut v = v.clone();
                if self.from_store.remove(&key) {
                    v["source"] = Value::from("store");
                }
                CadState::Done(v)
            }
            Err(e) => CadState::Failed(e.to_string()),
        };
        self.state.insert(key, s);
    }

    /// 選んだ品の 1 件だけを取る（Web 版は先に置き場から非同期に取ってキャッシュに入れる）
    /// step は品の `cad.step`
    #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
    fn start(&mut self, ctx: &egui::Context, key: (String, String), step: String) {
        if matches!(self.state.get(&key), Some(CadState::Pending(_))) {
            return;
        }
        let now = ctx.input(|i| i.time);
        self.state.insert(key.clone(), CadState::Pending(now));
        #[cfg(not(target_arch = "wasm32"))]
        self.calls.push(cad::call_of(&key));
        #[cfg(target_arch = "wasm32")]
        {
            let Some(store) = web_store() else {
                self.state
                    .insert(key, CadState::Failed(tr("No store is set").to_string()));
                return;
            };
            let (out, ctx) = (self.fetched.clone(), ctx.clone());
            wasm_bindgen_futures::spawn_local(async move {
                let r = web_fetch(store, key.1.clone(), step).await;
                out.lock_ok().push((key, r));
                ctx.request_repaint();
            });
        }
    }

    /// 品の CAD の欄: STEP を取るボタン・結果と、図面（PDF）のリンク。CAD の URL の無い品は何も出さない
    pub(crate) fn ui(&mut self, ui: &mut Ui, r: &LensRow) {
        #[cfg(not(target_arch = "wasm32"))]
        let store = lensbench_cad::store().is_some();
        #[cfg(target_arch = "wasm32")]
        let store = web_store().is_some();
        let Some(cad::Links {
            step,
            pdf,
            from_store,
        }) = cad::links(r, store)
        else {
            return;
        };
        // 折り返さない（カタログの詳細の横スクロールの行の中で、折り返すと見えない所に縦に積まれて行が高くなる）
        ui.horizontal(|ui| {
            if !pdf.is_empty() {
                ui.add(
                    egui::Hyperlink::from_label_and_url(tr("📄 Drawing (PDF)"), pdf.as_str())
                        .open_in_new_tab(true),
                );
            }
            if step.is_empty() && !from_store {
                return;
            }
            #[cfg(target_arch = "wasm32")]
            if !step.is_empty() {
                ui.add(
                    egui::Hyperlink::from_label_and_url(tr("STEP (official)"), step.as_str())
                        .open_in_new_tab(true),
                );
            }
            if !from_store && cfg!(target_arch = "wasm32") {
                return;
            }
            if let Some(key) = cad::key_of(r) {
                let st = self.state.get(&key).cloned();
                match st {
                    Some(CadState::Pending(since)) => {
                        ui.spinner();
                        let s = (ui.input(|i| i.time) - since).max(0.0) as u64;
                        ui.label(trf("Fetching the STEP… {} s", &[&s]))
                            .on_hover_text(tr(
                                "Stops with a message when the store or the vendor does not answer",
                            ));
                    }
                    _ => {
                        if ui
                            .button(tr("📥 Fetch detailed shape (STEP)"))
                            .on_hover_text(cad::fetch_hint(&step))
                            .clicked()
                        {
                            self.start(ui.ctx(), key.clone(), step.clone());
                        }
                    }
                }
            }
        });
        if let Some(st) = cad::key_of(r).and_then(|k| self.state.get(&k)) {
            match st {
                CadState::Pending(_) => {}
                CadState::Done(v) => {
                    let path = v["path"].as_str().unwrap_or("");
                    let l = ui
                        .label(cad::path_line(v))
                        .on_hover_text(tr("Right-click to copy the path"));
                    lensbench_gui_kit::widgets::menu::context_menu(&l, |ui| {
                        if ui.button(tr("Copy path")).clicked() {
                            ui.ctx().copy_text(path.to_string());
                            ui.close();
                        }
                    });
                    for l in cad::lines(v) {
                        ui.label(match l.warn {
                            true => RichText::new(l.text).color(ui.visuals().warn_fg_color),
                            false => RichText::new(l.text),
                        });
                    }
                }
                CadState::Failed(e) => {
                    ui.label(RichText::new(cad::failed_text(e)).color(ui.visuals().warn_fg_color));
                    if !r.url().is_empty() {
                        ui.add(
                            egui::Hyperlink::from_label_and_url(
                                tr("Open the product page"),
                                r.url(),
                            )
                            .open_in_new_tab(true),
                        );
                    }
                }
            }
        }
    }
}
