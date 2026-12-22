//! カタログの一覧の控え: 数万品のカタログを読むと数秒かかるので、玉 1 本ごと・ユーザーカタログのファイル 1 つごとに、
//! 作った行とその元になったもの（ガラスのカタログの引き先、読んだファイル、参照した玉）を覚え、変わった分だけを作り直す。
//!
//! 覚えるのは overlay を当てる前の行（[`super::rows_of`] の行）で、並べる・未完の品を除く・overlay を当てるのは毎回行う。
//! だからフォルダを足した・外した・並べ替えたときも、カタログを保存したときも、全部を読んだときと同じ一覧になる。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use lensbench_core::catalog::CatalogLens;
use lensbench_core::vfs::PathStamp;
use lensbench_core::{glass, par, vfs};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::Value;

/// 控えのファイルの名前（[`super::set_cache_dir`] のフォルダの中）
pub const CACHE_FILE: &str = "lens-list-cache.json";

/// 控えのファイルの中身。行は JSON の文のまま持つ（使う行だけを並列に読み、書くときは写すだけで済む）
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
    /// 探すガラスのフォルダ（既定のものも）
    dirs: Vec<PathBuf>,
    glass: HashMap<String, String>,
    files: HashMap<String, String>,
}

impl Now {
    /// カタログの名前の引き先: 最初に見つかる AGF のパスと更新時刻（無ければ "-"。同梱のものか見つからない）
    fn glass(&mut self, name: &str) -> &str {
        let dirs = &self.dirs;
        self.glass.entry(name.to_string()).or_insert_with(|| {
            glass::find_agf(name, dirs).map_or("-".into(), |p| {
                format!("{}\t{}", p.display(), stamp_text(&p))
            })
        })
    }

    fn file(&mut self, path: &str) -> &str {
        self.files
            .entry(path.to_string())
            .or_insert_with(|| stamp_text(Path::new(path)))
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

    /// 行を作ったときに引いたガラスと読んだファイルから、控えに書く元を作る。覚えられないもの（読んだ後に変わった
    /// ファイル、文字にできないパス）があれば None。ガラスのフォルダの並びは、引いた名前のほうで見る
    fn source(&mut self, glass: BTreeSet<String>, files: &[PathStamp]) -> Option<Source> {
        let mut out = Vec::new();
        for f in files {
            if self.dirs.iter().any(|d| d == f.path()) {
                continue;
            }
            if !f.matches() {
                return None;
            }
            out.push(f.path().to_str()?.to_string());
        }
        Some(Source { glass, files: out })
    }
}

/// 作った 1 つ分（玉 1 本の行、カタログ 1 つの品の行）と、作るときに引いたガラスのカタログの名前・読んだファイル
pub(super) struct Made<T> {
    pub(super) value: T,
    pub(super) glass: BTreeSet<String>,
    pub(super) files: Vec<PathStamp>,
}

impl<T> Made<T> {
    /// f を呼び、引いたガラスのカタログの名前と読んだファイルを取る
    pub(super) fn new(f: impl FnOnce() -> T) -> Made<T> {
        let ((value, files), glass) = glass::recording_names(|| vfs::recording_stamps(f));
        Made {
            value,
            glass,
            files,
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
        }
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
        let Some(source) = self.now.source(made.glass.clone(), &made.files) else {
            return;
        };
        let Ok(row) = serde_json::value::to_raw_value(&made.value) else {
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
        let real = vfs::canonicalize(path).ok();
        let (Some(key), Some(real)) = (path.to_str(), real.as_ref().and_then(|p| p.to_str()))
        else {
            return;
        };
        let Some(source) = self.now.source(made.glass.clone(), &made.files) else {
            return;
        };
        let rows = par::map(&made.value, |r| serde_json::value::to_raw_value(r).ok());
        let Some(rows) = rows.into_iter().collect() else {
            return;
        };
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
    }

    /// 足した分があれば書く。今回使わなかった行は残さない。書けなくてもよい（次も作り直すだけ）
    pub(super) fn save(mut self) {
        if !self.changed {
            return;
        }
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
        if let (Some(dir), Ok(text)) = (self.file.parent(), serde_json::to_string(&self.new)) {
            let _ = vfs::create_dir_all(dir).and_then(|_| vfs::write(&self.file, text));
        }
    }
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
