//! 組み直しを待つ間の面の表の値を、今の文書・行と一緒に扱うところ。覚え方と重ね方は lensbench-gui-model の
//! `lens_data::TypedRows`

use super::*;
use lensbench_docedit::face_edit::FaceWrite;

impl Core {
    /// 続けて打つ値をまとめる: 前の値は、始めの行（今の表に出ている行）から読む
    pub(super) fn typed_batch(&mut self, on: bool) {
        let base = on.then(|| {
            let rows = self.rows_now();
            rows.unwrap_or_else(|| self.d.sys.ld_rows.clone())
        });
        self.d.sys.typed.batch(base);
    }

    /// 面 j の行で打つ値 fields のうち、前の値も覚える列とその前の値（今の表に出ている値）
    pub(super) fn typed_before(
        &mut self,
        j: usize,
        fields: &Map<String, Value>,
    ) -> Vec<(String, Value)> {
        let now = match self.d.sys.typed.base() {
            Some(_) => None,
            None => self.rows_now(),
        };
        let sys = &self.d.sys;
        let rows = now.as_deref().or(sys.typed.base());
        let row = rows.unwrap_or(&sys.ld_rows).get(j);
        row.map_or_else(Vec::new, |r| lens_data::typed_before(r, fields))
    }

    /// 面 j の行の値（列・値・文書での当て先）を覚える。ids は要素の id（経路に沿った並び）
    pub(super) fn typed(
        &mut self,
        j: usize,
        ids: &[String],
        cells: Vec<(String, Value, Vec<FaceWrite>)>,
    ) {
        let rows = self.d.sys.ld_rows.len();
        self.d.sys.typed.push(j, ids, rows, cells);
    }

    /// 面の表に出す行: 行がまだ追いついていない値を重ねたもの。重ねる値が無ければ None（行のまま）
    pub(super) fn rows_now(&mut self) -> Option<Vec<lens_data::Row>> {
        if self.d.sys.typed.is_empty() {
            return None;
        }
        self.d.doc.sync();
        let (doc, sys) = (&self.d.doc, &mut self.d.sys);
        let ids = || doc.view().span_ids();
        let truth = doc.truth_ref();
        sys.typed
            .over(&sys.ld_rows, doc.rev, truth, doc.gui_view(), ids)
    }
}
