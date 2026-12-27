//! レンズカタログの差し込み口。
//!
//! CLI・GUI・Python が読む形式は拡張の表（[`crate::ext::Ext::add_catalog_source`]）で足せる（既定は .zmx と
//! .lbcat）。別の exe に組み込むときは、起動の最初に表を決めてから CLI・GUI の入口を呼ぶ。
//!
//! .lbcat は lensbench のレンズカタログの束（[`encode_lbcat`]）: メーカーのカタログ（ZMF など）を取り込みのときに
//! 1 回だけ変換したもの。実行時は解読せず、展開して読むだけ。

use crate::error::{Error, Result};
use std::path::Path;

/// 品がカタログに無いときの文の後ろに足す案内
pub const DIRS_HINT: &str =
    ". Pass lens catalog folders with --lens-catalog (CLI) or lens_catalogs (serve, Python)";

/// カタログ中の 1 レンズ（面データは .zmx 断片のまま持つ）。
#[derive(Debug, Clone)]
pub struct CatalogLens {
    pub vendor: String,
    pub part: String,
    pub efl: f64,
    pub zmx: String,
}

/// .lbcat の形式の版
pub(crate) const LBCAT_VERSION: u32 = 1;

/// レンズカタログの束 .lbcat のバイト列。zlib で圧縮した UTF-8 の文で、1 行目が
/// `LBCAT <版>\t<メーカー>\t<変換元>`、続いてレンズごとに `<型番>\t<焦点距離>\t<.zmx のバイト数>` の行と .zmx の本文
/// （そのバイト数ちょうど）。焦点距離が数でないレンズは `nan`。型番・メーカー・変換元にタブ・改行は使えない
pub fn encode_lbcat(vendor: &str, source: &str, lenses: &[CatalogLens]) -> crate::Result<Vec<u8>> {
    let clean = |what: &str, s: &str| {
        if s.contains(['\t', '\n', '\r']) {
            Err(format!("{what} {s:?} has a tab or line break"))
        } else {
            Ok(())
        }
    };
    clean("maker", vendor)?;
    clean("source", source)?;
    let mut out = format!("LBCAT {LBCAT_VERSION}\t{vendor}\t{source}\n").into_bytes();
    for l in lenses {
        clean("part number", &l.part)?;
        let efl = if l.efl.is_finite() {
            format!("{:?}", l.efl)
        } else {
            "nan".into()
        };
        out.extend(format!("{}\t{efl}\t{}\n", l.part, l.zmx.len()).bytes());
        out.extend(l.zmx.as_bytes());
    }
    Ok(miniz_oxide::deflate::compress_to_vec_zlib(&out, 9))
}

/// [`encode_lbcat`] のバイト列を読む。メーカーは束の値（空なら `default_vendor`）
pub fn decode_lbcat(bytes: &[u8], default_vendor: &str) -> crate::Result<Vec<CatalogLens>> {
    decode_lbcat_max(bytes, default_vendor, LBCAT_MAX)
}

/// 束を展開した大きさの上限 [バイト]（今の一番大きい束で 10 MB ほど。小さいファイルでメモリを使い切らない）
const LBCAT_MAX: usize = 256 << 20;

/// [`decode_lbcat`] の、展開した大きさの上限を決める版
#[doc(hidden)]
pub fn decode_lbcat_max(
    bytes: &[u8],
    default_vendor: &str,
    max: usize,
) -> crate::Result<Vec<CatalogLens>> {
    use miniz_oxide::inflate::{decompress_to_vec_zlib_with_limit, TINFLStatus};
    let b = decompress_to_vec_zlib_with_limit(bytes, max).map_err(|e| match e.status {
        TINFLStatus::HasMoreOutput => format!("over {max} bytes when inflated"),
        st => format!("can't be inflated ({st:?})"),
    })?;
    let mut o = 0usize;
    let line = |o: &mut usize| -> crate::Result<&str> {
        let end = b[*o..]
            .iter()
            .position(|&c| c == b'\n')
            .ok_or("a line is cut short")?;
        let s = std::str::from_utf8(&b[*o..*o + end]).map_err(|_| "a line is not UTF-8")?;
        *o += end + 1;
        Ok(s)
    };
    let head: Vec<String> = line(&mut o)?.split('\t').map(str::to_string).collect();
    let ver: u32 = head[0]
        .strip_prefix("LBCAT ")
        .and_then(|v| v.parse().ok())
        .ok_or("not a lensbench lens catalog bundle")?;
    if ver == 0 || ver > LBCAT_VERSION {
        return Err(format!("format version {ver} can't be read (up to {LBCAT_VERSION})").into());
    }
    let vendor = match head.get(1) {
        Some(v) if !v.trim().is_empty() => v.clone(),
        _ => default_vendor.to_string(),
    };
    let mut out = Vec::new();
    while o < b.len() {
        let f: Vec<String> = line(&mut o)?.split('\t').map(str::to_string).collect();
        let [part, efl, n] = &f[..] else {
            return Err(
                format!("a lens line doesn't have 3 fields (lens {})", out.len() + 1).into(),
            );
        };
        let n: usize = n
            .parse()
            .map_err(|_| format!("{part}: .zmx byte count {n}"))?;
        let end = o
            .checked_add(n)
            .filter(|&e| e <= b.len())
            .ok_or_else(|| format!("{part}: the .zmx is cut short"))?;
        let zmx = std::str::from_utf8(&b[o..end])
            .map_err(|_| format!("{part}: the .zmx is not UTF-8"))?
            .to_string();
        o = end;
        out.push(CatalogLens {
            vendor: vendor.clone(),
            part: part.clone(),
            efl: efl.parse().unwrap_or(f64::NAN),
            zmx,
        });
    }
    Ok(out)
}

/// レンズカタログの束 .lbcat（[`encode_lbcat`]）。メーカーは束の値（なければファイル名）
pub struct LbcatSource;

impl LensCatalogSource for LbcatSource {
    fn extensions(&self) -> &[&str] {
        &["lbcat"]
    }
    fn load(&self, path: &Path) -> Result<Vec<CatalogLens>> {
        let bytes = crate::vfs::read(path).map_err(|e| io_err(path, e))?;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        decode_lbcat(&bytes, &stem).map_err(|e| io_err(path, e))
    }
}

/// 外部のレンズカタログを読む実装が満たすトレイト。
pub trait LensCatalogSource {
    /// この実装が読める拡張子（小文字、ドットなし）。
    fn extensions(&self) -> &[&str];
    /// ファイルを読み、レンズの一覧を返す（読めなければ `Error::Io`、中身の誤りは `Error::Invalid` など）。
    fn load(&self, path: &Path) -> Result<Vec<CatalogLens>>;
}

/// path を読めなかった誤り（`<path>: <理由>`）
fn io_err(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Io(format!("{}: {e}", path.display()))
}

/// .zmx 1 つを 1 レンズとするカタログ（自作のレンズや、カタログから書き出したレンズ）。
/// メーカーは親フォルダの名前、型番はファイル名（拡張子なし）。焦点距離はカタログの値がないので NaN。
pub struct ZmxFileSource;

impl LensCatalogSource for ZmxFileSource {
    fn extensions(&self) -> &[&str] {
        &["zmx"]
    }
    fn load(&self, path: &Path) -> Result<Vec<CatalogLens>> {
        let zmx = crate::glass::read_text(path).map_err(|e| io_err(path, e))?;
        let name = |p: Option<&Path>| {
            p.and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let part = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // 相対パスでも親フォルダの名前が取れるように、絶対パスにしてから見る
        let abs = crate::vfs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Ok(vec![CatalogLens {
            vendor: name(abs.parent()),
            part,
            efl: f64::NAN,
            zmx,
        }])
    }
}

/// paths（ファイルかフォルダ）から読むカタログのファイルと、それを読む source の番号（読む順）。
/// フォルダは中のファイル（1 階層。カタログのファイルが 1 つも無ければメーカーのフォルダの親とみて 1 段下も）を
/// 名前の順に。フォルダの中の関係のないファイルは飛ばし、直に渡したファイルの形式が読めなければ誤り
fn catalog_files(
    paths: &[std::path::PathBuf],
    sources: &[&dyn LensCatalogSource],
) -> Result<Vec<(std::path::PathBuf, usize)>> {
    let source_of = |f: &std::path::Path| {
        let ext = f
            .extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        sources
            .iter()
            .position(|s| s.extensions().contains(&ext.as_str()))
    };
    let mut out = Vec::new();
    for p in paths {
        if !crate::vfs::is_dir(p) {
            let name = p.to_string_lossy().to_ascii_lowercase();
            let gz = std::path::PathBuf::from(format!("{}.gz", p.display()));
            let there = crate::vfs::is_file(p) || crate::vfs::is_file(&gz);
            match source_of(p) {
                Some(s) => out.push((p.clone(), s)),
                // lensbench の .json のカタログは、ここではなくカタログの .json の読み（project の
                // `load_lens_catalog`・`catalog_json_files`）が読む。フォルダの中の .json と同じに、ここでは飛ばす
                None if there && (name.ends_with(".json") || name.ends_with(".json.gz")) => {}
                None => {
                    return Err(Error::Invalid(format!(
                        "{}: a lens catalog in a format that can't be read",
                        p.display()
                    )))
                }
            }
            continue;
        }
        let rd = crate::vfs::read_dir(p).map_err(|e| io_err(p, e))?;
        let mut files: Vec<std::path::PathBuf> = rd
            .iter()
            .filter(|f| crate::vfs::is_file(f))
            .cloned()
            .collect();
        if !files.iter().any(|f| source_of(f).is_some()) {
            for d in rd.iter().filter(|d| crate::vfs::is_dir(d)) {
                if let Ok(sub) = crate::vfs::read_dir(d) {
                    files.extend(sub.into_iter().filter(|f| crate::vfs::is_file(f)));
                }
            }
        }
        files.sort();
        out.extend(
            files
                .into_iter()
                .filter_map(|f| source_of(&f).map(|s| (f, s))),
        );
    }
    Ok(out)
}

/// メーカー名の鍵: 英数字だけを大文字にしたもの（"EDMUND OPTICS" と "Edmund_Optics" は同じ）。メーカー名を比べる所は
/// 全部これを使う（以前は大文字にするだけ・英数字だけ・大文字の「含む」の 3 通りがあった）。
/// 同じメーカーかは鍵の一致、人が書いた名前での絞り込み（検索・差し替え探索・公差）は [`VendorKey::matches`]
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VendorKey(String);

impl VendorKey {
    pub fn new(name: &str) -> VendorKey {
        VendorKey(
            name.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_uppercase)
                .collect(),
        )
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// 鍵が空（名前が無いか、英数字を含まない）
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// 人が書いた名前 `pat` の絞り込みに合う: 鍵が `pat` の鍵を含む（"edmund" は "Edmund Optics" に合う）。
    /// 空の `pat` はすべてに合う
    pub fn matches(&self, pat: &VendorKey) -> bool {
        self.0.contains(&pat.0)
    }
}

/// 読み込んだレンズカタログの集まり。メーカーは [`VendorKey`] で、型番は前後の空白と大文字・小文字を区別しない。
#[derive(Debug, Clone, Default)]
pub struct LensCatalog {
    lenses: Vec<CatalogLens>,
    index: std::collections::HashMap<(VendorKey, String), usize>,
}

fn collect_catalog_stamps(
    files: &[(std::path::PathBuf, usize)],
    pre: &[Option<crate::vfs::Stamp>],
    recorded: &[crate::vfs::PathStamp],
) -> Option<Vec<crate::vfs::PathStamp>> {
    let by_path: std::collections::HashMap<&Path, &crate::vfs::PathStamp> =
        recorded.iter().map(|s| (s.path(), s)).collect();
    let mut out = Vec::with_capacity(files.len());
    for ((f, _), pre_st) in files.iter().zip(pre) {
        let pre_st = (*pre_st)?;
        let st = by_path.get(f.as_path())?;
        if !st.is_valid() || st.raw_stamp() != Some(pre_st) {
            return None;
        }
        out.push((*st).clone());
    }
    Some(out)
}

impl LensCatalog {
    /// ファイルまたはフォルダ（中のファイル、1 階層）を、拡張子が合う source で読む。
    /// 同じメーカー・型番は後に読んだものを使う。
    pub fn load(
        paths: &[std::path::PathBuf],
        sources: &[&dyn LensCatalogSource],
    ) -> Result<LensCatalog> {
        let mut c = LensCatalog::default();
        for (f, s) in catalog_files(paths, sources)? {
            for l in sources[s].load(&f)? {
                c.add(l);
            }
        }
        Ok(c)
    }

    /// [`load`](Self::load) を、今の拡張の表の形式（[`crate::ext::current`]）で。読んだものを読んだファイルの
    /// 更新時刻・大きさと共に覚えておき、どれも変わっていなければ読み直さない（以前は呼ぶたびにフォルダの
    /// 全カタログを読み直した）。フォルダにファイルが増えた・減ったときも読み直す
    pub fn load_registered(paths: &[std::path::PathBuf]) -> Result<std::sync::Arc<LensCatalog>> {
        use crate::sync::LockExt;
        use std::sync::{Arc, Mutex, OnceLock};
        type Key = (Vec<std::path::PathBuf>, Vec<String>);
        type Stamps = Vec<crate::vfs::PathStamp>;
        type Cache = std::collections::HashMap<Key, (Stamps, Arc<LensCatalog>)>;
        static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        let src = crate::ext::current().catalog_sources();
        let refs: Vec<&dyn LensCatalogSource> = src
            .iter()
            .map(|s| s.as_ref() as &dyn LensCatalogSource)
            .collect();
        let files = catalog_files(paths, &refs)?;
        let exts = refs
            .iter()
            .flat_map(|s| s.extensions().iter().map(|e| e.to_string()))
            .collect();
        let key: Key = (paths.to_vec(), exts);
        let cache = CACHE.get_or_init(Default::default);
        if let Some((st, c)) = cache.lock_ok().get(&key) {
            if st.len() == files.len()
                && st
                    .iter()
                    .zip(files.iter())
                    .all(|(s, (f, _))| s.path() == f.as_path() && s.matches())
            {
                crate::vfs::record_stamps(st);
                return Ok(c.clone());
            }
        }
        // 更新時刻が取れないファイル・読み込みを VFS 経由で追えないファイルがあれば覚えずに返す
        let pre: Vec<Option<crate::vfs::Stamp>> = files
            .iter()
            .map(|(f, _)| crate::vfs::stamp(f).ok())
            .collect();
        let (res, recorded) = crate::vfs::recording_stamps(|| {
            let mut c = LensCatalog::default();
            for (f, s) in &files {
                for l in refs[*s].load(f)? {
                    c.add(l);
                }
            }
            Ok::<_, crate::error::Error>(c)
        });
        let c = Arc::new(res?);
        if let Some(stamps) = collect_catalog_stamps(&files, &pre, &recorded) {
            cache.lock_ok().insert(key, (stamps, c.clone()));
        }
        Ok(c)
    }

    /// [`load_registered`](Self::load_registered) が読むファイル（読む順。中は読まない）
    #[doc(hidden)]
    pub fn registered_files(paths: &[std::path::PathBuf]) -> Result<Vec<std::path::PathBuf>> {
        let src = crate::ext::current().catalog_sources();
        let refs: Vec<&dyn LensCatalogSource> = src
            .iter()
            .map(|s| s.as_ref() as &dyn LensCatalogSource)
            .collect();
        Ok(catalog_files(paths, &refs)?
            .into_iter()
            .map(|(f, _)| f)
            .collect())
    }

    fn key(vendor: &str, part: &str) -> (VendorKey, String) {
        (VendorKey::new(vendor), part.trim().to_uppercase())
    }

    pub fn add(&mut self, l: CatalogLens) {
        let k = Self::key(&l.vendor, &l.part);
        match self.index.get(&k) {
            Some(&i) => self.lenses[i] = l,
            None => {
                self.index.insert(k, self.lenses.len());
                self.lenses.push(l);
            }
        }
    }

    pub fn get(&self, vendor: &str, part: &str) -> Option<&CatalogLens> {
        self.index
            .get(&Self::key(vendor, part))
            .map(|&i| &self.lenses[i])
    }

    /// (メーカー, 型番) → .zmx の本文（プロジェクトの展開に渡す形）
    pub fn zmx(&self, vendor: &str, part: &str) -> crate::Result<String> {
        let hint = DIRS_HINT;
        Ok(self
            .get(vendor, part)
            .map(|l| l.zmx.clone())
            .ok_or_else(|| format!("no {vendor} {part} in the lens catalogs{hint}"))?)
    }

    pub fn lenses(&self) -> &[CatalogLens] {
        &self.lenses
    }

    pub fn len(&self) -> usize {
        self.lenses.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lenses.is_empty()
    }
}
