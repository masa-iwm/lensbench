//! Web 版: 読み込んだファイル・ユーザーカタログをブラウザ（IndexedDB）に残す。
//!
//! 置き場（[`lensbench_core::vfs`]）のうち [`KEEP`] の下のファイルを、書いた・消したらすぐ IndexedDB に写し
//! （[`flush`]、毎フレーム）、ページを開き直したら起動の前に置き場へ戻す（[`restore`]）。
//! 設定（フォルダ・最近のファイル・並び）は eframe がブラウザの localStorage に残す。

use lensbench_core::vfs::sync;
use lensbench_gui_base::browser_files::Places;
use std::cell::Cell;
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
export function store_put(changes) {
  open().then(d => {
    const t = d.transaction(ST, "readwrite");
    const s = t.objectStore(ST);
    for (const [k, v] of changes) v ? s.put(v, k) : s.delete(k);
    return done(t);
  }).catch(e => console.warn("lensbench: ブラウザに残せない", e));
}
export async function store_clear() {
  const d = await open();
  const t = d.transaction(ST, "readwrite");
  t.objectStore(ST).clear();
  await done(t);
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn store_load() -> Result<JsValue, JsValue>;
    fn store_put(changes: js_sys::Array);
    #[wasm_bindgen(catch)]
    async fn store_clear() -> Result<(), JsValue>;
}

thread_local! {
    /// この版より後の置き場の変更を、次の [`flush`] で写す
    static SEQ: Cell<Option<u64>> = const { Cell::new(None) };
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
            web_sys::console::warn_2(
                &"lensbench: cannot read the files kept in the browser".into(),
                &e,
            );
            0
        }
    };
    SEQ.with(|s| s.set(Some(sync::seq())));
    n
}

/// 前の呼び出しから後に書いた・消した [`KEEP`] の下のファイルを IndexedDB に写す（毎フレーム呼ぶ）
pub fn flush() {
    let Some(last) = SEQ.with(Cell::get) else {
        return; // restore の前（通し確認など）
    };
    let now = sync::seq();
    if now == last {
        return;
    }
    SEQ.with(|s| s.set(Some(now)));
    let changes = js_sys::Array::new();
    for (p, b, _) in sync::changes_since(last) {
        if !kept(&p) {
            continue;
        }
        let v: JsValue = match b {
            Some(b) => js_sys::Uint8Array::from(&b[..]).into(),
            None => JsValue::NULL,
        };
        changes.push(&js_sys::Array::of2(&p.into(), &v));
    }
    if changes.length() > 0 {
        store_put(changes);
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
        // URL はすぐ消すとダウンロードが始まらないブラウザがあるので残す（ページを閉じれば消える）
        Some(())
    };
    let _ = run();
}

/// ブラウザに残したファイルを全部消す（置き場からも）
pub fn clear() {
    Places::default().clear();
    SEQ.with(|s| s.set(Some(sync::seq())));
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = store_clear().await {
            web_sys::console::warn_2(
                &"lensbench: cannot delete the files kept in the browser".into(),
                &e,
            );
        }
    });
}

/// ガラス・レンズのフォルダのうち、[`KEEP`] の下で置き場に無いものを外す
pub fn prune_dirs(glass: &mut Vec<String>, lens: &mut Vec<String>) {
    let gone = |d: &String| kept(d) && !lensbench_core::vfs::exists(d);
    glass.retain(|d| !gone(d));
    lens.retain(|d| !gone(d));
}
