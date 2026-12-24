//! 最適化の変数の名前の候補（[`lensbench_gui_model::run_set::names::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`lensbench_gui_model::run_set::var_names`]）

use super::*;
use lensbench_gui_model::run_set::doc_vars::{doc_sys, motion_doc, settle_names, split_motions};
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::sets::KINDS;

impl Core {
    pub(super) fn build_param_sys(&self) -> Sys {
        let sys = &self.d.sys;
        doc_sys(
            self.d.doc.truth_ref(),
            &self.d.doc.view(),
            &sys.ld_rows,
            sys.built(),
            &sys.ld_units,
            self.waves_um().len(),
        )
    }

    /// パラメータの名前 p を、組んだ系に頼める名前に: 候補に出す「要素の id_air」のうち、文書の空気にまだ付いていない名前は
    /// 計算の側に無いので、面の番号の名前にする
    pub(super) fn system_param(&self, p: String) -> String {
        let Some(air) = p.trim().strip_suffix(".t") else {
            return p;
        };
        let doc = &self.d.doc.truth_ref().blocks;
        if lensbench_docedit::doc_edit::find_block(doc, air).is_some() {
            return p;
        }
        let j = (self.param_sys().airs.iter()).position(|a| a.as_deref() == Some(air));
        j.map_or(p, |j| format!("{j}.t"))
    }

    /// 画面ごと: 変数に面の番号の名前があれば、読める系ができ次第直す。設定のファイル・前の実行の設定・開いた文書・戻した
    /// 設定のどこから来た番号も、変数の表を出していなくても残さない（残ると、並びを変えた後で別の面を指す）
    pub(super) fn settle_vars(&mut self) {
        let left = self.d.p.sets_mut().numbered();
        if left.is_empty() || !self.names_ready() {
            return;
        }
        // 直せない番号（要素に属さない面）は、文書か系が変わるまで見直さない
        let built = self.d.sys.gaps.as_ref().and_then(|g| g.rev);
        let key = Some((self.d.doc.rev, built, left));
        if self.d.numbered == key {
            return;
        }
        for k in KINDS {
            self.sync_var_names(k, false);
        }
        self.d.numbered = key;
    }

    /// 面の番号を今の文書のブロックに当てられるか。組み直しの途中は当たらない。文書の元に戻す・やり直すを待つ間も、
    /// 戻した設定の番号は済んだ後の系のもの
    fn names_ready(&self) -> bool {
        let moving = self.d.pending_undo.is_some() || self.undo_sent().is_some();
        !moving && self.rows_current()
    }

    /// 種類 k の設定のうち、面の番号の名前をブロックの住所の名前に直し、住所の名前が指す空気の id を固める
    /// （固めると文書が変わり、系を作り直す。設定を変えたときと、回す前 `run` だけ: いつも固めると、元に戻してもすぐ
    /// 付け直して先へ戻れない）
    pub(super) fn sync_var_names(&mut self, k: RunKind, run: bool) {
        if !KINDS.contains(&k) || !self.names_ready() {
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
        let ops = settle_names(&t, &self.d.doc.view().rows, &sys, &mut p, k);
        if !typed {
            self.d.set_hist.renamed(self.d.p.sets());
        }
        if !typed && !run {
            return;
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
        // 空気の id を付けた段を先に積み、設定の段から戻す
        self.d.combo_hist.commit(&mut self.d.doc);
        self.commit_sets();
        // 回すなら、名前を付けた文書を先に組む
        if run || !self.s.auto_build {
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
        let t = self.d.doc.truth();
        let (moves, rest) = split_motions(&t, &sys, vals);
        let q = motion_doc(&t, self.d.doc.gui_view().state.as_deref(), &moves)?;
        // 正との差の操作で当てる
        let ops = lensbench_project::doc_ops::diff(&t, &q)?;
        if !ops.is_empty() {
            self.apply_doc_ops(&ops)?;
        }
        Ok(rest)
    }
}
