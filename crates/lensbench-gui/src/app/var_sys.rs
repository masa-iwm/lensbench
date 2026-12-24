//! 最適化の変数の名前の候補（[`lensbench_gui_model::run_set::names::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`lensbench_gui_model::run_set::var_names`]）

use super::*;
use lensbench_gui_model::run_set::doc_vars::{doc_sys, motion_doc, settle_names, split_motions};
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::sets::BLOCK_KINDS;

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

    /// 設定を変えて、変数に面の番号の名前が入っていれば直す（設定のファイル・前の実行の設定から。段に積む前に呼ぶので、
    /// 表を出していなくても段に番号の名前は残らない）
    pub(super) fn settle_changed_vars(&mut self) {
        if !self.d.set_hist.changed(self.d.p.sets()) {
            return;
        }
        let numbered = |n: &mut String| n.trim_start().starts_with(|c: char| c.is_ascii_digit());
        for k in BLOCK_KINDS {
            if self.d.p.sets_mut().block_vars(k).into_iter().any(numbered) {
                self.sync_var_names(k);
            }
        }
    }

    /// 最適化・ズームカーブの変数のうち、面の番号の名前をブロックの住所の名前に直し、住所の名前が指す空気の id を固める
    /// （固めると文書が変わり、系を作り直す）
    pub(super) fn sync_var_names(&mut self, k: RunKind) {
        if !BLOCK_KINDS.contains(&k) {
            return;
        }
        // 組み直しの途中は、行の番号が今の文書のブロックに当たらない。文書の元に戻す・やり直すを待つ間も、戻した設定の
        // 番号は済んだ後の系のもの
        let moving = self.d.pending_undo.is_some() || self.undo_sent().is_some();
        if moving || !self.rows_current() {
            return;
        }
        let sys = self.param_sys();
        if sys.faces.is_empty() {
            return;
        }
        // 直した名前は、名前を変えた変更と同じ段に。変更が無ければ（開いた・戻した設定）新しい段にしない
        let typed = self.d.set_hist.changed(self.d.p.sets());
        let t = self.d.doc.truth();
        let mut p = self.d.p.sets_mut();
        let names = p.block_vars(k).into_iter();
        let ops = settle_names(&t, &self.d.doc.view().rows, &sys, names);
        if !typed {
            self.d.set_hist.renamed(self.d.p.sets());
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
