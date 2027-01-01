//! Web 版: 読み込んだファイル・ユーザーカタログをブラウザ（IndexedDB）に残す。
//!
//! 置き場（[`lensbench_core::vfs`]）のうち [`KEEP`] の下のファイルを、書いた・消したらすぐ IndexedDB に写し
//! （[`flush`]、毎フレーム。写せなかったら [`take_error`] と [`troubles`] が画面に知らせる）、ページを開き直したら起動の前に置き場へ戻す（[`restore`]）。
//! 設定（フォルダ・最近のファイル・並び）は eframe がブラウザの localStorage に残す。

use crate::keep_queue::{Changes, Job, KeepQueue};
use lensbench_core::vfs::sync;
use lensbench_gui_base::browser_files::Places;
use lensbench_gui_base::i18n::trf;
use std::cell::RefCell;
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

/// 残すフォルダ（読み込んだファイルとユーザーカタログ）
pub const KEEP: [&str; 2] = ["/uploads/", "/user/"];

/// ユーザーカタログを置くフォルダ（レンズのフォルダにも入れる）
pub const USER_CATALOGS: &str = "/user/catalogs";

#[wasm_bindgen(inline_js = r#"
const DB = "lensbench", ST = "files";
let db = null;
function open() {
  if (db) return db;
  db = new Promise((res, rej) => {
    const q = indexedDB.open(DB, 1);
    q.onupgradeneeded = () => q.result.createObjectStore(ST);
    q.onsuccess = () => res(q.result);
    q.onerror = () => rej(q.error);
  });
  // 開けなかったら、次に使うときに開き直す
  db.catch(() => { db = null; });
  return db;
}
function done(t) {
  return new Promise((res, rej) => { t.oncomplete = res; t.onerror = t.onabort = () => rej(t.error); });
}
export async function store_load() {
  // 消されにくくする（ブラウザが認めたときだけ）
  try { await navigator.storage?.persist?.(); } catch (_) {}
  const d = await open();
  const t = d.transaction(ST, "readonly");
  const out = [];
  await new Promise((res, rej) => {
    const c = t.objectStore(ST).openCursor();
    c.onsuccess = () => {
      const x = c.result;
      if (!x) return res();
      out.push([x.key, new Uint8Array(x.value)]);
      x.continue();
    };
    c.onerror = () => rej(c.error);
  });
  return out;
}
// 1 つずつ別に写す（大きくて入らないファイルがあっても、ほかは残る）。写せなかった [名前, 理由] の並び
export async function store_put(changes) {
  const bad = [];
  for (const [k, v] of changes) {
    try {
      const d = await open();
      const t = d.transaction(ST, "readwrite");
      const end = done(t);
      const s = t.objectStore(ST);
      v ? s.put(v, k) : s.delete(k);
      await end;
    } catch (e) { bad.push([k, why(e)]); }
  }
  return bad;
}
function why(e) { return String(e?.message || e?.name || e); }
export async function store_clear() {
  const d = await open();
  const t = d.transaction(ST, "readwrite");
  t.objectStore(ST).clear();
  await done(t);
}
export function store_why(e) { return why(e); }
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn store_load() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn store_put(changes: js_sys::Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn store_clear() -> Result<(), JsValue>;
    fn store_why(e: &JsValue) -> String;
}

thread_local! {
    /// 写しの順番
    static QUEUE: RefCell<KeepQueue> = RefCell::default();
    /// 画面にまだ知らせていない誤り
    static ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// 残したファイルを読めなかった・消せなかった誤り（全部を消せるまで続く）
    static BROKEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 前の呼び出しから後に、ブラウザに残せなかった・消せなかった・読めなかったこと（画面の下の行に出す）
pub fn take_error() -> Option<String> {
    ERROR.with(|e| e.borrow_mut().take())
}

/// 今も続いている、ブラウザに残すファイルの困りごと（下の行の文は次の知らせで替わるので、注意の一覧に出し続ける）
pub fn troubles() -> Vec<String> {
    let broken = BROKEN.with(|b| b.borrow().clone());
    broken.into_iter().chain(unkept()).collect()
}

/// 残せていないファイルの文
fn unkept() -> Option<String> {
    QUEUE.with(|q| {
        let q = q.borrow();
        let (p, why) = q.failed().first_key_value()?;
        let name = lensbench_gui_base::browser_files::name_only(p);
        Some(trf(
            "Could not keep {} file(s) in the browser ({}): {}. Closing the page loses them, so save them elsewhere",
            // ブラウザの文は句点で終わることがある
            &[&q.failed().len(), &name, &why.trim_end_matches('.')],
        ))
    })
}

fn tell(text: String) {
    ERROR.with(|e| *e.borrow_mut() = Some(text));
}

fn broken(text: String) {
    BROKEN.with(|b| *b.borrow_mut() = Some(text.clone()));
    tell(text);
}

fn kept(p: &str) -> bool {
    KEEP.iter().any(|k| p.starts_with(k))
}

/// 計算の側（Web Worker）だけが持つフォルダ（別の入口が束で配るメーカーのデータなど）。画面の置き場には無いので、
/// 画面で有無を調べると無いことになる
static WORKER_DIRS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// 計算の側だけが持つフォルダを決める（起動の前に 1 回）
pub fn set_worker_dirs(dirs: Vec<String>) {
    use lensbench_core::sync::LockExt;
    *WORKER_DIRS.lock_ok() = dirs;
}

/// d は計算の側だけが持つフォルダか
pub fn worker_has(d: &str) -> bool {
    use lensbench_core::sync::LockExt;
    WORKER_DIRS.lock_ok().iter().any(|w| w == d)
}

/// ブラウザに残したファイルを置き場に戻す（起動の前に 1 回）。戻したファイルの数
pub async fn restore() -> usize {
    let n = match store_load().await {
        Ok(v) => {
            let a: js_sys::Array = v.unchecked_into();
            let mut n = 0;
            for e in a.iter() {
                let e: js_sys::Array = e.unchecked_into();
                let (Some(k), b) = (
                    e.get(0).as_string(),
                    e.get(1).unchecked_into::<js_sys::Uint8Array>(),
                ) else {
                    continue;
                };
                if kept(&k) && lensbench_core::vfs::write(&k, b.to_vec()).is_ok() {
                    n += 1;
                }
            }
            n
        }
        Err(e) => {
            broken(trf(
                "Could not read the files kept in the browser: {}",
                &[&store_why(&e)],
            ));
            0
        }
    };
    QUEUE.with(|q| q.borrow_mut().start(sync::seq()));
    n
}

/// 前の呼び出しから後に書いた・消した [`KEEP`] の下のファイルを IndexedDB に写す（毎フレーム呼ぶ）。裏で回り、
/// 前の分が終わるまで次は始めない。終わったら wake を呼ぶ（画面を描き直して、結果を知らせ、待っている次を始める）
pub fn flush(wake: impl FnOnce() + 'static) {
    match QUEUE.with(|q| q.borrow_mut().next(sync::seq(), changes)) {
        None => {}
        Some(Job::Clear) => wasm_bindgen_futures::spawn_local(async {
            match store_clear().await {
                Ok(()) => BROKEN.with(|b| *b.borrow_mut() = None),
                Err(e) => broken(trf(
                    "Could not delete the files kept in the browser: {}",
                    &[&store_why(&e)],
                )),
            }
            QUEUE.with(|q| q.borrow_mut().clear_done());
            wake();
        }),
        Some(Job::Put { mut files, again }) => {
            for p in again {
                let b = lensbench_core::vfs::read(&p).ok();
                files.insert(p, b);
            }
            wasm_bindgen_futures::spawn_local(async move {
                let bad = put(files).await;
                QUEUE.with(|q| q.borrow_mut().put_done(bad));
                if let Some(t) = unkept() {
                    tell(t);
                }
                wake();
            });
        }
    }
}

/// 版 since より後に変わった、残すファイル
fn changes(since: u64) -> Changes {
    let new = sync::changes_since(since).into_iter();
    new.filter(|c| kept(&c.0)).map(|(p, b, _)| (p, b)).collect()
}

/// 写す。写せなかったファイルと理由
async fn put(files: Changes) -> BTreeMap<String, String> {
    let list = js_sys::Array::new();
    let names: Vec<String> = files.keys().cloned().collect();
    for (p, b) in files {
        let v = b.map_or(JsValue::NULL, |b| js_sys::Uint8Array::from(&b[..]).into());
        list.push(&js_sys::Array::of2(&p.into(), &v));
    }
    let text = |a: &js_sys::Array, i| a.get(i).as_string().unwrap_or_default();
    match store_put(list).await {
        Ok(bad) => (bad.unchecked_into::<js_sys::Array>().iter())
            .map(|b| b.unchecked_into::<js_sys::Array>())
            .map(|b| (text(&b, 0), text(&b, 1)))
            .collect(),
        Err(e) => names.into_iter().map(|p| (p, store_why(&e))).collect(),
    }
}

/// ダウンロードの置き場（[`Places::downloads`]）に書かれたファイルを、ブラウザのダウンロードにして置き場から消す（毎フレーム呼ぶ）
pub fn downloads() {
    let Ok(files) = lensbench_core::vfs::read_dir(Places::default().downloads()) else {
        return;
    };
    for p in files {
        // 書きかけ（別の名前に書いてから置き換える）は待つ
        if p.extension().is_some_and(|e| e == "tmp") || !lensbench_core::vfs::is_file(&p) {
            continue;
        }
        let Ok(b) = lensbench_core::vfs::read(&p) else {
            continue;
        };
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "lensbench".into());
        download(&name, &b);
        let _ = lensbench_core::vfs::remove_file(&p);
    }
}

/// バイト列をブラウザのダウンロードにする（Blob の URL を a 要素で開く）
fn download(name: &str, b: &[u8]) {
    let run = || -> Option<()> {
        let arr = js_sys::Uint8Array::from(b);
        let parts = js_sys::Array::of1(&arr);
        let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).ok()?;
        let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
        let doc = web_sys::window()?.document()?;
        let a: web_sys::HtmlAnchorElement = doc.create_element("a").ok()?.dyn_into().ok()?;
        a.set_href(&url);
        a.set_download(name);
        a.click();
        revoke_later(url);
        Some(())
    };
    let _ = run();
}

/// Blob の URL をしばらく後に放す（放すまで、ブラウザが中身を持ち続ける）。すぐ放すと、ダウンロードや読み込みが
/// 始まらないブラウザがある
pub fn revoke_later(url: String) {
    const WAIT_MS: i32 = 60_000;
    let Some(win) = web_sys::window() else {
        return;
    };
    let f = wasm_bindgen::closure::Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(f.unchecked_ref(), WAIT_MS);
}

/// ブラウザに残したファイルを全部消す（置き場からも）。IndexedDB は、写している分が終わってから [`flush`] が消す
pub fn clear() {
    Places::default().clear();
    QUEUE.with(|q| q.borrow_mut().clear(sync::seq()));
}

/// ガラス・レンズのフォルダのうち、[`KEEP`] の下で置き場に無いものを外す
pub fn prune_dirs(glass: &mut Vec<String>, lens: &mut Vec<String>) {
    let gone = |d: &String| kept(d) && !lensbench_core::vfs::exists(d);
    glass.retain(|d| !gone(d));
    lens.retain(|d| !gone(d));
}
