//! 同じ読み込み条件・ファイル内容に対する `read_file_notes` の使い回しと同時読み込みの合流。
//!
//! GUI で値を変えた直後に `Preview`（レイアウト）と `Load`（本読み込み）の 2 つのワーカーが同時に同じファイルを
//! 開くとき、先に入った方が `expand()` を進めている間は後のワーカーが同じ結果を待ち、すでに終わったばかりの
//! 同じ読み込み（参照先ファイルの更新の印とコンテキストも同じ）は再展開せずに返す。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use lensbench_core::{glass, vfs, Error, LockExt};

use super::{Files, Session};
use crate::load::{read_file_notes, ReadFile, SysSpec as LoadSpec};

/// 場ごとの `read_file_notes` のキャッシュと実行中スロット
#[derive(Default)]
pub(super) struct ReadCache {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    last: Option<Arc<CachedEntry>>,
    in_flight: Vec<(ReadKey, Arc<Slot>)>,
}

enum SlotState {
    Pending,
    Panicked,
    Done(Result<Arc<CachedEntry>, Error>),
}

struct Slot {
    done: Mutex<SlotState>,
    cv: Condvar,
}

impl Slot {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            done: Mutex::new(SlotState::Pending),
            cv: Condvar::new(),
        })
    }

    fn wait(&self) -> Option<Result<Arc<CachedEntry>, Error>> {
        let mut g = self.done.lock_ok();
        loop {
            match &*g {
                SlotState::Pending => {
                    g = match self.cv.wait(g) {
                        Ok(n) => n,
                        Err(e) => e.into_inner(),
                    };
                }
                SlotState::Panicked => return None,
                SlotState::Done(res) => return Some(res.clone()),
            }
        }
    }

    fn finish(&self, res: Option<Result<Arc<CachedEntry>, Error>>) {
        let mut g = self.done.lock_ok();
        if matches!(*g, SlotState::Pending) {
            *g = match res {
                Some(r) => SlotState::Done(r),
                None => SlotState::Panicked,
            };
            self.cv.notify_all();
        }
    }
}

struct FlightGuard<'a> {
    state: &'a Mutex<State>,
    slot: Arc<Slot>,
    armed: bool,
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.state
            .lock_ok()
            .in_flight
            .retain(|(_, s)| !Arc::ptr_eq(s, &self.slot));
        self.slot.finish(None);
    }
}

#[derive(Clone)]
struct ReadKey {
    file: PathBuf,
    bytes: Vec<u8>,
    glass_dir: Vec<PathBuf>,
    lens_catalog: Vec<PathBuf>,
    cfg: usize,
    state: Option<String>,
    path: Option<String>,
    names: lensbench_project::open::ArgNames,
    strict_macros: bool,
    ctx_glass: Option<Arc<[PathBuf]>>,
    ctx_macro: Option<Arc<[PathBuf]>>,
    ctx_ext: Option<Arc<lensbench_core::ext::Ext>>,
    root_allow: Option<PathBuf>,
}

fn opt_arc_ptr_eq<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        _ => false,
    }
}

impl PartialEq for ReadKey {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file
            && self.cfg == other.cfg
            && self.strict_macros == other.strict_macros
            && self.names == other.names
            && self.state == other.state
            && self.path == other.path
            && self.glass_dir == other.glass_dir
            && self.lens_catalog == other.lens_catalog
            && self.ctx_glass == other.ctx_glass
            && self.ctx_macro == other.ctx_macro
            && opt_arc_ptr_eq(self.ctx_ext.as_ref(), other.ctx_ext.as_ref())
            && self.root_allow == other.root_allow
            && self.bytes == other.bytes
    }
}

impl Eq for ReadKey {}

struct CachedEntry {
    key: ReadKey,
    deps: Vec<vfs::PathStamp>,
    dir_deps: Vec<vfs::PathStamp>,
    file: ReadFile,
}

fn deps_same(entry: &CachedEntry) -> bool {
    entry
        .deps
        .iter()
        .chain(entry.dir_deps.iter())
        .all(vfs::PathStamp::matches)
}

fn record_deps(entry: &CachedEntry) {
    vfs::record_stamps(&entry.deps);
    vfs::record_stamps(&entry.dir_deps);
}

fn build_key(sess: &Session, spec: &LoadSpec, bytes: Vec<u8>, root_scoped: bool) -> ReadKey {
    let cur = lensbench_core::par::current();
    let root_allow = match (&sess.files, root_scoped) {
        (Files::Root(_), true) => Some(
            spec.file
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        ),
        _ => None,
    };
    ReadKey {
        file: spec.file.clone(),
        bytes,
        glass_dir: spec.glass_dir.clone(),
        lens_catalog: spec.lens_catalog.clone(),
        cfg: spec.cfg,
        state: spec.state.clone(),
        path: spec.path.clone(),
        names: spec.names,
        strict_macros: spec.strict_macros,
        ctx_glass: cur.glass_dirs,
        ctx_macro: cur.macro_dirs,
        ctx_ext: cur.ext,
        root_allow,
    }
}

fn collect_stamps(paths: &[PathBuf]) -> Vec<vfs::PathStamp> {
    paths.iter().map(vfs::PathStamp::capture).collect()
}

fn collect_dirs(spec: &LoadSpec, key: &ReadKey) -> Vec<PathBuf> {
    let mut dirs = glass::catalog_dirs(&spec.glass_dir);
    let mut push_unique = |p: PathBuf| {
        if !p.as_os_str().is_empty() && !dirs.contains(&p) {
            dirs.push(p);
        }
    };
    if let Some(cg) = &key.ctx_glass {
        for g in cg.iter() {
            push_unique(g.clone());
        }
    }
    for c in &spec.lens_catalog {
        push_unique(c.clone());
    }
    if let Some(m) = &key.ctx_macro {
        for p in m.iter() {
            push_unique(p.clone());
        }
    }
    if let Some(parent) = spec.file.parent() {
        push_unique(parent.to_path_buf());
    }
    dirs
}

impl Session {
    /// `read_file_notes` を呼ぶ（同じ入力の直前キャッシュがあればそれを返し、同時実行中の同じ読み込みがあれば待つ）。
    /// `fresh` が true（`reload`）のときは直前キャッシュを捨てて必ず読み直す
    pub(super) fn read_cached(
        &self,
        spec: &LoadSpec,
        root_scoped: bool,
        fresh: bool,
    ) -> Result<ReadFile, Error> {
        if spec.cfg == 0 {
            return read_file_notes(spec);
        }
        let Ok((bytes, main_stamp)) = vfs::read_stamped(&spec.file) else {
            return read_file_notes(spec);
        };
        let key = build_key(self, spec, bytes, root_scoped);

        enum Action {
            CheckLast(Arc<CachedEntry>),
            Wait(Arc<Slot>),
            Run(Arc<Slot>),
        }

        let action = {
            let mut g = self.read_cache.state.lock_ok();
            if fresh {
                g.last = None;
            }
            if !fresh {
                if let Some(entry) = g.last.as_ref().filter(|e| e.key == key) {
                    Action::CheckLast(entry.clone())
                } else if let Some((_, slot)) = g.in_flight.iter().find(|(k, _)| *k == key) {
                    Action::Wait(slot.clone())
                } else {
                    let slot = Slot::new();
                    g.in_flight.push((key.clone(), slot.clone()));
                    Action::Run(slot)
                }
            } else if let Some((_, slot)) = g.in_flight.iter().find(|(k, _)| *k == key) {
                Action::Wait(slot.clone())
            } else {
                let slot = Slot::new();
                g.in_flight.push((key.clone(), slot.clone()));
                Action::Run(slot)
            }
        };

        let slot = match action {
            Action::CheckLast(entry) => {
                if deps_same(&entry) {
                    record_deps(&entry);
                    return Ok(entry.file.clone());
                }
                let mut g = self.read_cache.state.lock_ok();
                g.last = None;
                if let Some((_, s)) = g.in_flight.iter().find(|(k, _)| *k == key) {
                    let s = s.clone();
                    drop(g);
                    return wait_or_run(spec, s);
                }
                let slot = Slot::new();
                g.in_flight.push((key.clone(), slot.clone()));
                slot
            }
            Action::Wait(slot) => {
                return wait_or_run(spec, slot);
            }
            Action::Run(slot) => slot,
        };

        let mut guard = FlightGuard {
            state: &self.read_cache.state,
            slot: slot.clone(),
            armed: true,
        };

        let dir_deps = collect_stamps(&collect_dirs(spec, &key));
        let (res, deps) = vfs::recording_stamps(|| {
            vfs::record_stamps(std::slice::from_ref(&main_stamp));
            read_file_notes(spec)
        });
        match res {
            Ok(read_file) => {
                let cacheable = deps.iter().all(vfs::PathStamp::is_valid)
                    && dir_deps.iter().all(|d| d.is_valid() && d.matches());
                let finish = if cacheable {
                    let entry = Arc::new(CachedEntry {
                        key,
                        deps,
                        dir_deps,
                        file: read_file.clone(),
                    });
                    {
                        let mut g = self.read_cache.state.lock_ok();
                        g.in_flight.retain(|(_, s)| !Arc::ptr_eq(s, &slot));
                        g.last = Some(entry.clone());
                    }
                    Some(Ok(entry))
                } else {
                    let mut g = self.read_cache.state.lock_ok();
                    g.in_flight.retain(|(_, s)| !Arc::ptr_eq(s, &slot));
                    g.last = None;
                    None
                };
                slot.finish(finish);
                guard.armed = false;
                Ok(read_file)
            }
            Err(e) => {
                {
                    let mut g = self.read_cache.state.lock_ok();
                    g.in_flight.retain(|(_, s)| !Arc::ptr_eq(s, &slot));
                }
                slot.finish(Some(Err(e.clone())));
                guard.armed = false;
                Err(e)
            }
        }
    }
}

fn wait_or_run(spec: &LoadSpec, slot: Arc<Slot>) -> Result<ReadFile, Error> {
    match slot.wait() {
        Some(Ok(entry)) => {
            if deps_same(&entry) {
                record_deps(&entry);
                return Ok(entry.file.clone());
            }
            read_file_notes(spec)
        }
        Some(Err(e)) => Err(e),
        None => read_file_notes(spec),
    }
}
