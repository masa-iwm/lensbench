//! 最適化の変数の名前の候補（[`lensbench_gui_model::run_set::names::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`lensbench_gui_model::run_set::var_names`]）

use super::*;
use lensbench_gui_model::run_set::doc_vars::{doc_sys, motion_doc, settle_names, split_motions};
use lensbench_gui_model::run_set::names::Sys;

impl Core {
    pub(super) fn build_param_sys(&self) -> Sys {
        let sys = &self.d.sys;
        doc_sys(
            self.d.doc.truth_ref(),
            &self.d.doc.view(),
            &sys.ld_rows,
            sys.built(),
            sys.ld_units.iter().map(|u| u.name.clone()).collect(),
            self.waves_um().len(),
        )
    }

    /// 最適化・ズームカーブの変数のうち、面の番号の名前をブロックの住所の名前に直し、住所の名前が指す空気の id を固める
    /// （固めると文書が変わり、系を作り直す）
    pub(super) fn sync_var_names(&mut self, k: RunKind) {
        if !matches!(k, RunKind::Optimize | RunKind::Zoom) {
            return;
        }
        // 組み直しの途中は、行の番号が今の文書のブロックに当たらない
        if !self.rows_current() {
            return;
        }
        let sys = self.param_sys();
        if sys.faces.is_empty() {
            return;
        }
        // 直した名前は、名前を打った変更と同じ段に。打った変更が無ければ（開いた・戻した設定）段にしない
        let typed = self.d.set_hist.changed(self.d.p.sets());
        let p = &mut self.d.p;
        let names: Vec<&mut String> = match k {
            RunKind::Zoom => p.zoom.vars.iter_mut().map(|v| &mut v.name).collect(),
            _ => p.opt.vars.iter_mut().map(|v| &mut v.name).collect(),
        };
        let t = self.d.doc.truth();
        let ops = settle_names(&t, &self.d.doc.view().rows, &sys, names.into_iter());
        if !typed {
            self.d.set_hist.settle(self.d.p.sets());
        }
        let ops = match ops {
            Ok(x) => x,
            Err(e) => return self.fail(e),
        };
        if ops.is_empty() {
            return;
        }
        if let Err(e) = self.apply_doc_ops(&ops) {
            return self.fail(e);
        }
        // 空気の id を付けた段を先に積み、設定の段から戻す（変数が残っている間は、id を外してもまた付く）
        self.d.combo_hist.commit(&mut self.d.doc);
        self.commit_sets();
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }
}

impl Core {
    /// 変数の値 vals のうち、玉・群の動き（`L1.decenter/0`・`L1.dx`・`G1.shift` …）を要素・群の置き方に足す。
    /// ブロックの住所の面・空気の名前は今の系の面の番号の名前にして返す（[`Core::apply_values`] が当てる）。
    /// 当てられない動きがあれば何も変えずに Err
    pub(super) fn apply_motions(
        &mut self,
        vals: &[(String, f64)],
    ) -> Result<Vec<(String, f64)>, String> {
        let sys = self.param_sys();
        let (moves, rest) = split_motions(&sys, vals);
        let t = self.d.doc.truth();
        let q = motion_doc(&t, &moves)?;
        // 正との差の操作で当てる
        let ops = lensbench_project::doc_ops::diff(&t, &q)?;
        if !ops.is_empty() {
            self.apply_doc_ops(&ops)?;
        }
        Ok(rest)
    }
}
