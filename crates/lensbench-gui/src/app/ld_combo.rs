//! 組合せの系で、ソルブ・ピックアップで厚みが決まる寸法（面の表の決まりは lensbench-gui-model の `lens_data`）

use super::*;
impl Core {
    /// 今の組合せの系で、ソルブ・ピックアップで厚みが決まる寸法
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
        let stop = rows.iter().position(|r| r.stop);
        lensbench_docedit::figure::solved_gaps(&view, &spans, stop, |j| {
            let r = rows.get(j)?;
            let (mark, what) = lens_data::Col::T.solved(r)?;
            Some((r.t, mark, what))
        })
    }
}
