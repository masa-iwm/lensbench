//! 取った品の STEP（[`CadStep`]）と、キャッシュにある STEP を測る口（ネイティブと Web 版）。
//!
//! 取りに行く（配布元・置き場）のはネイティブだけ（[`crate::fetch_item`]）。Web 版は画面が置き場から取って
//! キャッシュ（vfs の `/cad`）に入れ、計算の側が [`measure_cached`] で測る（serve の `cad_step` と同じ結果）
use lensbench_project::UserItem;
use std::path::{Path, PathBuf};

/// STEP（展開したもの）の大きさの上限。配布元の STEP には 100 MB を超えるものがある
pub(crate) const MAX_STEP: u64 = 512 << 20;

/// STEP をどこから取ったか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Cache,
    /// 共有の置き場
    Store,
    /// 配布元（置き場は無いか、上げられなかった）
    Vendor,
    /// 配布元から取り、置き場にも上げた
    VendorUploaded,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Cache => "cache",
            Source::Store => "store",
            Source::Vendor => "vendor",
            Source::VendorUploaded => "vendor_uploaded",
        }
    }
}

/// 取った STEP
#[derive(Debug, Clone)]
pub struct CadStep {
    pub item: String,
    pub url: String,
    /// キャッシュのファイル
    pub path: PathBuf,
    /// キャッシュにあった（取りに行かなかった）
    pub cached: bool,
    /// どこから取ったか
    pub source: Source,
    /// 置き場を読めなかった・上げられなかった理由（STEP は取れている）
    pub store_notes: Vec<String>,
    /// STEP から測った寸法（測れなければ None、理由は `notes`）
    pub measured: Option<lensbench_catalog::step::StepSize>,
    /// 簡易外形との食い違い・測れなかった理由（空なら合う）
    pub notes: Vec<String>,
}

impl CadStep {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "item": self.item,
            "url": self.url,
            "path": self.path.display().to_string(),
            "cached": self.cached,
            "source": self.source.key(),
            "store_notes": self.store_notes,
            "measured": self.measured.as_ref().map(|m| serde_json::to_value(m).unwrap_or_default()),
            "notes": self.notes,
        })
    }
}

/// キャッシュのファイル（gzip の STEP）を読んで展開する
pub(crate) fn read_cached(path: &Path) -> lensbench_core::Result<Vec<u8>> {
    let at =
        |e: lensbench_core::Error| lensbench_core::Error::from(format!("{}: {e}", path.display()));
    let b =
        lensbench_core::vfs::read(path).map_err(lensbench_core::Error::io_at(path.display()))?;
    crate::detail::gunzip(b, MAX_STEP).map_err(at)
}

/// キャッシュ（`dir`）にある品の STEP を測り、品の簡易外形と比べる（取りに行かない）。キャッシュに無ければ Err
pub fn measure_cached(dir: &Path, name: &str, item: &UserItem) -> lensbench_core::Result<CadStep> {
    let url = item.cad.step.trim();
    let path: PathBuf = crate::cache::cad_cache_find(dir, name, url)
        .ok_or_else(|| format!("the STEP of {name} is not in the cache"))?;
    let text = read_cached(&path)?;
    let (measured, notes) = crate::detail::measure(item, &text);
    Ok(CadStep {
        item: name.to_string(),
        url: url.to_string(),
        path,
        cached: true,
        source: Source::Cache,
        store_notes: Vec::new(),
        measured,
        notes,
    })
}
