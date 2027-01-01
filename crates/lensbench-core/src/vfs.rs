//! ファイルの読み書きの入口。読み書きは今の計算のファイルの口（[`Fs`]）を通す。既定はネイティブなら
//! `std::fs` そのまま（[`StdFs`]）、wasm（ブラウザ）にはファイルシステムが無いのでプロセスの中のファイル置き場
//! （[`MemFs`]、見本の系・ガラス・利用者が読み込んだファイルは [`insert`] で入れてから、ネイティブと同じパスで読む）。
//! [`with`] で計算ごとに別の口（メモリの上の [`MemFs`] など）を渡せる: 文字列から系を組む・試験で偽のファイルを
//! 渡す、がディスクに触らずにできる。口は計算の文脈（[`crate::par::Ctx`]）に載り、並列の作業のスレッドにも効く。
//!
//! 系・カタログ・膜・マクロなど、利用者のファイルを読む・書く所は `std::fs` ではなくこれを通す
//! （テストと、ネイティブでしか動かない機能（serve・run など）はそのままでよい）。

use std::io;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// ファイルの読み書きの口（[`with`] で計算ごとに渡す）。パスはネイティブと同じ形で受ける
pub trait Fs: Send + Sync {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
    /// 書く（あれば置き換える）
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()>;
    /// 書く（途中で落ちても前か新しい中身のどちらかが残る）。既定は [`Fs::write`]
    fn write_atomic(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.write(p, b)
    }
    fn append(&self, p: &Path, b: &[u8]) -> io::Result<()>;
    fn is_file(&self, p: &Path) -> bool;
    fn is_dir(&self, p: &Path) -> bool;
    /// フォルダの中のファイル・フォルダのパス（並びは決まっていない）
    fn read_dir(&self, p: &Path) -> io::Result<Vec<PathBuf>>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    fn remove_file(&self, p: &Path) -> io::Result<()>;
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()>;
    /// 更新の印（読み直しの判定用）
    fn stamp(&self, p: &Path) -> io::Result<Stamp>;
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf>;
}

/// ファイルの更新の印（読み直しの判定用）: 更新時刻（分かれば）と大きさ
pub type Stamp = (Option<std::time::SystemTime>, u64);

#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod imp {
    use super::*;

    pub(super) fn read(p: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(p)
    }
    /// 同じフォルダの一時ファイルに書いてから名前を変える（書く途中で落ちても元のファイルは残る）。
    /// 書き先がシンボリックリンクならリンクの先を置き換え、普通のファイルでないもの（/dev/stdout・名前付きパイプなど）
    /// には直接書く（置き換えると壊す）
    #[doc(hidden)]
    pub fn write(p: &Path, b: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let resolved;
        let p = match std::fs::metadata(p) {
            Ok(m) if !m.is_file() => return std::fs::write(p, b),
            Ok(_) if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) => {
                resolved = std::fs::canonicalize(p)?;
                resolved.as_path()
            }
            _ => p,
        };
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let name = p
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
        let mut tmp_name = std::ffi::OsString::from(".");
        tmp_name.push(name);
        tmp_name.push(format!(
            ".{}-{}.tmp",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = p.with_file_name(tmp_name);
        let res = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(b)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, p)
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res
    }
    pub(super) fn append(p: &Path, b: &[u8]) -> io::Result<()> {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(p)?
            .write_all(b)
    }
    pub(super) fn is_file(p: &Path) -> bool {
        p.is_file()
    }
    pub(super) fn is_dir(p: &Path) -> bool {
        p.is_dir()
    }
    pub(super) fn read_dir(p: &Path) -> io::Result<Vec<PathBuf>> {
        std::fs::read_dir(p)?.map(|e| e.map(|e| e.path())).collect()
    }
    pub(super) fn create_dir_all(p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(p)
    }
    pub(super) fn remove_file(p: &Path) -> io::Result<()> {
        std::fs::remove_file(p)
    }
    pub(super) fn rename(a: &Path, b: &Path) -> io::Result<()> {
        std::fs::rename(a, b)
    }
    pub(super) fn stamp(p: &Path) -> io::Result<Stamp> {
        let m = std::fs::metadata(p)?;
        Ok((m.modified().ok(), m.len()))
    }
    pub(super) fn canonicalize(p: &Path) -> io::Result<PathBuf> {
        std::fs::canonicalize(p)
    }
}

/// ネイティブのファイルシステム（`std::fs`）
#[cfg(not(target_arch = "wasm32"))]
pub struct StdFs;

#[cfg(not(target_arch = "wasm32"))]
impl Fs for StdFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        imp::read(p)
    }
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        imp::write(p, b)
    }
    fn append(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        imp::append(p, b)
    }
    fn is_file(&self, p: &Path) -> bool {
        imp::is_file(p)
    }
    fn is_dir(&self, p: &Path) -> bool {
        imp::is_dir(p)
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<PathBuf>> {
        imp::read_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        imp::create_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        imp::remove_file(p)
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        imp::rename(a, b)
    }
    fn stamp(&self, p: &Path) -> io::Result<Stamp> {
        imp::stamp(p)
    }
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf> {
        imp::canonicalize(p)
    }
}

/// メモリの上のファイル置き場（パス → 中身）。wasm の既定の口で、ネイティブでも [`with`] で渡せる
/// （試験の偽のファイル・文字列から組む系）。パスは `/` 区切りの絶対パスに揃える（相対パスは `/` から）
#[derive(Default)]
pub struct MemFs {
    inner: std::sync::Mutex<MemInner>,
}

/// パス → 中身と版（書くたびに増やす。読み直しの判定に使う）、消したファイル（パス → 消したときの版）、版 → パス
/// （どのパスも、いちばん新しい版の 1 つだけ。数万のファイルから、ある版より後の変更だけを引く）
#[derive(Default)]
struct MemInner {
    store: std::collections::BTreeMap<String, (Vec<u8>, u64)>,
    removed: std::collections::BTreeMap<String, u64>,
    log: std::collections::BTreeMap<u64, String>,
    ver: u64,
}

impl MemInner {
    /// 次の版。版の数はプロセスで 1 つ（どの置き場でも増えるだけ）: 別の置き場の同じパス・同じ大きさのファイルの
    /// stamp が重ならず、stamp で読込を使い回す所（glass::load_agf_shared など）が前の置き場の中身を返さない
    fn next(&mut self) -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static VER: AtomicU64 = AtomicU64::new(0);
        self.ver = VER.fetch_add(1, Ordering::Relaxed) + 1;
        self.ver
    }
    /// 書いた版（消した印を外す）
    fn put(&mut self, k: String, b: Vec<u8>) -> u64 {
        let v = self.next();
        let gone = self.removed.remove(&k);
        self.log.insert(v, k.clone());
        let old = self.store.insert(k, (b, v)).map(|x| x.1);
        if let Some(o) = old.or(gone) {
            self.log.remove(&o);
        }
        v
    }
    /// 消す（消した印を付ける）
    fn drop_key(&mut self, k: &str) -> Option<u64> {
        let (_, old) = self.store.remove(k)?;
        let v = self.next();
        self.log.remove(&old);
        self.log.insert(v, k.to_string());
        self.removed.insert(k.to_string(), v);
        Some(v)
    }
    fn is_dir(&self, k: &str) -> bool {
        let pre = dir_prefix(k);
        self.store
            .range(pre.clone()..)
            .next()
            .is_some_and(|(f, _)| f.starts_with(&pre))
    }
}

/// `.`・`..`・重なった `/` を畳んだ絶対パス（相対パスは `/` から）
fn mem_key(p: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in p.to_string_lossy().replace('\\', "/").split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c.to_string()),
        }
    }
    format!("/{}", parts.join("/"))
}

fn dir_prefix(k: &str) -> String {
    if k == "/" {
        k.to_string()
    } else {
        format!("{k}/")
    }
}

fn not_found(p: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{}: no such file", p.display()),
    )
}

impl MemFs {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// いまの版（これより後の変更を [`MemFs::changes_since`] が返す）
    pub fn seq(&self) -> u64 {
        self.lock().ver
    }

    /// 版 seq より後に書いた・消したファイル（パス、中身（消したら None）、版）。版の順
    pub fn changes_since(&self, seq: u64) -> Vec<(String, Option<Vec<u8>>, u64)> {
        let g = self.lock();
        g.log
            .range((Bound::Excluded(seq), Bound::Unbounded))
            .map(|(v, k)| (k.clone(), g.store.get(k).map(|x| x.0.clone()), *v))
            .collect()
    }

    /// 別の置き場の変更を当てる（中身が None なら消す）。当てた後の版
    pub fn apply(&self, k: &str, b: Option<Vec<u8>>) -> u64 {
        let k = mem_key(Path::new(k));
        let mut g = self.lock();
        match b {
            Some(b) => g.put(k, b),
            None => g.drop_key(&k).unwrap_or(g.ver),
        }
    }

    /// 置き場のファイルの一覧（パスと大きさ）
    pub fn files(&self) -> Vec<(PathBuf, u64)> {
        self.lock()
            .store
            .iter()
            .map(|(k, (b, _))| (PathBuf::from(k), b.len() as u64))
            .collect()
    }
}

impl Fs for MemFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.lock()
            .store
            .get(&mem_key(p))
            .map(|x| x.0.clone())
            .ok_or_else(|| not_found(p))
    }
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.lock().put(mem_key(p), b.to_vec());
        Ok(())
    }
    fn append(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        let k = mem_key(p);
        let mut g = self.lock();
        let mut x = g.store.get(&k).map(|e| e.0.clone()).unwrap_or_default();
        x.extend_from_slice(b);
        g.put(k, x);
        Ok(())
    }
    fn is_file(&self, p: &Path) -> bool {
        self.lock().store.contains_key(&mem_key(p))
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.lock().is_dir(&mem_key(p))
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<PathBuf>> {
        let k = mem_key(p);
        let g = self.lock();
        if !g.is_dir(&k) {
            return Err(not_found(p));
        }
        let pre = dir_prefix(&k);
        let mut out: Vec<PathBuf> = Vec::new();
        for f in g.store.keys().filter(|f| f.starts_with(&pre)) {
            let first = f[pre.len()..].split('/').next().unwrap_or("");
            let q = PathBuf::from(format!("{pre}{first}"));
            if out.last() != Some(&q) {
                out.push(q);
            }
        }
        Ok(out)
    }
    fn create_dir_all(&self, _p: &Path) -> io::Result<()> {
        // フォルダはファイルのパスから決まる（空のフォルダは持たない）
        Ok(())
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.lock()
            .drop_key(&mem_key(p))
            .map(|_| ())
            .ok_or_else(|| not_found(p))
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        let mut g = self.lock();
        let ka = mem_key(a);
        let x = g
            .store
            .get(&ka)
            .map(|e| e.0.clone())
            .ok_or_else(|| not_found(a))?;
        g.drop_key(&ka);
        g.put(mem_key(b), x);
        Ok(())
    }
    fn stamp(&self, p: &Path) -> io::Result<Stamp> {
        let g = self.lock();
        let k = mem_key(p);
        if let Some((b, v)) = g.store.get(&k) {
            // 時刻の代わりに版を使う（同じ大きさで書き直しても読み直す。秒にするのは Windows の SystemTime が 100 ns 刻みのため）
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(*v);
            return Ok((Some(t), b.len() as u64));
        }
        if g.is_dir(&k) {
            let pre = dir_prefix(&k);
            let mut max_v = 0u64;
            let mut count = 0u64;
            for (f, (_, v)) in g.store.range(pre.clone()..) {
                if !f.starts_with(&pre) {
                    break;
                }
                max_v = max_v.max(*v);
                count += 1;
            }
            for (f, v) in g.removed.range(pre.clone()..) {
                if !f.starts_with(&pre) {
                    break;
                }
                max_v = max_v.max(*v);
            }
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(max_v);
            return Ok((Some(t), count));
        }
        Err(not_found(p))
    }
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf> {
        if self.is_file(p) || self.is_dir(p) {
            Ok(PathBuf::from(mem_key(p)))
        } else {
            Err(not_found(p))
        }
    }
}

/// wasm のプロセスの置き場（ブラウザにはこれしかファイルの置き場がない）
#[cfg(target_arch = "wasm32")]
fn wasm_store() -> &'static Arc<MemFs> {
    static S: std::sync::OnceLock<Arc<MemFs>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// プロセスの既定の口（ネイティブは [`StdFs`]、wasm はプロセスの置き場の [`MemFs`]）
pub fn default_fs() -> Arc<dyn Fs> {
    #[cfg(target_arch = "wasm32")]
    return wasm_store().clone();
    #[cfg(not(target_arch = "wasm32"))]
    {
        static S: std::sync::OnceLock<Arc<dyn Fs>> = std::sync::OnceLock::new();
        S.get_or_init(|| Arc::new(StdFs)).clone()
    }
}

/// 1 度調べたこと（ファイル・フォルダか、更新の印、中のファイル、実体のパス）を覚えて答える口。中身は毎回元の口から読む。
/// 数万品のカタログの一覧のように、同じファイル・フォルダを何万回も調べる 1 回の計算を [`with`] で包む（Windows では
/// 調べるたびに時間がかかる）。覚えた後の変更は見えないので、変わったかの判定（[`PathStamp::matches`]）は包みの外で行う
#[doc(hidden)]
pub struct Snapshot {
    inner: Arc<dyn Fs>,
    seen: std::sync::RwLock<Seen>,
}

#[derive(Default)]
struct Seen {
    file: SeenMap<bool>,
    dir: SeenMap<bool>,
    entries: SeenMap<Vec<PathBuf>>,
    stamp: SeenMap<Stamp>,
    real: SeenMap<PathBuf>,
}

type SeenMap<T> = std::collections::HashMap<PathBuf, Result<T, io::ErrorKind>>;

impl Snapshot {
    /// 今の口（[`current`]）の
    pub fn of_current() -> Arc<dyn Fs> {
        Arc::new(Snapshot {
            inner: current(),
            seen: Default::default(),
        })
    }

    fn get<T: Clone>(
        &self,
        p: &Path,
        map: fn(&mut Seen) -> &mut SeenMap<T>,
        seen: fn(&Seen) -> &SeenMap<T>,
        ask: impl FnOnce(&dyn Fs) -> io::Result<T>,
    ) -> io::Result<T> {
        if let Some(r) = seen(&self.seen.read().unwrap_or_else(|e| e.into_inner())).get(p) {
            return r.clone().map_err(io::Error::from);
        }
        let r = ask(&*self.inner);
        let keep = match &r {
            Ok(v) => Ok(v.clone()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(e.kind()),
            // ほかの誤りは文が要るので覚えない
            Err(_) => return r,
        };
        // 同時に調べた分は先に覚えた方を答える（1 つのパスの答えは変わらない）
        let mut w = self.seen.write().unwrap_or_else(|e| e.into_inner());
        let kept = map(&mut w).entry(p.to_path_buf()).or_insert(keep);
        kept.clone().map_err(io::Error::from)
    }

    /// フォルダは更新の印と中のファイルを一緒に調べて覚える（別々に調べると、間に足されたファイルが古い印に付く）。
    /// フォルダでないか、調べている間に変わり続ければ何もしない
    fn look_dir(&self, p: &Path) {
        let known = |s: &Seen| s.stamp.contains_key(p) || s.entries.contains_key(p);
        if known(&self.seen.read().unwrap_or_else(|e| e.into_inner())) || !self.inner.is_dir(p) {
            return;
        }
        for _ in 0..3 {
            let pre = self.inner.stamp(p);
            let entries = self.inner.read_dir(p);
            let (Ok(pre), Ok(entries), Ok(post)) = (pre, entries, self.inner.stamp(p)) else {
                return;
            };
            if pre == post {
                let mut w = self.seen.write().unwrap_or_else(|e| e.into_inner());
                if !known(&w) {
                    w.stamp.insert(p.to_path_buf(), Ok(pre));
                    w.entries.insert(p.to_path_buf(), Ok(entries));
                }
                return;
            }
        }
    }

    /// 書き換えたら、覚えたことを捨てる
    fn changed<T>(&self, r: T) -> T {
        *self.seen.write().unwrap_or_else(|e| e.into_inner()) = Seen::default();
        r
    }
}

impl Fs for Snapshot {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.inner.read(p)
    }
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.changed(self.inner.write(p, b))
    }
    fn write_atomic(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.changed(self.inner.write_atomic(p, b))
    }
    fn append(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.changed(self.inner.append(p, b))
    }
    fn is_file(&self, p: &Path) -> bool {
        self.get(p, |s| &mut s.file, |s| &s.file, |f| Ok(f.is_file(p)))
            .unwrap_or(false)
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.get(p, |s| &mut s.dir, |s| &s.dir, |f| Ok(f.is_dir(p)))
            .unwrap_or(false)
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<PathBuf>> {
        self.look_dir(p);
        self.get(p, |s| &mut s.entries, |s| &s.entries, |f| f.read_dir(p))
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.changed(self.inner.create_dir_all(p))
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.changed(self.inner.remove_file(p))
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        self.changed(self.inner.rename(a, b))
    }
    fn stamp(&self, p: &Path) -> io::Result<Stamp> {
        self.look_dir(p);
        self.get(p, |s| &mut s.stamp, |s| &s.stamp, |f| f.stamp(p))
    }
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf> {
        self.get(p, |s| &mut s.real, |s| &s.real, |f| f.canonicalize(p))
    }
}

/// 今の計算の口（[`with`] で渡したもの、無ければ [`default_fs`]）
pub fn current() -> Arc<dyn Fs> {
    crate::par::current_fs().unwrap_or_else(default_fs)
}

/// f をファイルの口 fs の下で回す（文脈のほかの項目は引き継ぐ。並列の作業のスレッドにも効く）
pub fn with<R>(fs: Arc<dyn Fs>, f: impl FnOnce() -> R) -> R {
    crate::par::with_fs(fs, f)
}

/// [`recording_stamps`] の間に読んだ・調べたパスの状態（`par::Ctx` に載せて並列スレッドにも引き継ぐ）
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Recorder(std::sync::Mutex<std::collections::BTreeMap<PathBuf, PathStamp>>);

impl Recorder {
    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<PathBuf, PathStamp>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note(&self, st: &PathStamp) {
        let mut g = self.lock();
        merge_entry(&mut g, st);
    }

    fn has(&self, p: &Path) -> bool {
        self.lock().contains_key(p)
    }

    fn insert_if_absent(&self, st: PathStamp) {
        self.lock().entry(st.path.clone()).or_insert(st);
    }

    fn merge_map(&self, other: &std::collections::BTreeMap<PathBuf, PathStamp>) {
        let mut g = self.lock();
        for st in other.values() {
            merge_entry(&mut g, st);
        }
    }

    fn take(&self) -> std::collections::BTreeMap<PathBuf, PathStamp> {
        std::mem::take(&mut *self.lock())
    }
}

fn merge_entry(map: &mut std::collections::BTreeMap<PathBuf, PathStamp>, next: &PathStamp) {
    match map.get_mut(&next.path) {
        Some(slot) => slot.merge_from(next),
        None => {
            map.insert(next.path.clone(), next.clone());
        }
    }
}

fn note_stamp(st: &PathStamp) {
    if let Some(r) = crate::par::current_record() {
        r.note(st);
    }
}

/// [`recording`] で得たパス paths を、今の計算の記録に足す（記録していなければ何もしない）。
/// 既にそのパスの記録がある場合は読み込み時の印を残す
pub fn record(paths: &[PathBuf]) {
    let Some(rec) = crate::par::current_record() else {
        return;
    };
    for p in paths {
        if !rec.has(p) {
            let st = PathStamp::capture(p);
            rec.insert_if_absent(st);
        }
    }
}

/// 読み込み時に得た [`PathStamp`] を、今の計算の記録に足す（記録していなければ何もしない）
pub fn record_stamps(stamps: &[PathStamp]) {
    let Some(rec) = crate::par::current_record() else {
        return;
    };
    for st in stamps {
        rec.note(st);
    }
}

/// f を呼び、その間に [`read`]・[`read_dir`]・[`exists`] 等で読んだ（調べた）パスの更新判定を並べて返す
/// （`par` で分岐した作業スレッドで読んだものも含める）。入れ子にすると内側の分は外側にも入る
pub fn recording_stamps<R>(f: impl FnOnce() -> R) -> (R, Vec<PathStamp>) {
    struct Flush {
        outer: Option<Arc<Recorder>>,
        inner: Arc<Recorder>,
    }
    impl Drop for Flush {
        fn drop(&mut self) {
            if let Some(outer) = &self.outer {
                outer.merge_map(&self.inner.take());
            }
        }
    }
    let outer = crate::par::current_record();
    let inner = Arc::new(Recorder::default());
    let guard = Flush {
        outer: outer.clone(),
        inner: inner.clone(),
    };
    let res = crate::par::with_record(Some(inner.clone()), f);
    let got = inner.take();
    if let Some(outer) = outer {
        outer.merge_map(&got);
    }
    // 中身は渡し終えたので、足す物は無い（途中で panic したときだけ、ここまでの分を外側に足す）
    drop(guard);
    (res, got.into_values().collect())
}

/// f を呼び、その間に [`read`]・[`read_dir`]・[`exists`] 等で開いた（開こうとした）パスを並べて返す
/// （読み直しの判定に使う。`par` で分岐した作業スレッドで読んだものも含める）。入れ子にすると内側の分は外側にも入る
pub fn recording<R>(f: impl FnOnce() -> R) -> (R, Vec<PathBuf>) {
    let (res, stamps) = recording_stamps(f);
    (res, stamps.into_iter().map(|s| s.path).collect())
}

/// ファイルの中身と、その読み込み時点の更新判定を返す
pub fn read_stamped(p: impl AsRef<Path>) -> io::Result<(Vec<u8>, PathStamp)> {
    let p = p.as_ref();
    let fs = current();
    let pre = fs.stamp(p).ok();
    let res = fs.read(p);
    let post = fs.stamp(p).ok();
    match res {
        Ok(bytes) => {
            let st = PathStamp::from_read(p, pre, post, &bytes);
            note_stamp(&st);
            Ok((bytes, st))
        }
        Err(e) => {
            let st = if pre.is_none() && post.is_none() && e.kind() == io::ErrorKind::NotFound {
                PathStamp::absent(p)
            } else {
                PathStamp::poisoned(p)
            };
            note_stamp(&st);
            Err(e)
        }
    }
}

/// ファイルの中身
pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    if crate::par::current_record().is_some() {
        read_stamped(p).map(|(b, _)| b)
    } else {
        current().read(p.as_ref())
    }
}

/// UTF-8 のテキストと、その読み込み時点の更新判定を返す
pub fn read_to_string_stamped(p: impl AsRef<Path>) -> io::Result<(String, PathStamp)> {
    let (bytes, st) = read_stamped(p)?;
    let s = String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok((s, st))
}

/// UTF-8 のテキストとして読む
pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(p)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// 書く（あれば置き換える）
pub fn write(p: impl AsRef<Path>, b: impl AsRef<[u8]>) -> io::Result<()> {
    current().write(p.as_ref(), b.as_ref())
}

/// 書く（あれば置き換える）。途中で落ちても前の中身か新しい中身のどちらかが残るように、同じフォルダの
/// 一時ファイルに書いて `sync_all` してから名前を替える。カタログ・系ファイルなど作り直しのきかないものの保存に
pub fn write_atomic(p: impl AsRef<Path>, b: impl AsRef<[u8]>) -> io::Result<()> {
    current().write_atomic(p.as_ref(), b.as_ref())
}

/// 末尾に足す（無ければ作る）
pub fn append(p: impl AsRef<Path>, b: impl AsRef<[u8]>) -> io::Result<()> {
    current().append(p.as_ref(), b.as_ref())
}

fn probe(p: &Path, check: impl FnOnce(&dyn Fs, &Path) -> bool) -> bool {
    let fs = current();
    if crate::par::current_record().is_none() {
        return check(&*fs, p);
    }
    let pre = fs.stamp(p).ok();
    let hit = check(&*fs, p);
    let post = fs.stamp(p).ok();
    let st = match (pre, post) {
        (None, None) => PathStamp::absent(p),
        (Some(a), Some(b)) if a == b => PathStamp::from_meta(p, Some(a)),
        _ => PathStamp::poisoned(p),
    };
    note_stamp(&st);
    hit
}

/// 連番のファイル `p`（`a.png` なら `a_001.png` から）の `n` 個のパス。桁は 3 つ（1000 個からは `n` の桁）
pub fn numbered(p: &Path, n: usize) -> impl Iterator<Item = PathBuf> + '_ {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let end = p.extension().map(|e| format!(".{}", e.to_string_lossy()));
    let end = end.unwrap_or_default();
    let digits = n.to_string().len().max(3);
    (1..=n).map(move |i| p.with_file_name(format!("{stem}_{i:0digits$}{end}")))
}

pub fn exists(p: impl AsRef<Path>) -> bool {
    probe(p.as_ref(), |fs, q| fs.is_file(q) || fs.is_dir(q))
}

pub fn is_file(p: impl AsRef<Path>) -> bool {
    probe(p.as_ref(), |fs, q| fs.is_file(q))
}

pub fn is_dir(p: impl AsRef<Path>) -> bool {
    probe(p.as_ref(), |fs, q| fs.is_dir(q))
}

/// フォルダの中のファイル・フォルダのパス（並びは決まっていない）
pub fn read_dir(p: impl AsRef<Path>) -> io::Result<Vec<PathBuf>> {
    let p = p.as_ref();
    let fs = current();
    if crate::par::current_record().is_none() {
        return fs.read_dir(p);
    }
    let pre = fs.stamp(p).ok();
    let res = fs.read_dir(p);
    let post = fs.stamp(p).ok();
    match res {
        Ok(entries) => {
            let st = PathStamp::from_dir_read(p, pre, post, &entries);
            note_stamp(&st);
            Ok(entries)
        }
        Err(e) => {
            let st = if pre.is_none() && post.is_none() && e.kind() == io::ErrorKind::NotFound {
                PathStamp::absent(p)
            } else {
                PathStamp::poisoned(p)
            };
            note_stamp(&st);
            Err(e)
        }
    }
}

pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    current().create_dir_all(p.as_ref())
}

pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    current().remove_file(p.as_ref())
}

/// 名前を変える（置き換え先があれば置き換える）
pub fn rename(a: impl AsRef<Path>, b: impl AsRef<Path>) -> io::Result<()> {
    current().rename(a.as_ref(), b.as_ref())
}

/// 更新の印（更新時刻と大きさ）
pub fn stamp(p: impl AsRef<Path>) -> io::Result<Stamp> {
    current().stamp(p.as_ref())
}

#[cfg(not(target_arch = "wasm32"))]
fn recent_stamp(t: Option<std::time::SystemTime>) -> bool {
    let Some(m) = t else {
        return true;
    };
    std::time::SystemTime::now()
        .duration_since(m)
        .map_or(true, |d| d < std::time::Duration::from_secs(3))
}

#[cfg(target_arch = "wasm32")]
fn recent_stamp(_t: Option<std::time::SystemTime>) -> bool {
    false
}

fn content_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn dir_entries_hash(entries: &mut [PathBuf]) -> u64 {
    entries.sort();
    let mut h: u64 = 0xcbf29ce484222325;
    for p in entries.iter() {
        for &b in p.to_string_lossy().as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// パスの更新判定（時刻・長さに加え、変更直後は中身または直下の名前一覧のハッシュも見る）。
/// 同じ時刻・同じ長さでの上書きを取りこぼさないため
#[derive(Debug)]
pub struct PathStamp {
    path: PathBuf,
    stamp: Option<Stamp>,
    hash: Option<(u64, std::sync::atomic::AtomicBool)>,
    poisoned: bool,
}

impl Clone for PathStamp {
    fn clone(&self) -> Self {
        Self {
            path: self.path.clone(),
            stamp: self.stamp,
            hash: self.hash.as_ref().map(|(h, settled)| {
                (
                    *h,
                    std::sync::atomic::AtomicBool::new(
                        settled.load(std::sync::atomic::Ordering::Relaxed),
                    ),
                )
            }),
            poisoned: self.poisoned,
        }
    }
}

impl PathStamp {
    fn absent(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            stamp: None,
            hash: None,
            poisoned: false,
        }
    }

    pub(crate) fn poisoned(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            stamp: None,
            hash: None,
            poisoned: true,
        }
    }

    fn from_meta(path: impl AsRef<Path>, stamp: Option<Stamp>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            stamp,
            hash: None,
            poisoned: stamp.is_none(),
        }
    }

    pub(crate) fn from_dir_read(
        path: impl AsRef<Path>,
        pre: Option<Stamp>,
        post: Option<Stamp>,
        entries: &[PathBuf],
    ) -> Self {
        let path = path.as_ref();
        match (pre, post) {
            (Some(a), Some(b)) if a == b => {
                let hash = if recent_stamp(a.0) {
                    let mut sorted = entries.to_vec();
                    Some((
                        dir_entries_hash(&mut sorted),
                        std::sync::atomic::AtomicBool::new(false),
                    ))
                } else {
                    None
                };
                Self {
                    path: path.to_path_buf(),
                    stamp: Some(a),
                    hash,
                    poisoned: false,
                }
            }
            _ => Self::poisoned(path),
        }
    }

    fn merge_from(&mut self, next: &Self) {
        if self.poisoned || next.poisoned || self.stamp != next.stamp {
            *self = Self::poisoned(&self.path);
            return;
        }
        match (&self.hash, &next.hash) {
            (Some((h1, s1)), Some((h2, s2))) => {
                if h1 != h2 {
                    *self = Self::poisoned(&self.path);
                } else if s2.load(std::sync::atomic::Ordering::Relaxed) {
                    s1.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            (None, Some((h2, s2))) => {
                self.hash = Some((
                    *h2,
                    std::sync::atomic::AtomicBool::new(
                        s2.load(std::sync::atomic::Ordering::Relaxed),
                    ),
                ));
            }
            (Some(_), None) | (None, None) => {}
        }
    }

    /// 読み込みや一覧取得の**前**に呼び、パスの更新の印と（変更直後なら）中身・一覧のハッシュを取る。
    /// 読み込み後に取ると古い中身に新しい印が結び付くため、読み込み対象のファイルには [`read_stamped`] か [`Self::from_read`] を使う
    pub fn capture(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let fs = current();
        let stamp = fs.stamp(&path).ok();
        let (hash, poisoned) = match stamp {
            Some(pre) if recent_stamp(pre.0) => {
                let h = Self::hash_current(&*fs, &path);
                let post = fs.stamp(&path).ok();
                if h.is_none() || post != Some(pre) {
                    (None, true)
                } else {
                    (
                        h.map(|h| (h, std::sync::atomic::AtomicBool::new(false))),
                        false,
                    )
                }
            }
            _ => (None, false),
        };
        Self {
            path,
            stamp,
            hash,
            poisoned,
        }
    }

    /// 読み込み**前**の印 `pre`・読み込み**後**の印 `post`・実際に読んだ `bytes` から更新判定を作る。
    /// 印が取れない場合や読み込み中に変わっていた（`pre != post`）場合は無効になり、[`Self::matches`] は常に `false` を返す
    pub fn from_read(
        path: impl AsRef<Path>,
        pre: Option<Stamp>,
        post: Option<Stamp>,
        bytes: &[u8],
    ) -> Self {
        let path = path.as_ref();
        match (pre, post) {
            (Some(a), Some(b)) if a == b => {
                let hash = if recent_stamp(a.0) {
                    Some((
                        content_hash(bytes),
                        std::sync::atomic::AtomicBool::new(false),
                    ))
                } else {
                    None
                };
                Self {
                    path: path.to_path_buf(),
                    stamp: Some(a),
                    hash,
                    poisoned: false,
                }
            }
            _ => Self::poisoned(path),
        }
    }

    /// 読み込み**前**に取った更新の印 `stamp` と実際に読んだ `bytes` から更新判定を作る。
    /// 内部で読み込み後の印と突き合わせるため古い中身に新しい印が結び付くことはない。ファイルを読む箇所では通常 [`read_stamped`] か [`Self::from_read`] を使う
    pub fn from_bytes(path: impl AsRef<Path>, stamp: Option<Stamp>, bytes: &[u8]) -> Self {
        let path = path.as_ref();
        let post = current().stamp(path).ok();
        Self::from_read(path, stamp, post, bytes)
    }

    fn hash_current(fs: &dyn Fs, path: &Path) -> Option<u64> {
        if fs.is_dir(path) {
            let mut entries = fs.read_dir(path).ok()?;
            Some(dir_entries_hash(&mut entries))
        } else {
            let bytes = fs.read(path).ok()?;
            Some(content_hash(&bytes))
        }
    }

    /// 対象のパス
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn raw_stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    /// 取得・読み込みの途中で書き換わっておらず、キャッシュの判定に使える有効な印か
    pub fn is_valid(&self) -> bool {
        !self.poisoned
    }

    /// 記録時点から変わっていないか（無効な印なら常に `false`。必要ならハッシュも照合し、猶予を過ぎたら確定させる）
    pub fn matches(&self) -> bool {
        if self.poisoned {
            return false;
        }
        let fs = current();
        let cur = fs.stamp(&self.path).ok();
        if cur != self.stamp {
            return false;
        }
        let Some((prev, settled)) = &self.hash else {
            return true;
        };
        if settled.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        let Some(now_hash) = Self::hash_current(&*fs, &self.path) else {
            return false;
        };
        if now_hash != *prev {
            return false;
        }
        if fs.stamp(&self.path).ok() != cur {
            return false;
        }
        if !recent_stamp(cur.and_then(|s| s.0)) {
            settled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        true
    }
}

pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    current().canonicalize(p.as_ref())
}

/// ファイルの中に書いてある名前 name が、フォルダの下のファイルだけを指すか（絶対パス・`..`・ドライブの名前なら false。
/// `/` と `\\` のどちらの区切りでも、どの OS でも同じ答え）
pub fn is_below(name: &str) -> bool {
    !name.contains(':') && (name.split(['/', '\\'])).all(|c| !c.is_empty() && c != ".." && c != ".")
}

/// 一時ファイルのフォルダ（ネイティブは `std::env::temp_dir`、wasm は置き場の `/tmp`。wasm の
/// `std::env::temp_dir` は panic する）
pub fn temp_dir() -> PathBuf {
    #[cfg(target_arch = "wasm32")]
    return PathBuf::from("/tmp");
    #[cfg(not(target_arch = "wasm32"))]
    std::env::temp_dir()
}

/// 一時フォルダに、本人だけが開ける（unix では 0700）新しいフォルダを作る。名前は `<prefix>-<乱数の 16 進>`。一時フォルダを
/// ほかの利用者と使う所で、先に同じ名前で作られたフォルダやリンクの中へ書かないように、既にある物は使わない
#[cfg(not(target_arch = "wasm32"))]
pub fn new_private_dir(prefix: &str) -> io::Result<PathBuf> {
    use std::hash::BuildHasher;
    let make = |d: &Path| {
        #[cfg(unix)]
        return std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(d);
        #[cfg(not(unix))]
        std::fs::create_dir(d)
    };
    let base = temp_dir();
    std::fs::create_dir_all(&base)?;
    let mut tries = 0;
    loop {
        // 名前は重ならなければよい（先に作られた物を使わないことは create が守る）。標準の HashMap の鍵の種は OS の乱数
        let n = std::collections::hash_map::RandomState::new().hash_one(tries);
        let d = base.join(format!("{prefix}-{n:016x}"));
        match make(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && tries < 16 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// 置き場にファイルを入れる（wasm 用。ネイティブでは [`write`] と同じ）
pub fn insert(p: impl AsRef<Path>, b: impl AsRef<[u8]>) -> io::Result<()> {
    write(p, b)
}

/// プロセスの置き場のファイルの一覧（パスと大きさ）。wasm だけ
#[cfg(target_arch = "wasm32")]
pub fn files() -> Vec<(PathBuf, u64)> {
    wasm_store().files()
}

/// プロセスの置き場を別の置き場（Web Worker の中の wasm）へ写す。wasm だけ
#[cfg(target_arch = "wasm32")]
pub mod sync {
    /// いまの版
    pub fn seq() -> u64 {
        super::wasm_store().seq()
    }
    /// 版 seq より後に書いた・消したファイル
    pub fn changes_since(seq: u64) -> Vec<(String, Option<Vec<u8>>, u64)> {
        super::wasm_store().changes_since(seq)
    }
    /// 別の置き場の変更を当てる
    pub fn apply(k: &str, b: Option<Vec<u8>>) -> u64 {
        super::wasm_store().apply(k, b)
    }
}
