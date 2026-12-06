//! 場の組合せ（`combo_set`・`combo_get`・`combo_edit`）: カタログの玉などの要素の並びと系の条件（lensbench-combo の
//! [`Combo`]）を場の文書として持ち、変えるたびに組合せのプロジェクトを書いて読み直す（GUI の組合せと同じ）。
//! 元に戻す段にも組合せを持つので、`undo` で系と組合せが一緒に戻る。組合せを置いている間の `set`・`edit` は、
//! 面の値を GUI の面の表の編集と同じく組合せの要素に当てて組み直す（当てられない変更は理由の誤り）

use super::*;
use lensbench_combo::edit::Edit;

/// 場の組合せ
pub(super) fn current_combo(sess: &Session) -> Option<Arc<Combo>> {
    sess.served().as_ref().and_then(|x| x.combo.clone())
}

/// 組合せを置いているときの `set` {values}: 面の値を組合せの要素に当てて組み直す（GUI の面の表の編集と同じ当て方）。
/// 当てられない値（面の値の曲率・曲率半径・円錐係数・厚さでないもの）は理由の誤りで、そのときは何も変えない
pub(super) fn combo_set_values(
    sess: &Session,
    combo: &Combo,
    values: &[(String, f64)],
) -> Result<Value, RpcErr> {
    let (s, _) = sess.current()?;
    let changes = parse_changes(&s, values)?;
    // ソルブ・ピックアップで決まる値などは、系に当てたときと同じ誤りに
    s.with_params(&changes)?;
    let mut edits: Vec<(usize, Map<String, Value>)> = Vec::new();
    let mut names = Vec::new();
    for (q, v) in &changes {
        edits.push(param_face(&s, *q, *v)?);
        names.push(s.param_name(*q));
    }
    apply_faces(sess, combo, &s, edits, json!({ "set": names }))
}

/// パラメータ q を値 v にする変更を、面の番号と面の値に（面の曲率・曲率半径・円錐係数・厚さだけ）
fn param_face(
    s: &System,
    q: lensbench_core::param::Param,
    v: f64,
) -> Result<(usize, Map<String, Value>), RpcErr> {
    use lensbench_core::param::{Kind, Target};
    let face = match (q.target, q.kind) {
        (Target::Surf(j), Kind::Radius) => Some((j, "r", v)),
        (Target::Surf(j), Kind::Curv) => Some((j, "r", if v == 0.0 { 0.0 } else { 1.0 / v })),
        (Target::Surf(j), Kind::Conic) => Some((j, "k", v)),
        (Target::Surf(j), Kind::Thick) => Some((j, "t", v)),
        _ => None,
    };
    let Some((j, key, x)) = face else {
        return Err(RpcErr::app(format!(
            "{}: this value of a combination can't be changed with set (change the combination with combo_edit)",
            s.param_name(q)
        )));
    };
    let mut m = Map::new();
    m.insert(key.into(), json!(x));
    Ok((j, m))
}

/// 組合せを置いているときの `edit` {ops}: 面の値の操作（`set_surface`・`set_material`・`set_param` の面の曲率・円錐係数・厚さ）だけを
/// 組合せの要素に当てる。ほかの操作（面を足す・消すなど）は組合せの形を変えるので誤り（`combo_edit` で）
pub(super) fn combo_edit_ops(
    sess: &Session,
    combo: &Combo,
    ops: &[lensbench_project::edit_ops::EditOp],
) -> Result<Value, RpcErr> {
    use lensbench_project::edit_ops::{EditOp as O, Ref};
    let (s, _) = sess.current()?;
    // 系に当てたときと同じ誤り（面の名前・値の形・ソルブ）
    let mut t = (*s).clone();
    lensbench_project::edit_ops::apply(&mut t, ops).map_err(RpcErr::app)?;
    let at = |r: &Ref| -> Result<usize, RpcErr> {
        match r {
            Ref::Index(j) => Ok(*j),
            Ref::Name(n) => Ok(s.find_surface(n)?),
        }
    };
    let mut edits: Vec<(usize, Map<String, Value>)> = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        match op {
            O::SetSurface { surface, fields } => edits.push((at(surface)?, fields.clone())),
            O::SetMaterial { surface, material } => {
                let mut m = Map::new();
                m.insert("material".into(), json!(material));
                edits.push((at(surface)?, m));
            }
            O::SetParam { param, value } => edits.push(param_face(&s, s.param(param)?, value.0)?),
            _ => {
                return Err(RpcErr::app(format!(
                    "edit: operation {} can't be applied to a combination (change the combination with combo_edit)",
                    i + 1
                )))
            }
        }
    }
    apply_faces(sess, combo, &s, edits, json!({ "edit": ops.len() }))
}

/// 系 s の面の値 edits（面の番号と値）を組合せの要素に当てて組み直す。what は元に戻す段の名前
fn apply_faces(
    sess: &Session,
    combo: &Combo,
    s: &System,
    edits: Vec<(usize, Map<String, Value>)>,
    what: Value,
) -> Result<Value, RpcErr> {
    use lensbench_combo::face_edit::{FaceMap, FaceRow};
    use lensbench_core::surface::SurfType;
    let rows = s
        .surfaces
        .iter()
        .enumerate()
        .map(|(j, d)| FaceRow {
            cb: d.typ() == SurfType::CoordBrk,
            stop: j == s.stop(),
            t: d.t,
        })
        .collect();
    let blocks = sess
        .served()
        .as_ref()
        .map(|x| x.blocks.clone())
        .unwrap_or_default();
    let fwd = blocks
        .iter()
        .map(|b| (b.id.clone(), b.forward.clone()))
        .collect();
    let back = blocks
        .iter()
        .map(|b| (b.id.clone(), b.back.clone()))
        .collect();
    let m = FaceMap::new(combo, rows, fwd, back);
    // 要素を分け直す硝材の変更は 1 つの値だけで（分け直すと対応が変わる）
    let all: Vec<(usize, &str, &Value)> = edits
        .iter()
        .flat_map(|(j, f)| {
            let m = &m;
            // 往路の 2 回目・復路の行は、当てる往路の行で見る
            f.iter().map(move |(k, v)| {
                let row = m.pass_row(*j).and_then(|p| p.row_for(k)).unwrap_or(*j);
                (row, k.as_str(), v)
            })
        })
        .collect();
    combo.reshape_alone(&m, &all).map_err(RpcErr::app)?;
    let mut c = combo.clone();
    let mut notes: Vec<String> = Vec::new();
    // ソルブ・ピックアップは系に当てて確かめた
    let solved = |_: usize, _: &str| None;
    for (j, f) in edits {
        let r = c.surface_fields(&m, j, f, &solved).map_err(RpcErr::app)?;
        notes.extend(r.notes);
    }
    let mut v = build(sess, c, &json!({}), what)?;
    if !notes.is_empty() {
        notes.dedup();
        v["notes"] = json!(notes);
    }
    Ok(v)
}

/// `combo_get`: 場の組合せ（無ければ null）と場の版
pub(super) fn combo_get(sess: &Session) -> Result<Value, RpcErr> {
    let c = current_combo(sess);
    let combo = match c {
        Some(c) => serde_json::to_value(&*c).map_err(|e| RpcErr::app(e.to_string()))?,
        None => Value::Null,
    };
    let mut v = json!({ "combo": combo, "rev": sess.rev() });
    add_history(sess, &mut v);
    Ok(v)
}

/// `combo_set` {combo, glass_dirs, lens_catalogs}: 組合せを置いて読む（前の系は元に戻す段に）
pub(super) fn combo_set(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let c = p
        .get("combo")
        .ok_or_else(|| RpcErr::params("combo_set needs combo"))?;
    let combo: Combo =
        serde_json::from_value(c.clone()).map_err(|e| RpcErr::params(format!("combo: {e}")))?;
    build(sess, combo, p, json!({ "combo": "set" }))
}

/// `combo_edit` {ops}: 場の組合せを書き換えて読み直す（ops は GUI の組合せの書き換えと同じ形）
pub(super) fn combo_edit(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let cur = current_combo(sess).ok_or_else(|| RpcErr::app("no combination (combo_set first)"))?;
    let e: Edit =
        serde_json::from_value(json!({ "ops": p.get("ops").cloned().unwrap_or(Value::Null) }))
            .map_err(|e| RpcErr::params(format!("combo_edit ops: {e}")))?;
    let mut c = (*cur).clone();
    e.apply(&mut c).map_err(RpcErr::params)?;
    if c == *cur {
        return Ok(json!({ "changed": false, "rev": sess.rev() }));
    }
    build(sess, c, p, json!({ "combo": "edit" }))
}

/// 場の組合せを組み直して読む（`reload` のとき。段は h のとおり）
pub(super) fn rebuild(sess: &Session, combo: Arc<Combo>, h: LoadHistory) -> Result<Value, RpcErr> {
    let (_, spec) = sess.current()?;
    let spec = combo_spec(sess, &combo, Some(&spec), &json!({}))?;
    let l = read_combo(sess, &spec)?;
    let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
    store_loaded(sess, l, spec, h, true, Some(combo), None);
    add_history(sess, &mut v);
    Ok(v)
}

/// 組合せのプロジェクトを書いて読み、場に置く。前の系は what の名前で元に戻す段に積む
fn build(sess: &Session, combo: Combo, p: &Value, what: Value) -> Result<Value, RpcErr> {
    let prev = sess.current().ok().map(|(_, s)| s);
    let spec = combo_spec(sess, &combo, prev.as_ref(), p)?;
    let l = read_combo(sess, &spec)?;
    let mut v = summary(&l.sys, &spec, &l.notes, &l.blocks);
    let combo = Some(Arc::new(combo));
    let mut g = sess.served();
    match g.as_mut() {
        Some(x) => {
            push_undo(x, what);
            x.sys = Arc::new(l.sys);
            x.spec = spec;
            x.src = Arc::new(l.src);
            x.blocks = Arc::new(l.blocks);
            x.faces = Arc::new(l.faces);
            x.notes = l.notes;
            x.log = Vec::new();
            x.last_set = None;
            x.combo = combo;
            drop(g);
            sess.bump();
        }
        None => {
            drop(g);
            store(sess, l, spec, combo);
        }
    }
    add_history(sess, &mut v);
    v["rev"] = json!(sess.rev());
    Ok(v)
}

/// 組合せのプロジェクトを作業のファイルに書き、その読み方を返す。ガラス・レンズのフォルダは p にあればそれ
/// （要求で与えたパスの扱いで確かめる）、無ければ前の読み方のもの
fn combo_spec(
    sess: &Session,
    combo: &Combo,
    prev: Option<&LoadSpec>,
    p: &Value,
) -> Result<LoadSpec, RpcErr> {
    // 組合せのプロジェクトは中で別のファイル（.zmx の玉など）を読むので、ファイルを読み書きしない場では断る
    if matches!(sess.files, Files::Deny) {
        return Err(RpcErr::app(
            "with --allow-remote, combinations can't be used (limit the place with --root to allow it)",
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
    let file = work_file(sess);
    // project() も .zmx を読む（ZmxRange の絞りの有無）ので、読むのと同じ口で
    let text = under_root(sess, None, || {
        serde_json::to_string_pretty(&combo.project())
    })
    .map_err(|e| RpcErr::app(e.to_string()))?;
    if let Some(d) = file.parent() {
        lensbench_core::vfs::create_dir_all(d)
            .map_err(|e| RpcErr::app(format!("{}: {e}", d.display())))?;
    }
    lensbench_core::vfs::write(&file, text)
        .map_err(|e| RpcErr::app(format!("{}: {e}", file.display())))?;
    Ok(LoadSpec {
        file,
        glass_dir,
        lens_catalog,
        cfg: 1,
        state: combo.active_state().map(str::to_string),
        path: None,
        names: lensbench_project::open::ArgNames::SERVE,
        strict_macros: false,
    })
}

/// 組合せのプロジェクトを読む。--root の場では、組合せの中のパス（.zmx の玉・カタログ・膜・機構部品など）が root の外を
/// 指していれば読まずに誤り（組合せはクライアントが送るので、中のパスも要求で与えたパスと同じく root の下だけ）。
/// 誤りの文の作業のファイルのパスは伏せる
fn read_combo(sess: &Session, spec: &LoadSpec) -> Result<crate::load::ReadFile, RpcErr> {
    let r = under_root(sess, spec.file.parent(), || read_file_notes(spec));
    r.map_err(RpcErr::from).map_err(|mut e| {
        e.msg = e
            .msg
            .replace(&spec.file.display().to_string(), "(combination)");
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

/// 許したフォルダ（--root と作業のフォルダ）の下だけを読めるファイルの口（組合せを読む間）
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

/// 組合せの作業のフォルダを消す（場を捨てるとき・プロセスを終えるとき。無ければ何もしない）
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

/// 場の組合せのプロジェクトを書くファイル（場ごと・プロセスごと）
fn work_file(sess: &Session) -> PathBuf {
    work_dir(sess).join("combo.json")
}

/// 場の作業のフォルダ（[`work_file`] のフォルダ）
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
const WORK_PREFIX: &str = "lensbench-serve-";

/// 落ちた・止められた serve が残した作業のフォルダ（そのプロセスがもう居ないもの）を一時フォルダから消す。
/// serve を始めるときに呼ぶ（窓を閉じる・`shutdown` では自分で消すが、kill されると残る）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sweep_work_dirs() {
    sweep_in(&std::env::temp_dir());
}

#[cfg(not(target_arch = "wasm32"))]
fn sweep_in(root: &std::path::Path) {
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

#[cfg(all(test, target_os = "linux"))]
mod sweep_tests {
    use super::*;

    /// 居ないプロセスの作業のフォルダは消え、居るプロセス・自分・名前の違うフォルダは残る
    #[test]
    fn sweep_removes_work_dirs_of_gone_processes() {
        let root =
            std::env::temp_dir().join(format!("lensbench-sweep-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // PID の上限（4194304）より大きいので居ない
        let gone = root.join(format!("{WORK_PREFIX}4294967295-0"));
        let own = root.join(format!("{WORK_PREFIX}{}-0", std::process::id()));
        let alive = root.join(format!("{WORK_PREFIX}1-3"));
        let other = root.join(format!("{WORK_PREFIX}4294967295-x"));
        // 前の版の名前（場のアドレスの 16 進）
        let old = root.join(format!("{WORK_PREFIX}4294967295-7ff60de5cbe0"));
        let old_alive = root.join(format!("{WORK_PREFIX}1-7ff60de5cbe0"));
        for d in [&gone, &own, &alive, &other, &old, &old_alive] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("combo.json"), "{}").unwrap();
        }
        sweep_in(&root);
        assert!(!gone.exists() && !old.exists());
        assert!(own.exists() && alive.exists() && other.exists() && old_alive.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
