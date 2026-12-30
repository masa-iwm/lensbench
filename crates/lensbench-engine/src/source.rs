//! 解析の登録簿の [`lensbench_analysis::Source`]: コマンドラインの引数（serve では load で選んだもの）からの系の読み方

use lensbench_core::{Error, Result, System};

use crate::load::SysSpec;
use lensbench_project::open::Source;
use std::sync::Arc;

/// 読み込んだ後の変更（serve の set・edit）を別に読んだ系に当てる口（系, 系の面の名前（プロジェクトでなければ空）,
/// 系の波長のままか（追跡する波長に置き換えて読んだ系は false で、波長・重み・主波長の変更は当てない）,
/// 説明に付ける名前, 当てなかった変更）
pub(crate) type Replay<'a> = &'a dyn Fn(
    System,
    &[Option<lensbench_project::FaceId>],
    bool,
    &str,
    &mut Vec<String>,
) -> lensbench_core::Result<System>;

/// 系を絞りの位置まで絞る口（系, 説明に付ける名前, 注意）
pub(crate) type Stop<'a> =
    &'a dyn Fn(System, &str, &mut Vec<String>) -> lensbench_core::Result<System>;

/// 系のファイルの読み方。ファイルは初めに要るときに 1 回だけ読み（[`lensbench_project::open::Source`]）、状態・経路・
/// プロジェクトの文字列・別の状態の系はそこから引く
pub struct FileSource<'a> {
    pub c: &'a SysSpec,
    /// serve で読み込んだ後の変更を当てる（CLI は None）
    pub replay: Option<Replay<'a>>,
    /// serve で読み込んだ系（読み込んだ後の変更の入った系。CLI は None）
    cur: Option<&'a System>,
    /// serve で絞りの位置を当てているとき: 絞りが開放の cur（マルチコンフィグの表はここから引く）と、引いた系を絞る口
    open: Option<(&'a System, Stop<'a>)>,
    /// serve で当てている絞りの F 値（CLI は `c.at` に入っている）
    iris: Option<f64>,
    /// serve で読んだときの検出器（標準の経路・状態のときのショートカット。CLI は None）
    detector: Option<Arc<Option<serde_json::Value>>>,
    src: std::sync::OnceLock<Result<Arc<Source>>>,
}

impl<'a> FileSource<'a> {
    /// CLI: ファイルは初めに要るときに読む
    pub fn new(c: &'a SysSpec, replay: Option<Replay<'a>>) -> Self {
        Self {
            c,
            replay,
            cur: None,
            open: None,
            iris: None,
            detector: None,
            src: Default::default(),
        }
    }

    /// serve: 読んだときのファイル src と、読み込んだ系 cur から引く。今の構成・状態・経路は cur そのもの、
    /// .zmx の別の構成は cur のマルチコンフィグの表から（変更が入ったまま）、ほかは src から読んで replay で変更を当てる
    pub fn loaded(c: &'a SysSpec, src: Arc<Source>, cur: &'a System, replay: Replay<'a>) -> Self {
        Self {
            c,
            replay: Some(replay),
            cur: Some(cur),
            open: None,
            iris: None,
            detector: None,
            src: std::sync::OnceLock::from(Ok(src)),
        }
    }

    /// 絞りが開放の系 s と、そこから引いた系を F 値 iris（当てていなければ None）に絞る口 f を持たせる
    pub(crate) fn with_open(mut self, s: &'a System, iris: Option<f64>, f: Stop<'a>) -> Self {
        self.open = Some((s, f));
        self.iris = iris;
        self
    }

    /// serve で読んだときの像面の検出器のブロックを持たせる（既定の状態・経路の解析で再展開を省く）
    pub fn with_detector(mut self, detector: Arc<Option<serde_json::Value>>) -> Self {
        self.detector = Some(detector);
        self
    }

    /// ファイルをもう読んだか（serve は読み込んだときのファイルを持つ）
    pub(crate) fn has_file(&self) -> bool {
        self.src.get().is_some()
    }

    /// 1 回だけ読んだファイル（分けて持つ）
    pub(crate) fn file(&self) -> Result<Arc<Source>> {
        self.src
            .get_or_init(|| Source::read(&self.c.file).map(Arc::new))
            .clone()
    }

    /// 1 回だけ読んだファイル
    fn src(&self) -> Result<&Source> {
        self.src
            .get_or_init(|| Source::read(&self.c.file).map(Arc::new))
            .as_ref()
            .map(|s| &**s)
            .map_err(Clone::clone)
    }

    /// 読む系に当てる位置。as_state なら、状態 state の値を置き換える動き（ズームと、その状態の印のある動き）を外す。
    /// motion はその動きだけの位置（今の位置と置き換える）
    fn positions(
        &self,
        state: Option<&str>,
        as_state: bool,
        motion: &Option<(String, Option<f64>)>,
    ) -> Result<Vec<lensbench_project::motions::MotionPos>> {
        use lensbench_project::motions::MotionRole;
        let mut at = self.c.at.clone();
        if as_state && !at.is_empty() {
            if let Some(p) = self.src()?.project() {
                at.retain(|x| {
                    !p.motion(&x.name).is_some_and(|m| {
                        m.role == MotionRole::Zoom || state.is_some_and(|n| m.mark_of(n).is_some())
                    })
                });
            }
        }
        if let Some((name, to)) = motion {
            match at.iter_mut().find(|x| x.name == *name) {
                Some(x) => x.at = *to,
                None => at.push(lensbench_project::motions::MotionPos {
                    name: name.clone(),
                    at: *to,
                }),
            }
        }
        Ok(at)
    }

    /// 読み込んだ系から引ける構成・状態の系（変更が入ったまま。引けなければ None）
    fn loaded_variant(
        &self,
        cfg: usize,
        state: &Option<String>,
        notes: &mut Vec<String>,
    ) -> Result<Option<System>> {
        let Some(cur) = self.cur else {
            return Ok(None);
        };
        if lensbench_analysis::Source::is_project(self) {
            return Ok((*state == self.c.state).then(|| cur.clone()));
        }
        let active = cur.configs.as_ref().map_or(self.c.cfg, |t| t.active);
        if cfg == active {
            return Ok(Some(cur.clone()));
        }
        match &cur.configs {
            Some(_) => Ok(Some(match self.open {
                Some((s, f)) => f(s.config(cfg)?, &format!("configuration {cfg}"), notes)?,
                None => cur.config(cfg)?,
            })),
            None => Ok(None),
        }
    }
}

impl lensbench_analysis::Source for FileSource<'_> {
    fn is_project(&self) -> bool {
        match self.src() {
            Ok(s) => s.kind() == lensbench_project::open::FileKind::Project,
            Err(_) => {
                lensbench_project::open::FileKind::of(&self.c.file)
                    == lensbench_project::open::FileKind::Project
            }
        }
    }
    fn states(&self) -> Result<Vec<String>> {
        Ok(self.src().map(|s| s.states()).unwrap_or_default())
    }
    fn beams(&self) -> Result<Vec<String>> {
        Ok(self.src().map(|s| s.beams()).unwrap_or_default())
    }
    fn state(&self) -> Option<String> {
        self.c.state.clone()
    }
    fn paths(&self) -> Result<Vec<String>> {
        if !self.is_project() {
            return Ok(Vec::new());
        }
        self.src()?.paths(&self.c.open_spec())
    }
    fn path(&self) -> Option<String> {
        self.c.path.clone()
    }
    fn glass_dirs(&self) -> &[std::path::PathBuf] {
        &self.c.glass_dir
    }
    fn load(&self, v: &lensbench_analysis::Variant, notes: &mut Vec<String>) -> Result<System> {
        let project = self.is_project();
        let (cfg, state) = match (&v.beam, project) {
            (None, _) => (self.c.cfg, self.c.state.clone()),
            (Some(b), true) => (1, Some(b.clone())),
            (Some(b), false) => {
                let k: usize = b.trim().parse().map_err(|_| {
                    Error::Invalid(format!("beam {b} (a configuration number in .zmx, from 1)"))
                })?;
                (k, None)
            }
        };
        let at = self.positions(state.as_deref(), v.as_state, &v.motion)?;
        if v.wavelengths.is_none() && v.path.is_none() && at == self.c.at {
            // 光束を選ばなければ読み込んだ系そのもの
            if let (None, Some(cur)) = (&v.beam, self.cur) {
                return Ok(cur.clone());
            }
            if let Some(s) = self.loaded_variant(cfg, &state, notes)? {
                return Ok(s);
            }
        }
        // 経路を持つ光束は自分の経路で読む（読み込んだ系の経路は残さない）
        let own_path = project
            && state.as_deref().is_some_and(|n| {
                self.src()
                    .ok()
                    .and_then(|s| s.project())
                    .and_then(|p| p.beam(n))
                    .is_some_and(|b| b.path.is_some())
            });
        // 経路を選んだときは、読み込んだ系そのもの・同じ状態の系の写しは使わない
        let c = SysSpec {
            cfg,
            path: if own_path {
                None
            } else {
                v.path.clone().or_else(|| self.c.path.clone())
            },
            state,
            at,
            ..self.c.clone()
        };
        let mut faces = Vec::new();
        let (s, n) = match &v.wavelengths {
            None if c.cfg == 0 => crate::load::load_file_notes(&c)?,
            None => {
                let (s, n, f) = crate::load::load_source_faces(self.src()?, &c)?;
                faces = f;
                (s, n)
            }
            Some(wl) => {
                let zmx = c
                    .file
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("zmx"));
                if !zmx && !project {
                    return Err(Error::Invalid(
                        "only .zmx and project files can be read with replaced trace wavelengths"
                            .into(),
                    ));
                }
                // 読んだときの中身から（ファイルは読み直さない）。プロジェクトは光束（状態）と経路のまま
                let mut o = c.open_spec();
                o.wavelengths = Some(wl.clone());
                o.primary = Some(1);
                let op = self.src()?.open(&o)?;
                faces = op.faces;
                let s = op.system;
                let mut n = op.warnings;
                n.extend(crate::load::system_notes(&s));
                (s, n)
            }
        };
        notes.extend(n);
        match self.replay {
            None => Ok(s),
            Some(r) => {
                let label = match &v.beam {
                    Some(b) if project => format!("state {b}"),
                    Some(b) => format!("configuration {b}"),
                    None if project => format!("state {}", c.state.as_deref().unwrap_or("default")),
                    None => format!("configuration {cfg}"),
                };
                r(s, &faces, v.wavelengths.is_none(), &label, notes)
            }
        }
    }
    fn lens_faces(
        &self,
        v: &lensbench_analysis::Variant,
    ) -> Result<Option<Vec<Option<serde_json::Value>>>> {
        let Some(p) = self.src()?.project() else {
            return Ok(None);
        };
        let state = v.beam.clone().or_else(|| self.c.state.clone());
        let own_path = state
            .as_deref()
            .is_some_and(|n| p.beam(n).is_some_and(|b| b.path.is_some()));
        // 構成は load と同じ（光束を選べば 1、選ばなければ読み込んだ系の構成）
        let c = SysSpec {
            cfg: if v.beam.is_some() { 1 } else { self.c.cfg },
            path: if own_path {
                None
            } else {
                v.path.clone().or_else(|| self.c.path.clone())
            },
            state,
            ..self.c.clone()
        };
        let o = crate::load::load_source_turns(self.src()?, &c)?;
        Ok(Some(turn_keys(&o.turns)))
    }
    fn block_map(
        &self,
        v: &lensbench_analysis::Variant,
    ) -> Result<Option<lensbench_analysis::BlockMap>> {
        let Some(p) = self.src()?.project() else {
            return Ok(None);
        };
        let state = v.beam.clone().or_else(|| self.c.state.clone());
        let own_path = state
            .as_deref()
            .is_some_and(|n| p.beam(n).is_some_and(|b| b.path.is_some()));
        // 構成・経路は load と同じ
        let c = SysSpec {
            cfg: if v.beam.is_some() { 1 } else { self.c.cfg },
            path: if own_path {
                None
            } else {
                v.path.clone().or_else(|| self.c.path.clone())
            },
            state,
            ..self.c.clone()
        };
        let o = crate::load::load_source_turns(self.src()?, &c)?;
        // カタログのカメラの参照は値に置き換え、品の値の出どころの注意は notes に
        let mut notes = Vec::new();
        let detector = match o.detector.and_then(|d| serde_json::to_value(d).ok()) {
            Some(mut d) => {
                lensbench_project::device_ref::resolve_value(
                    &mut d,
                    || lensbench_project::Registered::load(&self.c.lens_catalog),
                    &mut notes,
                )?;
                Some(d)
            }
            None => None,
        };
        Ok(Some(lensbench_analysis::BlockMap {
            owners: o.owners,
            detector,
            notes,
        }))
    }
    fn detector_block(
        &self,
        v: &lensbench_analysis::Variant,
    ) -> Result<Option<(Option<serde_json::Value>, Vec<String>)>> {
        let Some(p) = self.src()?.project() else {
            return Ok(None);
        };
        if let Some(det) = &self.detector {
            if v.beam.is_none() && v.path.is_none() {
                let mut notes = Vec::new();
                let detector = match det.as_ref().as_ref() {
                    Some(raw) => {
                        let mut d = raw.clone();
                        lensbench_project::device_ref::resolve_value(
                            &mut d,
                            || lensbench_project::Registered::load(&self.c.lens_catalog),
                            &mut notes,
                        )?;
                        Some(d)
                    }
                    None => None,
                };
                return Ok(Some((detector, notes)));
            }
        }
        if !has_detector_block(p) {
            let state = v.beam.as_deref().or(self.c.state.as_deref());
            let own_path = state.is_some_and(|n| p.beam(n).is_some_and(|b| b.path.is_some()));
            let path = if own_path {
                None
            } else {
                v.path.as_deref().or(self.c.path.as_deref())
            };
            let checked = match state {
                Some(st) => Some(
                    p.with_state_and_path(st, path.is_some())
                        .map_err(|e| e.at(self.c.file.display()))?,
                ),
                None => None,
            };
            let eff_path = path.is_some() || checked.as_ref().is_some_and(|q| q.path.is_some());
            if eff_path || blocks_have_splitter(&p.blocks) {
                return Ok(self.block_map(v)?.map(|m| (m.detector, m.notes)));
            }
            return Ok(Some((None, Vec::new())));
        }
        Ok(self.block_map(v)?.map(|m| (m.detector, m.notes)))
    }
    fn load_extra_beam(
        &self,
        beam: &serde_json::Value,
        notes: &mut Vec<String>,
    ) -> Result<Option<(System, Vec<Option<serde_json::Value>>)>> {
        let src = self.src()?;
        let Some(p) = src.project() else {
            return Ok(None);
        };
        let b: lensbench_project::Beam = serde_json::from_value(beam.clone())
            .map_err(|e| Error::Invalid(format!("beam: {e}")))?;
        let name = b.name.clone();
        let mut p = p.clone();
        p.beams.push(b);
        p.check_beams()?;
        let Some(src) = src.with_project(p.clone()) else {
            return Ok(None);
        };
        // 場面の系（経路ごとの系は読み込んだ系の構成）と同じ構成で展開する
        let c = SysSpec {
            cfg: self.c.cfg,
            state: Some(name.clone()),
            path: None,
            ..self.c.clone()
        };
        let o = crate::load::load_source_turns(&src, &c)?;
        let (s, faces) = (o.system, o.faces);
        notes.extend(o.warnings);
        let keys = turn_keys(&o.turns);
        let s = match self.replay {
            None => s,
            Some(r) => r(s, &faces, true, &format!("beam {name}"), notes)?,
        };
        Ok(Some((s, keys)))
    }
    fn bom_items(
        &self,
        v: &lensbench_analysis::Variant,
        notes: &mut Vec<String>,
    ) -> Result<Option<(Vec<serde_json::Value>, System)>> {
        if !self.is_project() {
            return Ok(None);
        }
        let state = v.beam.clone().or_else(|| self.c.state.clone());
        let own_path = state.as_deref().is_some_and(|n| {
            self.src()
                .ok()
                .and_then(|s| s.project())
                .and_then(|p| p.beam(n))
                .is_some_and(|b| b.path.is_some())
        });
        let c = SysSpec {
            cfg: 1,
            path: if own_path {
                None
            } else {
                v.path.clone().or_else(|| self.c.path.clone())
            },
            state,
            ..self.c.clone()
        };
        let Some((items, _)) = self.src()?.bom_items(&c.open_spec())? else {
            return Ok(None);
        };
        // メーカーのカタログの品の製品ページ・説明は、同じメーカーのユーザーカタログの url_template・overlay から
        let cats: Vec<std::sync::Arc<lensbench_project::UserCatalog>> =
            lensbench_project::catalog_json_files(&self.c.lens_catalog)
                .iter()
                .filter_map(|f| lensbench_project::UserCatalog::load_shared(f).ok())
                .collect();
        let refs: Vec<&lensbench_project::UserCatalog> = cats.iter().map(|c| &**c).collect();
        let rows = items
            .iter()
            .map(|it| {
                let mut row = serde_json::to_value(it).unwrap_or_default();
                if it.origin == lensbench_project::bom::Origin::Catalog && !refs.is_empty() {
                    let mut o = serde_json::json!({
                        "vendor": it.vendor, "part": it.name, "url": it.url, "description": it.title,
                    });
                    lensbench_catalog::spec::apply_overlays(&mut o, &refs);
                    row["url"] = o["url"].clone();
                    row["title"] = o["description"].clone();
                }
                row
            })
            .collect();
        let s = lensbench_analysis::Source::load(
            self,
            &lensbench_analysis::Variant {
                beam: v.beam.clone(),
                path: v.path.clone(),
                ..Default::default()
            },
            notes,
        )?;
        Ok(Some((rows, s)))
    }
    fn motions(&self) -> Result<Vec<(String, Option<f64>)>> {
        let (moves, _) = lensbench_project::motions::split_iris(&self.c.at)?;
        Ok(moves.into_iter().map(|m| (m.name, m.at)).collect())
    }
    fn iris(&self) -> Result<Option<f64>> {
        let (_, iris) = lensbench_project::motions::split_iris(&self.c.at)?;
        Ok(self.iris.or(iris))
    }
    fn f_number_without_state(&self) -> Result<Option<f64>> {
        if !self.is_project() {
            return Ok(None);
        }
        let (src, name) = (self.src()?, self.c.state.as_deref());
        let own = (src.project().into_iter().flat_map(|p| &p.states))
            .any(|s| Some(s.name.as_str()) == name && s.system.contains_key("aperture"));
        if !own {
            return Ok(None);
        }
        let c = SysSpec {
            state: None,
            at: self.positions(None, true, &None)?,
            ..self.c.clone()
        };
        // 状態を当てないと組めない文書もある（そのときは比べる値が無いだけ）
        let Ok((mut s, _, faces)) = crate::load::load_source_faces(src, &c) else {
            return Ok(None);
        };
        if let Some(r) = self.replay {
            s = r(s, &faces, true, "no state", &mut Vec::new())?;
        }
        Ok(lensbench_core::iris::f_number(&s))
    }
    fn project_text(&self) -> Result<Option<String>> {
        if !self.is_project() {
            return Ok(None);
        }
        Ok(self.src()?.project_text().map(str::to_string))
    }
    fn project_devices(&self, notes: &mut Vec<String>) -> Result<Option<String>> {
        if !self.is_project() {
            return Ok(None);
        }
        let Some(text) = self.src()?.project_text() else {
            return Ok(None);
        };
        // カメラ・光源のカタログの参照は値に置き換えて渡す（参照の無いプロジェクトはカタログを読まない）
        let out = lensbench_project::device_ref::resolve_text(
            text,
            || lensbench_project::Registered::load(&self.c.lens_catalog),
            notes,
        )?;
        Ok(Some(out.into_owned()))
    }
    fn system_hash(&self, s: &System) -> Result<String> {
        lensbench_project::sysfile::system_hash(s)
    }
}

/// 面ごとの、玉の面の書き方（[`lensbench_analysis::Source::lens_faces`]）
fn turn_keys(turns: &[Option<lensbench_project::TurnFace>]) -> Vec<Option<serde_json::Value>> {
    turns
        .iter()
        .map(|t| t.as_ref().and_then(|b| serde_json::to_value(b).ok()))
        .collect()
}

/// プロジェクトがどこにも検出器のブロックを持たないなら false（状態・経路を問わず展開せずに None と分かる）
fn has_detector_block(p: &lensbench_project::Project) -> bool {
    blocks_have_detector(&p.blocks)
        || p.states.iter().any(|st| {
            st.set.values().any(|fields| fields.contains_key("ports"))
                || st.picks.iter().any(|pk| {
                    matches!(
                        &pk.to,
                        lensbench_project::value_at::ValueAt::Item(it)
                            if it.item == "ports" || it.item.starts_with("ports/")
                    )
                })
        })
}

fn blocks_have_detector(bs: &[lensbench_project::Block]) -> bool {
    bs.iter().any(|b| match b {
        lensbench_project::Block::Detector(_) => true,
        lensbench_project::Block::Group { blocks, .. } => blocks_have_detector(blocks),
        lensbench_project::Block::Splitter { spec, .. } => {
            [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                .into_iter()
                .any(|arm| blocks_have_detector(arm))
        }
        _ => false,
    })
}

fn blocks_have_splitter(bs: &[lensbench_project::Block]) -> bool {
    bs.iter().any(|b| match b {
        lensbench_project::Block::Splitter { .. } => true,
        lensbench_project::Block::Group { blocks, .. } => blocks_have_splitter(blocks),
        _ => false,
    })
}
