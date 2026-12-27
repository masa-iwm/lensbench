//! 組合せの系で、ソルブ・ピックアップか動きの位置で厚みが決まる寸法（面の表の決まりは lensbench-gui-model の `lens_data`）

use super::*;
impl Core {
    /// 今の組合せの系で、ソルブ・ピックアップか動きの位置で厚みが決まる寸法
    pub(super) fn solved_gaps(&self) -> Vec<combo::SolvedGap> {
        let view = self.d.doc.view();
        let live = view.span_ids();
        let spans = lens_data::elem_spans(
            &live,
            &self.d.sys.elem_blocks,
            view.lead_stop,
            &self.d.sys.ld_rows,
        );
        let rows = &self.d.sys.ld_rows;
        lensbench_docedit::figure::solved_gaps(&view, &spans, |j| {
            let r = rows.get(j)?;
            let (mark, what) = lens_data::Col::T.decided(r)?;
            Some((r.shown().t, mark, what))
        })
    }
}
