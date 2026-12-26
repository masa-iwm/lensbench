//! 文書の行（[`DocView`]）と、行から作る一覧の写し。組合せが変わったときだけ作り直す（[`crate::combo_doc::ComboDoc::view`]）

use lensbench_docedit::doc_view::DocView;
use lensbench_draw::blocks::Inside;

/// 文書の行の写し（組合せと別に借りられるよう、文書と別の値）。組合せの版（[`ComboDoc::sync`] が画面ごとに 1 回
/// 進める）と経路の要素の数・前の絞りの有無が作ったときと同じ間は作り直さない。組合せを毎回比べない（大きい組合せでは
/// 比べるだけで 1 回 0.1 ms ほどかかる）ので、同じ画面の中で要素の数も前の絞りも変えない書き換え（名前・ロック・
/// ON/OFF・間隔）は次の画面から見える。組合せを書き換えた直後に同じ画面で読む所は、組合せから読む
///
/// [`ComboDoc::sync`]: crate::combo_doc::ComboDoc::sync
#[derive(Default)]
pub(super) struct ViewCache {
    /// 行と、作ったときの版
    view: std::cell::RefCell<Option<(u64, std::rc::Rc<DocView>)>>,
    /// 構造の木の行と、日本語で作ったか（行の名前に「絞り」「群」などの文が入る。[`ViewCache::tree`]）
    #[allow(clippy::type_complexity)]
    tree: std::cell::RefCell<Option<(bool, std::rc::Rc<lensbench_docedit::tree::Tree>)>>,
    /// 組合せの版（[`ViewCache::set_rev`]）
    rev: std::cell::Cell<u64>,
    /// マルチコンフィグの表が読む文書と、作ったときの版（[`ViewCache::mc`]）
    mc: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::state_table::McDoc>)>>,
}

impl ViewCache {
    /// 行を捨てる（次に読むとき、文書のほかの材料から作り直す）
    pub(super) fn forget_rows(&self) {
        self.view.borrow_mut().take();
    }

    /// 文書の正 p と見え方 v の行（inside は [`DocView::with_inside`]）。版の行（[`ViewCache::put`]）があればそれを使い、無ければ作る
    pub(super) fn get(
        &self,
        p: &lensbench_project::Project,
        v: &lensbench_docedit::gui_view::GuiView,
        inside: &[Inside],
    ) -> std::rc::Rc<DocView> {
        let mut x = self.view.borrow_mut();
        let rev = self.rev.get();
        match &*x {
            Some((r, d)) if *r == rev => d.clone(),
            _ => {
                let d = std::rc::Rc::new(DocView::build(p, v.shown(), v).with_inside(inside));
                *x = Some((rev, d.clone()));
                d
            }
        }
    }

    /// 版 rev のマルチコンフィグの表の読み口（版が進むまで作り直さない）
    pub(super) fn mc(
        &self,
        rev: u64,
        make: impl FnOnce() -> crate::state_table::McDoc,
    ) -> std::rc::Rc<crate::state_table::McDoc> {
        let mut m = self.mc.borrow_mut();
        match &*m {
            Some((r, x)) if *r == rev => x.clone(),
            _ => {
                let x = std::rc::Rc::new(make());
                *m = Some((rev, x.clone()));
                x
            }
        }
    }

    /// 版 rev の行を置く（[`crate::combo_doc::ComboDoc::sync`] が文書の正から作る）
    pub(super) fn put(&self, rev: u64, x: DocView) {
        self.set_rev(rev);
        *self.view.borrow_mut() = Some((rev, std::rc::Rc::new(x)));
    }

    /// 文書 p と見え方 v の構造の木（左の区画が毎画面読む。版が進むか言語が替わるまで作り直さない）
    pub(super) fn tree(
        &self,
        p: &lensbench_project::Project,
        v: &lensbench_docedit::gui_view::GuiView,
        inside: &[Inside],
    ) -> std::rc::Rc<lensbench_docedit::tree::Tree> {
        let rows = self.get(p, v, inside);
        let ja = lensbench_gui_base::i18n::is_ja();
        let mut t = self.tree.borrow_mut();
        match &*t {
            Some((l, x)) if *l == ja => x.clone(),
            _ => {
                let x = std::rc::Rc::new(lensbench_docedit::tree::Tree::build(p, v, &rows));
                *t = Some((ja, x.clone()));
                x
            }
        }
    }

    /// 組合せの版が進んだ（次に読むとき作り直す）
    pub(super) fn set_rev(&self, rev: u64) {
        if self.rev.replace(rev) != rev {
            self.view.borrow_mut().take();
            self.tree.borrow_mut().take();
        }
    }
}
