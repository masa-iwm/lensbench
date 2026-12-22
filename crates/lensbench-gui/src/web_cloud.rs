//! Web 版: Google Drive・OneDrive のファイルを開く・保存する。
//!
//! - **開く**（[`open`]）: ログインとファイルの窓（web_cloud.js・cloud.html）で選んだファイルを
//!   `/cloud/<サービス>/<番号>/<名前>` に入れ、ファイルと置き場の結び付き（ID・版・親のフォルダ）を覚える。
//!   入れたら [`take_opened`] が開くファイルを返す（窓に落としたファイルと同じに開く）
//! - **保存**: 結び付いたパスに書くと、[`flush`]（毎フレーム）がその置き場へ送る。送る前に置き場の版を確かめ、
//!   開いた後にほかで直されていたら上書きせず「（衝突 日時）」の写しを同じフォルダに作り、以後はその写しに結び直す
//! - **別の名前で保存**（[`set_save_target`]）: 次の保存の窓の答えを `/cloud/...` の新しいパスにし、書かれたら
//!   置き場に新しく作る（開いているファイルが同じ置き場のものならそのフォルダ、無ければ一番上）
//!
//! 外部ストレージは開く・保存の先として選ぶだけで、裏で同期はしない。`/cloud/` の中身はブラウザに残さない（トークンも
//! ページのメモリだけ）。どのファイルか（置き場・ID・名前）だけを覚え、再読み込みの後に最近使ったファイルから開くと
//! 読み直す（[`reopen`]）。クライアント ID は別の入口か組み立ての設定（[`set_config`]）で渡し、無ければ出さない

use crate::remote_plan;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/web_cloud.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn cloud_helper(p: &str, op: &str, cfg: &str) -> Result<JsValue, JsValue>;
    fn cloud_signed_in(p: &str) -> bool;
    #[wasm_bindgen(catch)]
    async fn cloud_meta(p: &str, id: &str, drive: Option<String>) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn cloud_get(p: &str, id: &str, drive: Option<String>) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn cloud_update(
        p: &str,
        id: &str,
        drive: Option<String>,
        version: &str,
        bytes: js_sys::Uint8Array,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn cloud_create(
        p: &str,
        drive: Option<String>,
        parent: Option<String>,
        name: &str,
        bytes: js_sys::Uint8Array,
    ) -> Result<JsValue, JsValue>;
    fn cloud_now() -> f64;
}

/// 置き場のファイルを入れるフォルダ
pub(crate) const CLOUD: &str = "/cloud";

/// クライアント ID など（ブラウザに出してよいものだけ。秘密は無い）
#[derive(Clone, Debug, Default, serde::Serialize)]
pub(crate) struct Config {
    pub google_client_id: String,
    pub google_api_key: String,
    pub google_app_id: String,
    pub onedrive_client_id: String,
}

/// 置き場（id、画面に出す名前）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Provider {
    pub id: &'static str,
    pub label: &'static str,
}

const GDRIVE: Provider = Provider {
    id: "gdrive",
    label: "Google Drive",
};
const ONEDRIVE: Provider = Provider {
    id: "onedrive",
    label: "OneDrive",
};

/// 結び付いたファイル
#[derive(Clone, Debug)]
struct Link {
    p: Provider,
    /// 置き場の ID（まだ作っていなければ None）
    id: Option<String>,
    /// OneDrive のドライブ
    drive: Option<String>,
    /// 親のフォルダ（無ければ一番上）
    parent: Option<String>,
    name: String,
    /// 開いた・送ったときの置き場の版
    version: String,
    /// 開いた・送ったときの中身の指紋（変わっていなければ送らない）
    hash: String,
}

/// 画面に知らせること
pub(crate) struct Report {
    pub text: String,
    pub error: bool,
}

thread_local! {
    static CFG: RefCell<Config> = RefCell::new(Config::default());
    static LINKS: RefCell<BTreeMap<String, Link>> = const { RefCell::new(BTreeMap::new()) };
    /// 見た vfs の変更の番号
    static SEQ: Cell<Option<u64>> = const { Cell::new(None) };
    /// 送るのを待っているパス
    static DIRTY: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    /// 送っている・開いている最中
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// ログインできなかった（次に書くまでログインの窓を出し直さない）
    static HALTED: Cell<bool> = const { Cell::new(false) };
    static OPENED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static REPORTS: RefCell<Vec<Report>> = const { RefCell::new(Vec::new()) };
    /// 次の保存の窓の答えをこの置き場にする（決めた時刻 [秒]）
    static TARGET: Cell<Option<(Provider, f64)>> = const { Cell::new(None) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

/// クライアント ID を決める（別の入口・組み立ての設定から、起動の前に）
pub(crate) fn set_config(c: Config) {
    CFG.with(|x| *x.borrow_mut() = c);
}

/// 使える置き場（クライアント ID があるもの）
pub(crate) fn providers() -> Vec<Provider> {
    CFG.with(|c| {
        let c = c.borrow();
        let mut v = Vec::new();
        if !c.google_client_id.is_empty() && !c.google_api_key.is_empty() {
            v.push(GDRIVE);
        }
        if !c.onedrive_client_id.is_empty() {
            v.push(ONEDRIVE);
        }
        v
    })
}

fn cfg_json() -> String {
    CFG.with(|c| serde_json::to_string(&*c.borrow()).unwrap_or_default())
}

fn report(text: String, error: bool) {
    REPORTS.with(|r| r.borrow_mut().push(Report { text, error }));
    repaint();
}

fn repaint() {
    CTX.with(|c| {
        if let Some(c) = &*c.borrow() {
            c.request_repaint();
        }
    });
}

/// 前の呼び出しから後に知らせること
pub(crate) fn take_report() -> Option<Report> {
    REPORTS.with(|r| {
        let mut r = r.borrow_mut();
        (!r.is_empty()).then(|| r.remove(0))
    })
}

/// 開き終わったファイル（一度だけ）
pub(crate) fn take_opened() -> Option<PathBuf> {
    OPENED.with(|o| o.borrow_mut().take())
}

/// JS の誤りの種類（`code`）
fn code(e: &JsValue) -> String {
    js_sys::Reflect::get(e, &"code".into())
        .ok()
        .and_then(|c| c.as_string())
        .unwrap_or_default()
}

/// JS の誤りを文に
fn why(p: Provider, e: &JsValue) -> String {
    match code(e).as_str() {
        "popup" => lensbench_gui_base::i18n::tr(
            "the sign-in window was blocked; allow pop-ups for this page and try again",
        )
        .to_string(),
        "auth" => lensbench_gui_base::i18n::trf("sign in to {} again", &[&p.label]),
        "cancel" | "closed" | "superseded" => {
            lensbench_gui_base::i18n::tr("sign-in was cancelled").to_string()
        }
        _ => js_sys::Reflect::get(e, &"message".into())
            .ok()
            .and_then(|m| m.as_string())
            .or_else(|| e.as_string())
            .unwrap_or_else(|| format!("{e:?}")),
    }
}

/// 答えの JSON の 1 つのファイル
#[derive(serde::Deserialize, Debug, Default)]
struct Item {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    drive: Option<String>,
}

fn parse<T: serde::de::DeserializeOwned>(v: JsValue) -> Result<T, String> {
    serde_json::from_str(&v.as_string().unwrap_or_default()).map_err(|e| e.to_string())
}

fn next_dir(p: Provider) -> String {
    loop {
        let n = NEXT.with(|x| x.replace(x.get() + 1));
        let d = format!("{CLOUD}/{}/{n}", p.id);
        if !lensbench_core::vfs::exists(&d) {
            return d;
        }
    }
}

/// ファイル名に使えない字を置き換える
fn safe_name(n: &str) -> String {
    let s: String = n
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if s.is_empty() || s == "." || s == ".." {
        "file".into()
    } else {
        s
    }
}

/// ログインとファイルの窓を出し、選んだファイルを開く（メニューから。押した後すぐ呼ぶと窓が止められない）
///
/// ファイルの窓を待つ間は止めない（もう一度開くと前の窓の待ちを捨てて開き直す）。止めるのは選んだファイルを読む間だけ
pub(crate) fn open(p: Provider) {
    let cfg = cfg_json();
    wasm_bindgen_futures::spawn_local(async move {
        let picked = match cloud_helper(p.id, "pick", &cfg).await {
            Ok(v) => parse::<Vec<Item>>(v),
            // 窓を閉じた・開き直した: 何も言わない
            Err(e) if matches!(code(&e).as_str(), "closed" | "superseded") => return,
            Err(e) => Err(why(p, &e)),
        };
        let r = match picked {
            Ok(picked) if picked.is_empty() => Ok(()),
            Ok(_) if BUSY.get() => Err(lensbench_gui_base::i18n::tr(
                "Still working with the cloud storage; try again in a moment",
            )
            .to_string()),
            Ok(picked) => {
                BUSY.set(true);
                let r = open_picked(p, picked).await;
                BUSY.set(false);
                r
            }
            Err(e) => Err(e),
        };
        if let Err(e) = r {
            report(
                lensbench_gui_base::i18n::trf("Could not open from {}: {}", &[&p.label, &e]),
                true,
            );
        }
        repaint();
    });
}

async fn open_picked(p: Provider, picked: Vec<Item>) -> Result<(), String> {
    let dir = next_dir(p);
    let mut first: Option<(usize, String)> = None;
    for it in picked {
        let path = fetch(p, it, |name| format!("{dir}/{name}")).await?;
        // 開くのはプロジェクト、無ければ系のファイル、無ければ最初のファイル
        let lower = path.to_ascii_lowercase();
        let rank = [".json", ".zmx", ".zos", ".seq", ".len"]
            .iter()
            .position(|e| lower.ends_with(e))
            .unwrap_or(9);
        if first.as_ref().is_none_or(|(r, _)| rank < *r) {
            first = Some((rank, path));
        }
    }
    if let Some((_, f)) = first {
        OPENED.with(|o| *o.borrow_mut() = Some(PathBuf::from(f)));
    }
    Ok(())
}

/// 置き場のファイル `it` を読んで `at(名前)` のパスに入れ、結び付ける。答えはそのパス
async fn fetch(p: Provider, it: Item, at: impl FnOnce(&str) -> String) -> Result<String, String> {
    let meta: Item = parse(
        cloud_meta(p.id, &it.id, it.drive.clone())
            .await
            .map_err(|e| why(p, &e))?,
    )?;
    let b = cloud_get(p.id, &it.id, meta.drive.clone().or(it.drive.clone()))
        .await
        .map_err(|e| why(p, &e))?;
    let b = b.unchecked_into::<js_sys::Uint8Array>().to_vec();
    let name = safe_name(if meta.name.is_empty() {
        &it.name
    } else {
        &meta.name
    });
    let path = at(&name);
    lensbench_core::vfs::write(&path, &b).map_err(|e| e.to_string())?;
    put(
        &path,
        Link {
            p,
            id: Some(it.id),
            drive: meta.drive.or(it.drive),
            parent: meta.parent.or(it.parent),
            name,
            version: meta.version,
            hash: remote_plan::hash(&b),
        },
    );
    Ok(path)
}

/// 結び付ける。置き場にあるファイルは、どのファイルか（置き場・ID・名前。版・中身・トークンは残さない）を
/// ブラウザに覚え、再読み込みの後に最近使ったファイルから開いたとき [`reopen`] が読み直す
fn put(path: &str, k: Link) {
    if let Some(id) = &k.id {
        let mut m = known();
        m.remove(path);
        // 古いものから捨てる（最近使ったファイルより十分多く）
        while m.len() >= KNOWN_MAX {
            m.pop_first();
        }
        m.insert(
            path.to_string(),
            (
                k.p.id.into(),
                id.clone(),
                k.drive.clone(),
                k.parent.clone(),
                k.name.clone(),
            ),
        );
        if let (Some(st), Ok(j)) = (storage(), serde_json::to_string(&m)) {
            let _ = st.set_item(KNOWN, &j);
        }
    }
    LINKS.with(|l| l.borrow_mut().insert(path.to_string(), k));
}

/// 置き場と結び付いたパスか（保存で書き戻す）
pub(crate) fn linked(p: &std::path::Path) -> bool {
    linked_to(p).is_some()
}

/// 結び付いた置き場の名前（メニューの「Google Drive に保存」）
pub(crate) fn linked_to(p: &std::path::Path) -> Option<&'static str> {
    LINKS.with(|l| l.borrow().get(&*p.to_string_lossy()).map(|k| k.p.label))
}

/// 覚えたファイル: パス → (置き場, ID, ドライブ, 親, 名前)
type Known = BTreeMap<String, (String, String, Option<String>, Option<String>, String)>;
const KNOWN: &str = "lensbench-cloud-files";
const KNOWN_MAX: usize = 100;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn known() -> Known {
    storage()
        .and_then(|s| s.get_item(KNOWN).ok().flatten())
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

/// 覚えたファイル（パス → 置き場の ID・名前）を忘れる（「最近のファイルを消す」。共用の端末に残さない）
pub(crate) fn forget_known() {
    if let Some(s) = storage() {
        let _ = s.remove_item(KNOWN);
    }
}

/// 最近使ったファイルの `/cloud/...` が置き場に無ければ（再読み込みの後）、覚えた ID で読み直して開く
/// （ログインしていなければ窓を出す。メニューから押した後すぐ呼ぶ）。答えはこちらで引き受けたか
pub(crate) fn reopen(f: &std::path::Path) -> bool {
    let path = f.to_string_lossy().replace('\\', "/");
    if !path.starts_with(&format!("{CLOUD}/"))
        || lensbench_core::vfs::exists(&path)
        || LINKS.with(|l| l.borrow().contains_key(&path))
    {
        return false;
    }
    let found = known()
        .get(&path)
        .cloned()
        .and_then(|(p, id, drive, parent, name)| {
            provider(&p).map(|p| {
                (
                    p,
                    Item {
                        id,
                        name,
                        parent,
                        drive,
                        ..Item::default()
                    },
                )
            })
        });
    let Some((p, it)) = found else {
        report(
            lensbench_gui_base::i18n::tr(
                "This file from a cloud drive is gone; open it again from the File menu",
            )
            .into(),
            true,
        );
        return true;
    };
    let cfg = cfg_json();
    wasm_bindgen_futures::spawn_local(async move {
        let r = async {
            if !cloud_signed_in(p.id) {
                cloud_helper(p.id, "login", &cfg)
                    .await
                    .map_err(|e| why(p, &e))?;
            }
            fetch(p, it, |_| path).await
        }
        .await;
        match r {
            Ok(path) => OPENED.with(|o| *o.borrow_mut() = Some(PathBuf::from(path))),
            Err(e) => report(
                lensbench_gui_base::i18n::trf("Could not open from {}: {}", &[&p.label, &e]),
                true,
            ),
        }
        repaint();
    });
    true
}

/// 次の保存の窓の答えをこの置き場の新しいファイルにする（メニューの「… に保存」から。続けて別の名前で保存する）
pub(crate) fn set_save_target(p: Provider) {
    TARGET.set(Some((p, cloud_now())));
}

/// 保存の窓（wasm）の答え: 置き場が決めてあれば（2 秒以内）、名前を聞いて、その置き場の新しいファイルのパス
/// （`Some(None)` は名前を聞いて取りやめた）
pub(crate) fn take_save_path(name: &str) -> Option<Option<PathBuf>> {
    let (p, at) = TARGET.take()?;
    if cloud_now() - at > 2.0 {
        return None;
    }
    let asked = web_sys::window()?
        .prompt_with_message_and_default(
            &lensbench_gui_base::i18n::trf("File name in {}", &[&p.label]),
            name,
        )
        .ok()
        .flatten();
    let Some(name) = asked
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
    else {
        return Some(None);
    };
    // 開いているファイルが同じ置き場のものなら、そのフォルダに作る（一番新しく結び付いたもの）
    let (drive, parent) = LINKS.with(|l| {
        l.borrow()
            .values()
            .rev()
            .find(|k| k.p == p && k.id.is_some())
            .map(|k| (k.drive.clone(), k.parent.clone()))
            .unwrap_or((None, None))
    });
    let name = safe_name(&name);
    let path = format!("{}/{name}", next_dir(p));
    LINKS.with(|l| {
        l.borrow_mut().insert(
            path.clone(),
            Link {
                p,
                id: None,
                drive,
                parent,
                name,
                version: String::new(),
                hash: String::new(),
            },
        )
    });
    Some(Some(PathBuf::from(path)))
}

/// 結び付いたファイルに書かれた分を置き場へ送る（毎フレーム）
pub(crate) fn flush(ctx: &egui::Context) {
    CTX.with(|c| {
        if c.borrow().is_none() {
            *c.borrow_mut() = Some(ctx.clone());
        }
    });
    let now = lensbench_core::vfs::sync::seq();
    let last = SEQ.with(|s| s.replace(Some(now)));
    if let Some(last) = last.filter(|l| *l != now) {
        for (path, b, _) in lensbench_core::vfs::sync::changes_since(last) {
            if !path.starts_with(CLOUD) {
                continue;
            }
            let Some(b) = b else { continue };
            let changed = LINKS.with(|l| {
                l.borrow()
                    .get(&path)
                    .is_some_and(|k| k.hash != remote_plan::hash(&b))
            });
            if changed {
                DIRTY.with(|d| d.borrow_mut().insert(path));
                HALTED.set(false);
            }
        }
    }
    if BUSY.get() || HALTED.get() || DIRTY.with(|d| d.borrow().is_empty()) {
        return;
    }
    BUSY.set(true);
    let cfg = cfg_json();
    wasm_bindgen_futures::spawn_local(async move {
        while let Some(path) = DIRTY.with(|d| d.borrow().first().cloned()) {
            let Some(link) = LINKS.with(|l| l.borrow().get(&path).cloned()) else {
                DIRTY.with(|d| d.borrow_mut().remove(&path));
                continue;
            };
            match send(&path, link.clone(), &cfg).await {
                Ok(()) => {
                    DIRTY.with(|d| d.borrow_mut().remove(&path));
                }
                Err(e) => {
                    // ログインできないなどは、次に書くまで待つ（書いた分はこのタブに残っている）
                    HALTED.set(true);
                    report(
                        lensbench_gui_base::i18n::trf(
                            "Could not save to {}: {}",
                            &[&link.p.label, &e],
                        ),
                        true,
                    );
                    break;
                }
            }
        }
        BUSY.set(false);
        repaint();
    });
}

async fn send(path: &str, link: Link, cfg: &str) -> Result<(), String> {
    let p = link.p;
    let Ok(b) = lensbench_core::vfs::read(path) else {
        return Ok(()); // 消えた
    };
    let hash = remote_plan::hash(&b);
    if hash == link.hash {
        return Ok(());
    }
    if !cloud_signed_in(p.id) {
        cloud_helper(p.id, "login", cfg)
            .await
            .map_err(|e| why(p, &e))?;
    }
    let u8a = || js_sys::Uint8Array::from(&b[..]);
    let created = |it: Item, name: String| Link {
        p,
        id: Some(it.id),
        drive: it.drive.or(link.drive.clone()),
        parent: it.parent.or(link.parent.clone()),
        name,
        version: it.version,
        hash: hash.clone(),
    };
    let Some(id) = link.id.clone() else {
        let it: Item = parse(
            cloud_create(
                p.id,
                link.drive.clone(),
                link.parent.clone(),
                &link.name,
                u8a(),
            )
            .await
            .map_err(|e| why(p, &e))?,
        )?;
        let name = if it.name.is_empty() {
            link.name.clone()
        } else {
            it.name.clone()
        };
        report(
            lensbench_gui_base::i18n::trf("Saved to {}: {}", &[&p.label, &name]),
            false,
        );
        put(path, created(it, name));
        return Ok(());
    };
    // 開いた後にほかで直されていないか
    let meta: Item = parse(
        cloud_meta(p.id, &id, link.drive.clone())
            .await
            .map_err(|e| why(p, &e))?,
    )?;
    let mut conflict = meta.version != link.version;
    if !conflict {
        match cloud_update(p.id, &id, link.drive.clone(), &link.version, u8a()).await {
            Ok(v) => {
                let mut k = link.clone();
                k.version = v.as_string().unwrap_or_default();
                k.hash = hash.clone();
                put(path, k);
                report(
                    lensbench_gui_base::i18n::trf("Saved to {}: {}", &[&p.label, &link.name]),
                    false,
                );
                return Ok(());
            }
            Err(e) => {
                let code = js_sys::Reflect::get(&e, &"code".into())
                    .ok()
                    .and_then(|c| c.as_string());
                if code.as_deref() != Some("conflict") {
                    return Err(why(p, &e));
                }
                conflict = true;
            }
        }
    }
    debug_assert!(conflict);
    // 上書きせず、同じフォルダに「（衝突 日時）」の写しを作って、以後はそれに結び直す
    let copy = remote_plan::conflict_name(&link.name, &crate::web_remote::stamp(), |_| false);
    let parent = meta.parent.clone().or(link.parent.clone());
    let drive = meta.drive.clone().or(link.drive.clone());
    let it: Item = parse(
        cloud_create(p.id, drive, parent, &copy, u8a())
            .await
            .map_err(|e| why(p, &e))?,
    )?;
    let name = if it.name.is_empty() {
        copy
    } else {
        it.name.clone()
    };
    report(
        lensbench_gui_base::i18n::trf(
            "{} was changed elsewhere after it was opened; your version was saved as {} instead",
            &[&link.name, &name],
        ),
        true,
    );
    put(path, created(it, name));
    Ok(())
}

/// 試験用の口: 結び付いたファイル（パス → [置き場, ID, 名前, 版]）の JSON
pub(crate) fn test_links() -> String {
    let m: BTreeMap<String, (String, Option<String>, String, String)> = LINKS.with(|l| {
        l.borrow()
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    (
                        v.p.id.to_string(),
                        v.id.clone(),
                        v.name.clone(),
                        v.version.clone(),
                    ),
                )
            })
            .collect()
    });
    serde_json::to_string(&m).unwrap_or_default()
}

/// 試験用の口: id の置き場を開く・新しく保存する先にする
pub(crate) fn provider(id: &str) -> Option<Provider> {
    providers().into_iter().find(|p| p.id == id)
}
