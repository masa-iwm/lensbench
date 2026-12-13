//! 組合せの窓が読む文書（[`Win`]: 文書の正・見え方と、正から作った行）。窓は組合せを読まない（combo.rs から分けた）

use super::*;

/// 組合せの窓が読む文書: 正・見え方と、正から作った行（[`DocView`]）。窓は組合せを読まない
#[derive(Clone, Copy)]
pub(crate) struct Win<'a> {
    pub(crate) p: &'a lensbench_project::Project,
    pub(crate) v: &'a crate::gui_view::GuiView,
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

/// 試験だけ: 組合せ c の文書（正・見え方・行）。組合せの試験から窓を描く（5d-3e-5 で試験を文書に移すまで）
#[cfg(test)]
pub(crate) struct TestWin {
    p: lensbench_project::Project,
    v: crate::gui_view::GuiView,
    rows: DocView,
}

#[cfg(test)]
impl TestWin {
    pub(crate) fn of(c: &Combo) -> TestWin {
        let p = crate::app::doc_file::doc_of(c).unwrap();
        let v = crate::gui_view::GuiView::of(c);
        let rows = DocView::build(&p, c.active_state(), &v);
        TestWin { p, v, rows }
    }

    pub(crate) fn win(&self) -> Win<'_> {
        Win {
            p: &self.p,
            v: &self.v,
            rows: &self.rows,
        }
    }
}

/// 試験だけ: 寸法 g の今の値の前の読み方（組合せから）
#[cfg(test)]
pub(crate) fn gap_get(c: &Combo, g: usize) -> Option<f64> {
    if g == STOP_GAP {
        Some(c.stop_gap())
    } else {
        c.gap_after_val(g)
    }
}
