//! 系のファイル（.zmx・プロジェクトファイル・系ファイル）を拡張子で見分けて読む。CLI・serve・Python
//! の共通の入口。誤りは core の [`Error`] で、種類（読込・不正・未対応）が付く

use std::path::{Path, PathBuf};

use lensbench_core::error::code;
use lensbench_core::{Error, System};
use lensbench_formats::zmx;

/// 読み方の引数の組み合わせ・値の誤り（符号 [`code::BAD_ARGUMENT`]）
fn bad_arg(m: String) -> Error {
    Error::Invalid(m).with_code(code::BAD_ARGUMENT)
}

/// 系のファイルの種類（拡張子と中身で決める）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// OpticStudio の .zmx（.json 以外はすべてこれとして読む）
    Zmx,
    /// プロジェクトファイル（ブロックで組む .json）
    Project,
    /// 系ファイル（lensbench 独自の .json、`"format": "lensbench-system"`）
    SystemFile,
}

impl FileKind {
    /// パスの種類。.json は中身を読んで系ファイルかを見る（読めなければプロジェクトとする）
    pub fn of(path: &Path) -> FileKind {
        if !is_json(path) {
            FileKind::Zmx
        } else if crate::sysfile::is_system_file(path) {
            FileKind::SystemFile
        } else {
            FileKind::Project
        }
    }
}

/// 同じファイルか（書き方の違うパス・リンクも）
pub fn same_file(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| {
        let own = || std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        lensbench_core::vfs::canonicalize(p).unwrap_or_else(|_| own())
    };
    a == b || full(a) == full(b)
}

/// 読んでいるファイル `input` がプロジェクトなら、展開したシステムをその上に書くのを断る（ブロック・状態・光束が
/// 失われる）。.zmx とシステムファイルは同じ形のまま書き直せる
pub fn keep_project(input: &Path, out: &Path) -> Result<(), Error> {
    if same_file(input, out) && FileKind::of(input) == FileKind::Project {
        return Err(bad_arg(format!(
            "{} is the project being read, and writing the system over it would lose its blocks, states and beams; write to another file",
            out.display()
        )));
    }
    Ok(())
}

/// 拡張子が .json か（大文字小文字を区別しない）
pub fn is_json(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
}

/// 読み方
#[derive(Clone, Default)]
pub struct OpenSpec<'a> {
    /// ガラスカタログを探すフォルダ
    pub glass_dirs: &'a [PathBuf],
    /// プロジェクトファイルのカタログレンズを探すレンズカタログ
    pub lens_catalogs: &'a [PathBuf],
    /// .zmx のマルチコンフィグの番号（1 始まり。0 は誤り）
    pub cfg: usize,
    /// プロジェクトファイルの状態の名前
    pub state: Option<&'a str>,
    /// プロジェクトファイルのビームスプリッターの経路
    pub split_path: Option<&'a str>,
    /// 動きと絞りの位置（[`crate::motions`]）
    pub at: &'a [crate::motions::MotionPos],
    /// システムの波長を置き換える [µm]
    pub wavelengths: Option<Vec<f64>>,
    /// 波長を置き換えたときの主波長の番号（1 始まり。None は元の番号のまま）
    pub primary: Option<usize>,
    /// 誤りの文に書く引数の名前
    pub names: ArgNames,
    /// プロジェクトの機構部品の詳しい形の STEP を引く口（[`crate::Env::step_files`]。None は簡易外形）
    pub step_files: Option<crate::StepLookup<'a>>,
}

impl OpenSpec<'_> {
    /// 展開で読んだものを使い回してよい範囲（[`crate::SourceCache::scope`]）
    fn cache_scope(&self) -> String {
        format!("{:?}|{:?}", self.glass_dirs, self.lens_catalogs)
    }
}

impl std::fmt::Debug for OpenSpec<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenSpec")
            .field("glass_dirs", &self.glass_dirs)
            .field("lens_catalogs", &self.lens_catalogs)
            .field("cfg", &self.cfg)
            .field("state", &self.state)
            .field("split_path", &self.split_path)
            .field("at", &self.at)
            .field("wavelengths", &self.wavelengths)
            .field("primary", &self.primary)
            .field("names", &self.names)
            .field("step_files", &self.step_files.is_some())
            .finish()
    }
}

/// 誤りの文に書く引数（構成・状態・経路）の名前。呼ぶ側の書き方に合わせる
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgNames {
    pub cfg: &'static str,
    pub state: &'static str,
    pub split_path: &'static str,
}

impl ArgNames {
    /// CLI の旗
    pub const CLI: ArgNames = ArgNames {
        cfg: "--cfg",
        state: "--state",
        split_path: "--beam-path",
    };
    /// serve の load の引数
    pub const SERVE: ArgNames = ArgNames {
        cfg: "cfg",
        state: "state",
        split_path: "beam_path",
    };
    /// Python の System.load の引数
    pub const PYTHON: ArgNames = ArgNames {
        cfg: "cfg",
        state: "state",
        split_path: "beam_path",
    };
}

/// 既定は CLI の旗
impl Default for ArgNames {
    fn default() -> Self {
        ArgNames::CLI
    }
}

/// 読んだ系
#[derive(Clone, Debug)]
pub struct Opened {
    pub system: System,
    /// 注意（呼ぶ側が表示する）
    pub warnings: Vec<String>,
    /// プロジェクトの id のあるブロック・群ごとの系の面の範囲（[`crate::block_spans`]。プロジェクトでなければ空）
    pub blocks: Vec<crate::BlockSpans>,
    /// プロジェクトの展開した系の面ごとの名前（[`crate::SurfOrigin::face`]。別の状態・経路へ編集を当て直す
    /// [`crate::retarget::Retarget`]）。プロジェクトでなければ空
    pub faces: Vec<Option<crate::FaceId>>,
    /// 面ごとの、光束の `turn` で指せる玉の面（[`crate::turn_points`]）。プロジェクトでなければ空
    pub turns: Vec<Option<crate::beams::TurnFace>>,
    /// 面ごとの、面を足したいちばん内の id のあるブロックと、鏡の `back` で復路にたどった面か（光量の通し計算の
    /// 行）。物体面・像面・id の無いブロックの面は None。プロジェクトでなければ空
    pub owners: Vec<Option<(String, bool)>>,
    /// 像面に置いた検出器のブロック（[`crate::Expansion::detector`]）。プロジェクトでなければ None
    pub detector: Option<crate::DetectorBlock>,
}

/// 系ファイル（lensbench 独自の JSON）・プロジェクトファイル（.json）・.zmx を読む（[`Source::read`] と [`Source::open`]）。
/// ファイルが無い・読めないときは [`Error::Io`]、引数の組み合わせや中身の誤りは [`Error::Invalid`]
pub fn open(path: &Path, o: &OpenSpec) -> Result<Opened, Error> {
    if o.cfg == 0 {
        return Err(bad_arg(format!("{} must be 1 or more", o.names.cfg)));
    }
    Source::read(path)?.open(o)
}

/// [`open`] に、プロジェクトの機構部品の詳しい形の STEP を引く口（[`crate::Env::step_files`]）を足したもの
pub fn open_with(
    path: &Path,
    o: &OpenSpec,
    step_files: Option<crate::StepLookup>,
) -> Result<Opened, Error> {
    open(
        path,
        &OpenSpec {
            step_files,
            ..o.clone()
        },
    )
}

/// 1 回だけ読んだ系のファイル。プロジェクトは JSON を 1 回読んで解釈し、状態の名前・ビームスプリッターの経路・
/// 状態ごとの系をそこから引く（CLI・serve・Python の共通の入口）。系ファイル・.zmx は種類とパスだけ持ち、[`Source::open`] で読む
#[derive(Clone, Debug)]
pub enum Source {
    /// .zmx（中身は読んだときのもの。別の構成もここから作り、ファイルは読み直さない）
    Zmx { path: PathBuf, text: String },
    /// 系ファイル（中身は読んだときのもの）
    SystemFile { path: PathBuf, text: String },
    Project {
        path: PathBuf,
        /// ファイルの中身（状態は当てない）
        text: String,
        project: Box<crate::Project>,
        /// 状態・経路ごとの展開で、ブロックが読むファイル・カタログの玉を使い回す
        cache: std::sync::Arc<crate::SourceCache>,
    },
}

impl Source {
    /// パスの種類を決め、プロジェクトなら読んで解釈する。無い・フォルダ・読めないは [`Error::Io`]、
    /// プロジェクトの中身の誤りは [`Error::Invalid`]
    pub fn read(path: &Path) -> Result<Source, Error> {
        if lensbench_core::vfs::is_dir(path) {
            return Err(
                Error::Io(format!("{}: a folder (give a system file)", path.display()))
                    .with_code(code::IS_FOLDER),
            );
        }
        if !lensbench_core::vfs::is_file(path) {
            return Err(Error::Io(format!("{}: no such file", path.display()))
                .with_code(code::FILE_NOT_FOUND));
        }
        let path_buf = path.to_path_buf();
        if !is_json(path) {
            let text = lensbench_core::glass::read_text(path)
                .map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
            return Ok(Source::Zmx {
                path: path_buf,
                text,
            });
        }
        let txt = lensbench_core::vfs::read_to_string(path)
            .map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
        if crate::sysfile::is_system_json(&txt) {
            return Ok(Source::SystemFile {
                path: path_buf,
                text: txt,
            });
        }
        let project = crate::Project::from_json(&txt).map_err(|e| e.at(path.display()))?;
        Ok(Source::Project {
            path: path_buf,
            text: txt,
            project: Box::new(project),
            cache: Default::default(),
        })
    }

    /// ファイルの種類
    pub fn kind(&self) -> FileKind {
        match self {
            Source::Zmx { .. } => FileKind::Zmx,
            Source::SystemFile { .. } => FileKind::SystemFile,
            Source::Project { .. } => FileKind::Project,
        }
    }

    /// ファイルのパス
    pub fn path(&self) -> &Path {
        match self {
            Source::Zmx { path: p, .. }
            | Source::SystemFile { path: p, .. }
            | Source::Project { path: p, .. } => p,
        }
    }

    /// .zmx の構成 cfgs（1 始まり、空なら全部）の系（読んだときの中身から。.zmx でなければ誤り）
    pub fn zmx_configs(
        &self,
        opt: &zmx::LoadOptions,
        cfgs: &[usize],
    ) -> Result<Vec<System>, Error> {
        match self {
            Source::Zmx { path, text } => zmx::load_configs_text(text, path, opt, cfgs),
            _ => Err(bad_arg("configurations are only for .zmx".into())),
        }
    }

    /// .zmx の構成の数（.zmx でなければ 1）
    pub fn configurations(&self) -> Result<usize, Error> {
        match self {
            Source::Zmx { text, .. } => Ok(zmx::parse_text(text)?.configurations()),
            _ => Ok(1),
        }
    }

    /// 読んだプロジェクト（プロジェクトファイルでなければ None）
    pub fn project(&self) -> Option<&crate::Project> {
        match self {
            Source::Project { project, .. } => Some(project),
            _ => None,
        }
    }

    /// 読んだプロジェクトを p に置き換えた写し（パス・展開の使い回しは同じ。プロジェクトファイルでなければ None）
    pub fn with_project(&self, p: crate::Project) -> Option<Source> {
        match self {
            Source::Project {
                path, text, cache, ..
            } => Some(Source::Project {
                path: path.clone(),
                text: text.clone(),
                project: Box::new(p),
                cache: cache.clone(),
            }),
            _ => None,
        }
    }

    /// プロジェクトファイルの中身（状態は当てない。プロジェクトファイルでなければ None）
    pub fn project_text(&self) -> Option<&str> {
        match self {
            Source::Project { text, .. } => Some(text),
            _ => None,
        }
    }

    /// プロジェクトの状態の名前（.zmx・系ファイルなら空）
    pub fn states(&self) -> Vec<String> {
        self.project()
            .map(|p| p.state_names().iter().map(|s| s.to_string()).collect())
            .unwrap_or_default()
    }

    /// プロジェクトの光束の名前（.zmx・系ファイル・光束なしなら空）
    pub fn beams(&self) -> Vec<String> {
        self.project()
            .map(|p| p.beam_names().iter().map(|s| s.to_string()).collect())
            .unwrap_or_default()
    }

    /// プロジェクトの状態 state（None は既定の状態）
    fn project_in(&self, state: Option<&str>) -> Result<Option<crate::Project>, Error> {
        let Some(p) = self.project() else {
            return Ok(None);
        };
        Ok(Some(match state {
            Some(n) => p.with_state(n)?,
            None => p.clone(),
        }))
    }

    /// プロジェクトを展開する場（相対パスはファイルのフォルダから）
    fn env<'c>(&self, o: &OpenSpec<'c>, cat: Option<crate::CatalogLookup<'c>>) -> crate::Env<'c> {
        crate::Env {
            base: self
                .path()
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default(),
            glass_dirs: o.glass_dirs.to_vec(),
            catalog: cat,
            step_files: o.step_files,
        }
    }

    /// 状態を当てた文書 p の面の上書きを、今の向きの番号にそろえる（[`crate::turn_edits::settle`]）
    pub(crate) fn settle(&self, o: &OpenSpec, p: &mut crate::Project) -> Result<(), Error> {
        let look = crate::Registered::load(o.lens_catalogs)?;
        let env = self.env(o, Some(&look));
        let q = crate::turn_edits::settle(p, &env, None)?;
        if let std::borrow::Cow::Owned(q) = q {
            *p = q;
        }
        Ok(())
    }

    /// 状態を当てた後のプロジェクト p を、このファイルの場で展開する（経路は o.split_path）
    pub(crate) fn expand_doc(
        &self,
        o: &OpenSpec,
        p: &crate::Project,
    ) -> Result<crate::Expansion, Error> {
        let look = crate::Registered::load(o.lens_catalogs)?;
        let cache = match self {
            Source::Project { cache, .. } => cache.clone(),
            _ => Default::default(),
        };
        cache.scope(&o.cache_scope());
        let opts = crate::ExpandOpts {
            path: o.split_path,
            cache: Some(&cache),
            ..Default::default()
        };
        crate::expand(p, &self.env(o, Some(&look)), &opts).map_err(Into::into)
    }

    /// 状態 o.state のビームスプリッターの経路の一覧（.zmx・系ファイル・BS なしなら空）
    pub fn paths(&self, o: &OpenSpec) -> Result<Vec<String>, Error> {
        let Some(p) = self.project_in(o.state)? else {
            return Ok(Vec::new());
        };
        let look = crate::Registered::load(o.lens_catalogs)?;
        let cache = match self {
            Source::Project { cache, .. } => cache.clone(),
            _ => Default::default(),
        };
        cache.scope(&o.cache_scope());
        crate::paths_cached(&p, &self.env(o, Some(&look)), &cache)
    }

    /// 状態 o.state で置いた品（部品表の元、[`crate::bom::items`]）と、その状態で読んだ系。プロジェクトでなければ None
    pub fn bom_items(
        &self,
        o: &OpenSpec,
    ) -> Result<Option<(Vec<crate::bom::Item>, Opened)>, Error> {
        let Some(p) = self.project_in(o.state)? else {
            return Ok(None);
        };
        let p = p.with_positions(&crate::motions::split_iris(o.at)?.0, o.state)?;
        let opened = self.open(o)?;
        let look = crate::Registered::load(o.lens_catalogs)?;
        let items = crate::bom::items(&p, &self.env(o, Some(&look)), &opened.faces);
        Ok(Some((items, opened)))
    }

    /// 系を読む（[`open`] と同じ誤り）。位置 `o.at` は、動きを状態の後のプロジェクトに、絞りを組んだ後の系に当てる
    pub fn open(&self, o: &OpenSpec) -> Result<Opened, Error> {
        let (moves, iris) = crate::motions::split_iris(o.at)?;
        let mut r = self.open_moved(o, &moves)?;
        if let Some(f) = iris {
            crate::motions::stop_iris(&mut r.system, f, &mut r.warnings)
                .map_err(|e| e.at(self.path().display()))?;
        }
        Ok(r)
    }

    /// [`Source::open`] で、動きの位置だけを当てたもの（絞りは開放）
    fn open_moved(
        &self,
        o: &OpenSpec,
        moves: &[crate::motions::MotionPos],
    ) -> Result<Opened, Error> {
        let ArgNames {
            cfg,
            state,
            split_path: split,
        } = o.names;
        if o.cfg == 0 {
            return Err(bad_arg(format!("{cfg} must be 1 or more")));
        }
        if self.project().is_none() {
            crate::motions::only_iris(moves)?;
        }
        match self {
            Source::SystemFile { path, text } => {
                if o.cfg != 1 || o.state.is_some() || o.split_path.is_some() {
                    return Err(bad_arg(format!(
                        "{cfg}, {state} and {split} can't be used with a system file"
                    )));
                }
                if o.wavelengths.is_some() {
                    return Err(bad_arg(
                        "wavelengths is only for .zmx and project files".into(),
                    ));
                }
                let (system, _, warnings) =
                    crate::sysfile::load_text_with(path, text, o.glass_dirs)?;
                Ok(Opened {
                    system,
                    warnings,
                    blocks: Vec::new(),
                    faces: Vec::new(),
                    turns: Vec::new(),
                    owners: Vec::new(),
                    detector: None,
                })
            }
            Source::Project {
                path,
                project,
                cache,
                ..
            } => {
                if o.cfg != 1 {
                    return Err(bad_arg(format!(
                        "choose the state with {state}, not {cfg}, in a project file"
                    )));
                }
                let at = |e: Error| e.at(path.display());
                let mut p = match o.state {
                    Some(n) => project
                        .with_state_and_path(n, o.split_path.is_some())
                        .map_err(at)?,
                    None => (**project).clone(),
                }
                .with_positions(moves, o.state)
                .map_err(at)?;
                // 追跡する波長を置き換える（重みは 1。.zmx と同じ）
                if let Some(w) = &o.wavelengths {
                    p.primary = o.primary.unwrap_or(p.primary);
                    if p.primary == 0 || p.primary > w.len() {
                        let (pw, nw) = (p.primary, w.len());
                        return Err(at(Error::Invalid(format!(
                            "primary wavelength {pw} (there are {nw} wavelengths)"
                        ))));
                    }
                    p.wavelengths = w
                        .iter()
                        .map(|&um| crate::model::Wave { um, weight: 1.0 })
                        .collect();
                }
                let look = crate::Registered::load(o.lens_catalogs)?;
                cache.scope(&o.cache_scope());
                let x = crate::expand(
                    &p,
                    &self.env(o, Some(&look)),
                    &crate::ExpandOpts {
                        path: o.split_path,
                        cache: Some(cache),
                        ..Default::default()
                    },
                )
                .map_err(|e| at(e.into()))?;
                let blocks = x.block_spans();
                let turns = crate::turn_points(&p, &x.map);
                let owners = x
                    .map
                    .iter()
                    .map(|o| o.blocks.first().map(|b| (b.clone(), o.back)))
                    .collect();
                let faces = x.map.into_iter().map(|o| o.face).collect();
                Ok(Opened {
                    system: x.system,
                    warnings: x.notes.into_iter().map(String::from).collect(),
                    blocks,
                    faces,
                    turns,
                    owners,
                    detector: x.detector,
                })
            }
            Source::Zmx { path, text } => {
                if o.state.is_some() {
                    return Err(bad_arg(format!(
                        "{state} is only for project files (.json) (.zmx uses {cfg})"
                    )));
                }
                if o.split_path.is_some() {
                    return Err(bad_arg(format!(
                        "{split} is only for project files (.json)"
                    )));
                }
                let opt = zmx::LoadOptions {
                    cfg: o.cfg,
                    catalog_dirs: o.glass_dirs.to_vec(),
                    wavelengths: o.wavelengths.clone(),
                    primary: o.primary,
                    ..Default::default()
                };
                Ok(Opened {
                    system: zmx::load_text_with(text, path, &opt)?,
                    warnings: Vec::new(),
                    blocks: Vec::new(),
                    faces: Vec::new(),
                    turns: Vec::new(),
                    owners: Vec::new(),
                    detector: None,
                })
            }
        }
    }
}
