//! 登録されたカタログ（レンズカタログのフォルダ・ファイル）: メーカーのカタログ（.zmx・ZMF・lbcat）の玉と、
//! lensbench 形式のカタログ（.json・.json.gz）の品。プロジェクトの `source.catalog` をメーカーと型番で引く口
//! （[`CatalogAccess`]）

use crate::{is_catalog_file, CatalogAccess, UserCatalog};
use lensbench_core::catalog::{LensCatalog, VendorKey};
use lensbench_core::vfs;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 登録されたカタログ
#[derive(Debug, Clone, Default)]
pub struct Registered {
    pub lens: Arc<LensCatalog>,
    /// (メーカー, 型番) → 品を持つ lensbench 形式のカタログのファイル（後に読んだものを使う）
    items: HashMap<(VendorKey, String), PathBuf>,
}

fn key(vendor: &str, part: &str) -> (VendorKey, String) {
    (VendorKey::new(vendor), part.trim().to_uppercase())
}

impl Registered {
    /// フォルダ（1 階層）・ファイルのカタログを読む（メーカーのカタログは [`LensCatalog::load_registered`]、
    /// lensbench 形式のカタログは [`UserCatalog::load_shared`] で、どちらも更新時刻で覚える）
    pub fn load(paths: &[PathBuf]) -> lensbench_core::Result<Registered> {
        let lens = LensCatalog::load_registered(paths)?;
        let mut items = HashMap::new();
        for f in catalog_json_files(paths) {
            // ユーザーカタログでない .json（系のファイルなど）は飛ばす
            let Ok(c) = UserCatalog::load_shared(&f) else {
                continue;
            };
            let vendor = match c.vendor.as_str() {
                "" => folder_name(&f),
                v => v.to_string(),
            };
            for name in c.items.keys() {
                items.insert(key(&vendor, name), f.clone());
            }
        }
        let r = Registered { lens, items };
        use lensbench_core::sync::LockExt;
        *LAST.lock_ok() = Some(Arc::new(r.clone()));
        Ok(r)
    }

    /// 最後に読んだ登録されたカタログ（組合せの欄が品の中身を見るため。まだ読んでいなければ None）
    pub fn last() -> Option<Arc<Registered>> {
        use lensbench_core::sync::LockExt;
        LAST.lock_ok().clone()
    }
}

static LAST: std::sync::Mutex<Option<Arc<Registered>>> = std::sync::Mutex::new(None);

impl CatalogAccess for Registered {
    fn zmx(&self, vendor: &str, part: &str) -> lensbench_core::Result<String> {
        self.lens.zmx(vendor, part)
    }

    fn item_file(&self, vendor: &str, part: &str) -> Option<PathBuf> {
        self.items.get(&key(vendor, part)).cloned()
    }
}

/// ファイルのあるフォルダの名前（メーカーを書かないカタログのメーカー）
pub fn folder_name(f: &Path) -> String {
    let abs = vfs::canonicalize(f).unwrap_or_else(|_| f.to_path_buf());
    abs.parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// レンズカタログのフォルダ（1 階層）・ファイルの中の lensbench 形式のカタログ（.json と、gzip で圧縮した
/// .json.gz。同じ名前の .json と .json.gz があれば .json だけ）
pub fn catalog_json_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let is_gz = |p: &Path| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gz"));
    let is_json = |p: &PathBuf| vfs::is_file(p) && is_catalog_file(p);
    let mut out = Vec::new();
    for p in paths {
        if vfs::is_dir(p) {
            let Ok(rd) = vfs::read_dir(p) else {
                continue;
            };
            let mut v: Vec<PathBuf> = rd.into_iter().filter(is_json).collect();
            v.sort();
            let plain: Vec<PathBuf> = v.iter().filter(|x| !is_gz(x)).cloned().collect();
            v.retain(|x| !is_gz(x) || !plain.contains(&x.with_extension("")));
            out.extend(v);
        } else if is_json(p) {
            out.push(p.clone());
        }
    }
    out
}
