//! 編集している文書 1 つ: 正（プロジェクト）と見え方。どちらの GUI もこれを持ち、ファイル・作業の保存・元に戻すの段・
//! 別の窓へ、この形で渡す

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lensbench_project::doc_ops::{
    apply, dropped_mechs, dropped_motions, map_paths, DocOp, DroppedMotions,
};
use lensbench_project::row_refs::{self, RowMove};
use lensbench_project::Project;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};

use crate::doc_from::{zmx_doc, OpenErr};
use crate::doc_open;
use crate::doc_view::DocView;
use crate::fig_edit::{fig_ops_of, new_id, FigEdit};
use crate::gui_view::GuiView;
use crate::i18n::tr;
use crate::sys_doc::SysDoc;
use crate::sys_parts::SysParts;
use crate::sysset::SysSnap;
use crate::trail::Trail;

/// 図の編集の文書の操作（[`Doc::place`]）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    pub ops: Vec<DocOp>,
    /// 最初に足した要素の id（当てた後に選ぶ）
    pub added: Option<String>,
    /// 当てた後に中身をロックする要素の id（カタログの玉）
    pub locks: Vec<String>,
}

/// 1 つの文書: 正（プロジェクト）と見え方（今の状態・光束・ロックなど。保存の `gui.view`）
#[derive(Debug, Clone)]
pub struct Doc {
    pub project: Arc<Project>,
    pub view: GuiView,
    /// 当てた操作のうち、要素・面の名前を付け替える物（当てた順）。文書の外の名前（実行の設定）を付いて行かせる側が
    /// 読んで空にする。保存にも比べるのにも入らない
    pub renames: Vec<DocOp>,
    /// 要素を消した・群を解いた操作で、置く所が無くなって一緒に消えた機構部品の名前（[`dropped_mechs`]）。画面が知らせて空にする
    pub dropped: Vec<String>,
    /// 要素を消した・群を解いた操作で、動きの表から外れた物（[`dropped_motions`]）。画面が知らせて空にする
    pub dropped_motions: DroppedMotions,
    /// 要素を消した・動かした・群を解いた操作で無くなった群の名前と、一緒に消えた置き方・状態の値
    /// （[`crate::group_edit::lost_groups`]）。画面が知らせて空にする
    pub lost_groups: Vec<(String, String)>,
    /// 要素の編集で一緒に消えた要素の id（[`crate::port_edit::lost_elems`]）。画面が知らせて空にする
    pub lost: Vec<String>,
    /// 要素・群の名前の付け替えの跡。保存にも比べるのにも入らない
    pub trail: Trail,
}

// 大きい文書を比べるのは、写しが別のときだけ
impl PartialEq for Doc {
    fn eq(&self, o: &Doc) -> bool {
        self.view == o.view && (Arc::ptr_eq(&self.project, &o.project) || self.project == o.project)
    }
}

impl Doc {
    /// `o` と、保存する中身が同じか。どの状態・光束を見ているかは数えない（切り替えて見ただけでは、保存していない変更に
    /// しない）
    pub fn same_content(&self, o: &Doc) -> bool {
        let plain = |v: &GuiView| GuiView {
            state: None,
            beam: None,
            ..v.clone()
        };
        plain(&self.view) == plain(&o.view)
            && (Arc::ptr_eq(&self.project, &o.project) || self.project == o.project)
    }
}

/// 視野・波長の行の動きだけを書いた操作（[`Doc::renames`] に入れる形）
pub fn moved_rows(rows: Vec<RowMove>) -> Option<DocOp> {
    (!rows.is_empty()).then(|| DocOp::SetProject {
        fields: Default::default(),
        rows: Some(rows),
    })
}

impl Doc {
    /// 文書 `o` と、見せている状態・光束だけが違うか（見て回っただけで、変更ではない。元に戻す段にしない）
    pub fn differs_only_in_shown(&self, o: &Doc) -> bool {
        self != o && self.same_content(o)
    }

    /// 文書と見え方（無い状態・光束を指していれば外す）
    pub fn new(project: Project, view: &GuiView) -> Result<Doc, String> {
        let (p, view) = view.apply_with(project, &[], false)?;
        Ok(Doc::of(Arc::new(p), view))
    }

    /// 正と見え方から
    pub fn of(project: Arc<Project>, view: GuiView) -> Doc {
        Doc {
            project,
            view,
            renames: Vec::new(),
            dropped: Vec::new(),
            dropped_motions: DroppedMotions::default(),
            lost_groups: Vec::new(),
            lost: Vec::new(),
            trail: Trail::default(),
        }
    }

    /// 要素が 1 つも無い
    pub fn is_empty(&self) -> bool {
        self.base_rows().is_empty()
    }

    /// 新しい文書のまま（要素が無く、瞳径・波長・視野などの設定も変えていない）。閉じても失う物が無い
    pub fn is_new(&self) -> bool {
        let view = GuiView {
            state: None,
            beam: None,
            ..self.view.clone()
        };
        view == GuiView::default() && doc_open::is_new(&self.project)
    }

    /// 基本の文書の行。段の名前はこの行から作る（今の状態を替えただけで要素の変更に見えない）
    pub fn base_rows(&self) -> DocView {
        DocView::build(&self.project, None, &self.view)
    }

    /// 選んでいる状態
    pub fn state(&self) -> Option<&str> {
        self.view.state.as_deref()
    }

    /// 操作を当てた文書（見え方も操作に合わせる）
    pub fn apply(&self, ops: &[DocOp]) -> Result<Doc, String> {
        if ops.is_empty() {
            return Ok(self.clone());
        }
        self.apply_with(ops, None)
    }

    /// 操作を当てた文書。見え方は `view`（元に戻すの段・窓が決めた見え方）か、無ければ今の見え方を操作に合わせたもの
    pub fn apply_with(&self, ops: &[DocOp], view: Option<&GuiView>) -> Result<Doc, String> {
        let p = (*self.project).clone();
        let (p, view) = match view {
            Some(v) => v.apply_with(p, ops, false)?,
            None => self.view.apply_with(p, ops, true)?,
        };
        let names = |o: &&DocOp| {
            matches!(
                o,
                DocOp::RenameBlock { .. }
                    | DocOp::RenumberSurfaces { .. }
                    | DocOp::ReverseGroup { .. }
                    | DocOp::AddState { .. }
                    | DocOp::MoveState { .. }
                    | DocOp::RenameState { .. }
                    | DocOp::RemoveState { .. }
            )
        };
        let rows = moved_rows(row_refs::moves_of(ops, &self.project, &p));
        let renames = ops.iter().filter(names).cloned().chain(rows);
        let dropped = dropped_mechs(ops, &self.project, &p);
        let mut motions = self.dropped_motions.clone();
        motions.append(dropped_motions(ops, &self.project));
        let groups = crate::group_edit::lost_groups(ops, &self.project, &p);
        Ok(Doc {
            renames: self.renames.iter().cloned().chain(renames).collect(),
            dropped: self.dropped.iter().cloned().chain(dropped).collect(),
            dropped_motions: motions,
            lost_groups: self.lost_groups.iter().cloned().chain(groups).collect(),
            lost: self.lost.clone(),
            trail: self.trail.with(ops),
            ..Doc::of(Arc::new(p), view)
        })
    }

    /// BS の分岐の欄の編集 e を当てた文書（一緒に消えた要素は [`Doc::lost`] に）
    pub fn port_edit(&self, e: &crate::port_edit::PortEdit) -> Result<Doc, String> {
        let ops = crate::port_edit::port_ops(&self.project, e)
            .ok_or_else(|| tr("This value cannot be changed here").to_string())??;
        let mut d = self.apply(&ops)?;
        d.lost
            .extend(crate::port_edit::lost_elems(&self.project, e));
        Ok(d)
    }

    /// 図の編集（要素を足す・間隔を変えるなど）を順に当てる操作。操作にできない編集は断る
    pub fn place(&self, edits: &[FigEdit]) -> Result<Placed, String> {
        let mut d = self.view.on_path(&self.project).into_owned();
        let mut out = Placed::default();
        for e in edits {
            if let FigEdit::Insert { pick, lock, .. } = e {
                let id = new_id(&d, pick);
                out.locks.extend(lock.then(|| id.clone()));
                out.added.get_or_insert(id);
            }
            let ops = fig_ops_of(&self.project, &d, self.state(), e)
                .ok_or_else(|| tr("This value cannot be changed here").to_string())??;
            d = apply(&d, &ops)?;
            out.ops.extend(ops);
        }
        Ok(out)
    }

    /// 見え方だけを変えた文書
    pub fn viewed(&self, f: impl FnOnce(&mut GuiView)) -> Doc {
        let mut d = self.clone();
        f(&mut d.view);
        d
    }

    /// ロックした要素を変える操作を断る（置き方だけを変える操作は、「位置も」のロックのときだけ）
    pub fn free(&self, ops: &[DocOp]) -> Result<(), String> {
        let place = |k: &String| matches!(k.as_str(), "decenter" | "tilt" | "shift");
        let hit = ops.iter().any(|o| match o {
            DocOp::SetBlock { block: id, fields }
            | DocOp::SetState {
                block: Some(id),
                fields,
                ..
            } => {
                self.view.is_locked(id) && (!fields.keys().all(place) || self.view.place_locked(id))
            }
            _ => false,
        });
        if hit {
            Err(tr("A locked element cannot be changed").into())
        } else {
            Ok(())
        }
    }

    pub fn states(&self) -> Vec<String> {
        self.project.states.iter().map(|s| s.name.clone()).collect()
    }

    /// 選んでいる状態が自分の系の値を持つか、持つことにしたか（なら、系の設定の欄はその状態の値を変える）
    pub fn sys_owner(&self) -> Option<&str> {
        let n = self.state()?;
        (self.view.sys_own.contains(n) || sys_doc(&self.project).state_has_sys(n)).then_some(n)
    }

    /// 系の設定の欄が見る値（状態の値を変える欄なら、その状態の値を当てた写し）
    pub fn sys_seen(&self) -> SysDoc {
        let mut d = SysDoc::new(&self.project, self.state(), &BTreeSet::new())
            .on_beam(self.view.beam.as_deref());
        if let Some(s) = self.sys_owner().map(|n| snap(&d, Some(n))) {
            d.apply_snap(&s);
        }
        d
    }

    /// 系の値を共有の層の口で書き換える操作。状態の値を変える欄なら、状態ごとに持てる値はその状態に、ほかは共通の値に
    pub fn sys_change(&self, f: impl FnOnce(&mut SysDoc)) -> Result<Vec<DocOp>, String> {
        let mut d = SysDoc::new(&self.project, self.state(), &BTreeSet::new())
            .on_beam(self.view.beam.as_deref());
        match self.sys_owner() {
            Some(n) => {
                let was = snap(&d, Some(n));
                d.edit_state(n, &was, f);
            }
            None => {
                let (base, projection) = (d.snap(), d.sys().projection.clone());
                f(&mut d);
                d.base_sys_changed(&base, &projection);
            }
        }
        d.change(&self.project, self.sys_owner())
    }

    // ---- ファイル ----

    /// プロジェクトの JSON `v`（相対パスは `base` から）を開いた文書。見え方は `gui`（無ければ `v` の `gui`）の `view`。
    /// 読めない・要素で書けない形なら誤り
    pub fn open(v: &Value, base: &Path, gui: Option<&Value>) -> Result<Doc, String> {
        let project = Arc::new(doc_open::open(v, base)?);
        let view = view_of(gui.or_else(|| v.get("gui")));
        Ok(Doc::of(project, view))
    }

    /// .zmx・システムファイルを要素に分けた文書。マルチコンフィグは構成ごとの状態を持ち、そのコメント行は見え方に
    pub fn from_zmx(
        file: &Path,
        glass_dirs: &[PathBuf],
        lens_catalogs: &[PathBuf],
    ) -> Result<Doc, OpenErr> {
        let (p, mc_comments) = zmx_doc(file, glass_dirs, lens_catalogs)?;
        let view = GuiView {
            mc_comments,
            ..Default::default()
        };
        Ok(Doc::of(Arc::new(p), view))
    }

    /// ファイル（.zmx・システムファイル・プロジェクトの .json）を開いた文書と、プロジェクトの設計の設定（`design`）
    pub fn open_file(
        file: &Path,
        glass_dirs: &[PathBuf],
        lens_catalogs: &[PathBuf],
    ) -> Result<(Doc, Value), String> {
        let at = |e: String| format!("{}: {e}", file.display());
        if lensbench_project::open::is_json(file) {
            let b = lensbench_core::vfs::read(file).map_err(|e| at(e.to_string()))?;
            let mut v: Value = serde_json::from_slice(&b).map_err(|e| at(e.to_string()))?;
            if v.get("blocks").is_some() {
                let file = crate::doc_from::absolute(file);
                let base = file.parent().unwrap_or(Path::new(""));
                doc_open::spell_out(&mut v, base, glass_dirs, lens_catalogs);
                let d = Doc::open(&v, base, None).map_err(at)?;
                return Ok((d, v["design"].clone()));
            }
        }
        let d = Doc::from_zmx(file, glass_dirs, lens_catalogs).map_err(|e| at(e.to_string()))?;
        Ok((d, Value::Null))
    }

    /// 保存する形: 正と見え方（`gui.view`、空なら書かない）
    pub fn file(&self) -> Value {
        let mut v = serde_json::to_value(&*self.project).unwrap_or_default();
        let view = self.view.to_map();
        if !view.is_empty() && v.is_object() {
            v["gui"] = json!({ "view": view });
        }
        v
    }

    /// 保存する形 `v`（[`Doc::file`]）の文書
    pub fn of_file(v: &Value) -> Result<Doc, String> {
        let mut p = Project::from_json(&v.to_string()).map_err(|e| e.to_string())?;
        let view = view_of(p.gui.take().as_ref());
        Ok(Doc::of(Arc::new(p), view))
    }

    /// 保存する形 `v` の文書。読めなければ空の文書（作業の保存が壊れていても起動する）
    pub fn of_stored(v: &Value) -> Doc {
        Doc::of_file(v).unwrap_or_default()
    }

    /// 中のファイルのパスを `f` で書き換える（ポータブルの作業の保存の相対パス）。膜ファイルの名前は検索フォルダから
    /// 引くので変えない。`%`・`$` で始まる名前（フォルダの印）と空の名前もそのまま
    pub fn map_paths(&mut self, f: &dyn Fn(&str) -> String) {
        let g = |p: &str| {
            if p.is_empty() || p.starts_with(['%', '$']) {
                p.to_string()
            } else {
                f(p)
            }
        };
        let mut v = serde_json::to_value(&*self.project).unwrap_or_default();
        map_paths(&mut v, &g, &|_| false);
        if let Ok(q) = serde_json::from_value(v) {
            self.project = Arc::new(q);
        }
    }
}

impl Default for Doc {
    /// 空の文書（[`doc_open::empty`]、見え方は既定）
    fn default() -> Doc {
        Doc::of(Arc::new(doc_open::empty()), GuiView::default())
    }
}

/// 作業の保存に入れる形: 保存するプロジェクトの形（[`Doc::file`]）で書き、読む（[`Doc::of_stored`]）
impl Serialize for Doc {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.file().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Doc {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Doc, D::Error> {
        Ok(Doc::of_stored(&Value::deserialize(d)?))
    }
}

/// 保存の `gui` の欄の見え方
fn view_of(gui: Option<&Value>) -> GuiView {
    gui.and_then(|g| g.get("view")?.as_object())
        .map(GuiView::from_map)
        .unwrap_or_default()
}

fn sys_doc(p: &Project) -> SysDoc {
    SysDoc::new(p, None, &BTreeSet::new())
}

fn snap(d: &SysDoc, state: Option<&str>) -> SysSnap {
    state
        .and_then(|n| d.state_snap(n))
        .unwrap_or_else(|| d.snap())
}

/// 基本（None）か状態の系の値（[`SysSnap`] の JSON）。状態が変えていない値は基本の値
pub fn sys_values(p: &Project, state: Option<&str>) -> Value {
    serde_json::to_value(snap(&sys_doc(p), state)).unwrap_or_default()
}
