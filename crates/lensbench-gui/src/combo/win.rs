//! 組合せの窓が読む文書（[`Win`]: 文書の正・見え方と、正から作った行）。窓は組合せを読まない（combo.rs から分けた）

use super::*;

/// 組合せの窓が読む文書: 正・見え方と、正から作った行（[`DocView`]）。窓は組合せを読まない
#[derive(Clone, Copy)]
pub(crate) struct Win<'a> {
    pub(crate) p: &'a lensbench_project::Project,
    pub(crate) v: &'a lensbench_docedit::gui_view::GuiView,
    pub(crate) rows: &'a DocView,
}

impl Win<'_> {
    /// 今の状態（None は基本）
    pub(crate) fn state(&self) -> Option<&str> {
        self.v.state.as_deref()
    }

    /// 経路の要素の数
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// 寸法 g の今の値（今の状態の値。[`STOP_GAP`] は前の絞りから最初の要素まで）
    pub(crate) fn gap(&self, g: usize) -> Option<f64> {
        if g == STOP_GAP {
            self.rows.stop_gap()
        } else {
            self.rows.gap_after(g)
        }
    }

    /// 前の絞りの半径 [mm]（開口が EPD なら入射瞳径の半分）。前の絞りが無ければ、図の縦の寸法線の離れの下限に
    /// 使うだけなので、組合せが前の絞りを隠したときと同じ [`STOP_SEMI`] にする（図の見え方を変えない）
    pub(crate) fn lead_semi(&self) -> f64 {
        use lensbench_core::system::ApertureKind;
        match (&self.p.aperture.kind, self.p.blocks.first()) {
            (ApertureKind::Epd, _) => self.p.aperture.value / 2.0,
            (_, Some(lensbench_project::Block::Stop { id, semi, .. })) if id.is_empty() => *semi,
            _ => STOP_SEMI,
        }
    }
}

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
        *self = TestWin::with_view(p, v);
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
                *self = TestWin::with_view(self.p.clone(), v);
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
                *self = TestWin::with_view(self.p.clone(), v);
                Ok(())
            }
            FigAct::Beam(n) => {
                let mut v = self.v.clone();
                v.set_beam(&self.p, &n);
                *self = TestWin::with_view(self.p.clone(), v);
                Ok(())
            }
            FigAct::Pick(_) => Ok(()),
            FigAct::Bar(e) => {
                let ops = lensbench_docedit::bar_edit::bar_ops(&self.p, &e);
                self.put(&ops)
            }
            FigAct::Edit(e) => {
                let ops = lensbench_docedit::fig_edit::fig_ops(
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

/// 試験だけ: 前の絞り（半径 semi、後の間隔 gap）の後に、自作の玉（L1・L2…）をそれぞれ後の空気 airs で並べた
/// 開いた文書（EPD は前の絞りの径）
#[cfg(test)]
pub(crate) fn lens_doc(semi: f64, gap: f64, airs: &[f64]) -> lensbench_project::Project {
    use serde_json::json;
    let mut blocks = vec![
        json!({"type": "stop", "semi": semi}),
        json!({"type": "air", "t": gap}),
    ];
    for (k, t) in airs.iter().enumerate() {
        blocks.push(test_lens(&format!("L{}", k + 1)));
        blocks.push(json!({"type": "air", "t": t}));
    }
    test_doc(json!({"type": "epd", "value": 2.0 * semi}), blocks)
}

/// 試験だけ: 自作の玉のブロック（新しい玉と同じ、両凸 R50・N-BK7）
#[cfg(test)]
pub(crate) fn test_lens(id: &str) -> serde_json::Value {
    serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50.0, "semi": 12.7, "t": 4.0, "medium": "N-BK7"},
        {"radius": -50.0, "semi": 12.7}]}})
}

/// 試験だけ: 開口 aperture、ブロック blocks の、開いた文書（新しい組合せと同じ系の値）
#[cfg(test)]
pub(crate) fn test_doc(
    aperture: serde_json::Value,
    blocks: Vec<serde_json::Value>,
) -> lensbench_project::Project {
    let v = serde_json::json!({
        "name": "Catalog lens combination",
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}],
        "primary": 2,
        "aperture": aperture,
        "fields": {"type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]]},
        "blocks": blocks,
    });
    let root = crate::expect::root();
    lensbench_docedit::doc_open::open(&v, &root).unwrap_or_else(|e| panic!("{e}"))
}
