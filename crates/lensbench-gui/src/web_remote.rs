//! Web 版: ブラウザに残すファイル（[`crate::web_store::KEEP`] の下）を、端末をまたいで合わせる置き場と合わせる。
//! 置き場は別の入口（カタログ・プラグインを足した版）が URL で渡す（[`set_url`]。公開版は渡さない）。
//!
//! 置き場の約束（HTTP）。パスは置き場の中の相対（`uploads/a.zmx`・`user/catalogs/x.json`）:
//! - `GET <url>/` → `[{"path", "etag", "size"}]`。見出し `X-Store-User`（任意）は利用者の印（メールなどの指紋）。
//!   あれば、合わせた版を利用者ごとに覚える。印が前に合わせた人から替わったら、前の人と合わせたままの手元のファイルは
//!   消し（前の人の置き場にある）、前の人の送っていない分は預かって次の人の置き場へ送らない（[`remote_plan::switch_user`]）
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
  const who = r.headers.get("X-Store-User");
  let data = null;
  if (r.ok && method === "GET") data = new Uint8Array(await r.arrayBuffer());
  else if (r.ok && method === "PUT") { try { data = (await r.json()).etag ?? etag; } catch (_) { data = etag; } }
  return [r.status, etag, data, who];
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
                text: lensbench_gui_base::i18n::trf(
                    "Could not sync with the cloud storage: {}",
                    &[&e],
                ),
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
        let mut t = lensbench_gui_base::i18n::trf(
            "Synced with the cloud storage: {} received, {} sent",
            &[
                &(self.pulled + self.deleted_local),
                &(self.pushed + self.deleted_remote),
            ],
        );
        if self.conflicts > 0 {
            t.push_str(&lensbench_gui_base::i18n::trf(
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

fn load_synced(key: &str) -> BTreeMap<String, Synced> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_synced(key: &str, m: &BTreeMap<String, Synced>) {
    if let (Some(s), Ok(t)) = (
        web_sys::window().and_then(|w| w.local_storage().ok().flatten()),
        serde_json::to_string(m),
    ) {
        let _ = s.set_item(key, &t);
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

/// 置き場への 1 回の要求の答え: (状態の番号, ETag, 中身か PUT の版, 利用者の印)
struct Answer {
    status: u16,
    etag: Option<String>,
    data: JsValue,
    user: Option<String>,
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
        user: a.get(3).as_string(),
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

/// 一覧と利用者の印（[`user_mark`] で確かめたもの）
async fn list(base: &str) -> Result<(Vec<Entry>, Option<String>), String> {
    let a = call("GET", &format!("{base}/"), None, None, false).await?;
    if a.status != 200 {
        return Err(format!("HTTP {}", a.status));
    }
    let user = user_mark(a.user.as_deref()).map(String::from);
    let v: serde_json::Value =
        serde_json::from_slice(&bytes(&a.data)).map_err(|e| e.to_string())?;
    let entries = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(Entry {
                path: x["path"].as_str()?.to_string(),
                etag: x["etag"].as_str()?.to_string(),
            })
        })
        .filter(|e| remote_of(&local_of(&e.path)).is_some())
        .collect();
    Ok((entries, user))
}

/// 利用者の印として使える値（英数字と `-` `_`、128 字まで）
fn user_mark(user: Option<&str>) -> Option<&str> {
    user.map(str::trim).filter(|u| {
        !u.is_empty()
            && u.len() <= 128
            && u.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

/// 合わせた版を覚える鍵: 利用者の印があれば `lensbench-remote-synced:<印>`
fn synced_key(user: Option<&str>) -> String {
    match user {
        Some(u) => format!("{SYNCED_KEY}:{u}"),
        None => SYNCED_KEY.to_string(),
    }
}

/// 最後に合わせた利用者の印・預かった前の人のファイル（パス → 持ち主）を覚える localStorage の鍵
const USER_KEY: &str = "lensbench-remote-user";
const HELD_KEY: &str = "lensbench-remote-held";

fn load_json<T: serde::de::DeserializeOwned + Default>(key: &str) -> T {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_json<T: serde::Serialize>(key: &str, v: &T) {
    if let (Some(s), Ok(t)) = (
        web_sys::window().and_then(|w| w.local_storage().ok().flatten()),
        serde_json::to_string(v),
    ) {
        let _ = s.set_item(key, &t);
    }
}

/// 利用者の印 cur で合わせる前に: 印が前に合わせた人から替わっていれば手元を分け（消した数と預かりを返す）、手元の
/// 一覧からほかの人の預かりを除く（置き場の一覧と覚えからは [`remote_plan::hide_held`] で）。前の版（印なしの鍵）の覚えは、初めて印が来たときにその人の覚えに移す
fn prepare_user(
    cur: &str,
    local: &mut BTreeMap<String, String>,
) -> (usize, BTreeMap<String, String>) {
    let prev: Option<String> = load_json(USER_KEY);
    let mut held: BTreeMap<String, String> = load_json(HELD_KEY);
    let mut dropped = 0;
    match prev.as_deref() {
        Some(p) if p != cur => {
            let pkey = synced_key(Some(p));
            let mut ps = load_synced(&pkey);
            for path in remote_plan::switch_user(p, cur, local, &mut ps, &mut held) {
                let _ = lensbench_core::vfs::remove_file(local_of(&path));
                local.remove(&path);
                dropped += 1;
            }
            save_synced(&pkey, &ps);
            save_json(HELD_KEY, &held);
        }
        Some(_) => {}
        None => {
            let key = synced_key(Some(cur));
            if load_synced(&key).is_empty() {
                let old = load_synced(SYNCED_KEY);
                if !old.is_empty() {
                    save_synced(&key, &old);
                }
            }
        }
    }
    save_json(USER_KEY, &cur);
    *local = remote_plan::visible(std::mem::take(local), &held, cur);
    (dropped, held)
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
    let (remote, user) = list(base).await?;
    let key = synced_key(user.as_deref());
    let mut local = local_hashes();
    let mut n = Counts::default();
    // 手元を分け、印なしの鍵の覚えを移してから（prepare_user）覚えを読む
    let prep = user.as_deref().map(|u| (u, prepare_user(u, &mut local)));
    let mut synced = load_synced(&key);
    let (remote, view) = match prep {
        Some((u, (dropped, held))) => {
            n.deleted_local += dropped;
            remote_plan::hide_held(remote, &synced, &held, u)
        }
        None => (remote, synced.clone()),
    };
    for step in remote_plan::plan(&remote, &view, &local) {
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
        save_synced(&key, &synced);
    }
    save_synced(&key, &synced);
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
