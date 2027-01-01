//! 画面の側: 前もって作ったカタログの一覧を、下書きの Web Worker の起動を待たずに画面が自分で取る。
//!
//! 一覧の置き場（URL）とそのフォルダの並びを起動の前に [`set`] で決めておく。一覧の要求の並びがそれと同じなら
//! [`ask`] が取って答え、違う（ユーザーカタログを足した）か、取れなければ、いつもどおり Web Worker が答える
//! （Web Worker は、束と品のファイルを読んで計算の場を作ってから要求を順に受けるので、遅い PC では数秒かかる）

use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
// gzip の印があればほどく（置き場が Content-Encoding を付けて、ブラウザが先にほどくこともある）
export async function list_bytes(url) {
  const t0 = performance.now();
  const r = await fetch(url, { credentials: "same-origin" });
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  let b = new Uint8Array(await r.arrayBuffer());
  const t1 = performance.now();
  if (b[0] === 0x1f && b[1] === 0x8b) {
    const s = new Blob([b]).stream().pipeThrough(new DecompressionStream("gzip"));
    b = new Uint8Array(await new Response(s).arrayBuffer());
  }
  return [b, t1 - t0, performance.now() - t1];
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn list_bytes(url: &str) -> Result<JsValue, JsValue>;
}

/// 前もって作った一覧（行を分けた形の JSON、`.gz` も）の置き場と、そのフォルダの並び
struct Prepared {
    url: String,
    lens_dirs: Vec<PathBuf>,
    glass_dirs: Vec<PathBuf>,
}

thread_local! {
    static PREPARED: RefCell<Option<Prepared>> = const { RefCell::new(None) };
}

/// 起動の前に 1 回（`lensbench_gui::set_web_lens_list`）
pub fn set(url: String, lens_dirs: &[String], glass_dirs: &[String]) {
    let paths = |v: &[String]| v.iter().map(PathBuf::from).collect();
    let p = Prepared {
        url,
        lens_dirs: paths(lens_dirs),
        glass_dirs: paths(glass_dirs),
    };
    PREPARED.with(|x| *x.borrow_mut() = Some(p));
}

/// 要求が前もって作った一覧のままで足りれば、その URL
fn url_of(j: &Job) -> Option<String> {
    let [Call::Lenses(r)] = &j.calls[..] else {
        return None;
    };
    PREPARED.with(|p| {
        let p = p.borrow();
        let p = p.as_ref()?;
        (r.split && r.lens_catalogs == p.lens_dirs && r.glass_dirs == p.glass_dirs)
            .then(|| p.url.clone())
    })
}

/// 一覧の JSON と、段ごとの時間（[`super::list_ms`]）
async fn read(url: &str) -> Result<(Value, Value), String> {
    let text = |e: JsValue| format!("{e:?}");
    let t0 = remote::since_open();
    let r = js_sys::Array::from(&list_bytes(url).await.map_err(text)?);
    let t1 = remote::since_open();
    let b = js_sys::Uint8Array::new(&r.get(0)).to_vec();
    let v: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    // 行を分けた形は `catalogs` を持つ
    if !v["lenses"].is_array() || !v["catalogs"].is_array() {
        return Err(format!("{url}: not a split lens list"));
    }
    let now = remote::since_open();
    let ms = serde_json::json!({
        "arrived": now, "fetch": r.get(1).as_f64(), "unpack": r.get(2).as_f64(), "worker": 0.0,
        "trip": now - t0, "decode": now - t1, "bytes": b.len(),
    });
    Ok((v, ms))
}

/// 前もって作った一覧で足りる要求なら、取って done に返す。取れなければ worker（Web Worker への列）に渡す。
/// 足りない要求はそのまま戻す
pub(super) fn ask(
    j: Job,
    done: &Sender<Done>,
    worker: &Sender<Job>,
    repaint: Rc<dyn Fn()>,
) -> Result<(), Job> {
    let Some(url) = url_of(&j) else {
        return Err(j);
    };
    let (done, worker) = (done.clone(), worker.clone());
    wasm_bindgen_futures::spawn_local(async move {
        match read(&url).await {
            Ok((v, ms)) => {
                let trip = ms["trip"].as_f64().unwrap_or(0.0);
                remote::LIST_MS.with(|m| *m.borrow_mut() = ms);
                let mut result = Some(v);
                let replies = (j.calls.into_iter())
                    .map(|call| Reply {
                        method: call.method().to_string(),
                        call,
                        result: Ok((result.take().unwrap_or_default(), Arrays::default())),
                        typed: None,
                    })
                    .collect();
                // 文書を閉じていれば受け手が無い
                let _ = done.send(Done {
                    tag: j.tag,
                    replies,
                    ms: trip,
                    skipped: false,
                    withdrawn: false,
                    gen: j.gen,
                });
            }
            Err(e) => {
                web_sys::console::warn_1(&format!("lens list: {e}").into());
                let _ = worker.send(j);
            }
        }
        repaint();
    });
    Ok(())
}
