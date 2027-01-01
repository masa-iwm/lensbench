//! 要求のファイルを限る場（`--root`・`--allow-remote`）のファイルの口と、起動した人が与えた場所。
//!
//! 要求が与えたパスは [`super::Files::check_path`] が確かめるが、読んだファイル（プロジェクト・.zmx）の中にもパスが
//! ある。どの道から読んでも許した場所の外へ出ないよう、場の計算（[`super::Session::enter`]）は全部 [`RootFs`] の下で回す。
//! 起動の引数の系が読む物は、起動・読み直しのときに全部の状態・光束・経路を 1 度読んで調べておく（計算の間に
//! 確かめない口へ替えることはしない）。

use super::*;
use lensbench_core::vfs::{self, Fs};
use std::collections::HashSet;
use std::io;

use lensbench_project::edit_ops::EditOp;

/// 起動の引数で与えた系（[`Session::open`]）から決まる、root の外でも読んでよい物
#[derive(Default)]
pub(super) struct Given {
    /// 与えたファイル（要求からは書き換えられないもの: root の外か、root の無い場）。読み直すときに中のパスを確かめない
    file: Option<PathBuf>,
    /// 与えたガラス・レンズのカタログ（フォルダかファイル、実体のパス）
    places: Vec<PathBuf>,
    /// 与えた系が読むファイル（実体のパス。[`given_files`]）
    read: Arc<HashSet<PathBuf>>,
}

/// 許した場所の下だけを読み書きするファイルの口
struct RootFs {
    inner: Arc<dyn Fs>,
    /// 書いてよいフォルダ（root など）。読んでもよい
    write: Vec<PathBuf>,
    /// 場の作業のフォルダ（要求の途中で作ることがある）。読み書きしてよい
    work: doc::WorkDir,
    /// 読むだけの場所
    read: Vec<PathBuf>,
    files: Arc<HashSet<PathBuf>>,
    /// --root の場か（誤りの文が変わる）
    root: bool,
}

/// p の実体（無いファイルは、在る所までの実体に残りの名前を足したもの）。先の無いシンボリックリンクは、書くと先にファイルが
/// できるので、先のパスで決める。決められなければ None
pub(super) fn real(fs: &dyn Fs, p: &Path) -> Option<PathBuf> {
    real_in(fs, p, 40)
}

/// [`real`]。links はたどってよい先の無いリンクの数
fn real_in(fs: &dyn Fs, p: &Path, links: usize) -> Option<PathBuf> {
    if let Ok(r) = fs.canonicalize(p) {
        return Some(r);
    }
    let p = std::path::absolute(p).ok()?;
    let mut at = p.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(to) = std::fs::read_link(at) {
            let mut to = at.parent()?.join(to);
            to.extend(rest.iter().rev());
            return real_in(fs, &to, links.checked_sub(1)?);
        }
        // `..` で終わるパスは名前が無い（無いフォルダを通る `..` は決められない）
        rest.push(at.file_name()?);
        at = at.parent()?;
        if let Ok(mut r) = fs.canonicalize(at) {
            r.extend(rest.iter().rev());
            return Some(r);
        }
    }
}

/// 許していない場所のパスの誤りの文（root は --root の場か）
pub(super) fn outside(p: &Path, root: bool) -> String {
    if root {
        format!("{} is outside --root", p.display())
    } else {
        format!(
            "{}: with --allow-remote, requests don't read or write files (limit the place with --root to allow it)",
            p.display()
        )
    }
}

impl Files {
    /// edit の操作の中のパス（膜ファイル・機構部品の STEP）を [`Files::check_path`] で確かめて、使うパスに替える。
    /// 系 sys にもうあるパスはそのまま（起動した人が与えた系の物を書き戻せるように）
    pub(super) fn check_op_paths(&self, ops: &mut [EditOp], sys: &System) -> Result<(), RpcErr> {
        if matches!(self, Files::Any) {
            return Ok(());
        }
        let known = |p: &str| {
            (sys.coating_file.iter()).any(|f| f == Path::new(p))
                || sys.mechanics.iter().any(|m| m.step == p)
        };
        let check = |p: &str| -> Result<String, RpcErr> {
            if p.is_empty() || known(p) {
                return Ok(p.to_string());
            }
            let q = self.check_path(Path::new(p), false)?;
            Ok(q.to_string_lossy().into_owned())
        };
        let item = |m: &mut Map<String, Value>, k: &str| -> Result<(), RpcErr> {
            match m.get_mut(k) {
                None | Some(Value::Null) => Ok(()),
                Some(Value::String(p)) => {
                    *p = check(p)?;
                    Ok(())
                }
                Some(_) => Err(RpcErr::params(format!("{k} must be a string"))),
            }
        };
        for op in ops {
            match op {
                EditOp::SetSystemData { data } => item(data, "coating_file")?,
                EditOp::SetMech { part, .. } => item(part, "step")?,
                EditOp::AddMech { part } => part.step = check(&part.step)?,
                _ => {}
            }
        }
        Ok(())
    }
}

/// 読んだ系 src の全部の状態・光束・経路が読むファイルとフォルダ（実体でないパスもそのまま）。膜は計算のときに
/// 読むので、膜ファイルのフォルダの膜（今の系が使わない物も）を足す。組めない状態・経路は飛ばす
fn given_files(src: &Source, spec: &LoadSpec) -> Vec<PathBuf> {
    let at = |state: Option<String>, path: Option<String>| LoadSpec {
        state,
        path,
        ..spec.clone()
    };
    let mut specs = vec![spec.clone(), at(None, spec.path.clone())];
    for n in src.states().into_iter().chain(src.beams()) {
        // 光束は自分の経路を持てる（読み込んだ系の経路は重ねない）
        specs.extend([at(Some(n.clone()), None), at(Some(n), spec.path.clone())]);
    }
    for s in [None, spec.state.clone()] {
        let c = at(s.clone(), None);
        let paths = src.paths(&c.open_spec()).unwrap_or_default();
        specs.extend(paths.into_iter().map(|p| at(s.clone(), Some(p))));
    }
    let (held, seen) = vfs::recording(|| {
        let mut held = Vec::new();
        for c in &specs {
            let Ok(s) = crate::load::load_source(src, c) else {
                continue;
            };
            held.extend(lensbench_core::coating::coating_places(&s));
            held.extend(s.mechanics.iter().map(|m| PathBuf::from(&m.step)));
            if let Some(d) = s.coating_file.as_deref().and_then(Path::parent) {
                held.push(d.join(lensbench_cad::COAT_INDEX));
            }
        }
        held
    });
    held.into_iter().chain(seen).collect()
}

impl RootFs {
    /// 実体 r が場の作業のフォルダの下か
    fn in_work(&self, r: &Path) -> bool {
        let work = self.work.lock_ok().clone();
        work.and_then(|w| real(&*self.inner, &w))
            .is_some_and(|w| r.starts_with(w))
    }

    /// p が許した場所の下か
    fn check(&self, p: &Path, write: bool) -> io::Result<()> {
        let under = |v: &[PathBuf], r: &Path| v.iter().any(|a| r.starts_with(a));
        let ok = real(&*self.inner, p).is_some_and(|r| {
            under(&self.write, &r)
                || self.in_work(&r)
                || !write && (under(&self.read, &r) || self.files.contains(&r))
        });
        if ok {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                outside(p, self.root),
            ))
        }
    }
}

impl Fs for RootFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.check(p, false)?;
        self.inner.read(p)
    }
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.check(p, true)?;
        self.inner.write(p, b)
    }
    fn write_atomic(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.check(p, true)?;
        self.inner.write_atomic(p, b)
    }
    fn append(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        self.check(p, true)?;
        self.inner.append(p, b)
    }
    fn is_file(&self, p: &Path) -> bool {
        self.check(p, false).is_ok() && self.inner.is_file(p)
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.check(p, false).is_ok() && self.inner.is_dir(p)
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<PathBuf>> {
        self.check(p, false)?;
        self.inner.read_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.check(p, true)?;
        self.inner.create_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.check(p, true)?;
        self.inner.remove_file(p)
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        self.check(a, true)?;
        self.check(b, true)?;
        self.inner.rename(a, b)
    }
    fn stamp(&self, p: &Path) -> io::Result<vfs::Stamp> {
        self.check(p, false)?;
        self.inner.stamp(p)
    }
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf> {
        self.check(p, false)?;
        self.inner.canonicalize(p)
    }
}

impl Session {
    /// f を、要求のファイルを限る場なら許した場所だけを読み書きするファイルの口の下で回す。書けるのは root の下
    /// （--root の無い --allow-remote では無し）と、置き場から取った膜のキャッシュ（名前と中身は目録で決まる）。
    /// 読むだけなら、起動した人が決めた場所（起動の引数の系とカタログ・環境変数のガラスとマクロのフォルダ・STEP の
    /// キャッシュ）も
    pub(super) fn under_root<R>(&self, f: impl FnOnce() -> R) -> R {
        let root = match &self.files {
            Files::Any => return f(),
            Files::Root { dir, .. } => Some(dir),
            Files::Deny => None,
        };
        let inner = vfs::current();
        let (mut read, files) = {
            let g = self.given.lock_ok();
            (g.places.clone(), g.read.clone())
        };
        let known = lensbench_core::glass::default_dirs()
            .into_iter()
            .chain(lensbench_core::zpl_solve::macro_dirs(&[], None))
            .chain([lensbench_cad::cad_cache_dir()]);
        read.extend(known.filter_map(|d| real(&*inner, &d)));
        let mut write: Vec<PathBuf> = root.cloned().into_iter().collect();
        write.extend(real(&*inner, &lensbench_cad::coat_cache_dir()));
        let fs = Arc::new(RootFs {
            inner,
            write,
            work: self.work.clone(),
            read,
            files,
            root: root.is_some(),
        });
        vfs::with(fs, f)
    }

    /// 起動の引数で与えた系を読む（中のパスも確かめない）。読んだ物を [`Given`] に覚える
    pub(super) fn read_given(
        &self,
        spec: &LoadSpec,
        fresh: bool,
    ) -> lensbench_core::Result<ReadFile> {
        let root = match &self.files {
            Files::Any => return self.read_cached(spec, fresh),
            Files::Root { dir, .. } => Some(dir),
            Files::Deny => None,
        };
        let fs = vfs::default_fs();
        let (r, seen) = vfs::with(fs.clone(), || {
            vfs::recording(|| {
                let r = self.read_cached(spec, fresh)?;
                let held = given_files(&r.src, spec);
                Ok::<_, lensbench_core::Error>((r, held))
            })
        });
        let (r, held) = r?;
        let real_of = |p: &PathBuf| fs.canonicalize(p).ok();
        *self.given.lock_ok() = Given {
            file: Some(spec.file.clone()).filter(|f| {
                !root.is_some_and(|root| fs.canonicalize(f).is_ok_and(|r| r.starts_with(root)))
            }),
            places: (spec.glass_dir.iter().chain(&spec.lens_catalog))
                .filter_map(real_of)
                .collect(),
            read: Arc::new(seen.iter().chain(&held).filter_map(real_of).collect()),
        };
        Ok(r)
    }

    /// 読み方 spec のファイルが、起動の引数で与えた、要求からは書き換えられないファイルか
    pub(super) fn is_given(&self, spec: &LoadSpec) -> bool {
        self.given.lock_ok().file.as_ref() == Some(&spec.file)
    }
}
