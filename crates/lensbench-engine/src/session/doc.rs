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
    let next = apply_ops(&cur, &spec, ops.clone())?;
    if serde_json::to_value(&next).ok() == serde_json::to_value(&cur).ok() {
        return Ok(json!({ "changed": false, "rev": sess.rev() }));
    }
    // 読み込んだファイルの相対パスは、そのフォルダから
    let mut v = serde_json::to_value(&next).map_err(|e| RpcErr::app(e.to_string()))?;
    if let Some(d) = spec.file.parent() {
        lensbench_project::doc_ops::absolutize(&mut v, d);
    }
    let gone = lensbench_project::doc_ops::dropped_mechs(&ops, &cur, &next);
    let moves = lensbench_project::doc_ops::dropped_motions(&ops, &cur);
    let next = Project::from_json(&v.to_string()).map_err(RpcErr::app)?;
    let mut out = build(sess, &next, &json!({}), json!({ "doc": "edit" }))?;
    if let Some(notes) = out["notes"].as_array_mut() {
        if !gone.is_empty() {
            notes.push(json!(format!(
                "mechanical parts placed on what was removed are gone too: {}",
                gone.join(", ")
            )));
        }
        if !moves.values.is_empty() {
            notes.push(json!(format!(
                "motions no longer move what was removed: {}",
                moves.values_text()
            )));
        }
        if !moves.tables.is_empty() {
            notes.push(json!(format!(
                "motions are gone with their tables, as what they move was removed: {}",
                moves.tables.join(", ")
            )));
        }
    }
    Ok(out)
}

/// 文書 cur に操作を順に当てる。群の反転は、面の数・長さ（`sizes`）が無ければ系を組んで測る
fn apply_ops(cur: &Project, spec: &LoadSpec, ops: Vec<DocOp>) -> Result<Project, RpcErr> {
    let bare = |o: &DocOp| matches!(o, DocOp::ReverseGroup { sizes, .. } if sizes.is_empty());
    let apply =
        |p: &Project, ops: &[DocOp]| lensbench_project::doc_ops::apply(p, ops).map_err(RpcErr::app);
    if !ops.iter().any(bare) {
        return apply(cur, &ops);
    }
    let look = lensbench_project::Registered::load(&spec.lens_catalog)?;
    let env = lensbench_project::Env {
        step_files: None,
        base: (spec.file.parent().map(|x| x.to_path_buf())).unwrap_or_default(),
        glass_dirs: spec.glass_dir.clone(),
        catalog: Some(&look),
    };
    let mut p = cur.clone();
    for o in ops {
        let o = match o {
            DocOp::ReverseGroup { group, sizes } if sizes.is_empty() => {
                lensbench_project::reverse_group_op(&p, &env, &group)
                    .map_err(|e| RpcErr::app(e.to_string()))?
            }
            o => o,
        };
        p = apply(&p, &[o])?;
    }
    Ok(p)
}

/// 文書を作業のファイルに書いて読み、場に置く。前の系は what の名前で元に戻す段に積む
fn build(sess: &Session, proj: &Project, p: &Value, what: Value) -> Result<Value, RpcErr> {
    let prev = sess.current().ok().map(|(_, s)| s);
    let spec = doc_spec(sess, proj, prev.as_ref(), p)?;
    let l = sess.read_cached(&spec, false)?;
    let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
    let h = if prev.is_some() {
        LoadHistory::Push
    } else {
        LoadHistory::Clear
    };
    store_loaded(sess, l, spec, h, false, Some(what), Vec::new(), None);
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
    let file = make_work_dir(sess)
        .map_err(|e| {
            RpcErr::app(format!(
                "{}: {e}",
                lensbench_core::vfs::temp_dir().display()
            ))
        })?
        .join(format!("doc-{n}.json"));
    lensbench_core::vfs::write(&file, proj.to_json())
        .map_err(|e| RpcErr::app(format!("{}: {e}", file.display())))?;
    Ok(LoadSpec {
        file,
        glass_dir,
        lens_catalog,
        cfg: 1,
        // 状態: p の state（null は基本のシステム）、無ければ前の状態（文書にその状態があれば）
        state: match p.get("state") {
            Some(Value::Null) => None,
            Some(s) => Some(
                s.as_str()
                    .ok_or_else(|| RpcErr::params("state must be a string or null"))?
                    .to_string(),
            ),
            None => prev
                .and_then(|s| s.state.clone())
                .filter(|s| proj.states.iter().any(|x| &x.name == s)),
        },
        path: None,
        at: Vec::new(),
        names: lensbench_project::open::ArgNames::SERVE,
        strict_macros: false,
    })
}

/// 誤りの文から、文書の作業のファイル（一時フォルダの `doc-<番号>.json`）の場所を外す。画面で開いた文書の誤りに、利用者の
/// 知らないファイルを出さないため。文書の隣として探したファイルは名前だけにする
pub(super) fn hide_work_file(sess: &Session, mut e: RpcErr) -> RpcErr {
    if let Some(d) = sess.work_dir() {
        e.msg = without_work_dir(e.msg, &d.display().to_string());
    }
    e
}

/// [`hide_work_file`] の文の側（`dir` は作業のフォルダ）
#[doc(hidden)]
pub fn without_work_dir(mut msg: String, dir: &str) -> String {
    let mut from = 0;
    while let Some(i) = msg[from..].find(dir).map(|i| i + from) {
        let rest = &msg[i + dir.len()..];
        let Some(name) = rest.strip_prefix(['/', '\\']) else {
            from = i + dir.len();
            continue;
        };
        let own = name.strip_prefix("doc-").and_then(|n| {
            let n = n.trim_start_matches(|c: char| c.is_ascii_digit());
            n.strip_prefix(".json")
        });
        let (left, put) = match own {
            Some(t) => match t.strip_prefix(": ") {
                Some(t) => (t.len(), ""),
                None => (t.len(), "(document)"),
            },
            None => (name.len(), ""),
        };
        msg.replace_range(i..msg.len() - left, put);
        from = i + put.len();
    }
    msg
}

/// 場の作業のフォルダ（[`doc_spec`] が文書を書くフォルダ）。作るまで None
pub(super) type WorkDir = Arc<Mutex<Option<PathBuf>>>;

/// 文書の作業のフォルダを消す（場を捨てるとき・プロセスを終えるとき。無ければ何もしない）
pub(super) fn remove_work_dir(sess: &Session) {
    let d = sess.work.lock_ok().take();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(d) = d {
        let _ = std::fs::remove_dir_all(d);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = d;
}

/// 場の作業のフォルダ（無ければ作る）
fn make_work_dir(sess: &Session) -> std::io::Result<PathBuf> {
    let mut at = sess.work.lock_ok();
    // 一時フォルダの掃除で消えていれば作り直す（wasm の置き場のフォルダは消えない）
    if let Some(d) = at
        .as_ref()
        .filter(|d| cfg!(target_arch = "wasm32") || d.is_dir())
    {
        return Ok(d.clone());
    }
    #[cfg(target_arch = "wasm32")]
    let d = {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        PathBuf::from(format!("/lensbench-serve-{n}"))
    };
    #[cfg(not(target_arch = "wasm32"))]
    let d = {
        let pid = std::process::id();
        lensbench_core::vfs::new_private_dir(&format!("{WORK_PREFIX}{pid}"))?
    };
    Ok(at.insert(d).clone())
}

/// 作業のフォルダの名前の頭（`lensbench-serve-<PID>-<乱数の 16 進>`）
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
