//! 場の文書（`doc_set`・`doc_get`・`doc_edit`）: 場の文書は読み込んだプロジェクトに、読み込んだ後の変更（`set`・
//! `edit`）をブロックの面の上書き・操作として書き戻したもの（`save_project` と同じ書き戻し）。.zmx・系ファイルを
//! 読んだ場には文書が無い。`doc_set`・`doc_edit` は文書を作業のファイルに書いて読み直す（前の系は元に戻す段に）

use super::*;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

/// 場の文書と、書き戻せなかった変更の注意（プロジェクトを読んでいない場は None）
pub(super) fn current_doc(
    sess: &Session,
) -> Result<Option<(Project, Vec<String>, LoadSpec)>, RpcErr> {
    let (_, spec) = sess.current()?;
    let is_project = {
        let g = sess.served();
        g.as_ref().is_some_and(|x| x.src.project().is_some())
    };
    if !is_project {
        return Ok(None);
    }
    let (_, proj, notes, spec2) = save_project::written(sess, None)?;
    debug_assert_eq!(spec.file, spec2.file);
    Ok(Some((proj, notes, spec2)))
}

/// `doc_get`: 場の文書（`project`、無ければ null）、書き戻せなかった変更の注意 `notes`、場の版 `rev`
pub(super) fn doc_get(sess: &Session) -> Result<Value, RpcErr> {
    let (project, notes) = match sess
        .current()
        .ok()
        .map(|_| current_doc(sess))
        .transpose()?
        .flatten()
    {
        Some((p, n, _)) => (
            serde_json::to_value(&p).map_err(|e| RpcErr::app(e.to_string()))?,
            n,
        ),
        None => (Value::Null, Vec::new()),
    };
    let mut v = json!({ "project": project, "notes": notes, "rev": sess.rev() });
    add_history(sess, &mut v);
    Ok(v)
}

/// `doc_set` {project, glass_dirs, lens_catalogs}: プロジェクトを場の文書にして読む（前の系は元に戻す段に）。
/// 中のパスは絶対パスで（作業のフォルダに書いて読むので、相対パスは指す先が変わる）
pub(super) fn doc_set(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let v = p
        .get("project")
        .ok_or_else(|| RpcErr::params("doc_set needs project"))?;
    let proj =
        Project::from_json(&v.to_string()).map_err(|e| RpcErr::params(format!("project: {e}")))?;
    build(sess, &proj, p, json!({ "doc": "set" }))
}

/// `doc_edit` {ops}: 場の文書に文書の操作（[`DocOp`]）を当てて読み直す。何も変わらなければ `changed: false`
pub(super) fn doc_edit(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let ops: Vec<DocOp> = serde_json::from_value(p.get("ops").cloned().unwrap_or(Value::Null))
        .map_err(|e| RpcErr::params(format!("doc_edit ops: {e}")))?;
    let (cur, notes, spec) = current_doc(sess)?
        .ok_or_else(|| RpcErr::app("no document (load a project or doc_set first)"))?;
    if !notes.is_empty() {
        return Err(RpcErr::app(format!(
            "the document can't hold the changes made since loading ({}); save or undo them first",
            notes.join("; ")
        )));
    }
    let next = lensbench_project::doc_ops::apply(&cur, &ops).map_err(RpcErr::app)?;
    if serde_json::to_value(&next).ok() == serde_json::to_value(&cur).ok() {
        return Ok(json!({ "changed": false, "rev": sess.rev() }));
    }
    // 読み込んだファイルの相対パスは、そのフォルダから
    let mut v = serde_json::to_value(&next).map_err(|e| RpcErr::app(e.to_string()))?;
    if let Some(d) = spec.file.parent() {
        lensbench_project::doc_ops::absolutize(&mut v, d);
    }
    let next = Project::from_json(&v.to_string()).map_err(RpcErr::app)?;
    build(sess, &next, &json!({}), json!({ "doc": "edit" }))
}

/// 文書を作業のファイルに書いて読み、場に置く。前の系は what の名前で元に戻す段に積む
fn build(sess: &Session, proj: &Project, p: &Value, what: Value) -> Result<Value, RpcErr> {
    let prev = sess.current().ok().map(|(_, s)| s);
    let spec = doc_spec(sess, proj, prev.as_ref(), p)?;
    let l = read_doc(sess, &spec)?;
    let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
    let h = if prev.is_some() {
        LoadHistory::Push
    } else {
        LoadHistory::Clear
    };
    store_loaded(sess, l, spec, h, false, Some(what), Vec::new());
    add_history(sess, &mut v);
    v["rev"] = json!(sess.rev());
    Ok(v)
}

/// 文書を作業のファイル（書くたびに別のファイル。元に戻した段の読み直しが、その段の文書を読むように）に書き、
/// その読み方を返す。ガラス・レンズのフォルダは p にあればそれ（要求で与えたパスの扱いで確かめる）、無ければ前の
/// 読み方のもの
fn doc_spec(
    sess: &Session,
    proj: &Project,
    prev: Option<&LoadSpec>,
    p: &Value,
) -> Result<LoadSpec, RpcErr> {
    // 文書は中で別のファイル（.zmx の玉など）を読むので、ファイルを読み書きしない場では断る
    if matches!(sess.files, Files::Deny) {
        return Err(RpcErr::app(
            "with --allow-remote, documents can't be set (limit the place with --root to allow it)",
        ));
    }
    let dirs = |k: &str, old: Option<&Vec<PathBuf>>| -> Result<Vec<PathBuf>, RpcErr> {
        match p.get(k) {
            Some(v) => str_list(v, k)?
                .iter()
                .map(|d| sess.files.check_path(d, false))
                .collect(),
            None => Ok(old.cloned().unwrap_or_default()),
        }
    };
    let glass_dir = dirs("glass_dirs", prev.map(|s| &s.glass_dir))?;
    let lens_catalog = dirs("lens_catalogs", prev.map(|s| &s.lens_catalog))?;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = work_dir(sess).join(format!("doc-{n}.json"));
    if let Some(d) = file.parent() {
        lensbench_core::vfs::create_dir_all(d)
            .map_err(|e| RpcErr::app(format!("{}: {e}", d.display())))?;
    }
    lensbench_core::vfs::write(&file, proj.to_json())
        .map_err(|e| RpcErr::app(format!("{}: {e}", file.display())))?;
    Ok(LoadSpec {
        file,
        glass_dir,
        lens_catalog,
        cfg: 1,
        // 状態: p の state、無ければ前の状態（文書にその状態があれば）
        state: match p.get("state").and_then(Value::as_str) {
            Some(s) => Some(s.to_string()),
            None => prev
                .and_then(|s| s.state.clone())
                .filter(|s| proj.states.iter().any(|x| &x.name == s)),
        },
        path: None,
        names: lensbench_project::open::ArgNames::SERVE,
        strict_macros: false,
    })
}

/// 文書の作業のファイルを読む。--root の場では、文書の中のパス（.zmx の玉・カタログ・膜・機構部品など）が root の外を
/// 指していれば読まずに誤り（文書はクライアントが送るので、中のパスも要求で与えたパスと同じく root の下だけ）。
/// 誤りの文の作業のファイルのパスは伏せる
fn read_doc(sess: &Session, spec: &LoadSpec) -> Result<crate::load::ReadFile, RpcErr> {
    let r = under_root(sess, spec.file.parent(), || {
        sess.read_cached(spec, true, false)
    });
    r.map_err(RpcErr::from).map_err(|mut e| {
        e.msg = e
            .msg
            .replace(&spec.file.display().to_string(), "(document)");
        e
    })
}

/// f を回す。--root の場では、その間のファイルの口を root（と work の作業のフォルダ）の下だけを読める [`RootFs`] にする
fn under_root<T>(sess: &Session, work: Option<&Path>, f: impl FnOnce() -> T) -> T {
    match &sess.files {
        Files::Root(root) => {
            let mut allow = vec![root.clone()];
            if let Some(d) = work {
                allow
                    .push(lensbench_core::vfs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf()));
            }
            let fs: Arc<dyn lensbench_core::vfs::Fs> = Arc::new(RootFs {
                inner: lensbench_core::vfs::current(),
                allow,
            });
            lensbench_core::vfs::with(fs, f)
        }
        _ => f(),
    }
}

/// 許したフォルダ（--root と作業のフォルダ）の下だけを読めるファイルの口（文書を読む間）
struct RootFs {
    inner: Arc<dyn lensbench_core::vfs::Fs>,
    allow: Vec<PathBuf>,
}

impl RootFs {
    /// p が許したフォルダの下か（在るものは実体で。無いものは読めないので外と同じに扱う）
    fn check(&self, p: &Path) -> std::io::Result<()> {
        let ok = self
            .inner
            .canonicalize(p)
            .is_ok_and(|r| self.allow.iter().any(|a| r.starts_with(a)));
        if ok {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} is outside --root", p.display()),
            ))
        }
    }
}

impl lensbench_core::vfs::Fs for RootFs {
    fn read(&self, p: &Path) -> std::io::Result<Vec<u8>> {
        self.check(p)?;
        self.inner.read(p)
    }
    fn write(&self, p: &Path, b: &[u8]) -> std::io::Result<()> {
        self.check(p)?;
        self.inner.write(p, b)
    }
    fn write_atomic(&self, p: &Path, b: &[u8]) -> std::io::Result<()> {
        self.check(p)?;
        self.inner.write_atomic(p, b)
    }
    fn append(&self, p: &Path, b: &[u8]) -> std::io::Result<()> {
        self.check(p)?;
        self.inner.append(p, b)
    }
    fn is_file(&self, p: &Path) -> bool {
        self.check(p).is_ok() && self.inner.is_file(p)
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.check(p).is_ok() && self.inner.is_dir(p)
    }
    fn read_dir(&self, p: &Path) -> std::io::Result<Vec<PathBuf>> {
        self.check(p)?;
        self.inner.read_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> std::io::Result<()> {
        self.check(p)?;
        self.inner.create_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> std::io::Result<()> {
        self.check(p)?;
        self.inner.remove_file(p)
    }
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        self.check(a)?;
        self.check(b)?;
        self.inner.rename(a, b)
    }
    fn stamp(&self, p: &Path) -> std::io::Result<lensbench_core::vfs::Stamp> {
        self.check(p)?;
        self.inner.stamp(p)
    }
    fn canonicalize(&self, p: &Path) -> std::io::Result<PathBuf> {
        self.check(p)?;
        self.inner.canonicalize(p)
    }
}

/// 文書の作業のフォルダを消す（場を捨てるとき・プロセスを終えるとき。無ければ何もしない）
pub(super) fn remove_work_dir(sess: &Session) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let d = work_dir(sess);
        if d.is_dir() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = sess;
}

/// 場の作業のフォルダ（[`doc_spec`] が文書を書くフォルダ）
pub(super) fn work_dir(sess: &Session) -> PathBuf {
    let id = sess.id;
    if cfg!(target_arch = "wasm32") {
        PathBuf::from(format!("/lensbench-serve-{id}"))
    } else {
        std::env::temp_dir().join(format!("lensbench-serve-{}-{id}", std::process::id()))
    }
}

/// 作業のフォルダの名前の頭（`lensbench-serve-<PID>-<場の番号>`。0.17 までは場の番号の代わりに場のアドレスの 16 進）
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub const WORK_PREFIX: &str = "lensbench-serve-";

/// 落ちた・止められた serve が残した作業のフォルダ（そのプロセスがもう居ないもの）を一時フォルダから消す。
/// serve を始めるときに呼ぶ（窓を閉じる・`shutdown` では自分で消すが、kill されると残る）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sweep_work_dirs() {
    sweep_in(&std::env::temp_dir());
}

#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub fn sweep_in(root: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let own = std::process::id();
    for e in entries.flatten() {
        let Some(pid) = e
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix(WORK_PREFIX))
            .and_then(|n| n.split_once('-'))
            // 場の番号（10 進）か、前の版の場のアドレス（16 進）
            .filter(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|(p, _)| p.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != own && gone(pid) && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// プロセス pid がもう居ないか（分からなければ false: 消さない）
#[cfg(not(target_arch = "wasm32"))]
fn gone(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        !std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, STILL_ACTIVE,
        };
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: 開いた handle は確かめて閉じる。exit code は u32 を 1 つ書くだけ
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                // 居ない PID は ERROR_INVALID_PARAMETER。権限が無いなどは居るとみなす
                return GetLastError() == ERROR_INVALID_PARAMETER;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            ok && code != STILL_ACTIVE as u32
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        false
    }
}
