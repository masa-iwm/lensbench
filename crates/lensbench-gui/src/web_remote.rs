//! Web 版: ブラウザに残すファイル（[`crate::web_store::KEEP`] の下）を、端末をまたいで合わせる置き場と合わせる。
//! 置き場は別の入口（カタログ・プラグインを足した版）が URL で渡す（[`set_url`]。公開版は渡さない）。
//!
//! 置き場の約束（HTTP）。パスは置き場の中の相対（`uploads/a.zmx`・`user/catalogs/x.json`）:
//! - `GET <url>/` → `[{"path", "etag", "size"}]`
//! - `GET <url>/<パス>` → 中身（ETag の見出しが版）
//! - `PUT <url>/<パス>` → `If-Match: <版>`（新しいときは `If-None-Match: *`）。合わなければ 412、合えば `{"etag"}`
//! - `DELETE <url>/<パス>` → `If-Match: <版>`。合わなければ 412
//!
//! 手元が主で、起動したとき・ファイルを変えて少し経ったとき・ページが前に出たとき・1 分ごと（前に出ている間）に
//! 合わせる。つながらなければ手元だけで動き、次の機会に合わせ直す。決め方は [`crate::remote_plan`]

use crate::remote_plan::{self, Entry, Step, Synced};
use crate::web_store::KEEP;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
async function call(method, url, body, headers) {
  const r = await fetch(url, { method, body, headers, credentials: "same-origin", cache: "no-store" });
  const etag = r.headers.get("ETag");
  let data = null;
  if (r.ok && method === "GET") data = new Uint8Array(await r.arrayBuffer());
  else if (r.ok && method === "PUT") { try { data = (await r.json()).etag ?? etag; } catch (_) { data = etag; } }
  return [r.status, etag, data];
}
export function remote_call(method, url, body, if_match, create) {
  const h = {};
  if (if_match) h["If-Match"] = if_match;
  if (create) h["If-None-Match"] = "*";
  return call(method, url, body ?? undefined, h);
}
export function remote_visible() { return document.visibilityState === "visible"; }
export function remote_now() { return Date.now() / 1000; }
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn remote_call(
        method: &str,
        url: &str,
        body: Option<js_sys::Uint8Array>,
        if_match: Option<String>,
        create: bool,
    ) -> Result<JsValue, JsValue>;
    fn remote_visible() -> bool;
    fn remote_now() -> f64;
}

/// 合わせた版を覚えておく localStorage の鍵
const SYNCED_KEY: &str = "lensbench-remote-synced";
/// ファイルを変えてから合わせるまで [秒]
const AFTER_CHANGE: f64 = 3.0;
/// 前に出ている間に合わせる間隔 [秒]
const EVERY: f64 = 60.0;

thread_local! {
    static URL: RefCell<Option<String>> = const { RefCell::new(None) };
    /// 合わせている最中
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// 最後に合わせ始めた時刻 [秒]、そのときの置き場の変更の番号
    static LAST: Cell<(f64, u64)> = const { Cell::new((f64::NEG_INFINITY, 0)) };
    /// 置き場の変更の番号が最後に変わった時刻 [秒] と番号
    static CHANGED: Cell<(f64, u64)> = const { Cell::new((0.0, 0)) };
    /// 前のフレームでページが前に出ていたか
    static VISIBLE: Cell<bool> = const { Cell::new(true) };
    /// 画面に知らせること（下の行の文、誤りか、ファイルが変わったか）
    static REPORT: RefCell<Option<Report>> = const { RefCell::new(None) };
}

/// 合わせた結果（画面の下の行に出す）
pub(crate) struct Report {
    pub text: String,
    pub error: bool,
    /// 手元のファイルを置き場の分で変えた（カタログの一覧を読み直す）
    pub changed: bool,
}

/// 置き場の URL（例 `/store`）。別の入口が起動の前に決める。None なら合わせない
pub(crate) fn set_url(url: Option<String>) {
    URL.with(|u| *u.borrow_mut() = url.map(|s| s.trim_end_matches('/').to_string()));
}

/// 毎フレーム呼ぶ: 合わせる時なら合わせ始める（裏で回り、結果は [`take_report`]）
pub(crate) fn tick() {
    let Some(url) = URL.with(|u| u.borrow().clone()) else {
        return;
    };
    let now = remote_now();
    let seq = lensbench_core::vfs::sync::seq();
    let (t_changed, s_changed) = CHANGED.with(Cell::get);
    if seq != s_changed {
        CHANGED.with(|c| c.set((now, seq)));
    }
    let visible = remote_visible();
    let came_back = visible && !VISIBLE.with(|v| v.replace(visible));
    if RUNNING.with(Cell::get) {
        return;
    }
    let (t_last, s_last) = LAST.with(Cell::get);
    let due = came_back
        || t_last == f64::NEG_INFINITY
        || (seq != s_last && now - t_changed.max(0.0) >= AFTER_CHANGE)
        || (visible && now - t_last >= EVERY);
    if !due {
        return;
    }
    RUNNING.with(|r| r.set(true));
    LAST.with(|l| l.set((now, seq)));
    wasm_bindgen_futures::spawn_local(async move {
        let r = run(&url).await;
        RUNNING.with(|x| x.set(false));
        // 合わせて書いた分は「変えた」に数えない
        let seq = lensbench_core::vfs::sync::seq();
        LAST.with(|l| l.set((l.get().0, seq)));
        CHANGED.with(|c| c.set((c.get().0, seq)));
        let report = match r {
            Ok(n) if n.quiet() => None,
            Ok(n) => Some(Report {
                text: n.text(),
                error: false,
                changed: n.pulled + n.deleted_local + n.conflicts > 0,
            }),
            Err(e) => Some(Report {
                text: crate::i18n::trf("Could not sync with the cloud storage: {}", &[&e]),
                error: true,
                changed: false,
            }),
        };
        if let Some(r) = report {
            REPORT.with(|x| *x.borrow_mut() = Some(r));
        }
    });
}

/// 前の呼び出しから後に合わせた結果
pub(crate) fn take_report() -> Option<Report> {
    REPORT.with(|r| r.borrow_mut().take())
}

/// 合わせた数
#[derive(Default)]
struct Counts {
    pulled: usize,
    pushed: usize,
    deleted_local: usize,
    deleted_remote: usize,
    conflicts: usize,
    /// 前の誤りから直った（直ったことを知らせる）
    recovered: bool,
}

impl Counts {
    fn quiet(&self) -> bool {
        self.pulled + self.pushed + self.deleted_local + self.deleted_remote + self.conflicts == 0
            && !self.recovered
    }

    fn text(&self) -> String {
        let mut t = crate::i18n::trf(
            "Synced with the cloud storage: {} received, {} sent",
            &[
                &(self.pulled + self.deleted_local),
                &(self.pushed + self.deleted_remote),
            ],
        );
        if self.conflicts > 0 {
            t.push_str(&crate::i18n::trf(
                " — {} changed on both sides; your copy was kept as \"(conflict …)\"",
                &[&self.conflicts],
            ));
        }
        t
    }
}

thread_local! {
    /// 前に合わせたときに誤りだったか
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

/// 置き場の中の相対パス → 手元のパス
fn local_of(p: &str) -> String {
    format!("/{p}")
}

/// 合わせる手元のパスか（`/uploads/…`・`/user/…`）→ 置き場の中の相対パス
fn remote_of(p: &str) -> Option<String> {
    KEEP.iter()
        .any(|k| p.starts_with(k))
        .then(|| p.trim_start_matches('/').to_string())
}

fn load_synced() -> BTreeMap<String, Synced> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(SYNCED_KEY).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_synced(m: &BTreeMap<String, Synced>) {
    if let (Some(s), Ok(t)) = (
        web_sys::window().and_then(|w| w.local_storage().ok().flatten()),
        serde_json::to_string(m),
    ) {
        let _ = s.set_item(SYNCED_KEY, &t);
    }
}

/// 手元のファイル（置き場の中の相対パス → 指紋）
fn local_hashes() -> BTreeMap<String, String> {
    lensbench_core::vfs::files()
        .into_iter()
        .filter_map(|(p, _)| {
            let s = p.to_string_lossy().into_owned();
            let r = remote_of(&s)?;
            let b = lensbench_core::vfs::read(&p).ok()?;
            Some((r, remote_plan::hash(&b)))
        })
        .collect()
}

/// 置き場への 1 回の要求の答え: (状態の番号, ETag, 中身か PUT の版)
struct Answer {
    status: u16,
    etag: Option<String>,
    data: JsValue,
}

async fn call(
    method: &str,
    url: &str,
    body: Option<&[u8]>,
    if_match: Option<&str>,
    create: bool,
) -> Result<Answer, String> {
    let v = remote_call(
        method,
        url,
        body.map(js_sys::Uint8Array::from),
        if_match.map(String::from),
        create,
    )
    .await
    .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
    let a: js_sys::Array = v.unchecked_into();
    Ok(Answer {
        status: a.get(0).as_f64().unwrap_or(0.0) as u16,
        etag: a.get(1).as_string(),
        data: a.get(2),
    })
}

fn bytes(v: &JsValue) -> Vec<u8> {
    v.clone().unchecked_into::<js_sys::Uint8Array>().to_vec()
}

fn file_url(base: &str, p: &str) -> String {
    let enc: Vec<String> = p
        .split('/')
        .map(|s| String::from(js_sys::encode_uri_component(s)))
        .collect();
    format!("{base}/{}", enc.join("/"))
}

async fn list(base: &str) -> Result<Vec<Entry>, String> {
    let a = call("GET", &format!("{base}/"), None, None, false).await?;
    if a.status != 200 {
        return Err(format!("HTTP {}", a.status));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&bytes(&a.data)).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(Entry {
                path: x["path"].as_str()?.to_string(),
                etag: x["etag"].as_str()?.to_string(),
            })
        })
        .filter(|e| remote_of(&local_of(&e.path)).is_some())
        .collect())
}

async fn get(base: &str, p: &str) -> Result<Option<(Vec<u8>, String)>, String> {
    let a = call("GET", &file_url(base, p), None, None, false).await?;
    match a.status {
        200 => Ok(Some((bytes(&a.data), a.etag.unwrap_or_default()))),
        404 => Ok(None),
        s => Err(format!("HTTP {s}: {p}")),
    }
}

/// 送る。版が合わなければ Ok(None)
async fn put(
    base: &str,
    p: &str,
    b: &[u8],
    if_match: Option<&str>,
) -> Result<Option<String>, String> {
    let a = call(
        "PUT",
        &file_url(base, p),
        Some(b),
        if_match,
        if_match.is_none(),
    )
    .await?;
    match a.status {
        200 | 201 => Ok(Some(a.data.as_string().or(a.etag).unwrap_or_default())),
        412 => Ok(None),
        s => Err(format!("HTTP {s}: {p}")),
    }
}

/// 一覧を取り、決めたことをする
async fn run(base: &str) -> Result<Counts, String> {
    let r = sync_once(base).await;
    let was = FAILED.with(|f| f.replace(r.is_err()));
    r.map(|mut c| {
        c.recovered = was;
        c
    })
}

async fn sync_once(base: &str) -> Result<Counts, String> {
    let remote = list(base).await?;
    let mut synced = load_synced();
    let local = local_hashes();
    let mut n = Counts::default();
    for step in remote_plan::plan(&remote, &synced, &local) {
        match step {
            Step::Pull(p) => {
                if let Some((b, etag)) = get(base, &p).await? {
                    let h = remote_plan::hash(&b);
                    write_local(&p, &b)?;
                    synced.insert(p, Synced { etag, hash: h });
                    n.pulled += 1;
                }
            }
            Step::Push { path, if_match } => {
                let Ok(b) = lensbench_core::vfs::read(local_of(&path)) else {
                    continue;
                };
                match put(base, &path, &b, if_match.as_deref()).await? {
                    Some(etag) => {
                        synced.insert(
                            path,
                            Synced {
                                etag,
                                hash: remote_plan::hash(&b),
                            },
                        );
                        n.pushed += 1;
                    }
                    // 置き場で先に変わっていた（ほかの端末が書いた）: 衝突として扱う
                    None => conflict(base, path, &mut synced, &mut n).await?,
                }
            }
            Step::DeleteRemote { path, etag } => {
                let a = call("DELETE", &file_url(base, &path), None, Some(&etag), false).await?;
                match a.status {
                    200 | 204 | 404 => {
                        synced.remove(&path);
                        n.deleted_remote += 1;
                    }
                    // 置き場で直された: 次に取る
                    412 => {
                        synced.remove(&path);
                    }
                    s => return Err(format!("HTTP {s}: {path}")),
                }
            }
            Step::DeleteLocal(p) => {
                let _ = lensbench_core::vfs::remove_file(local_of(&p));
                synced.remove(&p);
                n.deleted_local += 1;
            }
            Step::Forget(p) => {
                synced.remove(&p);
            }
            Step::Conflict(p) => conflict(base, p, &mut synced, &mut n).await?,
        }
        // 途中で切れても、済んだ分は覚えておく
        save_synced(&synced);
    }
    save_synced(&synced);
    Ok(n)
}

/// 両方で変わった p: 置き場の分を取り、中身が違えば手元の分を写しの名前で残して送り、置き場の分を元の名前にする
async fn conflict(
    base: &str,
    p: String,
    synced: &mut BTreeMap<String, Synced>,
    n: &mut Counts,
) -> Result<(), String> {
    let Some((rb, etag)) = get(base, &p).await? else {
        // 置き場で消えていた: 手元の分を新しく送る
        if let Ok(lb) = lensbench_core::vfs::read(local_of(&p)) {
            if let Some(e) = put(base, &p, &lb, None).await? {
                let hash = remote_plan::hash(&lb);
                synced.insert(p, Synced { etag: e, hash });
                n.pushed += 1;
            }
        }
        return Ok(());
    };
    let lb = lensbench_core::vfs::read(local_of(&p)).unwrap_or_default();
    if lb != rb {
        let copy =
            remote_plan::conflict_name(&p, &stamp(), |q| lensbench_core::vfs::exists(local_of(q)));
        write_local(&copy, &lb)?;
        if let Some(e) = put(base, &copy, &lb, None).await? {
            let hash = remote_plan::hash(&lb);
            synced.insert(copy, Synced { etag: e, hash });
        }
        write_local(&p, &rb)?;
        n.conflicts += 1;
    }
    let hash = remote_plan::hash(&rb);
    synced.insert(p, Synced { etag, hash });
    Ok(())
}

/// 次のフレームで合わせ始める（試験用の口）
pub(crate) fn sync_now() {
    LAST.with(|l| l.set((f64::NEG_INFINITY, l.get().1)));
}

fn write_local(p: &str, b: &[u8]) -> Result<(), String> {
    let l = local_of(p);
    if let Some(d) = std::path::Path::new(&l).parent() {
        let _ = lensbench_core::vfs::create_dir_all(d);
    }
    lensbench_core::vfs::write(&l, b).map_err(|e| e.to_string())
}

/// 衝突の写しの名前に付ける日時（手元の時刻、「2026-11-29 1030」）
pub(crate) fn stamp() -> String {
    let d = js_sys::Date::new_0();
    format!(
        "{:04}-{:02}-{:02} {:02}{:02}",
        d.get_full_year(),
        d.get_month() + 1,
        d.get_date(),
        d.get_hours(),
        d.get_minutes()
    )
}
