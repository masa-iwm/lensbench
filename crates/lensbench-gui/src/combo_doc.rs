//! 組合せ（GUI が持つ文書）と、カタログから足す位置。カタログのパネルは一覧だけを持ち、
//! 組合せは [`crate::app`] の Core が持つ

use crate::catalog::{pick_from, LensRow, RowKind};
use crate::combo::MechExt;
use crate::view_cache::ViewCache;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::prelude::*;
use lensbench_gui_base::i18n::{tr, trf};
/// 文書の写し: 正と見え方（前の文書に戻す `Core::back_to_doc`・元に戻すの段・保存した文書・系を組んだ文書）
#[derive(Clone)]
pub(crate) struct DocMark {
    pub truth: lensbench_project::Project,
    pub view: lensbench_docedit::gui_view::GuiView,
}

impl Default for DocMark {
    /// 空の文書
    fn default() -> Self {
        DocMark::empty()
    }
}

impl DocMark {
    /// 保存するプロジェクト: 正と見え方（`gui.view`、空なら書かない）
    pub(crate) fn file(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(&self.truth).unwrap_or_default();
        let view = self.view.to_map();
        if !view.is_empty() && v.is_object() {
            v["gui"] = serde_json::json!({ "view": view });
        }
        v
    }

    /// 保存するプロジェクトの形 v（[`DocMark::file`]）の写し
    pub(crate) fn of_file(v: &serde_json::Value) -> Result<DocMark, String> {
        let mut p =
            lensbench_project::Project::from_json(&v.to_string()).map_err(|e| e.to_string())?;
        let view = p
            .gui
            .take()
            .and_then(|g| {
                g.get("view")
                    .and_then(serde_json::Value::as_object)
                    .map(lensbench_docedit::gui_view::GuiView::from_map)
            })
            .unwrap_or_default();
        Ok(DocMark { truth: p, view })
    }

    /// 写しの見え方
    pub(crate) fn view(&self) -> &lensbench_docedit::gui_view::GuiView {
        &self.view
    }

    /// 空の文書（[`lensbench_docedit::doc_open::empty`]、見え方は既定）の写し
    pub(crate) fn empty() -> DocMark {
        DocMark {
            truth: lensbench_docedit::doc_open::empty(),
            view: Default::default(),
        }
    }

    /// 保存するプロジェクトの形 v の写し。読めなければ空の文書（作業の保存が壊れていても起動する）
    pub(crate) fn of_stored(v: serde_json::Value) -> DocMark {
        DocMark::of_file(&v).unwrap_or_else(|_| DocMark::empty())
    }

    /// 写しの中のファイルのパスを f で書き換える（ポータブルの作業の保存の相対パス）。膜ファイルの名前は検索
    /// フォルダから引くので変えない。`%`・`$` で始まる名前（フォルダの印）と空の名前もそのまま
    pub(crate) fn map_paths(&mut self, f: &dyn Fn(&str) -> String) {
        let g = |p: &str| {
            if p.is_empty() || p.starts_with(['%', '$']) {
                p.to_string()
            } else {
                f(p)
            }
        };
        let map =
            |v: &mut serde_json::Value| lensbench_project::doc_ops::map_paths(v, &g, &|_| false);
        let mut v = serde_json::to_value(&self.truth).unwrap_or_default();
        map(&mut v);
        if let Ok(q) = serde_json::from_value(v) {
            self.truth = q;
        }
    }
}

/// 作業の保存（`Session`）の文書: 保存するプロジェクトの形（[`DocMark::file`]）で書き、読む
pub(crate) mod stored_mark {
    use super::DocMark;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(crate) fn serialize<S: Serializer>(m: &DocMark, s: S) -> Result<S::Ok, S::Error> {
        m.file().serialize(s)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DocMark, D::Error> {
        Ok(DocMark::of_stored(serde_json::Value::deserialize(d)?))
    }

    /// [`stored_mark`] の Option 版
    pub(crate) mod opt {
        use super::*;

        pub(crate) fn serialize<S: Serializer>(
            m: &Option<DocMark>,
            s: S,
        ) -> Result<S::Ok, S::Error> {
            m.as_ref().map(DocMark::file).serialize(s)
        }

        pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
            d: D,
        ) -> Result<Option<DocMark>, D::Error> {
            Ok(Option::<serde_json::Value>::deserialize(d)?.map(DocMark::of_stored))
        }
    }
}

/// 文書（正と見え方）と、カタログから足すときの位置
pub(crate) struct ComboDoc {
    /// 足す玉をこの要素の直後へ（組合せの図で選んでいる要素。無ければ後ろ）
    pub insert_after: Option<usize>,
    /// 最後に玉を足した: 系ができたら像面を近軸の焦点へ動かす
    pub refocus: bool,
    /// 文書の版。文書を置くたび（[`ComboDoc::set_doc`]）に 1 つ進める（写しと同じかは版で見て、毎フレーム文書を
    /// 丸ごと比べない）
    pub rev: u64,
    /// 文書の行（版が進んだら作り直す、[`ComboDoc::view`]）
    pub views: ViewCache,
    /// 文書の正（型つきのプロジェクト）
    truth: lensbench_project::Project,
    /// 見え方（ロック・今の状態・表のコメント行と行の順・状態だけの値の印）
    gui_view: lensbench_docedit::gui_view::GuiView,
    /// 数えた版と [`ComboDoc::census`]（毎画面数え直さない）
    census_at: std::cell::Cell<Option<(u64, [usize; 3])>>,
    /// 品のストロークを入れた範囲と、作った版・カタログ（[`ComboDoc::ranges`]。毎画面引き直さない）
    ranges_at: std::cell::RefCell<Option<RangesAt>>,
    /// 当てた操作のうち、パネルの設定の変数の名前を付け替えるもの（id の変更・面の番号の付け替え）。
    /// `Core::follow_names` が取り出してパネルに当てる
    pub renames: Vec<lensbench_project::doc_ops::DocOp>,
    /// renames を積み始める前の正（パネルの名前の段の前の側）
    pub renames_from: Option<lensbench_project::Project>,
}

impl Default for ComboDoc {
    /// 空の文書
    fn default() -> Self {
        let mut d = ComboDoc::blank();
        d.clear();
        d
    }
}

/// 文書の写し（最後に系を作った・保存した文書）と、今の文書と比べた版とその答え。版が同じ間は比べ直さない
#[derive(Default)]
pub(crate) struct Snap {
    mark: Option<DocMark>,
    /// 写したときの文書の版（[`Snap::of_mark`] の写しは分からない）
    pub rev: Option<u64>,
    /// 今の文書と比べた版と、そのときの答え
    seen_at: std::cell::Cell<Option<(u64, bool)>>,
}

impl Snap {
    /// 文書 doc の今の写し
    pub(crate) fn of(doc: &ComboDoc) -> Snap {
        Snap {
            mark: Some(doc.mark_ref()),
            rev: Some(doc.rev),
            seen_at: std::cell::Cell::new(Some((doc.rev, true))),
        }
    }

    /// 別の文書の写し m（今の文書の版と比べた答えは覚えていない。版はほかの文書のものと重なりうる）
    pub(crate) fn of_mark(m: DocMark) -> Snap {
        Snap {
            mark: Some(m),
            rev: None,
            seen_at: Default::default(),
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        self.mark.is_none()
    }

    /// 写した文書
    pub(crate) fn get(&self) -> Option<&DocMark> {
        self.mark.as_ref()
    }

    /// doc の今の文書と同じか（正と見え方）。比べた版のままなら前の答えを返す
    pub(crate) fn same(&self, doc: &ComboDoc) -> bool {
        if let Some((rev, same)) = self.seen_at.get() {
            if rev == doc.rev {
                return same;
            }
        }
        let same = self.mark.as_ref().is_some_and(|m| doc.is_at(m));
        self.seen_at.set(Some((doc.rev, same)));
        same
    }
}

impl ComboDoc {
    /// 何も置いていない文書（置く前だけ）
    fn blank() -> Self {
        ComboDoc {
            insert_after: None,
            refocus: false,
            rev: 0,
            views: ViewCache::default(),
            truth: lensbench_docedit::doc_open::empty(),
            gui_view: Default::default(),
            census_at: Default::default(),
            ranges_at: Default::default(),
            renames: Vec::new(),
            renames_from: None,
        }
    }

    /// 文書を空の文書（[`lensbench_docedit::doc_open::empty`]、見え方は既定）にする
    pub(crate) fn clear(&mut self) {
        self.put_doc(lensbench_docedit::doc_open::empty(), &Default::default())
            .expect("the empty document");
    }

    /// 別の文書 m を開いた: 前の文書との差を操作にしない
    pub(crate) fn open(&mut self, m: DocMark) -> Result<(), String> {
        self.put_mark(m)
    }

    /// 文書の正の JSON
    pub(crate) fn project(&mut self) -> serde_json::Value {
        self.sync();
        self.project_now()
    }

    /// [`ComboDoc::project`]（前の [`ComboDoc::sync`] のまま）
    pub(crate) fn project_now(&self) -> serde_json::Value {
        serde_json::to_value(&self.truth).unwrap_or_default()
    }

    /// 保存するプロジェクト: 文書の正と見え方（`gui.view`、空なら書かない）
    pub(crate) fn project_file(&mut self) -> serde_json::Value {
        self.sync();
        self.mark_ref().file()
    }

    /// 写し m の文書（作業の保存から戻す）。見え方を当てられなければ空の文書（作業の保存が壊れていても起動する）
    pub(crate) fn of_mark(m: DocMark) -> Self {
        let mut d = ComboDoc::default();
        let _ = d.put_mark(m);
        d
    }

    /// 系の名前
    pub(crate) fn name(&self) -> &str {
        &self.truth.name
    }

    /// 文書の正の写し
    pub(crate) fn truth(&mut self) -> lensbench_project::Project {
        self.sync();
        self.truth.clone()
    }

    /// 文書の正を借りる（前の [`ComboDoc::sync`] のもの。毎画面描く窓が写さずに読む）
    pub(crate) fn truth_ref(&self) -> &lensbench_project::Project {
        &self.truth
    }

    /// 動かす量の範囲（文書の正の `ranges`。ステージの品を引く範囲は、最後に読んだカタログで品のストロークを
    /// 入れたもの。品が引けなければその範囲は限りなし）。毎フレーム描く表から呼ぶので、版とカタログが同じ間は作り直さない
    pub(crate) fn ranges(&self) -> std::rc::Rc<Vec<lensbench_project::ranges::Range>> {
        let cat = lensbench_project::Registered::last();
        let same = |r: &&RangesAt| {
            r.rev == self.rev
                && match (&r.cat, &cat) {
                    (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                }
        };
        if let Some(r) = self.ranges_at.borrow().as_ref().filter(same) {
            return r.ranges.clone();
        }
        let ranges = std::rc::Rc::new(stage_ranges(&self.truth, cat.as_deref()));
        *self.ranges_at.borrow_mut() = Some(RangesAt {
            rev: self.rev,
            cat,
            ranges: ranges.clone(),
        });
        ranges
    }

    /// マルチコンフィグの表が読む文書（文書の正と、状態を当てた写し）
    pub(crate) fn mc_doc(&self) -> std::rc::Rc<crate::state_table::McDoc> {
        let (t, v) = (&self.truth, &self.gui_view);
        self.views.mc(self.rev, || {
            crate::state_table::McDoc::of(t, v.state.as_deref(), &v.sys_own).with_view(v)
        })
    }

    /// 今の文書に戻すための写し（[`DocMark`]）
    pub(crate) fn mark(&mut self) -> DocMark {
        self.sync();
        self.mark_ref()
    }

    /// [`ComboDoc::mark`]（前の [`ComboDoc::sync`] のまま）
    pub(crate) fn mark_ref(&self) -> DocMark {
        DocMark {
            truth: self.truth.clone(),
            view: self.gui_view.clone(),
        }
    }

    /// 今の文書が写し m と同じ（正と見え方）
    pub(crate) fn is_at(&self, m: &DocMark) -> bool {
        m.truth == self.truth && m.view == self.gui_view
    }

    /// 文書を写し m にする
    pub(crate) fn put_mark(&mut self, m: DocMark) -> Result<(), String> {
        self.put_doc(m.truth, &m.view)
    }

    /// 文書の要素・状態・面の上書きと面の操作の数（消す操作の後に戻し方を出す）
    pub(crate) fn census(&self) -> [usize; 3] {
        fn walk(bs: &[lensbench_project::Block], top: bool, n: &mut [usize; 3]) {
            use lensbench_project::Block;
            for (i, b) in bs.iter().enumerate() {
                let ty = b.type_name();
                let lead = top && i == 0 && ty == "stop" && b.id().is_empty();
                // 要素だけ（空気・群・検出器・系の入射の絞りは数えない）
                if lensbench_docedit::beam_doc::ELEMS.contains(&ty) && !lead {
                    n[0] += 1;
                    if let Some(f) = b.faces() {
                        n[2] += f.surface_edits.len() + f.surface_ops.len();
                    }
                }
                match b {
                    Block::Group { blocks, .. } => walk(blocks, false, n),
                    Block::Splitter { spec, .. } => {
                        for arm in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            walk(arm, false, n);
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some((rev, n)) = self.census_at.get() {
            if rev == self.rev {
                return n;
            }
        }
        let p = &self.truth;
        let mut n = [0, p.states.len(), 0];
        walk(&p.blocks, true, &mut n);
        self.census_at.set(Some((self.rev, n)));
        n
    }

    /// 見え方（保存の `gui.view`）
    pub(crate) fn gui_view(&self) -> &lensbench_docedit::gui_view::GuiView {
        &self.gui_view
    }

    /// 文書の行（今の正から。版が前に作ったときと同じなら作り直さない）
    pub(crate) fn view(&self) -> std::rc::Rc<DocView> {
        self.views.get(&self.truth, &self.gui_view)
    }

    /// 構造の木の行（版が前に作ったときと同じなら作り直さない）
    pub(crate) fn tree(&self) -> std::rc::Rc<lensbench_docedit::tree::Tree> {
        self.views.tree(&self.truth, &self.gui_view)
    }

    /// 組合せの窓が読む文書（正・見え方と行 rows＝[`ComboDoc::view`]）
    pub(crate) fn win<'a>(&'a self, rows: &'a DocView) -> crate::combo::Win<'a> {
        crate::combo::Win {
            p: &self.truth,
            v: &self.gui_view,
            rows,
        }
    }

    /// 文書を正 truth と見え方 view にする。版を進め、画面の行も正から作る
    fn set_doc(
        &mut self,
        truth: lensbench_project::Project,
        view: lensbench_docedit::gui_view::GuiView,
    ) {
        self.gui_view = view;
        self.rev += 1;
        self.truth = truth;
        let v = &self.gui_view;
        let x = lensbench_docedit::doc_view::DocView::build(&self.truth, v.shown(), v);
        self.views.put(self.rev, x);
        self.views.set_rev(self.rev);
    }

    /// 文書の操作を正に当てる。見え方は view（元に戻すの段・窓が決めた見え方）か、無ければ今の見え方を操作に
    /// 合わせたもの（[`lensbench_docedit::gui_view::GuiView::apply_with`]）
    pub(crate) fn apply_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        view: Option<&lensbench_docedit::gui_view::GuiView>,
    ) -> Result<(), String> {
        use lensbench_project::doc_ops::DocOp;
        let renames: Vec<DocOp> = ops
            .iter()
            .filter(|o| {
                matches!(
                    o,
                    DocOp::RenameBlock { .. }
                        | DocOp::RenumberSurfaces {
                            coordbrk: false,
                            ..
                        }
                )
            })
            .cloned()
            .collect();
        let t = self.truth();
        let from = (!renames.is_empty() && self.renames_from.is_none()).then(|| t.clone());
        let (q, v) = match view {
            Some(v) => v.apply_with(t, ops, false)?,
            None => self.gui_view.apply_with(t, ops, true)?,
        };
        self.set_doc(q, v);
        if from.is_some() {
            self.renames_from = from;
        }
        self.renames.extend(renames);
        Ok(())
    }

    /// 文書を丸ごと q と見え方 view にする（元に戻すの段で、差の操作にできない側）
    pub(crate) fn put_doc(
        &mut self,
        q: lensbench_project::Project,
        view: &lensbench_docedit::gui_view::GuiView,
    ) -> Result<(), String> {
        let (q, v) = view.apply_with(q, &[], false)?;
        self.set_doc(q, v);
        Ok(())
    }

    /// 画面ごとに 1 回呼ぶ: 画面の行の覚えを今の版にする。文書は置くとき（[`ComboDoc::set_doc`]）にだけ変わるので、
    /// ここでは比べない
    pub(crate) fn sync(&mut self) {
        self.views.set_rev(self.rev);
    }

    /// 試験だけ: 正の写しを f で書き換え、今の正との差の操作にして当てる（見え方は操作に合わせる）。差が操作に
    /// できない・当たらないなら panic
    #[cfg(test)]
    pub(crate) fn edit_truth(&mut self, f: impl FnOnce(&mut lensbench_project::Project)) {
        let t = self.truth();
        let mut d = t.clone();
        f(&mut d);
        let ops = lensbench_project::doc_ops::diff(&t, &d).unwrap_or_else(|e| panic!("{e}"));
        self.apply_ops(&ops, None).unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: 今の文書の写し（書き換えて差を送る・前と比べる）
    #[cfg(test)]
    pub(crate) fn copy(&self) -> ComboDoc {
        ComboDoc::of_mark(self.mark_ref())
    }

    /// 試験だけ: 見え方を f で変える
    #[cfg(test)]
    pub(crate) fn edit_view(&mut self, f: impl FnOnce(&mut lensbench_docedit::gui_view::GuiView)) {
        let mut v = self.gui_view.clone();
        f(&mut v);
        self.apply_ops(&[], Some(&v))
            .unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: 並びの要素の読み口（id の順）
    #[cfg(test)]
    pub(crate) fn picks(&self) -> Vec<crate::combo::Block> {
        let t = self.truth_ref();
        let ids = self.view().ids();
        ids.iter()
            .filter_map(|id| lensbench_docedit::doc_edit::pick_in(t, id))
            .collect()
    }

    /// 試験だけ: 前の絞りの径（開口が EPD なら入射瞳径）
    #[cfg(test)]
    pub(crate) fn lead_dia(&self) -> f64 {
        let v = self.view();
        2.0 * self.win(&v).lead_semi()
    }

    /// 試験だけ: 前の絞りの径を d に（開口が EPD なら入射瞳径、文書の操作で）
    #[cfg(test)]
    pub(crate) fn set_lead_dia(&mut self, d: f64) {
        use lensbench_core::system::ApertureKind;
        self.edit_truth(|p| match (&p.aperture.kind, p.blocks.first_mut()) {
            (ApertureKind::Epd, _) => p.aperture.value = d,
            (_, Some(lensbench_project::Block::Stop { semi, .. })) => *semi = d / 2.0,
            _ => panic!("no lead stop"),
        });
    }

    /// 試験だけ: 前の絞りから最初の要素までの間隔を t に（図の寸法と同じ操作で）
    #[cfg(test)]
    pub(crate) fn set_stop_gap(&mut self, t: f64) {
        use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
        let p = self.truth();
        let st = self.gui_view.state.clone();
        let ops = fig_ops(&p, st.as_deref(), &FigEdit::Gap { k: None, t })
            .expect("a stop gap")
            .unwrap_or_else(|e| panic!("{e}"));
        self.apply_ops(&ops, None).unwrap_or_else(|e| panic!("{e}"));
    }

    /// 試験だけ: プロジェクトの JSON v を開いた文書（GUI が開くのと同じ [`crate::app::doc_file::opened`]、見え方は
    /// `gui.view`）。work は相対パスの元。開けなければ panic
    #[cfg(test)]
    pub(crate) fn of_json(v: &serde_json::Value, work: &std::path::Path) -> Self {
        let m = crate::app::doc_file::opened(v, work, None).unwrap_or_else(|e| panic!("{e}"));
        let mut d = ComboDoc::blank();
        d.open(m).unwrap_or_else(|e| panic!("{e}"));
        d
    }

    /// 素子 `lens` に合わせて機構部品を足す編集: 組合せにその素子があれば、そこに置いて保持する
    pub(crate) fn add_mech_for(
        &self,
        mech: &LensRow,
        lens: &LensRow,
        lenses: &[LensRow],
    ) -> CatEdit {
        let view = self.view();
        let same = |k: usize| view.catalog_part(k) == Some((&lens.vendor, &lens.part));
        // 同じ玉が 2 つ以上あれば、選んでいる方を優先
        let k = self
            .insert_after
            .filter(|&k| same(k))
            .or_else(|| (0..view.len()).find(|&k| same(k)));
        self.add_row_at(k.or(self.insert_after), mech, lenses)
    }

    /// カタログの行を足す編集（未完の品は呼び手が除く）。`lenses` は機構部品が保持する玉を探す一覧
    pub(crate) fn add_row(&self, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        self.add_row_at(self.insert_after, r, lenses)
    }

    /// [`ComboDoc::add_row`] の、選んでいる要素を after とした形
    fn add_row_at(&self, after: Option<usize>, r: &LensRow, lenses: &[LensRow]) -> CatEdit {
        use lensbench_docedit::fig_edit::FigEdit;
        // 機構部品は要素の並びでなく「機構部品」へ（選んでいる要素に置く）
        if r.kind == RowKind::Mech {
            let ids = self.view().ids();
            let at = after
                .and_then(|k| ids.get(k).cloned())
                .or_else(|| ids.iter().find(|x| !x.is_empty()).cloned())
                .unwrap_or_default();
            // 名前は文書の中で別々に（つなぐ相手を名前で選ぶので）
            let mut ms = self.mechanics();
            let mut name = r.part.clone();
            let mut n = 2;
            while ms.iter().any(|m| m.name == name) {
                name = format!("{} {n}", r.part);
                n += 1;
            }
            // 置く要素がカタログの玉で、その径が部品の保持径に入るなら、その玉を保持して座に合わせる
            let view = self.view();
            let held = ids
                .iter()
                .position(|x| !at.is_empty() && *x == at)
                .and_then(|k| view.catalog_part(k))
                .and_then(|(vendor, part)| {
                    lenses
                        .iter()
                        .find(|l| l.vendor == vendor && l.part == part && l.kind != RowKind::Mech)
                })
                .is_some_and(|l| lensbench_catalog::spec::fits_row(&r.raw, l.diameter));
            // 登録されたカタログの品をメーカーと型番で（パスを書かない）
            let mut m = lensbench_docedit::elem::mech::new_mech(&name, &r.vendor, "", &r.part);
            m.holds = if held { vec![at.clone()] } else { Vec::new() };
            m.seat = held;
            m.set_on(&at, 0);
            ms.push(m);
            return CatEdit::Mechanics(ms);
        }
        let view = self.view();
        let n = view.len();
        let at = after.map_or(n, |k| k + 1);
        let (pick, air, lock) = pick_from(r);
        let mut edits = Vec::new();
        // 最後に足す: 前の最後の要素の後（像面までだった空気）は小さな間隔にし、足した玉の後の空気は系ができたら
        // 近軸の焦点まで（2 枚目で像面が遠くに残って像が崩れない）。間に入れるときは前の空気を半分ずつ分ける
        let last = at >= n && n > 0;
        if last {
            let air_after = view.air(n - 1).is_some();
            if air_after {
                edits.push(FigEdit::Gap {
                    k: Some(n - 1),
                    t: 5.0,
                });
            }
        }
        edits.push(FigEdit::Insert {
            at,
            pick: Box::new(pick),
            air,
            split: !last,
            lock,
        });
        CatEdit::Fig {
            edits,
            refocus: last || n == 0,
        }
    }
}

/// カタログの編集の文書の操作、足した要素の id（選ぶ）、中身をロックする要素の id（[`ComboDoc::cat_ops`]）
pub(crate) type CatOps = (
    Vec<lensbench_project::doc_ops::DocOp>,
    Option<String>,
    Vec<String>,
);

/// カタログのパネルから組合せへの編集（GUI が文書の操作にして当てる、`Core::apply_cat`）
#[derive(Clone, Debug)]
pub(crate) enum CatEdit {
    /// 図の編集（玉を足す）。refocus なら系ができたら像面を近軸の焦点へ動かす
    Fig {
        edits: Vec<lensbench_docedit::fig_edit::FigEdit>,
        refocus: bool,
    },
    /// 機構部品の並び（足した・差し替えた後）
    Mechanics(Vec<crate::combo::MechPlacement>),
    /// 経路の k 番目の要素を pick に差し替える（id が空なら品の型番から付け直す）
    Replace(usize, Box<crate::combo::Block>),
}

impl ComboDoc {
    /// 経路の k 番目の玉をカタログの玉の行 `r` に差し替える編集（id・前後の間隔・反転・群は残す）と、状態の行に
    /// 出す文
    pub(crate) fn replace_row(&self, k: usize, r: &LensRow) -> Result<(String, CatEdit), String> {
        let old = self
            .pick_at(k)
            .filter(|p| p.is_lens_like())
            .ok_or_else(|| tr("Only a lens can be replaced with a catalog lens").to_string())?;
        let (new, ..) = pick_from(r);
        if !new.is_lens_like() || r.kind != RowKind::Lens {
            return Err(tr("Only a catalog lens can replace a lens").into());
        }
        let label = old.label();
        let p = old.replaced_by(new);
        let msg = trf("Replaced {} with {}", &[&label, &p.label()]);
        Ok((msg, CatEdit::Replace(k, Box::new(p))))
    }

    /// 機構部品 `name` の品をカタログの行 `r`（機構部品）に差し替える編集（置く所・保持・座・つなぎ・反転は残す）
    pub(crate) fn replace_mech(
        &self,
        name: &str,
        r: &LensRow,
    ) -> Result<(String, CatEdit), String> {
        if r.kind != RowKind::Mech {
            return Err(tr("Only a mechanical part can replace a mechanical part").into());
        }
        let Some(cat) = r.source.clone() else {
            return Err(trf("{} has no catalog file", &[&r.part]));
        };
        let mut ms = self.mechanics();
        let m = ms
            .iter_mut()
            .find(|m| m.name == name)
            .ok_or_else(|| trf("No mechanical part {}", &[&name]))?;
        let msg = trf(
            "Replaced {} with {}",
            &[&format!("{name} ({})", m.item()), &r.part],
        );
        let vendor = m.vendor().to_string();
        m.set_part(&vendor, &cat, &r.part);
        Ok((msg, CatEdit::Mechanics(ms)))
    }

    /// 文書の機構部品の並び
    fn mechanics(&self) -> Vec<crate::combo::MechPlacement> {
        self.truth.mechanics.clone()
    }

    /// 経路の k 番目の要素（文書の基本のブロックと後の空気から。状態は当てない）
    fn pick_at(&self, k: usize) -> Option<crate::combo::Block> {
        let id = self.view().span_ids().get(k).cloned()?;
        lensbench_docedit::doc_edit::pick_in(&self.truth, &id)
    }

    /// カタログの編集 e の文書の操作（今の正に当てる形）、足した要素の id（当てた後に選ぶ）と、当てた後に中身を
    /// ロックする要素の id（カタログの玉、見え方）。玉を足すのは図の編集（[`lensbench_docedit::fig_edit::fig_ops`] を
    /// 当てた文書に順に積む）、機構部品は並びの差、差し替えは要素のブロックの置き換え（`replace_block`、id を型番から
    /// 付け直すなら `rename_block`）。操作にできない形は断る
    pub(crate) fn cat_ops(&self, e: &CatEdit) -> Result<CatOps, String> {
        use lensbench_docedit::fig_edit::{fig_ops, new_id, FigEdit};
        use lensbench_project::doc_ops::{apply, diff, DocOp};
        let cant = || tr("This value cannot be changed here").to_string();
        let t = &self.truth;
        match e {
            CatEdit::Fig { edits, .. } => {
                let st = self.gui_view.state.as_deref();
                let sel = edits.iter().find_map(|e| match e {
                    FigEdit::Insert { pick, .. } => Some(new_id(t, pick)),
                    _ => None,
                });
                let (mut d, mut all, mut locks) = (
                    self.gui_view.on_path(t).into_owned(),
                    Vec::new(),
                    Vec::new(),
                );
                for e in edits {
                    if let FigEdit::Insert {
                        pick, lock: true, ..
                    } = e
                    {
                        locks.push(new_id(&d, pick));
                    }
                    let ops = fig_ops(&d, st, e).ok_or_else(cant)??;
                    d = apply(&d, &ops)?;
                    all.extend(ops);
                }
                Ok((all, sel, locks))
            }
            CatEdit::Mechanics(ms) => {
                let mut d = t.clone();
                d.mechanics.clone_from(ms);
                Ok((diff(t, &d)?, None, Vec::new()))
            }
            CatEdit::Replace(k, p) => {
                // id の無い要素（開いた文書の要素はいつも id を持つ）は断る
                let id = self.view().span_ids().get(*k).cloned().unwrap_or_default();
                if id.is_empty() {
                    return Err(cant());
                }
                let mut ops = vec![DocOp::ReplaceBlock {
                    block: id.clone(),
                    with: Box::new(p.out_block(&id)),
                }];
                // 型番を id にしていた玉は、新しい品の型番（使われていれば `型番#2`…）に付け直す
                if p.id().is_empty() && lensbench_docedit::fig_edit::part_id(&p.part_no()) != id {
                    let d = apply(t, &ops)?;
                    let to = new_id(&d, p);
                    if to != id {
                        ops.push(DocOp::RenameBlock {
                            block: id.clone(),
                            to,
                        });
                    }
                }
                // 差し替えた先はカタログの玉なので中身をロックする（位置のロックは元のまま。見え方は操作の前に当てる
                // ので前の id で、付け直した id に付いていく）
                Ok((ops, None, vec![id]))
            }
        }
    }

    /// 試験だけ: カタログの編集 e を文書の操作で当てる（GUI と同じ操作、[`ComboDoc::cat_ops`]）。足した要素を選ぶ
    /// （続けて足すとその後ろへ）。当てられなければ panic
    #[cfg(test)]
    pub(crate) fn apply_cat(&mut self, e: CatEdit) {
        let (ops, sel, locks) = self.cat_ops(&e).unwrap_or_else(|e| panic!("{e}"));
        let v = self.gui_view.locking(&locks);
        self.apply_ops(&ops, Some(&v))
            .unwrap_or_else(|e| panic!("{e}"));
        if let Some(k) = sel.and_then(|id| self.view().ids().iter().position(|x| *x == id)) {
            self.insert_after = Some(k);
        }
        if let CatEdit::Fig { refocus: true, .. } = e {
            self.refocus = true;
        }
    }
}

/// [`ComboDoc::ranges`] の覚え: 作った版と、そのときのカタログ（持っておき、同じものかを比べる）
struct RangesAt {
    rev: u64,
    cat: Option<std::sync::Arc<lensbench_project::Registered>>,
    ranges: std::rc::Rc<Vec<lensbench_project::ranges::Range>>,
}

/// p の範囲の、ステージの品を引く範囲にカタログ cat の品のストロークを入れたもの（[`ComboDoc::ranges`]）。品が
/// 引けなければ書いた側だけ（ステージの誤りは解析の range-check が出す）
pub(crate) fn stage_ranges(
    p: &lensbench_project::Project,
    cat: Option<&lensbench_project::Registered>,
) -> Vec<lensbench_project::ranges::Range> {
    if !p.has_stage_ranges() {
        return p.ranges.clone();
    }
    let mut q = p.clone();
    if cat.is_some_and(|c| q.resolve_stage_ranges(c).is_ok()) {
        return q.ranges;
    }
    p.ranges
        .iter()
        .map(|r| lensbench_project::ranges::Range {
            stage: None,
            center: None,
            ..r.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combo::{lens_doc, test_doc, test_lens};
    use serde_json::json;

    /// 文書 p（見え方は既定）
    fn doc_of(p: lensbench_project::Project) -> ComboDoc {
        let mut d = ComboDoc::default();
        d.put_doc(p, &Default::default()).unwrap();
        d
    }

    /// 要素 id のブロックの JSON
    fn block(d: &ComboDoc, id: &str) -> serde_json::Value {
        let b = lensbench_project::doc_ops::find_block(&d.truth_ref().blocks, id);
        serde_json::to_value(b.expect("block")).unwrap()
    }

    /// 空の文書: 要素も状態も無く、見え方は既定。保存の形は空の文書の形
    #[test]
    fn the_empty_document_is_empty() {
        let mut d = ComboDoc::default();
        assert!(d.view().is_empty());
        assert_eq!(d.census(), [0; 3]);
        assert!(*d.gui_view() == lensbench_docedit::gui_view::GuiView::default());
        let want = serde_json::to_value(lensbench_docedit::doc_open::empty()).unwrap();
        assert_eq!(d.project_file(), want);
    }

    /// 基本の面の上書きを変えると、正の状態の並びの受け継いだ項目も付いていく（状態で変えた項目は残る）
    #[test]
    fn base_edits_follow_into_the_states_of_the_truth() {
        let mut l = test_lens("L1");
        l["surface_edits"] = json!([{"surface": 0, "set": {"conic": -0.5}}]);
        let mut v = serde_json::to_value(test_doc(
            json!({"type": "epd", "value": 5.0}),
            vec![l, json!({"type": "air", "t": 5.0})],
        ))
        .unwrap();
        v["states"] = json!([{"name": "S", "set": {"L1": {"surface_edits": [
            {"surface": 0, "set": {"conic": -0.5, "radius": 40.0}}]}}}]);
        let mut d = ComboDoc::of_json(&v, std::path::Path::new(""));
        // 面の表・要素の欄と同じ、ブロックの欄の書き換え
        let ops = [lensbench_project::doc_ops::DocOp::SetBlock {
            block: "L1".into(),
            fields: json!({"surface_edits": [{"surface": 0, "set": {"conic": -1.0}}]})
                .as_object()
                .unwrap()
                .clone(),
        }];
        d.apply_ops(&ops, None).unwrap();
        let t = serde_json::to_value(d.truth()).unwrap();
        let es = &t["states"][0]["set"]["L1"]["surface_edits"];
        assert_eq!(
            es,
            &json!([{"surface": 0, "set": {"conic": -1.0, "radius": 40.0}}])
        );
    }

    /// 正のブロックの id は変わらない: 前に要素を足しても後の要素の id はずれず、状態の値も同じブロックに付いたまま。
    /// カタログの玉の型番を替えると、id が前の型番なら新しい型番への id の変更になる
    #[test]
    fn ids_in_the_truth_stay() {
        use lensbench_docedit::fig_edit::FigEdit;
        let mut v = serde_json::to_value(test_doc(
            json!({"type": "epd", "value": 5.0}),
            vec![
                test_lens("L1"),
                json!({"type": "air", "id": "A1", "t": 5.0}),
            ],
        ))
        .unwrap();
        v["states"] = json!([{"name": "S", "set": {"A1": {"t": 7.0}}}]);
        let mut d = ComboDoc::of_json(&v, std::path::Path::new(""));
        let set0 = serde_json::to_value(d.truth()).unwrap()["states"][0]["set"].clone();
        let pick = crate::combo::Block::new(crate::combo::ElemKind::Plate);
        d.apply_cat(CatEdit::Fig {
            edits: vec![FigEdit::Insert {
                at: 0,
                pick: Box::new(pick),
                air: 5.0,
                split: true,
                lock: false,
            }],
            refocus: false,
        });
        let ids = d.view().ids();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[1], "L1", "{ids:?}");
        let t1 = serde_json::to_value(d.truth()).unwrap();
        assert_eq!(t1["states"][0]["set"], set0);
        // 型番の差し替え
        let row = |part: &str| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl: 50.0,
            diameter: 25.4,
            thickness: 3.0,
            ..Default::default()
        };
        d.insert_after = None;
        let e = d.add_row(&row("AAA"), &[]);
        d.apply_cat(e);
        let t2 = serde_json::to_value(d.truth()).unwrap();
        assert!(t2.to_string().contains("\"id\":\"AAA\""), "{t2}");
        let k = d.view().len() - 1;
        let (_, e) = d.replace_row(k, &row("BBB")).unwrap();
        d.apply_cat(e);
        let t3 = serde_json::to_value(d.truth()).unwrap();
        assert!(t3.to_string().contains("\"id\":\"BBB\""), "{t3}");
        assert!(!t3.to_string().contains("\"id\":\"AAA\""), "{t3}");
    }

    /// カタログの玉は足すと中身がロックされ（見え方）、差し替えた先もロック（位置のロックは元のまま）。カタログでない
    /// 要素はロックしない
    #[test]
    fn catalog_lenses_come_locked() {
        use lensbench_docedit::fig_edit::FigEdit;
        let row = |part: &str| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl: 50.0,
            diameter: 25.4,
            thickness: 3.0,
            ..Default::default()
        };
        let mut d = ComboDoc::default();
        let e = d.add_row(&row("AAA"), &[]);
        d.apply_cat(e);
        assert!(d.gui_view().is_locked("AAA"), "{:?}", d.gui_view());
        assert!(!d.gui_view().place_locked("AAA"));
        // 中身のロックを外し位置だけロックして差し替えると、中身はロックし位置のロックは残る
        let mut v = d.gui_view().clone();
        v.set_lock("AAA", false, true);
        d.apply_ops(&[], Some(&v)).unwrap();
        let (_, e) = d.replace_row(0, &row("BBB")).unwrap();
        d.apply_cat(e);
        assert!(d.gui_view().is_locked("BBB"), "{:?}", d.gui_view());
        assert!(d.gui_view().place_locked("BBB"));
        assert!(!d.gui_view().is_locked("AAA"));
        d.apply_cat(CatEdit::Fig {
            edits: vec![FigEdit::Insert {
                at: 0,
                pick: Box::new(crate::combo::Block::new(crate::combo::ElemKind::Plate)),
                air: 5.0,
                split: true,
                lock: false,
            }],
            refocus: false,
        });
        assert_eq!(d.gui_view().locked, vec!["BBB".to_string()]);
    }

    /// 型番に `/`・`:` を含む品も、型番から付いた id（`-` に替えたもの）なら差し替えで新しい型番の id に付け直す
    #[test]
    fn swapping_renames_ids_made_from_part_numbers() {
        let row = |part: &str| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl: 50.0,
            diameter: 25.4,
            thickness: 3.0,
            ..Default::default()
        };
        let mut d = ComboDoc::default();
        let e = d.add_row(&row("AB/12"), &[]);
        d.apply_cat(e);
        assert_eq!(d.view().ids(), vec!["AB-12".to_string()]);
        let (_, e) = d.replace_row(0, &row("CD:3")).unwrap();
        d.apply_cat(e);
        assert_eq!(d.view().ids(), vec!["CD-3".to_string()]);
        let p = lensbench_docedit::doc_edit::pick_in(d.truth_ref(), "CD-3").unwrap();
        let q = p.replaced_by(crate::catalog::pick_from(&row("EF/4")).0);
        assert_eq!(q.id(), "", "the id is made again from the new part");
    }

    /// カタログの玉を最後に足すと、前の最後の玉の後（像面までだった空気）は 5 mm になり、像面は系ができたら近軸の
    /// 焦点へ（refocus）。1 枚目の後の空気は焦点距離のまま残らない（2 枚目で像面が遠くに残らない）
    #[test]
    fn adding_at_the_end_refocuses() {
        let row = |part: &str, efl: f64| LensRow {
            vendor: "V".into(),
            part: part.into(),
            efl,
            diameter: 25.4,
            thickness: 3.0,
            pieces: 1,
            ..Default::default()
        };
        let mut d = ComboDoc::default();
        let e = d.add_row(&row("A", 45.0), &[]);
        d.apply_cat(e);
        assert!(std::mem::take(&mut d.refocus));
        let e = d.add_row(&row("B", 100.0), &[]);
        d.apply_cat(e);
        assert!(d.refocus);
        assert_eq!(d.view().len(), 2);
        assert_eq!(d.view().air(0), Some(5.0));
    }

    /// P19 の L1（自作の玉）をカタログの玉に、tube を別の長さのチューブに差し替える。id・後の空気・保持・座・置く所は
    /// 残り、文書は手で書いたプロジェクト（L1 をカタログの品、tube の item を替えたもの）を開いたものと同じ
    #[test]
    fn replace_keeps_settings_and_matches_hand_written() {
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let ex = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let dir = ex.join("projects");
        let text = std::fs::read_to_string(dir.join("P19_tube_cage.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut d = ComboDoc::of_json(&v, &dir);
        // 長さ 50 のチューブを足したカタログ（試験ごとに別の名前）
        let tmp = std::env::temp_dir().join(format!("lensbench-replace-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut cat: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(ex.join("lenses/LBP/parts.json")).unwrap(),
        )
        .unwrap();
        let mut t50 = cat["items"]["TUBE-25-30"].clone();
        t50["mech"]["length"] = 50.into();
        t50["mech"]["bores"][0]["z1"] = 50.into();
        cat["items"]["TUBE-25-50"] = t50;
        let cat_path = tmp.join("parts.json");
        std::fs::write(&cat_path, cat.to_string()).unwrap();
        let cat_s = cat_path.display().to_string();

        let ids = d.view().ids();
        let k = ids.iter().position(|x| x == "L1").unwrap();
        let air = d.view().air(k);
        let lens = LensRow {
            vendor: "LB".into(),
            part: "SL-254-50".into(),
            source: Some(cat_s.clone().into()),
            kind: RowKind::Lens,
            efl: 50.0,
            diameter: 25.4,
            thickness: 5.0,
            pieces: 1,
            ..Default::default()
        };
        let (msg, e) = d.replace_row(k, &lens).unwrap();
        d.apply_cat(e);
        assert!(
            msg.starts_with("Replaced ") && msg.ends_with("LB SL-254-50"),
            "{msg}"
        );
        let b = block(&d, "L1");
        assert_eq!(
            (&b["type"], &b["source"]["user"]["item"], d.view().air(k)),
            (&json!("import"), &json!("SL-254-50"), air)
        );
        let tube = LensRow {
            part: "TUBE-25-50".into(),
            source: Some(cat_s.clone().into()),
            kind: RowKind::Mech,
            ..Default::default()
        };
        let (_, e) = d.replace_mech("tube", &tube).unwrap();
        d.apply_cat(e);
        // 機構部品でない行・玉でない要素は差し替えない
        assert!(d.replace_mech("tube", &lens).is_err());
        assert!(d.replace_mech("nope", &tube).is_err());
        let stop = ids.iter().position(|x| x == "stop").unwrap();
        assert!(d.replace_row(stop, &lens).is_err());

        let mut hand = v.clone();
        let b = hand["blocks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|b| b["id"] == "L1")
            .unwrap();
        *b = json!({ "type": "import", "id": "L1", "source": {"user": {"path": cat_s, "item": "SL-254-50"}} });
        hand["mechanics"][0]["source"] = json!({ "user": { "path": cat_s, "item": "TUBE-25-50" } });
        let want = ComboDoc::of_json(&hand, &dir);
        assert_eq!(d.project_now(), want.project_now());
        let m = &d.truth_ref().mechanics[0];
        assert_eq!((m.at(), m.holds.clone()), ("stop", vec!["L1".to_string()]));
        // 差し替えた文書で系ができる（保持する L1 はユーザーカタログの品になった）
        let f = tmp.join("p.json");
        std::fs::write(&f, d.project_now().to_string()).unwrap();
        let gd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let lay = lensbench_engine::Session::new().preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &json!({}),
        )
        .unwrap();
        assert_eq!(lay["mechs"].as_array().map(Vec::len), Some(2), "{lay}");
        std::fs::remove_dir_all(&tmp).ok();
    }

    /// 保存するプロジェクト（正と見え方）を開き直しても、作業の保存から戻しても同じ文書。例題全部で
    #[test]
    fn the_saved_file_opens_as_the_same_document() {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let dir = root.join("examples/projects");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let f = e.unwrap().path();
            if f.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            if crate::app::doc_file::opened(&v, &dir, None).is_err() {
                continue;
            }
            let mut d = ComboDoc::of_json(&v, &dir);
            let want = d.project_file();
            let mut again = ComboDoc::of_json(&want, &dir);
            assert_eq!(again.project_file(), want, "{f:?}");
            let mut back = ComboDoc::of_mark(DocMark::of_stored(want.clone()));
            assert_eq!(back.project_file(), want, "{f:?}");
            n += 1;
        }
        assert!(n > 20, "{n}");
    }

    /// 見え方は文書の操作に付いていく: id を変えた要素のロックは新しい id に、消した要素のロックは消え、名前を変えた
    /// 状態は今の状態のまま、消した状態は基本に、足した状態は今の状態に
    #[test]
    fn the_view_follows_the_operations() {
        use lensbench_project::doc_ops::DocOp;
        let mut d = doc_of(lens_doc(2.5, 2.0, &[5.0, 5.0]));
        let add = [DocOp::AddState {
            state: "S".into(),
            from: None,
            after: None,
        }];
        d.apply_ops(&add, None).unwrap();
        let ids = d.view().ids();
        let (a, b) = (ids[0].clone(), ids[1].clone());
        let mut v = d.gui_view().clone();
        v.set_lock(&a, true, true);
        v.set_lock(&b, true, false);
        v.state = Some("S".into());
        d.apply_ops(&[], Some(&v)).unwrap();
        let ops = [DocOp::RenameBlock {
            block: a.clone(),
            to: "X".into(),
        }];
        d.apply_ops(&ops, None).unwrap();
        let g = d.gui_view();
        assert!(
            g.is_locked("X") && g.place_locked("X") && !g.is_locked(&a),
            "{g:?}"
        );
        assert!(d.view().locked(0));
        let ops = [DocOp::RemoveBlock {
            block: b.clone(),
            air: true,
        }];
        d.apply_ops(&ops, None).unwrap();
        assert_eq!(d.gui_view().locked, vec!["X".to_string()]);
        let ops = [DocOp::RenameState {
            state: "S".into(),
            to: "T".into(),
        }];
        d.apply_ops(&ops, None).unwrap();
        assert_eq!(d.gui_view().state.as_deref(), Some("T"));
        let ops = [DocOp::AddState {
            state: "U".into(),
            from: Some("T".into()),
            after: None,
        }];
        d.apply_ops(&ops, None).unwrap();
        assert_eq!(d.gui_view().state.as_deref(), Some("U"));
        let ops = [DocOp::RemoveState { state: "U".into() }];
        d.apply_ops(&ops, None).unwrap();
        assert_eq!(d.gui_view().state, None);
    }

    /// 別の文書から作った写しは、版が同じでも中身を比べる（作業の保存から戻した文書の未保存の印）
    #[test]
    fn a_snap_of_another_document_compares_the_content() {
        let saved = Snap::of_mark(doc_of(lens_doc(2.5, 2.0, &[5.0])).mark_ref());
        let d = doc_of(lens_doc(2.5, 2.0, &[5.0, 5.0]));
        assert!(!saved.same(&d));
        assert!(Snap::of(&d).same(&d));
    }

    #[test]
    fn census_matches_json_walk_with_groups_splitters_detectors_and_edits() {
        use serde_json::json;
        fn json_census(p: &lensbench_project::Project) -> [usize; 3] {
            fn walk(bs: &serde_json::Value, top: bool, n: &mut [usize; 3]) {
                for (i, b) in bs.as_array().into_iter().flatten().enumerate() {
                    let ty = b["type"].as_str().unwrap_or_default();
                    let lead =
                        top && i == 0 && ty == "stop" && b["id"].as_str().unwrap_or("").is_empty();
                    if lensbench_docedit::beam_doc::ELEMS.contains(&ty) && !lead {
                        n[0] += 1;
                        for k in ["surface_edits", "surface_ops"] {
                            n[2] += b[k].as_array().map_or(0, Vec::len);
                        }
                    }
                    for k in lensbench_project::BLOCK_LISTS {
                        if let Some(sub) = b.pointer(k) {
                            walk(sub, false, n);
                        }
                    }
                }
            }
            let mut n = [0, p.states.len(), 0];
            let v = serde_json::to_value(&p.blocks).unwrap();
            walk(&v, true, &mut n);
            n
        }
        let raw = json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "states": [
                { "name": "S1", "set": {} },
                { "name": "S2", "set": {} }
            ],
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "t": 5.0 },
                {
                    "type": "lens",
                    "id": "L1",
                    "source": { "surfaces": [
                        { "radius": 40.0, "t": 4.0, "medium": "BK7", "semi": 8.0 },
                        { "radius": -40.0, "semi": 8.0 }
                    ]},
                    "surface_edits": [{ "surface": 1, "set": { "radius": 45.0 } }]
                },
                {
                    "type": "group",
                    "id": "G1",
                    "blocks": [
                        { "type": "stop", "id": "S_IN", "semi": 3.0 },
                        {
                            "type": "lens",
                            "id": "L2",
                            "source": { "surfaces": [{ "radius": 0.0, "t": 2.0, "semi": 5.0 }] },
                            "surface_ops": [{ "op": "add_solve", "surface": 0, "kind": "marginal_height", "value": 0.0 }]
                        }
                    ]
                },
                {
                    "type": "splitter",
                    "id": "BS1",
                    "form": "plate",
                    "semi": 6.0,
                    "thickness": 2.0,
                    "glass": "BK7",
                    "ports": {
                        "b": [
                            { "type": "air", "t": 10.0 },
                            {
                                "type": "lens",
                                "id": "LB",
                                "source": { "surfaces": [{ "radius": 50.0, "t": 3.0, "semi": 6.0 }] },
                                "surface_edits": [{ "surface": 1, "set": { "t": 3.5 } }]
                            },
                            { "type": "camera", "id": "CAM_B", "sensor": { "pixel_um": 5.0, "pixels": [100, 100], "qe": 0.5 }, "exposure_s": 0.01 }
                        ],
                        "c": [
                            { "type": "mirror", "id": "M1", "fold": [45.0, 0.0], "surface": { "semi": 6.0 } }
                        ],
                        "d": []
                    }
                },
                { "type": "air", "t": 20.0 },
                { "type": "camera", "id": "CAM_TOP", "sensor": { "pixel_um": 5.0, "pixels": [100, 100], "qe": 0.5 }, "exposure_s": 0.01 }
            ]
        });
        let p = lensbench_project::Project::from_json(&raw.to_string()).unwrap();
        let expected = json_census(&p);
        let d = doc_of(p);
        assert_eq!(d.census(), expected);
        assert_eq!(expected, [6, 2, 3]);
    }
}
