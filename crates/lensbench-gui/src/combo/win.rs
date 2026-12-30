//! 試験だけ: 組合せの窓が読む文書（[`Win`]）に、図・キーの編集を当てる

use super::*;
use lensbench_draw::blocks::Inside;

/// 試験だけ: 窓が読む文書（正・見え方と、正から作った行）。図・キーの編集を窓の当てる側（`Core::apply_fig`）と
/// 同じく文書の操作と見え方で当てる
#[cfg(test)]
pub(crate) struct TestWin {
    pub(crate) p: lensbench_project::Project,
    pub(crate) v: lensbench_docedit::gui_view::GuiView,
    rows: DocView,
}

#[cfg(test)]
impl TestWin {
    /// 文書 p（見え方は既定）
    pub(crate) fn new(p: lensbench_project::Project) -> TestWin {
        TestWin::with_view(p, lensbench_docedit::gui_view::GuiView::default())
    }

    pub(crate) fn with_view(
        p: lensbench_project::Project,
        v: lensbench_docedit::gui_view::GuiView,
    ) -> TestWin {
        let rows = DocView::build(&p, v.shown(), &v);
        TestWin { p, v, rows }
    }

    /// 編集の後の文書（インポートの中の長さは持ち越す）
    fn next(
        &self,
        p: lensbench_project::Project,
        v: lensbench_docedit::gui_view::GuiView,
    ) -> TestWin {
        let mut n = TestWin::with_view(p, v);
        n.set_inside(self.rows.inside());
        n
    }

    /// インポートの中にある前後の長さを置く（窓は組んだ系の答えから置く）
    pub(crate) fn set_inside(&mut self, inside: &[Inside]) {
        self.rows = DocView::build(&self.p, self.v.shown(), &self.v).with_inside(inside);
    }

    pub(crate) fn win(&self) -> Win<'_> {
        Win {
            p: &self.p,
            v: &self.v,
            rows: &self.rows,
        }
    }

    /// 文書の操作 ops を当てる
    pub(crate) fn put(&mut self, ops: &[lensbench_project::doc_ops::DocOp]) -> Result<(), String> {
        let (p, v) = self.v.apply_with(self.p.clone(), ops, true)?;
        *self = self.next(p, v);
        Ok(())
    }

    /// 図・キーの編集を当てる（当てる先の無い編集は断る）。`Core::apply_fig` と違い、足した要素を選び直しはしない
    pub(crate) fn apply(&mut self, a: FigAct) -> Result<(), String> {
        let cant = || "no document operation".to_string();
        match a {
            FigAct::Lock(k) => {
                let id = self.rows.ids().get(k).cloned().ok_or_else(cant)?;
                let mut v = self.v.clone();
                let (l, p) = (v.is_locked(&id), v.place_locked(&id));
                v.set_lock(&id, !l, p);
                *self = self.next(self.p.clone(), v);
                Ok(())
            }
            FigAct::Doc(r) => self.put(&r?),
            FigAct::Port(e) => {
                let ops =
                    lensbench_docedit::port_edit::port_ops(&self.p, &e).ok_or_else(cant)??;
                self.put(&ops)
            }
            FigAct::State(st) => {
                let mut v = self.v.clone();
                v.set_state(st);
                *self = self.next(self.p.clone(), v);
                Ok(())
            }
            FigAct::Beam(n) => {
                let mut v = self.v.clone();
                v.set_beam(&self.p, &n);
                *self = self.next(self.p.clone(), v);
                Ok(())
            }
            FigAct::Bar(e) => {
                let ops = lensbench_docedit::bar_edit::bar_ops(&self.p, &e);
                self.put(&ops)
            }
            FigAct::Edit(e) => {
                let ops = lensbench_docedit::fig_edit::fig_ops_of(
                    &self.p,
                    &self.v.on_path(&self.p),
                    self.state(),
                    &e,
                )
                .ok_or_else(cant)??;
                self.put(&ops)
            }
        }
    }

    /// 窓 v に積んだ編集を当てる
    pub(crate) fn take(&mut self, v: &mut View) {
        for a in std::mem::take(&mut v.edits) {
            self.apply(a).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    fn state(&self) -> Option<&str> {
        self.v.state.as_deref()
    }

    /// 寸法 g の今の値
    pub(crate) fn gap(&self, g: usize) -> Option<f64> {
        self.win().gap(g)
    }

    /// 要素 id のブロックの JSON の項目 key
    pub(crate) fn item(&self, id: &str, key: &str) -> serde_json::Value {
        let b = lensbench_project::doc_ops::find_block(&self.p.blocks, id).expect("block");
        serde_json::to_value(b).unwrap()[key].clone()
    }
}
