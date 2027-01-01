//! 画面が持つ文書（[`ComboDoc`]: 正と見え方・版・行の覚え）と、カタログから足す位置。文書の写し（[`Snap`]）と、組合せの
//! 窓が読む文書（[`Win`]）

mod view_cache;

use crate::catalog::Target;
use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::selection::Place;
use lensbench_docedit::trail::Trail;
use lensbench_draw::blocks::Inside;
use view_cache::ViewCache;
/// 文書（正と見え方）と、カタログから足すときの位置
pub struct ComboDoc {
    /// カタログから部品を足す所（文書の選択から、[`lensbench_docedit::selection::Selection::place`]）
    pub place: Place,
    /// 選んでいる要素（経路の上の番号。カタログの玉に差し替える相手）
    pub picked: Option<usize>,
    /// 系ができたら像面を近軸の焦点へ動かす（最後に玉を足した・メニューで選んだ）
    pub refocus: Option<crate::refocus::Refocus>,
    /// 像面を動かす先の計算を頼んだ（返事を待っている）
    pub focusing: Option<crate::refocus::Refocus>,
    /// 要素を足した続きの像面合わせ（[`crate::refocus::Refocus::Added`]）の、足す前の像面までの間隔
    pub gap_was: Option<crate::refocus::LastGap>,
    /// 文書の版。文書を置くたび（[`ComboDoc::set_doc`]）に 1 つ進める（写しと同じかは版で見て、毎フレーム文書を
    /// 丸ごと比べない）
    pub rev: u64,
    /// 文書の行（版が進んだら作り直す、[`ComboDoc::view`]）
    views: ViewCache,
    /// 今の文書（正と見え方）
    doc: Doc,
    /// 組んだ系のインポートの中の前後の長さ（[`ComboDoc::set_inside`]）
    inside: Vec<Inside>,
    /// 数えた版と [`ComboDoc::census`]（毎画面数え直さない）
    census_at: std::cell::Cell<Option<(u64, [usize; 3])>>,
    /// 品のストロークを入れた範囲と、作った版・カタログ（[`ComboDoc::ranges`]。毎画面引き直さない）
    ranges_at: std::cell::RefCell<Option<RangesAt>>,
    /// 当てた操作のうち、パネルの設定の変数の名前を付け替えるもの（id の変更・面の番号の付け替え）。
    /// 使う側が取り出してパネルに当てる
    pub renames: Vec<lensbench_project::doc_ops::DocOp>,
    /// 置いてあった要素と一緒に消えた機構部品の名前（[`Doc::dropped`]）。使う側が取り出して知らせる
    pub dropped: Vec<String>,
    /// 要素を消した・群を解いた操作で、動きの表から外れた物（[`Doc::dropped_motions`]）。使う側が取り出して知らせる
    pub dropped_motions: lensbench_project::doc_ops::DroppedMotions,
    /// 無くなった群の名前と、一緒に消えた置き方・状態の値（[`Doc::lost_groups`]）。使う側が取り出して知らせる
    pub lost_groups: Vec<(String, String)>,
    /// 要素の編集で一緒に消えた要素の id（[`Doc::lost`]）。使う側が取り出して知らせる
    pub lost: Vec<String>,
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
pub struct Snap {
    mark: Option<Doc>,
    /// 写したときの文書の版（[`Snap::of_mark`] の写しは分からない）
    pub rev: Option<u64>,
    /// 今の文書と比べた版と、そのときの答え
    seen_at: std::cell::Cell<Option<(u64, bool)>>,
    /// [`Self::same_content`] の版と答え
    content_at: std::cell::Cell<Option<(u64, bool)>>,
}

impl Snap {
    /// 文書 doc の今の写し
    pub fn of(doc: &ComboDoc) -> Snap {
        Snap {
            mark: Some(doc.mark_ref()),
            rev: Some(doc.rev),
            seen_at: std::cell::Cell::new(Some((doc.rev, true))),
            content_at: Default::default(),
        }
    }

    /// 別の文書の写し m（今の文書の版と比べた答えは覚えていない。版はほかの文書のものと重なりうる）
    pub fn of_mark(m: Doc) -> Snap {
        Snap {
            mark: Some(m),
            rev: None,
            seen_at: Default::default(),
            content_at: Default::default(),
        }
    }

    pub fn is_none(&self) -> bool {
        self.mark.is_none()
    }

    /// 写した文書
    pub fn get(&self) -> Option<&Doc> {
        self.mark.as_ref()
    }

    /// doc の今の文書と同じか（正と見え方）。比べた版のままなら前の答えを返す
    pub fn same(&self, doc: &ComboDoc) -> bool {
        if let Some((rev, same)) = self.seen_at.get() {
            if rev == doc.rev {
                return same;
            }
        }
        let same = self.mark.as_ref().is_some_and(|m| doc.is_at(m));
        self.seen_at.set(Some((doc.rev, same)));
        same
    }

    /// doc の今の文書と、保存する中身が同じか（[`Doc::same_content`]）。比べた版のままなら前の答えを返す
    pub fn same_content(&self, doc: &ComboDoc) -> bool {
        if let Some((_, same)) = self.content_at.get().filter(|x| x.0 == doc.rev) {
            return same;
        }
        let same = (self.mark.as_ref()).is_some_and(|m| doc.mark_ref().same_content(m));
        self.content_at.set(Some((doc.rev, same)));
        same
    }
}

impl ComboDoc {
    /// 何も置いていない文書（置く前だけ）
    fn blank() -> Self {
        ComboDoc {
            place: Place::End,
            picked: None,
            refocus: None,
            gap_was: None,
            focusing: None,
            rev: 0,
            views: ViewCache::default(),
            doc: Doc::default(),
            inside: Vec::new(),
            census_at: Default::default(),
            ranges_at: Default::default(),
            renames: Vec::new(),
            dropped: Vec::new(),
            dropped_motions: Default::default(),
            lost_groups: Vec::new(),
            lost: Vec::new(),
        }
    }

    /// 文書を空の文書（[`lensbench_docedit::doc_open::empty`]、見え方は既定）にする
    pub fn clear(&mut self) {
        self.put_mark(Doc::default()).expect("the empty document");
    }

    /// カタログの品を足す・差し替える相手（文書と、足す所・選んでいる要素）
    pub fn target(&self) -> Target<'_> {
        Target {
            doc: &self.doc,
            rows: self.view(),
            place: self.place,
            picked: self.picked,
        }
    }

    /// 別の文書 m を開いた: 前の文書との差を操作にしない
    pub fn open(&mut self, m: Doc) -> Result<(), String> {
        self.put_mark(m)
    }

    /// 文書の正の JSON
    pub fn project(&mut self) -> serde_json::Value {
        self.sync();
        self.project_now()
    }

    /// [`ComboDoc::project`]（前の [`ComboDoc::sync`] のまま）
    pub fn project_now(&self) -> serde_json::Value {
        serde_json::to_value(&*self.doc.project).unwrap_or_default()
    }

    /// 保存するプロジェクト: 文書の正と見え方（`gui.view`、空なら書かない）
    pub fn project_file(&mut self) -> serde_json::Value {
        self.sync();
        self.mark_ref().file()
    }

    /// 写し m の文書（作業の保存から戻す）。見え方を当てられなければ空の文書（作業の保存が壊れていても起動する）
    pub fn of_mark(m: Doc) -> Self {
        let mut d = ComboDoc::default();
        let _ = d.put_mark(m);
        d
    }

    /// 系の名前
    pub fn name(&self) -> &str {
        &self.doc.project.name
    }

    /// 文書の正の写し
    pub fn truth(&mut self) -> lensbench_project::Project {
        self.sync();
        (*self.doc.project).clone()
    }

    /// 文書の正を借りる（前の [`ComboDoc::sync`] のもの。毎画面描く窓が写さずに読む）
    pub fn truth_ref(&self) -> &lensbench_project::Project {
        &self.doc.project
    }

    /// 動かす量の範囲（文書の正の `ranges`。ステージの品を引く範囲は、最後に読んだカタログで品のストロークを
    /// 入れたもの。品が引けなければその範囲は限りなし）。毎フレーム描く表から呼ぶので、版とカタログが同じ間は作り直さない
    pub fn ranges(&self) -> std::rc::Rc<Vec<lensbench_project::ranges::Range>> {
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
        let ranges = std::rc::Rc::new(crate::state_table::stage_ranges(
            &self.doc.project,
            cat.as_deref(),
        ));
        *self.ranges_at.borrow_mut() = Some(RangesAt {
            rev: self.rev,
            cat,
            ranges: ranges.clone(),
        });
        ranges
    }

    /// マルチコンフィグの表が読む文書（文書の正と、状態を当てた写し）
    pub fn mc_doc(&self) -> std::rc::Rc<crate::state_table::McDoc> {
        let (t, v) = (&*self.doc.project, &self.doc.view);
        self.views.mc(self.rev, || {
            crate::state_table::McDoc::of(t, v.state.as_deref(), &v.sys_own).with_view(v)
        })
    }

    /// 今の文書に戻すための写し（[`Doc`]）
    pub fn mark(&mut self) -> Doc {
        self.sync();
        self.mark_ref()
    }

    /// 新しい文書のまま（[`Doc::is_new`]）
    pub fn is_new(&self) -> bool {
        self.doc.is_new()
    }

    /// [`ComboDoc::mark`]（前の [`ComboDoc::sync`] のまま）
    pub fn mark_ref(&self) -> Doc {
        self.doc.clone()
    }

    /// 今の文書が写し m と同じ（正と見え方）
    pub fn is_at(&self, m: &Doc) -> bool {
        self.doc == *m
    }

    /// 文書を写し m にする
    pub fn put_mark(&mut self, m: Doc) -> Result<(), String> {
        let (p, view) = (std::sync::Arc::unwrap_or_clone(m.project), m.view);
        self.put_doc(p, &view)?;
        self.doc.trail = m.trail;
        Ok(())
    }

    /// 今の文書の、名前の付け替えの跡
    pub fn trail(&self) -> &Trail {
        &self.doc.trail
    }

    /// 今の文書は、名前の付け替えの跡 `t` の文書（差の操作で同じ文書にした後）
    pub fn set_trail(&mut self, t: Trail) {
        self.doc.trail = t;
    }

    /// 文書の要素・状態・面の上書きと面の操作の数（消す操作の後に戻し方を出す）
    pub fn census(&self) -> [usize; 3] {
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
        let p = &self.doc.project;
        let mut n = [0, p.states.len(), 0];
        walk(&p.blocks, true, &mut n);
        self.census_at.set(Some((self.rev, n)));
        n
    }

    /// 見え方（保存の `gui.view`）
    pub fn gui_view(&self) -> &lensbench_docedit::gui_view::GuiView {
        &self.doc.view
    }

    /// 文書の行（今の正から。版が前に作ったときと同じなら作り直さない）
    pub fn view(&self) -> std::rc::Rc<DocView> {
        self.views
            .get(&self.doc.project, &self.doc.view, &self.inside)
    }

    /// 構造の木の行（版が前に作ったときと同じなら作り直さない）
    pub fn tree(&self) -> std::rc::Rc<lensbench_docedit::tree::Tree> {
        self.views
            .tree(&self.doc.project, &self.doc.view, &self.inside)
    }

    /// 組合せの窓が読む文書（正・見え方と行 rows＝[`ComboDoc::view`]）
    pub fn win<'a>(&'a self, rows: &'a DocView) -> Win<'a> {
        Win {
            p: &self.doc.project,
            v: &self.doc.view,
            rows,
        }
    }

    /// 待っている像面合わせをやめる
    pub fn stop_refocus(&mut self) {
        (self.refocus, self.focusing, self.gap_was) = (None, None, None);
    }

    /// 今の文書を d にする。版を進め、画面の行も作る
    fn set_doc(&mut self, d: Doc) {
        let x = DocView::build(&d.project, d.view.shown(), &d.view).with_inside(&self.inside);
        if self.refocus.is_some() || self.focusing.is_some() {
            // 待っている間に像面までの間隔を決めたら、像面合わせはやめる（決めた値を後から上書きしない）。要素の並びや
            // 状態を替えて変わった間隔は、決めた値ではない
            let old = self.view();
            let last = |v: &DocView| v.rows.last().map(|r| r.after);
            if self.doc.view.shown() == d.view.shown()
                && old.ids() == x.ids()
                && last(&old) != last(&x)
            {
                self.stop_refocus();
            }
        }
        self.rev += 1;
        self.doc = d;
        self.views.put(self.rev, x);
        self.views.set_rev(self.rev);
    }

    /// 組んだ系の答えから、インポートの中にある前後の長さを置く（[`DocView::with_inside`]）。文書ではないので、
    /// 版・元に戻す・保存には入らない
    pub fn set_inside(&mut self, inside: Vec<Inside>) {
        if self.inside != inside {
            self.inside = inside;
            self.views.forget_rows();
        }
    }

    /// 文書の操作を正に当てる。見え方は view（元に戻すの段・窓が決めた見え方）か、無ければ今の見え方を操作に
    /// 合わせたもの（[`lensbench_docedit::gui_view::GuiView::apply_with`]）
    pub fn apply_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        view: Option<&lensbench_docedit::gui_view::GuiView>,
    ) -> Result<(), String> {
        self.sync();
        let mut d = self.doc.apply_with(ops, view)?;
        self.renames.append(&mut d.renames);
        self.dropped.append(&mut d.dropped);
        self.dropped_motions
            .append(std::mem::take(&mut d.dropped_motions));
        self.lost_groups.append(&mut d.lost_groups);
        self.set_doc(d);
        Ok(())
    }

    /// 文書を丸ごと q と見え方 view にする（元に戻すの段で、差の操作にできない側）
    pub fn put_doc(
        &mut self,
        q: lensbench_project::Project,
        view: &lensbench_docedit::gui_view::GuiView,
    ) -> Result<(), String> {
        self.set_doc(Doc::new(q, view)?);
        Ok(())
    }

    /// 画面ごとに 1 回呼ぶ: 画面の行の覚えを今の版にする。文書は置くとき（[`ComboDoc::set_doc`]）にだけ変わるので、
    /// ここでは比べない
    pub fn sync(&mut self) {
        self.views.set_rev(self.rev);
    }
}

/// [`ComboDoc::ranges`] の覚え: 作った版と、そのときのカタログ（持っておき、同じものかを比べる）
struct RangesAt {
    rev: u64,
    cat: Option<std::sync::Arc<lensbench_project::Registered>>,
    ranges: std::rc::Rc<Vec<lensbench_project::ranges::Range>>,
}

/// 組合せの窓が読む文書: 正・見え方と、正から作った行（[`DocView`]）。窓は組合せを読まない
#[derive(Clone, Copy)]
pub struct Win<'a> {
    pub p: &'a lensbench_project::Project,
    pub v: &'a lensbench_docedit::gui_view::GuiView,
    pub rows: &'a DocView,
}

impl Win<'_> {
    /// 今の状態（None は基本）
    pub fn state(&self) -> Option<&str> {
        self.v.state.as_deref()
    }

    /// 経路の要素の数
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// 経路に要素が無い
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 寸法 g の今の値（[`DocView::gap`]）
    pub fn gap(&self, g: usize) -> Option<f64> {
        self.rows.gap(g)
    }

    /// 前の絞りの半径 [mm]
    pub fn lead_semi(&self) -> f64 {
        lensbench_docedit::figure::lead_semi(self.p)
    }
}

#[cfg(feature = "testing")]
mod testing;
#[cfg(feature = "testing")]
pub use testing::{lens_doc, test_doc, test_lens};
