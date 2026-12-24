//! `--root` の場のファイルの口と、起動した人が与えた場所。
//!
//! 要求が与えたパスは [`super::Files::check_path`] が確かめるが、読んだファイル（プロジェクト・.zmx）の中にもパスが
//! ある。どの道から読んでも root の外へ出ないよう、場の計算（[`super::Session::enter`]）は全部 [`RootFs`] の下で回す。

use super::*;
use lensbench_core::vfs::{self, Fs};
use std::collections::HashSet;
use std::io;

/// 起動の引数で与えた系（[`Session::open`]）から決まる、root の外でも読んでよい物
#[derive(Default)]
pub(super) struct Given {
    /// 与えたファイル（root の外のもの）。要求からは書き換えられないので、中のパスも確かめずに読む
    file: Option<PathBuf>,
    /// 与えたガラス・レンズのカタログ（フォルダかファイル、実体のパス）
    places: Vec<PathBuf>,
    /// 与えた系を読んだときに読んだファイル（実体のパス）
    read: Arc<HashSet<PathBuf>>,
}

/// 許した場所の下だけを読み書きするファイルの口
struct RootFs {
    inner: Arc<dyn Fs>,
    /// 書いてよいフォルダ（root と、場の作業のフォルダ）。読んでもよい
    write: Vec<PathBuf>,
    /// 読むだけの場所
    read: Vec<PathBuf>,
    files: Arc<HashSet<PathBuf>>,
}

/// p の実体（無いファイルは、在る所までの実体に残りの名前を足したもの）。決められなければ None
fn real(fs: &dyn Fs, p: &Path) -> Option<PathBuf> {
    if let Ok(r) = fs.canonicalize(p) {
        return Some(r);
    }
    let p = std::path::absolute(p).ok()?;
    let mut at = p.as_path();
    let mut rest = Vec::new();
    loop {
        // `..` で終わるパスは名前が無い（無いフォルダを通る `..` は決められない）
        rest.push(at.file_name()?);
        at = at.parent()?;
        if let Ok(mut r) = fs.canonicalize(at) {
            r.extend(rest.iter().rev());
            return Some(r);
        }
    }
}

impl RootFs {
    /// p が許した場所の下か
    fn check(&self, p: &Path, write: bool) -> io::Result<()> {
        let under = |v: &[PathBuf], r: &Path| v.iter().any(|a| r.starts_with(a));
        let ok = real(&*self.inner, p).is_some_and(|r| {
            under(&self.write, &r) || !write && (under(&self.read, &r) || self.files.contains(&r))
        });
        if ok {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} is outside --root", p.display()),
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
    /// f を、--root の場なら root の下だけを読み書きするファイルの口の下で回す。読むだけなら、起動した人が決めた場所
    /// （起動の引数のカタログ・環境変数のガラスとマクロのフォルダ・STEP のキャッシュ）も
    pub(super) fn under_root<R>(&self, f: impl FnOnce() -> R) -> R {
        let Files::Root { dir: root, .. } = &self.files else {
            return f();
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
        let mut write = vec![root.clone()];
        write.extend(real(&*inner, &doc::work_dir(self)));
        let fs = Arc::new(RootFs {
            inner,
            write,
            read,
            files,
        });
        vfs::with(fs, f)
    }

    /// 起動の引数で与えた系を読む（中のパスも確かめない）。読んだ物を [`Given`] に覚える
    pub(super) fn read_given(
        &self,
        spec: &LoadSpec,
        fresh: bool,
    ) -> lensbench_core::Result<ReadFile> {
        let Files::Root { dir: root, .. } = &self.files else {
            return self.read_cached(spec, fresh);
        };
        let fs = vfs::default_fs();
        let (r, seen) = vfs::with(fs.clone(), || {
            vfs::recording(|| self.read_cached(spec, fresh))
        });
        let r = r?;
        let real_of = |p: &PathBuf| fs.canonicalize(p).ok();
        *self.given.lock_ok() = Given {
            file: Some(spec.file.clone())
                .filter(|f| !fs.canonicalize(f).is_ok_and(|r| r.starts_with(root))),
            places: (spec.glass_dir.iter().chain(&spec.lens_catalog))
                .filter_map(real_of)
                .collect(),
            read: Arc::new(seen.iter().filter_map(real_of).collect()),
        };
        Ok(r)
    }

    /// 読み方 spec のファイルが、起動の引数で与えた root の外のファイルか
    pub(super) fn is_given(&self, spec: &LoadSpec) -> bool {
        self.given.lock_ok().file.as_ref() == Some(&spec.file)
    }
}
