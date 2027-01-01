//! lensbench の Web 版の入口。GUI（lensbench-gui）をブラウザのキャンバスで動かす。
//!
//! ファイルシステムが無いので、見本の系・公開用のガラス・例題のカタログを wasm に同梱し、起動時に
//! [`lensbench_core::vfs`] の置き場（/lensbench/...）へ入れる。日本語のフォントはページ（index.html）が
//! 読み込んで [`start`] に渡す。
//!
//! 計算は Web Worker（`worker.js`）の中の同じ wasm で回す（[`worker_init`]・[`worker_call`]）。
//!
//! 別の入口（非公開版など）は、この crate を依存にした wasm の crate を作り、`#[wasm_bindgen(start)]` で
//! カタログの形式・プラグインを登録して [`set_extra`] でファイルを足す（JS の口・ページはこの crate のまま）。
//! スレッドありの版では、同じ wasm・同じメモリの見張りのスレッド（`monitor.js`）が、計算の途中で
//! 中断・停止・進み具合の問い合わせを受ける（`monitor_*`）。
#![allow(clippy::unwrap_used, clippy::panic)] // 入口の exe（計算の中身のクレートは検査の内）

/// メモリを大きめに広げる割り当て（[`lensbench_gui_run::grow`]。画面と計算の Web Worker の wasm の両方）
#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: lensbench_gui_run::grow::Grow = lensbench_gui_run::grow::Grow;

/// 並列: rayon のスレッドを Web Worker で作る（JS の initThreadPool(n)）。作った後に threads_ready
#[cfg(all(target_arch = "wasm32", feature = "threads"))]
pub use wasm_bindgen_rayon::init_thread_pool;

/// 別の入口（非公開版など）が足すファイルとカタログのフォルダ。[`set_extra`]
#[derive(Default, Clone)]
pub struct Extra {
    /// 置き場に入れるファイル（パス、中身）。画面と計算の Web Worker の両方に入れる
    pub files: Vec<(&'static str, &'static [u8])>,
    /// 起動のときに読んで置き場に入れる、ファイルの束（ページからの相対の URL）。大きいデータを wasm に
    /// 入れずに配る（Cloudflare Pages は 1 ファイル 25 MiB まで）。計算の Web Worker（serve と同じ要求・下書き）が
    /// それぞれ読む（2 回目からはブラウザのキャッシュ）。画面はカタログを読まない（一覧・フォルダの様子・STEP の
    /// 照合は下書きの Worker に頼む）ので読まない。束の形は [`unpack`]
    pub packs: Vec<&'static str>,
    /// ガラスのフォルダ（置き場のパス）
    pub glass_dirs: Vec<String>,
    /// レンズカタログのフォルダ（置き場のパス）
    pub lens_dirs: Vec<String>,
    /// 前もって作ったカタログの一覧（ページからの相対の URL、`.json` か `.json.gz`）。既定のフォルダの並び（見本の
    /// 玉・機構部品・カメラ・光源と lens_dirs、ガラスは見本と glass_dirs）の一覧は、画面が Web Worker の起動を待たずにこれを取って出す。
    /// 計算の Web Worker も起動のときに読み、後ろにフォルダを足した並びなら、その分だけを読んで足す
    /// （`lensbench_engine::set_prepared_lens_list`）。ビルドのときに `lensbench catalog-search --json` で作り、
    /// `lensbench_engine::split_rows` で行を分けておく（分けていないと画面は使わず、Web Worker が答える）
    pub lens_index: Option<&'static str>,
    /// 品の STEP の共有の置き場の URL（例 `/cad`。同じサイトの口なら Access のログインがそのまま効く）。
    /// あれば、カタログの詳細から品の STEP を取り、3D・書き出しで機構部品を詳しい形で描ける
    pub cad_store: Option<&'static str>,
    /// 端末をまたいで合わせる置き場の URL（例 `/store`。約束は lensbench-gui-run の web_remote.rs）。あれば、ブラウザに
    /// 残すファイル（読み込んだファイル・ユーザーカタログ）をその置き場と合わせ、別の端末の Web 版でも同じものを開ける
    pub file_store: Option<&'static str>,
    /// Google Drive・OneDrive のクライアント ID など。None なら組み立てのときの環境変数
    /// （[`CloudIds::from_build`]）。どれも空なら、開く・保存の先に出さない
    pub cloud: Option<CloudIds>,
}

/// Google Drive・OneDrive のクライアント ID など（ブラウザに出してよいものだけ。登録の手順は docs/web.md）
#[derive(Default, Clone, Debug)]
pub struct CloudIds {
    /// Google Cloud の OAuth クライアント ID（ウェブ アプリケーション）
    pub google_client_id: &'static str,
    /// Google Picker の API キー
    pub google_api_key: &'static str,
    /// Google Cloud のプロジェクトの番号（Picker で選んだファイルを drive.file で触れるようにする）
    pub google_app_id: &'static str,
    /// Microsoft Entra のアプリ（SPA）の ID
    pub onedrive_client_id: &'static str,
}

impl CloudIds {
    /// 組み立てのときの環境変数 `LENSBENCH_GOOGLE_CLIENT_ID`・`LENSBENCH_GOOGLE_API_KEY`・`LENSBENCH_GOOGLE_APP_ID`・
    /// `LENSBENCH_ONEDRIVE_CLIENT_ID`（scripts/build_web.sh に渡す）
    pub fn from_build() -> Self {
        Self {
            google_client_id: option_env!("LENSBENCH_GOOGLE_CLIENT_ID").unwrap_or(""),
            google_api_key: option_env!("LENSBENCH_GOOGLE_API_KEY").unwrap_or(""),
            google_app_id: option_env!("LENSBENCH_GOOGLE_APP_ID").unwrap_or(""),
            onedrive_client_id: option_env!("LENSBENCH_ONEDRIVE_CLIENT_ID").unwrap_or(""),
        }
    }
}

/// 別の入口（この crate を依存にした wasm の crate）が、起動より前（`#[wasm_bindgen(start)]`）に、同梱する
/// ファイルとフォルダを足す（拡張の表 `lensbench_core::ext::Ext` の欄）。カタログの形式・プラグインの登録も同じ所で行う
pub fn set_extra(e: Extra) {
    lensbench_core::ext::update_default(|x| *x.slot_mut::<Extra>() = e);
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn extra() -> Extra {
    lensbench_core::ext::default_ext()
        .slot::<Extra>()
        .cloned()
        .unwrap_or_default()
}

/// ファイルの束が gzip なら展開する（先頭が gzip の印でなければそのまま。置き場が `Content-Encoding: gzip` で
/// 配って、ブラウザが先に展開した場合も読める）
pub fn ungzip(b: Vec<u8>) -> Result<Vec<u8>, String> {
    if !b.starts_with(&[0x1f, 0x8b]) {
        return Ok(b);
    }
    ungzip_max(&b, UNGZIP_MAX)
}

/// 束を展開した大きさの上限 [バイト]（wasm のメモリは 4 GB まで）
const UNGZIP_MAX: u64 = 1 << 30;

fn ungzip_max(b: &[u8], max: u64) -> Result<Vec<u8>, String> {
    // gzip の終わりの 4 バイトが展開した大きさ（2^32 の余り）。その分だけを先に取る（deflate は 1032 倍より大きくならない）
    let size = b.last_chunk().map_or(0, |x| u32::from_le_bytes(*x));
    let cap = u64::from(size).min(max).min(b.len() as u64 * 1032);
    let mut out = Vec::new();
    out.try_reserve_exact(cap as usize).map_err(|e| {
        lensbench_core::Error::io_at("gzip can't be inflated")(std::io::Error::other(e))
    })?;
    let r = std::io::Read::take(flate2::read::GzDecoder::new(b), max + 1);
    std::io::Read::read_to_end(&mut { r }, &mut out)
        .map_err(lensbench_core::Error::io_at("gzip can't be inflated"))?;
    if out.len() as u64 > max {
        return Err("the gzip content is too large".into());
    }
    Ok(out)
}

/// ファイルの束を解く: u32 の数、続けてファイルごとに（u32 の長さ＋パス（UTF-8）、u32 の長さ＋中身）。
/// 数はすべてリトルエンディアン
pub fn unpack(b: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
        if b.len() < n {
            return Err("the file bundle is cut short".into());
        }
        let (x, rest) = b.split_at(n);
        *b = rest;
        Ok(x)
    }
    fn u32(b: &mut &[u8]) -> Result<usize, String> {
        let x = take(b, 4)?;
        Ok(u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
    }
    let mut b = b;
    let n = u32(&mut b)?;
    let mut out = Vec::with_capacity(n.min(1 << 16));
    for _ in 0..n {
        let l = u32(&mut b)?;
        let p = String::from_utf8(take(&mut b, l)?.to_vec()).map_err(|e| e.to_string())?;
        let l = u32(&mut b)?;
        out.push((p, take(&mut b, l)?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unpack_reads_the_python_layout() {
        let mut b = Vec::new();
        b.extend(2u32.to_le_bytes());
        for (p, d) in [("/vendor/a.agf", &b"xy"[..]), ("/vendor/b", &b""[..])] {
            b.extend((p.len() as u32).to_le_bytes());
            b.extend(p.as_bytes());
            b.extend((d.len() as u32).to_le_bytes());
            b.extend(d);
        }
        let v = super::unpack(&b).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].0.as_str(), v[0].1), ("/vendor/a.agf", &b"xy"[..]));
        assert_eq!((v[1].0.as_str(), v[1].1), ("/vendor/b", &b""[..]));
        for n in 0..b.len() {
            assert!(super::unpack(&b[..n]).is_err());
        }
        // gzip の束も、gzip でない束も同じ中身になる
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, &b).unwrap();
        let gz = gz.finish().unwrap();
        let n = b.len() as u64;
        assert_eq!(super::ungzip_max(&gz, n).unwrap(), b);
        assert!(super::ungzip_max(&gz, n - 1).is_err());
        // 展開した大きさの分だけを取る
        assert_eq!(super::ungzip_max(&gz, 1 << 30).unwrap().capacity(), b.len());
        assert_eq!(super::ungzip(gz).unwrap(), b);
        assert_eq!(super::ungzip(b.clone()).unwrap(), b);
        assert!(super::ungzip(vec![0x1f, 0x8b, 0, 1]).is_err());
    }
}

#[cfg(target_arch = "wasm32")]
// #[wasm_bindgen] の関数は JS へ出すので pub のまま（Rust からは見えない）
#[allow(unreachable_pub)]
mod web {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    include!(concat!(env!("OUT_DIR"), "/samples.rs"));

    /// URL の中身（画面でも Web Worker でも、その場所の fetch で）
    async fn fetch_bytes(url: &str) -> Result<Vec<u8>, JsValue> {
        use js_sys::{Function, Promise, Reflect};
        use wasm_bindgen_futures::JsFuture;
        let g = js_sys::global();
        let f: Function = Reflect::get(&g, &"fetch".into())?.dyn_into()?;
        let r = JsFuture::from(f.call1(&g, &url.into())?.dyn_into::<Promise>()?).await?;
        if !Reflect::get(&r, &"ok".into())?.as_bool().unwrap_or(false) {
            return Err(JsValue::from_str(&format!("{url} を読めない")));
        }
        let ab: Function = Reflect::get(&r, &"arrayBuffer".into())?.dyn_into()?;
        let buf = JsFuture::from(ab.call0(&r)?.dyn_into::<Promise>()?).await?;
        Ok(js_sys::Uint8Array::new(&buf).to_vec())
    }

    /// 同梱のファイル・足したファイルを置き場に入れる。packs はファイルの束も（計算の Web Worker だけ。画面は
    /// カタログを読まないので要らない）。束を取りに行った時間と、展開して入れた時間 [ms] を返す
    async fn insert_all(extra: &super::Extra, packs: bool) -> Result<[f64; 2], JsValue> {
        let err = |e: std::io::Error| JsValue::from_str(&e.to_string());
        for (p, b) in FILES.iter().chain(extra.files.iter()) {
            lensbench_core::vfs::insert(p, b).map_err(err)?;
        }
        let mut ms = [0.0; 2];
        if !packs {
            return Ok(ms);
        }
        for url in &extra.packs {
            let t0 = js_sys::Date::now();
            let b = fetch_bytes(url).await?;
            let t1 = js_sys::Date::now();
            let b = super::ungzip(b).map_err(|e| JsValue::from_str(&format!("{url}: {e}")))?;
            for (p, d) in
                super::unpack(&b).map_err(|e| JsValue::from_str(&format!("{url}: {e}")))?
            {
                lensbench_core::vfs::insert(p, d).map_err(err)?;
            }
            ms[0] += t1 - t0;
            ms[1] += js_sys::Date::now() - t1;
        }
        if let Some(url) = extra.lens_index {
            let t0 = js_sys::Date::now();
            lensbench_core::vfs::insert(index_path(url), fetch_bytes(url).await?).map_err(err)?;
            ms[0] += js_sys::Date::now() - t0;
        }
        Ok(ms)
    }

    /// 計算の Web Worker の置き場での、前もって作った一覧のパス
    fn index_path(url: &str) -> String {
        format!("/index/{url}")
    }

    /// 起動時に開く見本
    #[cfg(feature = "gui")]
    const FIRST: &str = "/lensbench/tests/refs/A0/system.zmx";

    /// 既定のフォルダの並び（ガラス、レンズカタログ）。prepare は前もって作った一覧があれば、この並びで登録する
    /// （計算の Web Worker だけ）
    fn default_dirs(extra: &super::Extra, prepare: bool) -> (Vec<String>, Vec<String>) {
        let mut glass_dirs = vec!["/lensbench/tests/glass".to_string()];
        glass_dirs.extend(extra.glass_dirs.iter().cloned());
        // 見本の玉・機構部品・カメラと光源（.json のカタログは渡したフォルダの直下だけを読むので 1 つずつ）
        let mut lens_dirs: Vec<String> = ["LB", "LBP", "LBD", "LBS"]
            .map(|d| format!("/lensbench/examples/lenses/{d}"))
            .into();
        lens_dirs.extend(extra.lens_dirs.iter().cloned());
        if let Some(f) = extra.lens_index.filter(|_| prepare) {
            let pb = |v: &[String]| v.iter().map(std::path::PathBuf::from).collect();
            lensbench_engine::set_prepared_lens_list(
                pb(&lens_dirs),
                pb(&glass_dirs),
                index_path(f).into(),
            );
        }
        (glass_dirs, lens_dirs)
    }

    #[cfg(feature = "worker")]
    /// Web Worker の中で始める（`worker.js`）。kind は受ける要求（0: serve と同じ、1: 下書き）
    #[wasm_bindgen]
    pub async fn worker_init(kind: u8) -> Result<(), JsValue> {
        let extra = super::extra();
        let boot = insert_all(&extra, true).await?;
        lensbench_gui_run::worker::entry::set_boot(boot);
        default_dirs(&extra, true);
        lensbench_gui_run::worker::entry::init(kind);
        Ok(())
    }

    #[cfg(feature = "worker")]
    /// 並列: rayon のプールを作り終えた（これより後の計算は並列に回す）
    #[cfg(feature = "threads")]
    #[wasm_bindgen]
    pub fn threads_ready() {
        lensbench_core::par::set_pool_ready();
    }

    #[cfg(feature = "worker")]
    /// 並列: rayon のスレッドが止まった（wasm-bindgen-rayon の workerHelpers.js から。scripts/build_web.sh が呼び出しを足す）
    #[cfg(feature = "threads")]
    #[wasm_bindgen]
    pub fn thread_failed(why: String) {
        lensbench_gui_run::worker::entry::thread_failed(why);
    }

    #[cfg(feature = "worker")]
    /// Web Worker の中で要求を回す（受け渡しの形は lensbench-gui-run の wire.rs）
    #[wasm_bindgen]
    pub fn worker_call(req: &[u8]) -> Vec<u8> {
        lensbench_gui_run::worker::entry::call(lensbench_engine::global(), req)
    }

    #[cfg(feature = "worker")]
    /// 並列: 見張りのスレッド（`monitor.js`）を同じ wasm・同じメモリで始めるための [module, memory]
    #[cfg(feature = "threads")]
    #[wasm_bindgen]
    pub fn worker_shared() -> js_sys::Array {
        js_sys::Array::of2(&wasm_bindgen::module(), &wasm_bindgen::memory())
    }

    #[cfg(feature = "worker")]
    /// 見張りのスレッドから: 要求 id を回していれば、解析に途中でやめるよう頼む
    #[wasm_bindgen]
    pub fn monitor_cancel(id: u32) {
        lensbench_gui_run::worker::entry::cancel(id);
    }

    #[cfg(feature = "worker")]
    /// 見張りのスレッドから: 要求 id を回していれば、最適化・公差・差し替え探索を止める
    #[wasm_bindgen]
    pub fn monitor_stop(id: u32, what: &str) {
        lensbench_gui_run::worker::entry::stop(lensbench_engine::global(), id, what);
    }

    #[cfg(feature = "worker")]
    /// 見張りのスレッドから: 最適化・公差・差し替え探索の進み具合（JSON）
    #[wasm_bindgen]
    pub fn monitor_progress() -> String {
        lensbench_gui_run::worker::entry::progress(lensbench_engine::global())
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 画面の今の様子の JSON（待っている要求・開いている系・解析パネルの結果の有無）。
    /// 起動確認（scripts/web_smoke.mjs）が要求の片付くのを待って結果を確かめる
    #[wasm_bindgen]
    pub fn test_state() -> String {
        lensbench_gui::web_test_state()
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: ドックの最初の解析のパネルを別の窓に出す（出したら true）。起動確認が、別の窓が自分で計算し
    /// ブラウザに残さないことを確かめる
    #[wasm_bindgen]
    pub fn test_detach_analysis() -> bool {
        lensbench_gui::web_test_detach_analysis()
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 種類 kind（`"LensData"` など）のパネルを別の窓に出す（出したら true）。起動確認が、文書のパネルの
    /// 別の窓が元のタブの写しを持ち、操作を元のタブへ送ることを確かめる
    #[wasm_bindgen]
    pub fn test_detach_panel(kind: &str) -> bool {
        lensbench_gui::web_test_detach_panel(kind)
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 端末をまたいで合わせる置き場の URL を決め（起動の後でも）、次のフレームで合わせ始める
    /// （scripts/web_sync.mjs）。公開版は置き場を持たないので、試験の置き場を渡す
    #[wasm_bindgen]
    pub fn test_file_store(url: &str) {
        lensbench_gui::set_web_file_store(Some(url.to_string()));
        lensbench_gui::web_test_sync_now();
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 次のフレームで置き場と合わせ始める
    #[wasm_bindgen]
    pub fn test_sync_now() {
        lensbench_gui::web_test_sync_now();
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: ブラウザに残すファイル（`/uploads/`・`/user/`）のパスと中身（文字）の JSON
    #[wasm_bindgen]
    pub fn test_kept_files() -> String {
        lensbench_gui::web_test_kept_files()
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: ブラウザに残すファイルを書く（画面で保存したのと同じ。書けたら true）
    #[wasm_bindgen]
    pub fn test_write(path: &str, text: &str) -> bool {
        (path.starts_with("/uploads/") || path.starts_with("/user/") || path.starts_with("/cloud/"))
            && lensbench_core::vfs::write(path, text).is_ok()
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: Google Drive・OneDrive を使えるようにする（偽物の web_cloud.js と組む。scripts/web_cloud.mjs）
    #[wasm_bindgen]
    pub fn test_cloud(google_client_id: &str, onedrive_client_id: &str) {
        lensbench_gui::set_web_cloud(google_client_id, "test-key", "0", onedrive_client_id);
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: Google Drive（`gdrive`）・OneDrive（`onedrive`）から開く（メニューの「… から開く」と同じ）
    #[wasm_bindgen]
    pub fn test_cloud_open(p: &str) -> bool {
        lensbench_gui::web_test_cloud_open(p)
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 「… に保存」の後の保存の窓の答え（そのパスに書くと置き場に新しく作る）
    #[wasm_bindgen]
    pub fn test_cloud_save_path(p: &str, name: &str) -> Option<String> {
        lensbench_gui::web_test_cloud_save_path(p, name)
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: Google Drive・OneDrive と結び付いたファイルの JSON
    #[wasm_bindgen]
    pub fn test_cloud_links() -> String {
        lensbench_gui::web_test_cloud_links()
    }

    #[cfg(feature = "gui")]
    /// 試験用の口: 操作（別の窓から元のタブへ送る形の JSON）をパネルから出したように入れる（入れたら true）
    #[wasm_bindgen]
    pub fn test_send(op: &str) -> bool {
        lensbench_gui::web_test_send(op)
    }

    #[cfg(feature = "gui")]
    /// キャンバス（id）で GUI を始める。font は日本語のフォント（.ttf・.otf、無ければ欧文だけ）
    #[wasm_bindgen]
    pub async fn start(canvas_id: String, font: Option<Vec<u8>>) -> Result<(), JsValue> {
        let extra = super::extra();
        insert_all(&extra, false).await?;
        if let Some(f) = font {
            lensbench_core::vfs::insert(lensbench_gui::WEB_FONT, f)
                .map_err(|e| JsValue::from_str(&e.to_string()))?;
        }
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&canvas_id))
            .ok_or_else(|| JsValue::from_str(&format!("{canvas_id} が無い")))?
            .dyn_into::<web_sys::HtmlCanvasElement>()?;
        // 見本: 例題の組合せ（開くと組合せに戻る）、プロジェクト、tests/refs の系の順
        let samples: Vec<String> = FILES
            .iter()
            .map(|f| f.0)
            .filter(|p| {
                ((p.starts_with("/lensbench/examples/combos/")
                    || p.starts_with("/lensbench/examples/projects/"))
                    && p.ends_with(".json"))
                    || p.ends_with("/system.zmx")
            })
            .map(String::from)
            .collect();
        let (glass_dirs, lens_dirs) = default_dirs(&extra, false);
        // 束で配るフォルダは計算の Web Worker の置き場にだけある（画面で有無を調べない）
        lensbench_gui::set_web_worker_dirs(
            extra
                .glass_dirs
                .iter()
                .chain(&extra.lens_dirs)
                .cloned()
                .collect(),
        );
        if let Some(url) = extra.lens_index {
            lensbench_gui::set_web_lens_list(url, &lens_dirs, &glass_dirs);
        }
        lensbench_gui::set_web_cad_store(extra.cad_store.map(String::from));
        lensbench_gui::set_web_file_store(extra.file_store.map(String::from));
        let ids = extra
            .cloud
            .clone()
            .unwrap_or_else(crate::CloudIds::from_build);
        lensbench_gui::set_web_cloud(
            ids.google_client_id,
            ids.google_api_key,
            ids.google_app_id,
            ids.onedrive_client_id,
        );
        let args = lensbench_gui::Args {
            open: Some(FIRST.into()),
            glass_dirs,
            lens_dirs,
            samples,
            ..Default::default()
        };
        lensbench_gui::start_web(canvas, args).await
    }
}
