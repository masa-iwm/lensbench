//! カタログの一覧の控え: 数万品のカタログを読むと数秒かかるので、玉 1 本ごと・ユーザーカタログのファイル 1 つごとに、
//! 作った行とその元になったもの（ガラスのカタログの引き先、読んだファイル、参照した玉）を覚え、変わった分だけを作り直す。
//!
//! 覚えるのは overlay を当てる前の行（[`super::rows_of`] の行）で、並べる・未完の品を除く・overlay を当てるのは毎回行う。
//! だからフォルダを足した・外した・並べ替えたときも、カタログを保存したときも、全部を読んだときと同じ一覧になる。
//!
//! 何も変わっていないとき（ふつうの起動）のために、でき上がった一覧の文も覚える（[`READY_FILE`]）。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lensbench_core::catalog::{CatalogLens, LensCatalog};
use lensbench_core::vfs::PathStamp;
use lensbench_core::{glass, par, vfs};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;

/// 控えのファイルの名前（[`super::set_cache_dir`] のフォルダの中）
pub const CACHE_FILE: &str = "lens-list-cache.json";

/// 控えのファイルの中身（gzip の JSON）。行は JSON の文のまま持つ（使う行だけを並列に読み、書くときは写すだけで済む）
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// 行を作ったプログラム（[`program`]）。違えば全部捨てる
    program: String,
    /// ガラスのカタログの名前 → 引き先（[`Now::glass`]）
    glass: BTreeMap<String, String>,
    /// 読んだファイル → 更新時刻・大きさ（[`stamp_text`]）
    files: BTreeMap<String, String>,
    /// 玉（[`lens_key`]）→ 行
    lenses: HashMap<String, Lens>,
    /// ユーザーカタログのファイル → 品の行
    catalogs: BTreeMap<String, Catalog>,
}

/// 行の元になったもの（値は [`Saved`] の表にまとめて持つ）
#[derive(Clone, Default, Serialize, Deserialize)]
struct Source {
    /// 引いたガラスのカタログの名前
    glass: BTreeSet<String>,
    /// 読んだ（調べた）ファイル
    files: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Lens {
    source: Source,
    row: Box<RawValue>,
}

#[derive(Serialize, Deserialize)]
struct Catalog {
    source: Source,
    /// 実体のパス（行に入っている）
    real: String,
    /// 品が参照した玉（メーカー・型番・文のハッシュ）
    refs: Vec<(String, String, String)>,
    /// 一覧の行に当てるもの（overlay・url_template）があるか
    overlay: bool,
    rows: Vec<Box<RawValue>>,
}

/// 今のガラスのカタログの引き先とファイルの更新時刻（1 回の一覧の間は同じ物を 2 度調べない）
struct Now {
    /// 行を作るのと同じ口。行を作っている間に変わったファイル・ガラスは変わる前の印で覚えるので、次に作り直される
    fs: Arc<dyn vfs::Fs>,
    /// 探すガラスのフォルダ（既定のものも）
    dirs: Vec<PathBuf>,
    glass: HashMap<String, String>,
    files: HashMap<String, String>,
}

impl Now {
    /// カタログの名前の引き先（[`glass_text`]）
    fn glass(&mut self, name: &str) -> &str {
        let (dirs, fs) = (&self.dirs, &self.fs);
        self.glass
            .entry(name.to_string())
            .or_insert_with(|| vfs::with(fs.clone(), || glass_text(name, dirs)))
    }

    fn file(&mut self, path: &str) -> &str {
        let fs = &self.fs;
        self.files
            .entry(path.to_string())
            .or_insert_with(|| vfs::with(fs.clone(), || stamp_text(Path::new(path))))
    }

    /// 元になったものが、控え old を作ったときと同じか
    fn same(&mut self, s: &Source, old: &Saved) -> bool {
        s.glass
            .iter()
            .all(|n| old.glass.get(n).map(String::as_str) == Some(self.glass(n)))
            && s.files
                .iter()
                .all(|f| old.files.get(f).map(String::as_str) == Some(self.file(f)))
    }

    /// 行を作ったときに引いたガラスと読んだファイルから、控えに書く元を作る。覚えられないもの（読めなかった・読んだ
    /// 後に変わったファイル、文字にできないパス）があれば None。ガラスのフォルダの並びは、引いた名前のほうで見る
    fn source<T>(&self, made: &Made<T>) -> Option<Source> {
        if !made.glass_read {
            return None;
        }
        let mut out = Vec::new();
        for f in &made.files {
            if f.is_valid() && self.dirs.iter().any(|d| d == f.path()) {
                continue;
            }
            if !f.matches() {
                return None;
            }
            out.push(f.path().to_str()?.to_string());
        }
        Some(Source {
            glass: made.glass.clone(),
            files: out,
        })
    }
}

/// 作った 1 つ分（玉 1 本の行、カタログ 1 つの品の行）と、作るときに引いたガラスのカタログの名前・読んだファイル
pub(super) struct Made<T> {
    pub(super) value: T,
    pub(super) glass: BTreeSet<String>,
    pub(super) files: Vec<PathStamp>,
    /// 前もって読んだガラスのカタログが読めた（読み損なったものを使った行は覚えない）
    pub(super) glass_read: bool,
}

impl<T> Made<T> {
    /// f を呼び、引いたガラスのカタログの名前と読んだファイルを取る
    pub(super) fn new(f: impl FnOnce() -> T) -> Made<T> {
        let ((value, files), glass) = glass::recording_names(|| vfs::recording_stamps(f));
        Made {
            value,
            glass,
            files,
            glass_read: true,
        }
    }
}

/// 控え（読んだものと、今回の一覧の分）
pub(super) struct Cache {
    file: PathBuf,
    now: Now,
    old: Saved,
    new: Saved,
    /// 前の控えに無い分を足した（書き直す）
    changed: bool,
    /// 今回の一覧の行の元が全部分かっている（覚えられない行があれば false）
    complete: bool,
}

impl Cache {
    pub(super) fn open(dir: &Path, glass_dirs: &[PathBuf]) -> Cache {
        let file = dir.join(CACHE_FILE);
        let program = program();
        let old = lensbench_project::read_text(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Saved>(&t).ok())
            .filter(|s| s.program == program)
            .unwrap_or_default();
        Cache {
            file,
            now: Now {
                fs: vfs::Snapshot::of_current(),
                dirs: glass::catalog_dirs(glass_dirs),
                glass: HashMap::new(),
                files: HashMap::new(),
            },
            old,
            new: Saved {
                program,
                ..Saved::default()
            },
            changed: false,
            complete: true,
        }
    }

    /// 行を作る間のファイルの口
    pub(super) fn fs(&self) -> Arc<dyn vfs::Fs> {
        self.now.fs.clone()
    }

    /// 玉の行のうち、控えのものが使えるもの（使えなければ None）
    pub(super) fn lenses(&mut self, lenses: &[CatalogLens]) -> Vec<Option<Value>> {
        let keys = par::map(lenses, lens_key);
        let found: Vec<Option<Lens>> = keys
            .iter()
            .map(|k| {
                self.old
                    .lenses
                    .remove(k)
                    .filter(|l| self.now.same(&l.source, &self.old))
            })
            .collect();
        let rows = par::map(&found, |l| serde_json::from_str(l.as_ref()?.row.get()).ok());
        for (k, l) in keys.into_iter().zip(found) {
            if let Some(l) = l {
                self.new.lenses.insert(k, l);
            }
        }
        rows
    }

    /// 作った玉の行を覚える
    pub(super) fn put_lens(&mut self, lens: &CatalogLens, made: &Made<Value>) {
        let source = self.now.source(made);
        let row = serde_json::value::to_raw_value(&made.value).ok();
        let (Some(source), Some(row)) = (source, row) else {
            self.complete = false;
            return;
        };
        self.changed = true;
        self.new.lenses.insert(lens_key(lens), Lens { source, row });
    }

    /// ユーザーカタログの品の行（控えのものが使えるとき）と、一覧の行に当てるものがあるか。
    /// lens は、品が参照する玉の文
    pub(super) fn catalog(
        &mut self,
        path: &Path,
        lens: impl Fn(&str, &str) -> Option<String>,
    ) -> Option<(Vec<Value>, bool)> {
        let key = path.to_str()?;
        if let Some(c) = self.old.catalogs.remove(key) {
            let real = vfs::canonicalize(path).ok()?;
            let same = real.to_str() == Some(&c.real)
                && self.now.same(&c.source, &self.old)
                && (c.refs.iter()).all(|(v, p, h)| ref_hash(lens(v, p).as_deref()) == *h);
            if same {
                self.new.catalogs.insert(key.to_string(), c);
            }
        }
        // 同じフォルダが重ねて並んでいれば、2 度目は今回の分から
        let c = self.new.catalogs.get(key)?;
        let rows = par::map(&c.rows, |r| serde_json::from_str(r.get()).ok());
        let rows: Vec<Value> = rows.into_iter().collect::<Option<_>>()?;
        let overlay = c.overlay;
        Some((rows, overlay))
    }

    /// 作ったユーザーカタログの品の行を覚える。refs は品が参照した玉とその文
    pub(super) fn put_catalog(
        &mut self,
        path: &Path,
        made: &Made<Vec<Value>>,
        overlay: bool,
        refs: BTreeMap<(String, String), Option<String>>,
    ) {
        if self.try_put_catalog(path, made, overlay, refs).is_none() {
            self.complete = false;
        }
    }

    /// [`Cache::put_catalog`]。覚えられなければ None
    fn try_put_catalog(
        &mut self,
        path: &Path,
        made: &Made<Vec<Value>>,
        overlay: bool,
        refs: BTreeMap<(String, String), Option<String>>,
    ) -> Option<()> {
        let real = vfs::canonicalize(path).ok()?;
        let (key, real) = (path.to_str()?, real.to_str()?);
        let source = self.now.source(made)?;
        let rows = par::map(&made.value, |r| serde_json::value::to_raw_value(r).ok());
        let rows = rows.into_iter().collect::<Option<_>>()?;
        let refs = refs
            .into_iter()
            .map(|((v, p), t)| (v, p, ref_hash(t.as_deref())))
            .collect();
        self.changed = true;
        self.new.catalogs.insert(
            key.to_string(),
            Catalog {
                source,
                real: real.to_string(),
                refs,
                overlay,
                rows,
            },
        );
        Some(())
    }

    /// 足した分があれば書く。今回使わなかった行は残さない。書けなくてもよい（次も作り直すだけ）。
    /// 一覧 listed（[`listed`]、行を作る前に取ったもの）から作ったでき上がりの一覧を覚えるときの元を返す
    /// （覚えられない行か、一覧を作る間に読めなかった・変わったファイル（read の無効な印）があれば None）
    pub(super) fn save(
        mut self,
        listed: Option<Vec<PathStamp>>,
        read: &[PathStamp],
    ) -> Option<Origin> {
        let sources = (self.new.lenses.values().map(|l| &l.source))
            .chain(self.new.catalogs.values().map(|c| &c.source));
        for s in sources {
            for n in &s.glass {
                if !self.new.glass.contains_key(n) {
                    let v = self.now.glass(n).to_string();
                    self.new.glass.insert(n.clone(), v);
                }
            }
            for f in &s.files {
                if !self.new.files.contains_key(f) {
                    let v = self.now.file(f).to_string();
                    self.new.files.insert(f.clone(), v);
                }
            }
        }
        if self.changed {
            if let Ok(text) = serde_json::to_string(&self.new) {
                write(&self.file, &text);
            }
        }
        let whole = self.complete && read.iter().all(PathStamp::is_valid);
        let listed = listed.filter(|_| whole)?;
        let mut files = self.new.files;
        let mut names = Vec::with_capacity(listed.len());
        for f in &listed {
            let name = f.path().to_str()?.to_string();
            files.insert(name.clone(), stamp_text(f.path()));
            names.push(name);
        }
        // 作っている間に変わったファイルがあれば覚えない
        listed.iter().all(PathStamp::matches).then_some(Origin {
            program: self.new.program,
            listed: names,
            files,
            glass: self.new.glass,
        })
    }
}

/// 控えを書く（4 万品で約 40 MB の JSON なので gzip にする。約 1/10）
fn write(file: &Path, text: &str) {
    if let (Some(dir), Ok(z)) = (file.parent(), lensbench_project::gzip(text.as_bytes())) {
        let _ = vfs::create_dir_all(dir).and_then(|_| vfs::write(file, z));
    }
}

/// でき上がった一覧（行を分けた形）の控えのファイルの名前（gzip）。1 行目が元（[`Origin`]）、
/// 2 行目からが一覧の JSON の文
pub const READY_FILE: &str = "lens-list-ready.json";

/// でき上がった一覧の元になったもの。どれも変わっていなければ、一覧は作り直しても同じ
#[derive(Serialize, Deserialize)]
pub(super) struct Origin {
    /// [`Saved::program`]
    program: String,
    /// フォルダの並びから見つかるカタログのファイル（並びも。[`listed`]）
    listed: Vec<String>,
    /// 読んだファイル → 更新時刻・大きさ（listed も含む）
    files: BTreeMap<String, String>,
    /// ガラスのカタログの名前 → 引き先（[`Now::glass`]）
    glass: BTreeMap<String, String>,
}

/// フォルダの並びから見つかるカタログのファイル（玉のカタログ、ユーザーカタログの順）の今の更新の印
pub(super) fn listed(paths: &[PathBuf]) -> Option<Vec<PathStamp>> {
    let mut files = LensCatalog::registered_files(paths).ok()?;
    files.extend(lensbench_project::catalog_json_files(paths));
    let stamps: Vec<PathStamp> = files.iter().map(PathStamp::capture).collect();
    stamps.iter().all(PathStamp::is_valid).then_some(stamps)
}

/// でき上がった一覧の文を覚える
pub(super) fn put_ready(dir: &Path, origin: &Origin, text: &str) {
    if let Ok(head) = serde_json::to_string(origin) {
        write(&dir.join(READY_FILE), &format!("{head}\n{text}"));
    }
}

/// 覚えたでき上がりの一覧の文（元が変わっていれば None）
pub(super) fn ready(dir: &Path, paths: &[PathBuf], glass_dirs: &[PathBuf]) -> Option<String> {
    let mut text = lensbench_project::read_text(&dir.join(READY_FILE)).ok()?;
    let at = text.find('\n')?;
    let origin: Origin = serde_json::from_str(&text[..at]).ok()?;
    if origin.program != program() {
        return None;
    }
    let now = listed(paths)?;
    let mut now = now.iter().map(|f| f.path().to_str());
    if !(origin.listed.iter()).all(|f| now.next() == Some(Some(f))) || now.next().is_some() {
        return None;
    }
    let dirs = glass::catalog_dirs(glass_dirs);
    let same = (origin.files.iter()).all(|(f, s)| stamp_text(Path::new(f)) == *s)
        && (origin.glass.iter()).all(|(n, s)| glass_text(n, &dirs) == *s);
    same.then(|| text.split_off(at + 1))
}

/// カタログの名前の引き先: 最初に見つかる AGF のパスと更新時刻（無ければ "-"。同梱のものか見つからない）
fn glass_text(name: &str, dirs: &[PathBuf]) -> String {
    glass::find_agf(name, dirs).map_or("-".into(), |p| {
        format!("{}\t{}", p.display(), stamp_text(&p))
    })
}

/// 行を作るプログラムの印（版と、実行ファイルの更新時刻・大きさ）
fn program() -> String {
    let exe = std::env::current_exe().map(|p| stamp_text(&p));
    format!("{}\t{}", env!("CARGO_PKG_VERSION"), exe.unwrap_or_default())
}

/// ファイル・フォルダの更新時刻 [ns]・大きさ（無ければ None）の文字列
fn stamp_text(p: &Path) -> String {
    let st = vfs::stamp(p).ok();
    let t = st
        .as_ref()
        .and_then(|x| x.0)
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos());
    format!("{:?}\t{:?}", t, st.map(|x| x.1))
}

/// 行の中身を決めるもの（メーカー・型番・焦点距離・文）のハッシュ
fn lens_key(l: &CatalogLens) -> String {
    hash(&[
        l.vendor.as_bytes(),
        l.part.as_bytes(),
        &l.efl.to_bits().to_le_bytes(),
        l.zmx.as_bytes(),
    ])
}

/// 参照した玉の文のハッシュ（玉が無ければ "-"）
fn ref_hash(text: Option<&str>) -> String {
    text.map_or("-".into(), |t| hash(&[t.as_bytes()]))
}

/// ハッシュ（FNV-1a 64 bit、版によらず同じ）と長さ
fn hash(parts: &[&[u8]]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut n = 0;
    for p in parts {
        // 区切りも入れる（隣の項目との境が違うものを分ける）
        for b in p.iter().chain(&[0xff]) {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        n += p.len();
    }
    format!("{h:016x}-{n}")
}
