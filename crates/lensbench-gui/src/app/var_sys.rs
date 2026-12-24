//! 最適化の変数の名前の候補（[`lensbench_gui_model::run_set::names::Sys`]）と、組合せの変数をブロックの住所で書く・当てる
//! （[`lensbench_gui_model::run_set::var_names`]）

use super::*;
use lensbench_gui_model::run_set::doc_vars::{
    air_name_of, air_names, doc_moves, motion_doc, Motions,
};
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::var_names;

impl Core {
    pub(super) fn build_param_sys(&self) -> Sys {
        let rows = &self.d.sys.ld_rows;
        let n = rows.len();
        let mut faces = vec![None; n];
        for ((id, i), j) in self.sys_faces().faces {
            if let Some(f) = faces.get_mut(j) {
                *f = Some((id, i));
            }
        }
        let view = self.d.doc.view();
        let units: Vec<String> = self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect();
        // 要素の後の空気の厚さは、要素の面の範囲の最後の面（置き方の戻りの座標ブレークを含む）の厚さ
        let mut airs = vec![None; n];
        let t = self.d.doc.truth_ref();
        let spans = lens_data::elem_spans(
            &view.span_ids(),
            &self.d.sys.elem_blocks,
            view.lead_stop,
            rows,
        );
        for (a, span) in air_names(t, &view.rows).into_iter().zip(spans) {
            if let (Some([_, b]), Some(a)) = (span, a) {
                if let Some(x) = airs.get_mut(b).filter(|_| b + 1 < n) {
                    *x = Some(a);
                }
            }
        }
        let moves = doc_moves(t, view.groups(), &units);
        Sys {
            surfs: rows
                .iter()
                .map(|r| {
                    (
                        r.typ.clone(),
                        r.comment.clone(),
                        r.material.eq_ignore_ascii_case("MIRROR"),
                    )
                })
                .collect(),
            units,
            waves: self.waves_um().len(),
            faces,
            airs,
            moves,
        }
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
        let mut wanted = Vec::new();
        for n in names {
            if let Some(b) = var_names::to_block(&sys, n) {
                *n = b;
            }
            wanted.extend(n.trim().strip_suffix(".t").map(str::to_string));
        }
        if !typed {
            self.d.set_hist.settle(self.d.p.sets());
        }
        let t = self.d.doc.truth();
        // 経路の要素の後の id の無い空気のうち、変数の名前（「要素の id_air」）のものに id を付ける
        let view = self.d.doc.view();
        let mut ops = Vec::new();
        for r in &view.rows {
            if r.air.as_ref().is_some_and(|a| !a.id.is_empty()) {
                continue;
            }
            match lensbench_docedit::doc_edit::name_air_ops(&t, &r.id) {
                Some((o, name)) if wanted.contains(&name) => ops.extend(o),
                Some(_) => {}
                None if wanted.contains(&air_name_of(&t, &r.id)) => {
                    return self.fail(tr("This value cannot be changed here"));
                }
                None => {}
            }
        }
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
        let mut moves = Motions::new();
        let mut rest = Vec::new();
        for (n, x) in vals {
            match var_names::motion(n) {
                Some((id, i)) => moves.entry(id.to_string()).or_default()[i] = Some(*x),
                None => rest.push((
                    var_names::to_system(&sys, n).unwrap_or_else(|| n.clone()),
                    *x,
                )),
            }
        }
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
