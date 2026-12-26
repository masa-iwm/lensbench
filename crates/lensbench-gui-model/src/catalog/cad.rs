//! 品の詳しい形（公式の STEP）を 1 件だけ取る欄（serve の `cad_step`）と、STEP の共有の置き場の設定

use lensbench_gui_base::i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::LensRow;

/// 品を指す鍵: カタログのファイルと品の名前
pub type Key = (String, String);

/// 行の品の鍵（lensbench 形式のカタログの品だけ）
pub fn key_of(r: &LensRow) -> Option<Key> {
    let of = |k: &str| Some(r.rest["source"][k].as_str()?.to_owned());
    Some((of("catalog")?, of("item")?))
}

/// 品の `cad_step` の params
pub fn call_of((catalog, item): &Key) -> Value {
    json!({ "catalog": catalog, "item": item })
}

/// [`call_of`] の params が指す品
pub fn key_in(params: &Value) -> Option<Key> {
    let of = |k: &str| Some(params[k].as_str()?.to_owned());
    Some((of("catalog")?, of("item")?))
}

/// 品の行に出す物
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Links {
    /// 公式の STEP の URL（無ければ空）
    pub step: String,
    /// 図面（PDF）の URL（無ければ空）
    pub pdf: String,
    /// STEP の URL は無いが、共有の置き場から取れるかもしれない機構部品
    pub from_store: bool,
}

/// 品の行の CAD の物。`store` は共有の置き場があるか。出す物が無ければ None
pub fn links(r: &LensRow, store: bool) -> Option<Links> {
    let of = |k: &str| r.rest["cad"][k].as_str().unwrap_or_default().to_owned();
    let (step, pdf) = (of("step"), of("pdf"));
    let from_store = step.is_empty() && store && r.raw.get("mech").is_some();
    (!step.is_empty() || !pdf.is_empty() || from_store).then_some(Links {
        step,
        pdf,
        from_store,
    })
}

/// 取った結果の 1 行（`warn` は目立つ字）
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub warn: bool,
}

/// 取れた STEP のファイルの行
pub fn path_line(v: &Value) -> String {
    let from = match v["source"].as_str() {
        Some("cache") => tr(" (cached)"),
        Some("store") => tr(" (from the store)"),
        Some("vendor_uploaded") => tr(" (also uploaded to the store)"),
        _ => "",
    };
    trf(
        "STEP: {}{}",
        &[&v["path"].as_str().unwrap_or_default(), &from],
    )
}

/// 置き場の断りと、簡易外形との食い違い
pub fn lines(v: &Value) -> Vec<Line> {
    let of = |k: &str| {
        let all = v[k].as_array().into_iter().flatten();
        all.filter_map(Value::as_str)
            .map(lensbench_core::i18n::tr)
            .collect::<Vec<_>>()
    };
    let warn = |text: String| Line { text, warn: true };
    let store = of("store_notes").into_iter();
    let mut out: Vec<Line> = store.map(|n| warn(trf("Store: {}", &[&n]))).collect();
    let notes = of("notes");
    if notes.is_empty() {
        let t = tr("Matches the simple outline (length, outer size and shape)");
        out.push(Line {
            text: t.into(),
            warn: false,
        });
    }
    let differs = notes.into_iter();
    out.extend(differs.map(|n| warn(trf("Differs from the simple outline: {}", &[&n]))));
    out
}

/// 取れなかったわけ
pub fn failed_text(e: &str) -> String {
    trf(
        "Could not fetch the STEP (drawing the simple outline): {}",
        &[&e],
    )
}

/// 取るボタンの説明
pub fn fetch_hint(step: &str) -> String {
    format!(
        "{}\n{step}",
        tr("Fetch only this item's STEP and cache it in the settings folder (the cache is used from the second time). If a shared store is set, it is checked first, and a STEP fetched from the vendor is also uploaded to it")
    )
}

/// 品の STEP の共有の置き場。取るときは配布元より先に見て、配布元から取った STEP を上げる
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CadStore {
    /// 口の URL（例 `https://<プロジェクト>.pages.dev/cad`）
    pub url: String,
    /// Cloudflare Access のサービストークン（Client ID・Client Secret）。空なら送らない
    pub id: String,
    /// Client Secret は設定ファイルに書かない（ポータブルの設定をフォルダごと渡すと付いていくため）。
    /// 起動のたびに入れるか、環境変数 `LENSBENCH_CAD_STORE_SECRET` に置く（欄が空ならそれを使う）
    #[serde(skip)]
    pub secret: String,
}

// secret を出さない
impl std::fmt::Debug for CadStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (f.debug_struct("CadStore").field("url", &self.url))
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl CadStore {
    /// 欄の字を整えた URL・Client ID・Client Secret（Secret の欄が空なら環境変数）
    pub fn used(&self) -> [String; 3] {
        let secret = match self.secret.trim() {
            "" => std::env::var("LENSBENCH_CAD_STORE_SECRET").unwrap_or_default(),
            s => s.to_owned(),
        };
        [&self.url, &self.id, &secret].map(|t| t.trim().to_owned())
    }
}

/// 置き場の欄の説明
pub fn store_note() -> &'static str {
    tr("When fetching an item's STEP, this is checked before the vendor. STEP files fetched from the vendor are also uploaded here. Client ID and Secret are a Cloudflare Access service token (leave empty for an unprotected endpoint). An empty URL uses the LENSBENCH_CAD_STORE environment variable. The Secret is not saved in the settings file (enter it each time, or set the LENSBENCH_CAD_STORE_SECRET environment variable).")
}
