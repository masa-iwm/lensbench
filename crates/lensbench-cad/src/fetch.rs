//! 品の CAD データ（公式の STEP）を 1 件だけ取って、キャッシュに置く。
//!
//! カタログには機構部品の簡易外形（`mech`）だけを入れ、詳しい形の STEP はメーカーの配布元の URL（品の `cad.step`）
//! から、ユーザーが品を選んで求めたときにその 1 ファイルだけを取る。裏でまとめて取りには行かない。
//! キャッシュのファイルは品の名前と URL から決めるので、2 回目からはキャッシュを使い、URL が変われば取り直す。
//! 取った STEP は `catalog-step` と同じ読み方で測り、簡易外形との食い違いを返す。
//!
//! 共有の置き場（[`Store`]、自前の HTTP の口。Cloudflare R2 を Access で守った口など）を決めてあれば、配布元より先に
//! 置き場を見て、配布元から取った STEP は置き場にも上げる。置き場の鍵はキャッシュのファイル名
//! （`<品>-<URL のハッシュ>.step`）。`cad.step` の URL の無い品も、置き場に上げてあれば取れる。
//! 口は `GET <url>/<鍵>`（無ければ 404）と `PUT <url>/<鍵>`（本文は STEP）だけ。
use crate::found::{CadStep, Source, MAX_STEP};
use lensbench_core::LockExt;
use lensbench_project::UserItem;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 置き場とやりとりする本文の大きさの上限（受け口の上限と同じ。STEP は gzip で約 1/4 になる）
const MAX_BYTES: u64 = 64 << 20;

/// キャッシュのフォルダ（[`crate::cache::cad_cache_dir`]。GUI は設定のフォルダの `cad` に決める）
pub fn default_cache_dir() -> PathBuf {
    crate::cache::cad_cache_dir()
}

/// キャッシュのファイル（[`crate::cache::cad_cache_path`]）
pub fn cache_path(dir: &Path, item: &str, url: &str) -> PathBuf {
    crate::cache::cad_cache_path(dir, item, url)
}

/// 品の STEP を取る。キャッシュ → 置き場 → 配布元（`cad.step`）の順に見て、配布元から取ったら置き場にも上げる。
/// 品の簡易外形と測った寸法を比べる。
/// 取れなかったら Err（呼ぶ側は簡易外形のまま描き、品ページ `url` を示す）
pub fn fetch_item(dir: &Path, name: &str, item: &UserItem) -> lensbench_core::Result<CadStep> {
    fetch_item_from(dir, name, item, store().as_ref(), true)
}

/// [`fetch_item`] の、品の URL（`cad.step`）へは取りに行かない版（キャッシュと置き場だけ）。URL を決めるのが離れた所の
/// 相手のとき（serve --allow-remote）、このプロセスから届く内側の口を読ませないように
pub fn fetch_item_stored(
    dir: &Path,
    name: &str,
    item: &UserItem,
) -> lensbench_core::Result<CadStep> {
    fetch_item_from(dir, name, item, store().as_ref(), false)
}

/// [`fetch_item`] の置き場を指定する版（None は置き場を使わない）
pub fn fetch_item_with(
    dir: &Path,
    name: &str,
    item: &UserItem,
    store: Option<&Store>,
) -> lensbench_core::Result<CadStep> {
    fetch_item_from(dir, name, item, store, true)
}

fn fetch_item_from(
    dir: &Path,
    name: &str,
    item: &UserItem,
    store: Option<&Store>,
    vendor: bool,
) -> lensbench_core::Result<CadStep> {
    let url = item.cad.step.trim();
    if url.is_empty() && store.is_none() {
        return Err(format!("{name} has no STEP URL (cad.step)").into());
    }
    let found = crate::cache::cad_cache_find(dir, name, url);
    let cached = found.is_some();
    let path = found.unwrap_or_else(|| cache_path(dir, name, url));
    let mut source = Source::Cache;
    let mut store_notes = Vec::new();
    let text = if cached {
        crate::found::read_cached(&path)?
    } else {
        let key = store_key(&path);
        let from_store = match store {
            Some(s) => match s.get(&key) {
                Ok(b) => b,
                Err(e) => {
                    store_notes.push(String::from(e));
                    None
                }
            },
            None => None,
        };
        let b = match from_store {
            Some(b) => {
                source = Source::Store;
                b
            }
            None if url.is_empty() => {
                let mut e = format!("{name} has no STEP URL (cad.step) and is not in the store");
                for n in &store_notes {
                    e.push_str(&format!("（{n}）"));
                }
                return Err(e.into());
            }
            None if !vendor => {
                return Err(format!(
                    "{name} is not in the cache or the store (with --allow-remote, STEP files are not fetched from the URLs in catalogs)"
                )
                .into());
            }
            None => {
                source = Source::Vendor;
                step_bytes(download(url, SILENT, TOTAL)?)?
            }
        };
        write_cache(dir, &path, &crate::detail::gzip(&b))?;
        if source == Source::Vendor {
            // 読み取り専用の置き場（配る exe に組み込んだ GET だけのトークン）には上げない
            if let Some(s) = store.filter(|s| !s.read_only) {
                match s.put(&key, &b) {
                    Ok(()) => source = Source::VendorUploaded,
                    Err(e) => store_notes.push(String::from(e)),
                }
            }
        }
        b
    };
    let (measured, notes) = crate::detail::measure(item, &text);
    Ok(CadStep {
        item: name.to_string(),
        url: url.to_string(),
        path,
        cached,
        source,
        store_notes,
        measured,
        notes,
    })
}

/// キャッシュに書く（途中で止まっても壊れたファイルを残さない）
pub(crate) fn write_cache(dir: &Path, path: &Path, b: &[u8]) -> lensbench_core::Result<()> {
    use lensbench_core::vfs;
    vfs::create_dir_all(dir).map_err(lensbench_core::Error::io_at(dir.display()))?;
    vfs::write_atomic(path, b).map_err(lensbench_core::Error::io_at(path.display()))
}

/// 置き場の鍵（キャッシュのファイル名から `.gz` を除いたもの）
pub fn store_key(cache_file: &Path) -> String {
    let n = cache_file
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    n.strip_suffix(".gz").map(str::to_string).unwrap_or(n)
}

/// 共有の置き場（自前の HTTP の口）。`GET <url>/<鍵>` で STEP（無ければ 404）、`PUT <url>/<鍵>` で上げる。
/// Cloudflare Access で守った口には、サービストークン（`id`・`secret`）を `CF-Access-Client-Id`・
/// `CF-Access-Client-Secret` の見出しで渡す
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Store {
    /// 口の URL（例 `https://example.pages.dev/cad`）
    pub url: String,
    /// Access のサービストークンの Client ID（空なら送らない）
    pub id: String,
    /// Access のサービストークンの Client Secret
    pub secret: String,
    /// 読むだけ（[`Store::put`] は誤り、品の STEP を取ったときも上げない）。配る exe に組み込む読み取り用の
    /// トークンはこれにする（exe から取り出しても置き場には書けない）
    pub read_only: bool,
}

static STORE: std::sync::Mutex<Option<Store>> = std::sync::Mutex::new(None);

static DEFAULT_STORE: std::sync::Mutex<Option<Store>> = std::sync::Mutex::new(None);

/// 組み込みの置き場（配る版がビルドのときに決めたもの）。設定・環境変数の無いときに使う
pub fn set_default_store(s: Option<Store>) {
    *DEFAULT_STORE.lock_ok() = s.filter(|s| !s.url.trim().is_empty());
}

/// 置き場を決める（GUI の設定）。None・URL が空なら環境変数に戻す
pub fn set_store(s: Option<Store>) {
    *STORE.lock_ok() = s.filter(|s| !s.url.trim().is_empty());
}

/// 今の置き場: [`set_store`] で決めたもの、無ければ環境変数 `LENSBENCH_CAD_STORE`（URL）・
/// `LENSBENCH_CAD_STORE_ID`・`LENSBENCH_CAD_STORE_SECRET`、無ければ組み込みの置き場（[`set_default_store`]）。
/// 組み込みの置き場は、URL の環境変数が無くトークン（ID・SECRET）の環境変数があれば、そのトークンで読み書きする
/// （組み込みは読み取り用、書き込み用のトークンは手元の環境変数だけに置く）。
/// どれも無ければ None（配布元だけ）
pub fn store() -> Option<Store> {
    let env = |k: &str| std::env::var(k).unwrap_or_default().trim().to_string();
    resolve_store(
        STORE.lock_ok().clone(),
        [
            env("LENSBENCH_CAD_STORE"),
            env("LENSBENCH_CAD_STORE_ID"),
            env("LENSBENCH_CAD_STORE_SECRET"),
        ],
        DEFAULT_STORE.lock_ok().clone(),
    )
}

/// [`store`] の決め方（環境変数は [URL, ID, SECRET]）
fn resolve_store(set: Option<Store>, env: [String; 3], default: Option<Store>) -> Option<Store> {
    if set.is_some() {
        return set;
    }
    let [url, id, secret] = env;
    if !url.is_empty() {
        return Some(Store {
            url,
            id,
            secret,
            read_only: false,
        });
    }
    default.map(|d| {
        if id.is_empty() || secret.is_empty() {
            d
        } else {
            Store {
                id,
                secret,
                read_only: false,
                ..d
            }
        }
    })
}

/// 組み込みの置き場があるか（GUI の欄の説明に使う）
pub fn has_default_store() -> bool {
    DEFAULT_STORE.lock_ok().is_some()
}

// secret を出さない
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("url", &self.url)
            .field("id", &self.id)
            .field("secret", &if self.secret.is_empty() { "" } else { "***" })
            .field("read_only", &self.read_only)
            .finish()
    }
}

impl Store {
    /// トークンを送るのは https の口だけ（試験の手元の口 http://127.0.0.1・localhost は許す）
    fn check_scheme(&self) -> lensbench_core::Result<()> {
        let u = self.url.trim();
        // http は手元の口だけ（ホストが 127.0.0.1・localhost にちょうど一致）
        // つなぐ側と同じ読み方でホストを見る（`http://localhost:x@host/` のホストは host）
        let local = (u.parse::<ureq::http::Uri>()).is_ok_and(|u| {
            u.scheme_str() == Some("http") && matches!(u.host(), Some("127.0.0.1" | "localhost"))
        });
        if self.id.trim().is_empty() || u.starts_with("https://") || local {
            Ok(())
        } else {
            Err(format!("a store that gets a token must be https: {u}").into())
        }
    }

    fn url_of(&self, key: &str) -> String {
        let k: String = key
            .chars()
            .map(|c| match c {
                // + はそのまま（受け口が道をデコードしなくても鍵の形に合う）
                // / は鍵の中の区切り（膜のモデルは coat/<膜>-<ハッシュ>.lbcb）
                'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '+' | '/' => c.to_string(),
                c => {
                    let mut b = [0u8; 4];
                    c.encode_utf8(&mut b)
                        .bytes()
                        .map(|x| format!("%{x:02X}"))
                        .collect()
                }
            })
            .collect();
        format!("{}/{k}", self.url.trim().trim_end_matches('/'))
    }

    fn agent() -> ureq::Agent {
        // Access のログインへの転送は追わずに誤りにする（ログインのページを STEP と取り違えない）
        limited(SILENT, TOTAL)
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into()
    }

    fn auth<B>(&self, r: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        if self.id.trim().is_empty() {
            r
        } else {
            r.header("CF-Access-Client-Id", self.id.trim())
                .header("CF-Access-Client-Secret", self.secret.trim())
        }
    }

    fn status_err(&self, what: &str, st: u16) -> lensbench_core::Error {
        match st {
            301..=303 | 307 | 308 | 401 | 403 => format!(
                "can't {what} the store ({st}; check the Access service token): {}",
                self.url
            ),
            _ => format!("can't {what} the store ({st}): {}", self.url),
        }
        .into()
    }

    /// 鍵の STEP（無ければ Ok(None)）
    pub fn get(&self, key: &str) -> lensbench_core::Result<Option<Vec<u8>>> {
        match self.get_raw(key)? {
            None => Ok(None),
            Some(b) => Ok(step_bytes(b).map(Some).map_err(|e| {
                format!(
                    "the store content is not a STEP ({}): {e}",
                    self.url_of(key)
                )
            })?),
        }
    }

    /// 鍵の中身（確かめない。無ければ Ok(None)）
    pub fn get_raw(&self, key: &str) -> lensbench_core::Result<Option<Vec<u8>>> {
        self.check_scheme()?;
        let u = self.url_of(key);
        let mut r = self
            .auth(Self::agent().get(&u))
            .call()
            .map_err(why)
            .map_err(|e| format!("the store can't be read ({u}): {e}"))?;
        let st = r.status().as_u16();
        if st == 404 {
            return Ok(None);
        }
        if st != 200 {
            return Err(self.status_err("reach", st));
        }
        let mut b = Vec::new();
        r.body_mut()
            .as_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut b)
            .map_err(why_io)
            .map_err(|e| format!("the store can't be read ({u}): {e}"))?;
        if b.len() as u64 > MAX_BYTES {
            return Err(format!("the store content is too large: {u}").into());
        }
        Ok(Some(b))
    }

    /// 鍵で上げる（STEP・膜のモデル）。STEP は gzip にして上げる（取るときは [`step_bytes`] が展開する）
    pub fn put(&self, key: &str, step: &[u8]) -> lensbench_core::Result<()> {
        if self.read_only {
            return Err(format!(
                "not uploading to a read-only store (put a write token in LENSBENCH_CAD_STORE_ID and LENSBENCH_CAD_STORE_SECRET): {}",
                self.url
            ).into());
        }
        self.check_scheme()?;
        let u = self.url_of(key);
        let is_step = key.ends_with(".step");
        let gz;
        let body = if is_step && !step.starts_with(&[0x1f, 0x8b]) {
            gz = crate::detail::gzip(step);
            &gz[..]
        } else {
            step
        };
        if body.len() as u64 > MAX_BYTES {
            let mb = MAX_BYTES >> 20;
            if is_step {
                return Err(
                    format!("can't upload to the store (over {mb} MB even gzipped): {u}").into(),
                );
            }
            return Err(format!("can't upload to the store (over {mb} MB): {u}").into());
        }
        let r = self
            .auth(Self::agent().put(&u))
            .header(
                "Content-Type",
                if is_step {
                    "application/gzip"
                } else {
                    "application/octet-stream"
                },
            )
            .send(body)
            .map_err(why)
            .map_err(|e| format!("can't upload to the store ({u}): {e}"))?;
        let st = r.status().as_u16();
        if (200..300).contains(&st) {
            Ok(())
        } else {
            Err(self.status_err("upload to", st))
        }
    }

    /// 鍵があるか（HEAD）
    pub fn has(&self, key: &str) -> lensbench_core::Result<bool> {
        self.check_scheme()?;
        let u = self.url_of(key);
        let r = self
            .auth(Self::agent().head(&u))
            .call()
            .map_err(why)
            .map_err(|e| format!("the store can't be read ({u}): {e}"))?;
        match r.status().as_u16() {
            200 => Ok(true),
            404 => Ok(false),
            st => Err(self.status_err("reach", st)),
        }
    }
}

/// 名前を比べる形（英数字だけを大文字で）
fn norm(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// 区切りで切り落とす側がメーカーの付け足しだけか（`ttn170465-e0w`・`TTN051068-E0W`・`22933-e0w`・`edm`・
/// `Newport`・`STP` など）。付け足しとみなす区切りは、`STP`・`STEP`・`E0W`、5 桁以上の数字か `TTN`・`ETN`・`DTN`・
/// `ITN` に数字が続く ID、小文字を含む 3 文字以上。それ以外（`B`・`PZ`・`MZ8`・`N` など）は別の品番の一部とみなす。
/// 残す側と同じ品番の繰り返し（OptoSigma の `C16_AP_12.7_STP__C16-AP-12.7`、Thorlabs の `CP1M12_M_cp1m12_m-e0w`・
/// `ELL12_ELL12-E0W`）も付け足し
fn is_decoration(dropped: &str, kept: &str) -> bool {
    let is_id = |u: &str| {
        let d = ["TTN", "ETN", "DTN", "ITN"]
            .iter()
            .find_map(|p| u.strip_prefix(p))
            .filter(|d| !d.is_empty());
        match d {
            Some(d) => d.chars().all(|c| c.is_ascii_digit()),
            None => u.len() >= 5 && u.chars().all(|c| c.is_ascii_digit()),
        }
    };
    // tag: 決まった付け足しを除いた残り、rest: さらに小文字の区切りも除いた残り
    let (mut tag, mut rest) = (String::new(), String::new());
    for t in dropped.split(['_', '-', ' ']) {
        let u = t.to_ascii_uppercase();
        if t.is_empty() || u == "STP" || u == "STEP" || u == "E0W" || is_id(&u) {
            continue;
        }
        tag.push_str(t);
        if !(t.len() >= 3 && t.chars().any(|c| c.is_ascii_lowercase())) {
            rest.push_str(t);
        }
    }
    let k = norm(kept);
    rest.is_empty() || norm(&rest) == k || norm(&tag) == k
}

/// 手元の STEP（.step・.stp・それを入れた .zip）のファイルを、カタログの品に当てる。ファイル名（拡張子を除く）の
/// 全体が品の名前と英数字だけで一致すればそれを当てる。全体で当たらない品には、区切り（`_`・`-`・空白）で切った
/// 前の部分・後ろの部分が一致し、切り落とした側がメーカーの付け足しだけ（[`is_decoration`]）のファイルを当てる
/// （`edm_11-211`・`CM1L03_ttn170465-e0w`・`C16_AP_12.7_STP__C16-AP-12.7`・`Newport-M-100.zip` など）。
/// `CFS1-B` を `CFS1` に、`PH-20-ARS-N` を `PH-20-ARS` に当てることはしない。
/// 1 つのファイルに品が 2 つ当たれば長い名前の方、1 つの品にファイルが 2 つ当たれば全体で一致した方、
/// 同じなら名前順で先の方。返すのは（品の名前、ファイル）の名前順の並びと、当たらなかったファイル
pub fn match_files<'a>(
    items: impl IntoIterator<Item = &'a str>,
    files: &[PathBuf],
) -> (Vec<(String, PathBuf)>, Vec<PathBuf>) {
    let mut by_norm: std::collections::HashMap<String, Vec<&str>> = Default::default();
    for n in items {
        let k = norm(n);
        if k.len() >= 3 {
            by_norm.entry(k).or_default().push(n);
        }
    }
    let mut files: Vec<PathBuf> = files.to_vec();
    files.sort();
    // 品 → （全体で一致したか、ファイル）
    let mut got: std::collections::BTreeMap<String, (bool, PathBuf)> = Default::default();
    let mut miss = Vec::new();
    for f in &files {
        let stem = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut cands = vec![(stem.as_str(), true)];
        for (i, c) in stem.char_indices() {
            if matches!(c, '_' | '-' | ' ') {
                let (head, tail) = (&stem[..i], &stem[i + c.len_utf8()..]);
                if is_decoration(tail, head) {
                    cands.push((head, false));
                }
                if is_decoration(head, tail) {
                    cands.push((tail, false));
                }
            }
        }
        let best = cands
            .iter()
            .filter_map(|(c, whole)| by_norm.get(&norm(c)).map(|ns| (ns, *whole)))
            .flat_map(|(ns, whole)| ns.iter().map(move |n| (*n, whole)))
            .max_by_key(|(n, whole)| (norm(n).len(), *whole, std::cmp::Reverse(*n)));
        match best {
            Some((n, whole)) => {
                let e = got.entry(n.to_string()).or_insert((whole, f.clone()));
                if whole && !e.0 {
                    *e = (true, f.clone());
                }
            }
            None => miss.push(f.clone()),
        }
    }
    (got.into_iter().map(|(n, (_, f))| (n, f)).collect(), miss)
}

/// フォルダの中のファイル（下のフォルダも。名前の順）。リンクで同じフォルダが何度も出てきても 1 度だけ見る
/// （上のフォルダを指すリンクがあっても終わる）
fn files_under(dir: &Path) -> lensbench_core::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let at = || lensbench_core::Error::io_at(d.display());
        if !seen.insert(std::fs::canonicalize(&d).map_err(at())?) {
            continue;
        }
        for e in std::fs::read_dir(&d).map_err(at())? {
            let p = e?.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// フォルダの中の STEP（.step・.stp・.zip、下のフォルダも）
pub fn step_files(dir: &Path) -> lensbench_core::Result<Vec<PathBuf>> {
    let mut files = files_under(dir)?;
    files.retain(|p| {
        let n = p.to_string_lossy().to_ascii_lowercase();
        [".step", ".stp", ".zip", ".step.gz"]
            .iter()
            .any(|x| n.ends_with(x))
    });
    Ok(files)
}

/// [`step_files`] と同じだが、STEP を 2 つ以上入れた zip は中の STEP を 1 つずつ `<zip>/<中の道>` の形で返す
/// （束ねた zip の中身を品に当てるため。[`read_source`] で読む）。STEP が 1 つの zip は zip のまま
pub fn step_sources(dir: &Path) -> lensbench_core::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for f in step_files(dir)? {
        let is_zip = f
            .extension()
            .map(|x| x.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        let entries = if is_zip { zip_steps(&f) } else { Vec::new() };
        if entries.len() >= 2 {
            out.extend(entries.iter().map(|n| f.join(n)));
        } else {
            out.push(f);
        }
    }
    out.sort();
    Ok(out)
}

/// zip の中の .step・.stp の名前（読めなければ空）。zip の外を指す名前（絶対パス・`..`）は除く（[`read_source`] が
/// zip の道につないで使う）
fn zip_steps(f: &Path) -> Vec<String> {
    let Ok(file) = std::fs::File::open(f) else {
        return Vec::new();
    };
    let Ok(z) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    let mut v: Vec<String> = z
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            lensbench_core::vfs::is_below(n) && (l.ends_with(".step") || l.ends_with(".stp"))
        })
        .collect();
    v.sort();
    v
}

/// ファイルを読む。無ければ、道の途中の zip の中のもの（[`step_sources`] の `<zip>/<中の道>`）を読む
pub fn read_source(path: &Path) -> lensbench_core::Result<Vec<u8>> {
    if path.is_file() {
        // 大きすぎるファイルは読む前に断る
        let at = || lensbench_core::Error::io_at(path.display());
        if std::fs::metadata(path).map_err(at())?.len() > MAX_STEP {
            return Err(format!("{} is too large", path.display()).into());
        }
        return std::fs::read(path).map_err(lensbench_core::Error::io_at(path.display()));
    }
    for z in path.ancestors().skip(1) {
        if z.is_file() {
            let entry = path
                .strip_prefix(z)
                .map_err(|e| e.to_string())?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let file = std::fs::File::open(z).map_err(|e| format!("{}: {e}", z.display()))?;
            let mut a = zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", z.display()))?;
            let f = a
                .by_name(&entry)
                .map_err(|e| format!("{entry} of {}: {e}", z.display()))?;
            let mut out = Vec::new();
            f.take(MAX_STEP + 1)
                .read_to_end(&mut out)
                .map_err(lensbench_core::Error::io_at(format!(
                    "{entry} of {}",
                    z.display()
                )))?;
            if out.len() as u64 > MAX_STEP {
                return Err(format!("{entry} of {} is too large", z.display()).into());
            }
            return Ok(out);
        }
    }
    Err(format!("{}: no such file", path.display()).into())
}

/// ユーザーカタログを読む。フォルダなら中の .json・.json.gz を全部（下のフォルダも）読んで品を合わせる
pub fn load_catalogs(path: &Path) -> lensbench_core::Result<lensbench_project::UserCatalog> {
    if !path.is_dir() {
        return lensbench_project::UserCatalog::load(path);
    }
    let mut files = files_under(path)?;
    files.retain(|p| {
        let n = p.to_string_lossy().to_ascii_lowercase();
        n.ends_with(".json") || n.ends_with(".json.gz")
    });
    let mut all = lensbench_project::UserCatalog::default();
    for f in &files {
        // 品の無い JSON（目録など）は読めなくても飛ばす
        let Ok(c) = lensbench_project::UserCatalog::load(f) else {
            continue;
        };
        for (k, v) in c.items {
            all.items.entry(k).or_insert(v);
        }
    }
    if all.items.is_empty() {
        return Err(format!(
            "no catalog (a .json or .json.gz with items) in {}",
            path.display()
        )
        .into());
    }
    Ok(all)
}

/// 置き場に上げるファイルの選び方
pub enum UploadFrom<'a> {
    /// キャッシュのフォルダの STEP をそのまま（ファイル名が鍵）
    Cache(&'a Path),
    /// フォルダの STEP（zip の中も）をファイル名で機構部品の品に当てる（cad-step と同じ鍵）
    CatalogDir { catalog: &'a Path, dir: &'a Path },
    /// 1 品だけ、ファイルを指定して
    CatalogItem {
        catalog: &'a Path,
        item: &'a str,
        file: &'a Path,
    },
}

/// 上げるもの（鍵・ファイル・品の名前、キャッシュなら品は空）と、品に当たらなかったファイル
pub type UploadJobs = (Vec<(String, PathBuf, String)>, Vec<PathBuf>);

/// カタログの品の置き場の鍵（cad-step がキャッシュに置く名前と同じ）
fn catalog_key(
    cat: &lensbench_project::UserCatalog,
    catalog: &Path,
    name: &str,
) -> lensbench_core::Result<String> {
    let it = cat
        .items
        .get(name)
        .ok_or_else(|| format!("no item {name} in {}", catalog.display()))?;
    Ok(store_key(&cache_path(Path::new(""), name, &it.cad.step)))
}

/// 上げるものを決める（上げはしない。上げるのは [`upload_file`]）
pub fn upload_jobs(from: UploadFrom) -> lensbench_core::Result<UploadJobs> {
    let mut jobs = Vec::new();
    let mut unmatched = Vec::new();
    match from {
        UploadFrom::Cache(d) => {
            for f in step_files(d)? {
                let n = f.to_string_lossy();
                if n.ends_with(".step") || n.ends_with(".step.gz") {
                    jobs.push((store_key(&f), f, String::new()));
                }
            }
        }
        UploadFrom::CatalogItem {
            catalog,
            item,
            file,
        } => {
            let cat = load_catalogs(catalog)?;
            jobs.push((
                catalog_key(&cat, catalog, item)?,
                file.to_path_buf(),
                item.to_string(),
            ));
        }
        UploadFrom::CatalogDir { catalog, dir } => {
            let cat = load_catalogs(catalog)?;
            // 機構部品（mech）の品だけに当てる
            let names = cat
                .items
                .iter()
                .filter(|(_, it)| it.mech().is_some())
                .map(|(k, _)| k.as_str());
            let (got, miss) = match_files(names, &step_sources(dir)?);
            unmatched = miss;
            for (name, f) in got {
                jobs.push((catalog_key(&cat, catalog, &name)?, f, name));
            }
        }
    }
    Ok((jobs, unmatched))
}

/// 置き場に上げた結果（1 ファイル）
#[derive(Debug, Clone)]
pub struct Uploaded {
    pub key: String,
    pub file: PathBuf,
    /// 品の名前（キャッシュをそのまま上げたときは空）
    pub item: String,
    /// "uploaded"・"exists"（置き場にあったので上げない）・"dry_run"・"error"
    pub status: &'static str,
    pub error: String,
}

impl Uploaded {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "key": self.key, "file": self.file.display().to_string(), "item": self.item,
            "status": self.status, "error": self.error,
        })
    }
}

/// 1 ファイルを鍵で上げる（STEP か確かめる。overwrite でなければ置き場にある鍵は上げない）
pub fn upload_file(
    store: &Store,
    key: &str,
    file: &Path,
    item: &str,
    overwrite: bool,
    dry_run: bool,
) -> Uploaded {
    let mut u = Uploaded {
        key: key.to_string(),
        file: file.to_path_buf(),
        item: item.to_string(),
        status: "error",
        error: String::new(),
    };
    let r = (|| -> lensbench_core::Result<&'static str> {
        let b = step_bytes(read_source(file)?)?;
        if dry_run {
            return Ok("dry_run");
        }
        if !overwrite && store.has(key)? {
            return Ok("exists");
        }
        store.put(key, &b)?;
        Ok("uploaded")
    })();
    match r {
        Ok(s) => u.status = s,
        Err(e) => u.error = String::from(e),
    }
    u
}

/// 相手が黙っている時間の限り。つながらない所（パケットを捨てる網など）で、全体の限り [`TOTAL`] まで待たせない
const SILENT: Duration = Duration::from_secs(20);

/// 1 回のやりとり全体の限り（遅い回線で大きい STEP を取る分）
const TOTAL: Duration = Duration::from_secs(120);

/// 時間の限りを決めた HTTP の設定: 名前を引く・つなぐ・答えの頭を待つのがそれぞれ silent まで、本文は silent の間
/// 1 バイトも進まなければやめる。全体は total まで
fn limited(
    silent: Duration,
    total: Duration,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let s = Some(silent);
    ureq::Agent::config_builder()
        .timeout_global(Some(total))
        .timeout_resolve(s)
        .timeout_connect(s)
        .timeout_recv_response(s)
        .timeout_per_read(s)
        .timeout_per_write(s)
        .user_agent(concat!("lensbench/", env!("CARGO_PKG_VERSION")))
}

/// 通信の誤りの文（時間切れは分かる文に）
fn why(e: ureq::Error) -> String {
    match e {
        // 届いてはいるが、全体の限りまでに終わらなかった
        ureq::Error::Timeout(ureq::Timeout::Global) => TOO_SLOW.into(),
        ureq::Error::Timeout(_) => TIMED_OUT.into(),
        e => e.to_string(),
    }
}

/// 本文を読む間の誤りの文（ureq は時間切れを io の誤りに包む）
fn why_io(e: std::io::Error) -> String {
    why(ureq::Error::from(e))
}

const TIMED_OUT: &str = "timed out waiting for the server";
const TOO_SLOW: &str = "the transfer didn't finish in time";

/// URL の中身（http・https。環境変数のプロキシを使う）。相手が silent の間黙るか、total までに終わらなければ誤り
fn download(url: &str, silent: Duration, total: Duration) -> lensbench_core::Result<Vec<u8>> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("STEP URLs must be http(s): {url}").into());
    }
    let agent: ureq::Agent = limited(silent, total).build().into();
    let mut r = agent
        .get(url)
        .call()
        .map_err(why)
        .map_err(|e| format!("the STEP can't be fetched ({url}): {e}"))?;
    let mut b = Vec::new();
    r.body_mut()
        .as_reader()
        .take(MAX_STEP + 1)
        .read_to_end(&mut b)
        .map_err(why_io)
        .map_err(|e| format!("the STEP can't be fetched ({url}): {e}"))?;
    if b.len() as u64 > MAX_STEP {
        return Err(format!("the STEP is too large (over {} MB): {url}", MAX_STEP >> 20).into());
    }
    Ok(b)
}

/// 取った中身から STEP の文字を取り出す（gzip なら展開、zip なら中の最初の .step・.stp）。STEP でなければ Err
/// （ログインの要るページの HTML など）
pub fn step_bytes(b: Vec<u8>) -> lensbench_core::Result<Vec<u8>> {
    let b = crate::detail::gunzip(b, MAX_STEP)?;
    let b = if b.starts_with(b"PK\x03\x04") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b))
            .map_err(|e| format!("the zip can't be read: {e}"))?;
        let name = z
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.into_owned()))
            .filter(|n| {
                let l = n.to_ascii_lowercase();
                l.ends_with(".step") || l.ends_with(".stp")
            })
            .min()
            .ok_or("no .step or .stp in the zip")?;
        let f = z
            .by_name(&name)
            .map_err(|e| format!("{name} in the zip: {e}"))?;
        let mut out = Vec::new();
        f.take(MAX_STEP + 1)
            .read_to_end(&mut out)
            .map_err(lensbench_core::Error::io_at(format!("{name} in the zip")))?;
        if out.len() as u64 > MAX_STEP {
            return Err(format!("{name} in the zip is too large").into());
        }
        out
    } else {
        b
    };
    let head = String::from_utf8_lossy(&b[..b.len().min(256)]).to_ascii_uppercase();
    if !head
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with("ISO-10303-21")
    {
        return Err(
            "the fetched content is not a STEP (ISO-10303-21) (a page that needs a login?)".into(),
        );
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_is_gzip() {
        let d = std::env::temp_dir().join(format!("lb-cad-find-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = cache_path(&d, "X1", "u");
        assert!(p.to_string_lossy().ends_with(".step.gz"));
        assert_eq!(store_key(&p), store_key(&p.with_extension("")));
        assert!(store_key(&p).ends_with(".step"));
        assert_eq!(crate::cache::cad_cache_find(&d, "X1", "u"), None);
        // gzip でない以前の形の .step は使わない
        std::fs::write(p.with_extension(""), b"ISO-10303-21;").unwrap();
        assert_eq!(crate::cache::cad_cache_find(&d, "X1", "u"), None);
        std::fs::write(&p, crate::detail::gzip(b"ISO-10303-21;")).unwrap();
        assert_eq!(crate::cache::cad_cache_find(&d, "X1", "u"), Some(p.clone()));
        let gz = std::fs::read(&p).unwrap();
        assert_eq!(step_bytes(gz).unwrap(), b"ISO-10303-21;");
        std::fs::remove_dir_all(&d).ok();
    }

    /// つながるが黙っている口・本文の途中で止まる口では、全体の限りを待たずに時間切れの誤りになる。少しずつ届き続ける口は
    /// 黙っていないので、全体の限りで別の文の誤りになる
    #[test]
    fn a_silent_server_times_out() {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 1024];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = b"HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\nISO";
                if buf[..n].starts_with(b"GET /half") {
                    let _ = s.write_all(head);
                } else if buf[..n].starts_with(b"GET /slow") {
                    let _ = s.write_all(head);
                    while s.write_all(b"x").is_ok() {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                kept.push(s);
            }
        });
        let ms = Duration::from_millis;
        for (p, total, why) in [
            ("quiet", TOTAL, TIMED_OUT),
            ("half", TOTAL, TIMED_OUT),
            ("slow", ms(2000), TOO_SLOW),
        ] {
            let t = std::time::Instant::now();
            let e = download(&format!("{base}/{p}"), ms(1000), total).unwrap_err();
            assert!(e.to_string().ends_with(why), "{p}: {e}");
            assert!(t.elapsed() < Duration::from_secs(10), "{p}");
        }
    }

    #[test]
    fn cache_path_depends_on_item_and_url() {
        let d = Path::new("c");
        let a = cache_path(d, "SM1L10", "https://example.com/a.step");
        assert!(a.starts_with(d));
        assert!(a
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("SM1L10-"));
        assert_ne!(a, cache_path(d, "SM1L10", "https://example.com/b.step"));
        assert_ne!(a, cache_path(d, "SM1L05", "https://example.com/a.step"));
        let w = cache_path(d, "a/b:c", "u");
        assert!(w
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("a_b_c-"));
    }

    #[test]
    fn match_files_finds_part_numbers_in_vendor_names() {
        let items = [
            "11-211",
            "CM1L03",
            "CMA1",
            "C16-AP-12.7",
            "C16-AP-12.7A",
            "M-100.5",
        ];
        let files: Vec<PathBuf> = [
            "edm_11-211.step",
            "CM1L03_ttn170465-e0w.step",
            "CMA1_cma1-e0w.step",
            "C16_AP_12.7_STP__C16-AP-12.7.stp",
            "C16_AP_12.7A_STP__C16-AP-12.7A.stp",
            "Newport-M-100_5.zip",
            "other.step",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let (got, miss) = match_files(items, &files);
        let g: Vec<(&str, &str)> = got
            .iter()
            .map(|(n, f)| (n.as_str(), f.to_str().unwrap()))
            .collect();
        assert_eq!(
            g,
            [
                ("11-211", "edm_11-211.step"),
                ("C16-AP-12.7", "C16_AP_12.7_STP__C16-AP-12.7.stp"),
                ("C16-AP-12.7A", "C16_AP_12.7A_STP__C16-AP-12.7A.stp"),
                ("CM1L03", "CM1L03_ttn170465-e0w.step"),
                ("CMA1", "CMA1_cma1-e0w.step"),
                ("M-100.5", "Newport-M-100_5.zip"),
            ]
        );
        assert_eq!(miss, [PathBuf::from("other.step")]);
    }

    #[test]
    fn match_files_does_not_take_longer_part_numbers() {
        // 正しいファイルが同じフォルダにあっても、長い別品番のファイルを当てていた
        let items = [
            "CFS1",
            "KC1T",
            "PRM1",
            "PH-20-ARS",
            "MHX-25.4A",
            "CM1L03",
            "C4W-CC",
            "B5C1",
            "CP1M12/M",
            "ELL12",
        ];
        let files: Vec<PathBuf> = [
            "CFS1-B.step",
            "CFS1.step",
            "KC1-T-PZ.step",
            "KC1T-Step.step",
            "PRM1_MZ8.step",
            "PH_20_ARS_N_STP__PH-20-ARS-N.stp",
            "MHX-25.4A-PDM.stp",
            "CM1L03_ttn170465-e0w.step",
            "C4W-CC_22933-e0w.step",
            "B5C1_TTN051068-E0W.step",
            "CP1M12_M_cp1m12_m-e0w.step",
            "ELL12_ELL12-E0W.step",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let (got, miss) = match_files(items, &files);
        let g: Vec<(&str, &str)> = got
            .iter()
            .map(|(n, f)| (n.as_str(), f.to_str().unwrap()))
            .collect();
        assert_eq!(
            g,
            [
                ("B5C1", "B5C1_TTN051068-E0W.step"),
                ("C4W-CC", "C4W-CC_22933-e0w.step"),
                ("CFS1", "CFS1.step"),
                ("CM1L03", "CM1L03_ttn170465-e0w.step"),
                ("CP1M12/M", "CP1M12_M_cp1m12_m-e0w.step"),
                ("ELL12", "ELL12_ELL12-E0W.step"),
                ("KC1T", "KC1T-Step.step"),
            ]
        );
        let m: Vec<&str> = miss.iter().map(|f| f.to_str().unwrap()).collect();
        assert_eq!(
            m,
            [
                "CFS1-B.step",
                "KC1-T-PZ.step",
                "MHX-25.4A-PDM.stp",
                "PH_20_ARS_N_STP__PH-20-ARS-N.stp",
                "PRM1_MZ8.step",
            ]
        );
    }

    /// 組み込みの読み取り用の置き場には上げない。書き込みは手元の環境変数のトークンだけ
    #[test]
    fn xct14_read_only_store_does_not_put_and_env_token_overrides_default() {
        let ro = Store {
            url: "https://x.example/cad".into(),
            id: "read".into(),
            secret: "r".into(),
            read_only: true,
        };
        let e = ro
            .put("A-0123456789abcdef.step", b"ISO-10303-21;")
            .unwrap_err();
        assert!(e.message().unwrap_or_default().contains("read-only"), "{e}");
        let none = || [String::new(), String::new(), String::new()];
        // 環境変数が無ければ組み込みのまま（読むだけ）
        assert_eq!(
            resolve_store(None, none(), Some(ro.clone())),
            Some(ro.clone())
        );
        // ID・SECRET の環境変数があれば、組み込みの URL に書き込み用のトークン
        let w = resolve_store(
            None,
            [String::new(), "write".into(), "w".into()],
            Some(ro.clone()),
        )
        .unwrap();
        assert_eq!(
            (w.url.as_str(), w.id.as_str(), w.read_only),
            ("https://x.example/cad", "write", false)
        );
        // 片方だけでは差し替えない
        let half = resolve_store(
            None,
            [String::new(), "write".into(), String::new()],
            Some(ro.clone()),
        );
        assert_eq!(half, Some(ro.clone()));
        // URL の環境変数は組み込みより先
        let u = resolve_store(
            None,
            ["https://y/cad".into(), String::new(), String::new()],
            Some(ro.clone()),
        )
        .unwrap();
        assert_eq!((u.url.as_str(), u.read_only), ("https://y/cad", false));
        // 設定で決めたものが一番先
        let set = Store {
            url: "https://z/cad".into(),
            ..Default::default()
        };
        assert_eq!(
            resolve_store(Some(set.clone()), none(), Some(ro)),
            Some(set)
        );
    }

    #[test]
    fn store_url_escapes_key() {
        let s = Store {
            url: "https://x.example/cad/".into(),
            ..Default::default()
        };
        assert_eq!(s.url_of("A+B 1.step"), "https://x.example/cad/A+B%201.step");
        assert!(!format!(
            "{:?}",
            Store {
                secret: "S3".into(),
                ..s.clone()
            }
        )
        .contains("S3"));
        let t = |url: &str| {
            Store {
                url: url.into(),
                id: "i".into(),
                secret: "s".into(),
                read_only: false,
            }
            .check_scheme()
        };
        assert!(t("https://x/cad").is_ok());
        assert!(t("http://127.0.0.1:9/cad").is_ok());
        assert!(t("http://x.example/cad").is_err());
        assert!(t("http://localhost/cad").is_ok());
        assert!(t("http://localhost.example.com/cad").is_err());
        assert!(t("http://127.0.0.1.example.com/cad").is_err());
        assert!(t("http://localhost:7000/cad").is_ok());
        // 「:」「@」の前はホストではない（利用者の名前とパスワード）
        assert!(t("http://localhost:x@x.example/cad").is_err());
        assert!(t("http://127.0.0.1@x.example/cad").is_err());
        let plain = Store {
            url: "http://x.example/cad".into(),
            ..Default::default()
        };
        assert!(plain.check_scheme().is_ok());
    }

    /// zip の外を指す名前（絶対パス・`..`）は、zip の中の STEP に数えない
    #[test]
    fn zip_entries_stay_in_the_zip() {
        let d = std::env::temp_dir().join(format!("lb-cad-zip-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(d.join("a.zip")).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for n in ["/etc/x.step", "../../y.step", "s/b.step", "c.stp"] {
            z.start_file(n, o).unwrap();
        }
        z.finish().unwrap();
        let zip = d.join("a.zip");
        assert_eq!(
            step_sources(&d).unwrap(),
            [zip.join("c.stp"), zip.join("s/b.step")]
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn step_bytes_accepts_step_and_zip_and_rejects_html() {
        let step = b"ISO-10303-21;\nHEADER;\nENDSEC;\n".to_vec();
        assert_eq!(step_bytes(step.clone()).unwrap(), step);
        assert!(step_bytes(b"<!DOCTYPE html><html>".to_vec()).is_err());
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("readme.txt", o).unwrap();
            std::io::Write::write_all(&mut z, b"x").unwrap();
            z.start_file("part.STP", o).unwrap();
            std::io::Write::write_all(&mut z, &step).unwrap();
            z.finish().unwrap();
        }
        assert_eq!(step_bytes(buf.into_inner()).unwrap(), step);
    }
}
