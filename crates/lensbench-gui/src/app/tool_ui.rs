//! 最適化・ズーム・公差・差し替え・系の設定のパネル（app.rs から分けた）

use super::*;
use lensbench_combo::sys_parts::SysParts;

impl Core {
    /// 最適化
    pub(super) fn optimize_ui(&mut self, ui: &mut Ui) {
        use crate::optim_panel as op;
        if self.d.sys.summary.is_none() {
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from a combination to optimize.",
            ));
            return;
        }
        let cands = op::Cands {
            units: self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect(),
            combo: true,
            sys: self.param_sys(),
            rows: &self.d.sys.ld_rows,
        };
        let progress = if self.d.p.opt.running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
            self.tool_progress_as::<Vec<f64>>(&Kind::Optimize)
        } else {
            None
        };
        let acts = op::ui(ui, &mut self.d.p.opt, &cands, progress.as_deref());
        self.sync_var_names();
        for a in acts {
            self.msgs.push(Msg::Opt(a));
        }
        // 設定の読み込み（窓は操作が出す。選び終わった後のフレームで返るので毎フレーム見る）
        if let Some(path) = crate::files::open("opt-load", false, crate::files::FileDialog::new) {
            let r = lensbench_core::vfs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                .and_then(|v| self.d.p.opt.set_params(&v));
            if let Err(e) = r {
                self.fail(format!("{}: {e}", path.display()));
            }
        }
    }

    /// モンテカルロ公差
    /// ズーム軌跡を解ける状態（.zmx の構成か、プロジェクトの状態）
    pub(super) fn zoom_cands(&self) -> Vec<crate::zoom_panel::Cand> {
        self.d
            .overlay
            .items
            .iter()
            .filter(|x| x.0 == "cfgs" || x.0 == "states")
            .map(|x| (x.0 == "cfgs", x.1.clone()))
            .collect()
    }

    pub(super) fn zoom_ui(&mut self, ui: &mut Ui) {
        if self.d.sys.summary.is_none() {
            ui.add_space(8.0);
            ui.label(tr("Open a system to solve a zoom track."));
            return;
        }
        let cands = self.zoom_cands();
        let sys = self.param_sys();
        if let Some(p) = crate::zoom_panel::ui(ui, &mut self.d.p.zoom, &cands, &sys) {
            self.msgs.push(Msg::Zoom(p));
        }
    }

    /// 文字列をファイルに保存する（保存先はダイアログで選ぶ）
    pub(super) fn save_text(&mut self, filter: &str, ext: &str, name: &str, txt: String) {
        let d = crate::files::FileDialog::new()
            .add_filter(filter, &[ext])
            .set_file_name(name);
        self.save_as(d, move |c, p| c.write_reported(&p, txt));
    }

    pub(super) fn tolerance_ui(&mut self, ui: &mut Ui) {
        use crate::tol_panel as tp;
        if self.d.sys.summary.is_none() {
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from a combination to run tolerancing.",
            ));
            return;
        }
        let cands = crate::optim_panel::Cands {
            units: self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect(),
            // 補償子は系の中で動かすだけ（組合せに当てない）ので、面の値の種類を絞らない
            combo: false,
            sys: self.param_sys(),
            rows: &self.d.sys.ld_rows,
        };
        let progress = if self.d.p.tol.running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            Some(self.tool_progress_as(&Kind::Tolerance).unwrap_or((0, 0)))
        } else {
            None
        };
        let acts = tp::ui(ui, &mut self.d.p.tol, &cands, progress);
        for a in acts {
            self.msgs.push(Msg::Tol(a));
        }
        // 設定の読み込み（窓は操作が出す。選び終わった後のフレームで返るので毎フレーム見る）
        if let Some(path) = crate::files::open("tol-load", false, crate::files::FileDialog::new) {
            let r = lensbench_core::vfs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                .and_then(|v| self.d.p.tol.set_spec(&v));
            if let Err(e) = r {
                self.fail(format!("{}: {e}", path.display()));
            }
        }
    }

    /// 差し替え探索
    pub(super) fn swap_ui(&mut self, ui: &mut Ui) {
        use crate::swap_panel as sp;
        if self.d.sys.summary.is_none() {
            ui.add_space(8.0);
            ui.label(tr(
                "Build a system from a combination to run a swap search.",
            ));
            return;
        }
        let (_, mut cands) = sp::combo_project(self.d.doc.combo());
        // 同時に評価できる状態
        cands.states = self.d.doc.combo().state_list();
        let progress = if self.d.p.swap.running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
            self.tool_progress_as::<(usize, usize)>(&Kind::Swap)
        } else {
            None
        };
        cands.sys = self.param_sys();
        let acts = sp::ui(ui, &mut self.d.p.swap, &cands, progress);
        for a in acts {
            self.msgs.push(Msg::Swap(a));
        }
        // 設定の読み込み（窓は操作が出す。選び終わった後のフレームで返るので毎フレーム見る）
        if let Some(path) = crate::files::open("swap-load", false, crate::files::FileDialog::new) {
            let r = lensbench_core::vfs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                .and_then(|v| self.d.p.swap.set_spec(&v));
            if let Err(e) = r {
                self.fail(format!("{}: {e}", path.display()));
            }
        }
    }

    /// 変数の値を組合せの要素に当てて作り直す。
    /// 当てられない値があれば何もせず false
    pub(super) fn apply_values(&mut self, vals: &[(String, f64)]) -> bool {
        if vals.is_empty() {
            return false;
        }
        // 玉・群の動きは要素・群の置き方へ、ブロックの住所の面・空気は今の系の面の番号へ
        let (vals, moved) = match self.apply_motions(vals) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return false;
            }
        };
        if !moved.is_empty() {
            self.d.p.opt.undo_place = Some(moved);
        }
        if vals.is_empty() {
            if !self.s.auto_build {
                {
                    let p = self.d.doc.project();
                    self.build_combo(p);
                }
            }
            return true;
        }
        let vals = vals.as_slice();
        // 厚さ・半径・コーニックは要素の欄に。ほかの値（非球面係数・偏心など）があれば、serve の write_back で
        // 要素の面の上書きにする（返事で要素に入れて作り直す）
        let Some(edits) = vals
            .iter()
            .map(|(n, x)| crate::optim_panel::combo_edit(n, *x).ok())
            .collect::<Option<Vec<_>>>()
        else {
            use lensbench_project::edit_spec::{EditOp, Num};
            let ops = vals
                .iter()
                .map(|(k, x)| EditOp::SetParam {
                    param: k.clone(),
                    value: Num(*x),
                })
                .collect();
            self.call(Tag::WriteBack, Call::WriteBack { ops });
            return true;
        };
        let ids = self.d.doc.view().span_ids();
        let lead = self.d.doc.view().lead_stop;
        let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        for (j, key, value) in edits {
            if !self.combo_surface_edit(&spans, j, key, value) {
                return false;
            }
        }
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
        true
    }

    /// 面の材料を組合せの要素に当てる（ガラスの置き換えの結果）。当てられなければ false
    pub(super) fn apply_materials(&mut self, mats: &[(usize, String)]) -> bool {
        if mats.is_empty() {
            return false;
        }
        let ids = self.d.doc.view().span_ids();
        let lead = self.d.doc.view().lead_stop;
        let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        for (j, m) in mats {
            if !self.combo_surface_edit(&spans, *j, "material", json!(m)) {
                return false;
            }
        }
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
        true
    }

    /// ガラスの置き換えの結果 gs（問題の構成 i は状態 states[i]。空は開いている系）を組合せに当てる。当てられなければ
    /// None、当てたら元に戻す材料。状態があれば、置き換えた状態の材料を書き、states_only でなければ基本の系の面の
    /// 材料も基本の構成の状態の新しい硝材にする（書き方は [`crate::optim_panel::plan_glass`]）
    pub(super) fn apply_glass(
        &mut self,
        gs: &[crate::optim_panel::GlassApply],
        states: &[String],
        states_only: bool,
    ) -> Option<Vec<crate::optim_panel::GlassUndo>> {
        let mut undo = Vec::new();
        if self
            .apply_glass_into(gs, states, states_only, &mut undo)
            .is_some()
        {
            return Some(undo);
        }
        // 途中で当てられなくなったら、それまでに書いた状態の上書きを戻す（半端に替わった組合せを残さない）
        if !undo.is_empty() {
            self.undo_glass(&undo);
        }
        None
    }

    /// [`Self::apply_glass`] の本体。書いた分の元に戻す材料を undo に足していく
    fn apply_glass_into(
        &mut self,
        gs: &[crate::optim_panel::GlassApply],
        states: &[String],
        states_only: bool,
        undo: &mut Vec<crate::optim_panel::GlassUndo>,
    ) -> Option<()> {
        use crate::optim_panel::GlassUndo;
        let c = &self.d.doc.combo();
        // 問題の構成の状態（状態の無い組合せ・基本を開いて構成を並べなかったときは面の材料だけ）
        let probs: Vec<String> = match (states, &c.state) {
            _ if c.state_count() == 0 => Vec::new(),
            ([], None) => Vec::new(),
            ([], Some(n)) => vec![n.clone()],
            _ => states.to_vec(),
        };
        let view = self.d.doc.view();
        let ids = view.span_ids();
        let spans = lens_data::elem_spans(
            &ids,
            &self.d.sys.elem_blocks,
            view.lead_stop,
            &self.d.sys.ld_rows,
        );
        let mut base: Vec<(usize, String)> = Vec::new();
        let mut base_old: Vec<(usize, String)> = Vec::new();
        // 基本の系にも書く設定で、状態の上書きだけにした面（系の面の番号）
        let mut kept: Vec<usize> = Vec::new();
        for g in gs {
            let j = g.surface;
            if probs.is_empty() {
                if let Some(Some((from, to))) = g.per.first() {
                    base.push((j, to.clone()));
                    base_old.push((j, from.clone()));
                }
                continue;
            }
            // 置き換えた状態の (状態, 前, 後)
            let hits: Vec<(&String, &String, &String)> = probs
                .iter()
                .zip(&g.per)
                .filter_map(|(n, x)| x.as_ref().map(|(a, b)| (n, a, b)))
                .filter(|(n, _, _)| self.d.doc.combo().has_state(n))
                .collect();
            if hits.is_empty() {
                continue;
            }
            let Some((k, face)) = self.combo_face(&spans, j) else {
                self.fail(tr("This value cannot be changed here"));
                return None;
            };
            let loc = self.d.doc.combo().chain().get(k)?.loc.clone();
            let c = &self.d.doc.combo();
            let p = c.get(&loc)?;
            let own = |n: &str| c.state_edit(&loc, n, face, "material");
            // 面の材料に従う状態と、その .zmx の構成
            let users: Vec<(String, usize)> = self
                .d
                .doc
                .combo()
                .state_names()
                .filter(|n| own(n).is_none())
                .map(|n| (n.to_string(), self.d.doc.combo().config_in(&loc, Some(n))))
                .collect();
            let hits: Vec<(String, String, String)> = hits
                .into_iter()
                .map(|(n, a, b)| (n.clone(), a.clone(), b.clone()))
                .collect();
            let plan = crate::optim_panel::plan_glass(&users, &hits, p.zmx_config(), states_only);
            if plan.base_kept {
                kept.push(j);
            }
            let olds: Vec<Option<Value>> = plan.writes.iter().map(|(n, _)| own(n)).collect();
            if let Some((from, m)) = plan.base {
                base.push((j, m));
                base_old.push((j, from));
            }
            if !plan.writes.is_empty() {
                let id = ids.get(k).cloned().unwrap_or_default();
                let writes: Vec<(String, Option<Value>)> = plan
                    .writes
                    .iter()
                    .map(|(n, m)| (n.clone(), Some(json!(m))))
                    .collect();
                match self.state_materials(&loc, &id, face, &writes) {
                    Ok(id) => {
                        undo.extend(plan.writes.into_iter().zip(olds).map(|((n, _), old)| {
                            GlassUndo::State {
                                id: id.clone(),
                                loc: loc.clone(),
                                face,
                                state: n,
                                old,
                            }
                        }))
                    }
                    Err(e) => {
                        self.fail(e);
                        return None;
                    }
                }
            }
        }
        if !kept.is_empty() {
            let list: Vec<String> = kept.iter().map(usize::to_string).collect();
            // 下の行は作り直しの知らせで消えるので、履歴にも残す
            let msg = trf(
                "Surface {}: the glass was written only to the states (the earlier glass of a state that follows the base system is unknown)",
                &[&list.join(", ")],
            );
            self.note_history(vec![msg.clone()]);
            self.info(msg);
        }
        // 面の材料は状態の上書きの後に（材料で要素を分け直すことがある）
        if !base.is_empty() {
            if !self.apply_materials(&base) {
                return None;
            }
            undo.extend(base_old.into_iter().map(|(j, m)| GlassUndo::Base(j, m)));
        } else if !undo.is_empty() && !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
        Some(())
    }

    /// ガラスの置き換えを当てる前の材料に戻す（[`Self::apply_glass`] の逆）
    pub(super) fn undo_glass(&mut self, undo: &[crate::optim_panel::GlassUndo]) {
        use crate::optim_panel::GlassUndo;
        let mut base = Vec::new();
        // 同じ要素・面の状態の上書きは 1 回の操作でまとめて戻す
        let mut i = 0;
        while i < undo.len() {
            match &undo[i] {
                GlassUndo::Base(j, m) => {
                    base.push((*j, m.clone()));
                    i += 1;
                }
                GlassUndo::State { id, loc, face, .. } => {
                    let mut w = Vec::new();
                    while let Some(GlassUndo::State {
                        id: x,
                        face: f,
                        state,
                        old,
                        ..
                    }) = undo.get(i)
                    {
                        if x != id || f != face {
                            break;
                        }
                        w.push((state.clone(), old.clone()));
                        i += 1;
                    }
                    if let Err(e) = self.state_materials(loc, id, *face, &w) {
                        self.fail(e);
                    }
                }
            }
        }
        if !base.is_empty() {
            self.apply_materials(&base);
        } else if !undo.is_empty() && !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }

    /// 要素 id（id が無ければ組合せの場所 loc）の面 face の、状態ごとの材料の上書き writes（状態, 値。None は
    /// 上書きをやめる）を文書の操作で当てる。文書で指せない要素（id の無い要素）は組合せの写しに当て、付けた id を
    /// 返す（元に戻すときはその id で指す）
    pub(super) fn state_materials(
        &mut self,
        loc: &[usize],
        id: &str,
        face: usize,
        writes: &[(String, Option<Value>)],
    ) -> Result<String, String> {
        use lensbench_combo::combo::state_face_ops;
        let ops = (!id.is_empty())
            .then(|| self.d.doc.truth())
            .flatten()
            .and_then(|t| {
                let mut doc = t;
                let mut all = Vec::new();
                for (n, v) in writes {
                    let ops = state_face_ops(&doc, n, id, face, "material", v.clone())?;
                    if !ops.is_empty() {
                        doc = match lensbench_project::doc_ops::apply(&doc, &ops) {
                            Ok(d) => d,
                            Err(e) => return Some(Err(e)),
                        };
                        all.extend(ops);
                    }
                }
                Some(Ok(all))
            });
        if let Some(ops) = ops {
            self.apply_doc_ops(&ops?)?;
            return Ok(id.to_string());
        }
        // 文書で指せない要素: 組合せの写しに書く（書くと要素に id が付く）
        let mut fixed = id.to_string();
        self.edit_combo(|c| {
            if let Some(x) = c.freeze_elem(loc) {
                fixed = x;
            }
            for (n, v) in writes {
                match v {
                    Some(v) => c.set_state_edit(loc, n, face, "material", v.clone()),
                    None => c.clear_state_edit(loc, n, face, "material"),
                }
            }
            Ok(())
        })?;
        Ok(fixed)
    }

    /// 組合せの系の設定
    pub(super) fn sysset_ui(&mut self, ui: &mut Ui) {
        self.ask_folders();
        if self.d.doc.truth_ref().is_some() {
            self.sysset_doc_ui(ui);
        } else {
            // 組合せがプロジェクトとして読めない: 当てる文書が無いので、理由だけを出す
            let t = tr("The combination can't be written as a project");
            let e = self.d.doc.truth_err.clone().unwrap_or_default();
            ui.label(RichText::new(format!("{t}: {e}")).color(ui.visuals().warn_fg_color));
            ui.weak(tr(
                "Undo (Ctrl+Z) to go back to the last combination that could be written",
            ));
        }
        if std::mem::take(&mut self.d.p.sys_tables.want) {
            self.calc(
                Tag::Coatings,
                serde_json::json!({ "cmd": "coatings", "table_rows": true }),
            );
        }
    }

    /// 系の設定の窓を文書の写し（[`SysDoc`]）に描き、変えたら正との差を文書の操作で当てる。写しは文書の版が
    /// 進むまで持つ（条件の視野の打ちかけの面は、読めるまで写しの下書きにだけある）
    ///
    /// [`SysDoc`]: lensbench_combo::sys_doc::SysDoc
    fn sysset_doc_ui(&mut self, ui: &mut Ui) {
        use lensbench_combo::sys_doc::SysDoc;
        let rev = self.d.doc.rev;
        let Some(t) = self.d.doc.truth_ref() else {
            return;
        };
        let v = self.d.doc.gui_view();
        let mut sd = match self.d.p.sys_doc.take() {
            Some((r, sd)) if r == rev => sd,
            old => {
                let mut sd = SysDoc::new(t, v.state.as_deref(), &v.sys_own);
                // 打ちかけ（読めない）の視野の条件は作り直しても残す
                if let Some((_, o)) = old.filter(|(_, o)| o.field_solve.spec().is_err()) {
                    sd.field_solve = o.field_solve;
                }
                sd
            }
        };
        let before = sd.clone();
        let cats = &self.folders.agf;
        let tables = &mut self.d.p.sys_tables;
        egui::ScrollArea::vertical()
            .id_salt("sysset_scroll")
            .show(ui, |ui| crate::sysset::ui(ui, &mut sd, cats, tables));
        if sd == before {
            self.d.p.sys_doc = Some((rev, sd));
            return;
        }
        let r = self.apply_sys_doc(&sd);
        match r {
            // 当てたら版が進むので、次の画面で正から作り直す（下書きは残る）
            Ok(()) => self.d.p.sys_doc = Some((self.d.doc.rev, sd)),
            Err(e) => self.fail(e),
        }
    }

    /// 系の設定の窓の下書き sd を当てる: 系の値と状態の系の値は正との差の文書の操作で、この状態だけの値を使う
    /// 状態は見え方で
    pub(super) fn apply_sys_doc(
        &mut self,
        sd: &lensbench_combo::sys_doc::SysDoc,
    ) -> Result<(), String> {
        let Some(t) = self.d.doc.truth_ref() else {
            return Ok(());
        };
        let ops = lensbench_project::doc_ops::diff(t, &sd.doc())?;
        let mut v = self.d.doc.gui_view().clone();
        v.sys_own.clone_from(&sd.sys_own);
        self.apply_doc_view(&ops, v)
    }

    /// 組合せの窓を当てる: 要素の欄の下書き elem は文書の操作で（[`Core::apply_elem`]）、図・キー・並びの編集
    /// （[`crate::combo::View::edits`]）も文書の操作で（[`Core::apply_fig`]）。窓は組合せを読むだけ
    pub(super) fn apply_window(&mut self, elem: Option<crate::combo::ElemChange>) {
        if let Some(ch) = elem {
            self.apply_elem(ch);
        }
        for a in std::mem::take(&mut self.d.p.combo_view.edits) {
            self.apply_fig(a);
        }
    }

    /// 図・キーの編集を当てる: 文書の操作で（操作にできない形は前と同じく組合せの写しで）、ロックは見え方で
    pub(super) fn apply_fig(&mut self, a: crate::combo::FigAct) {
        use lensbench_combo::combo::Pick;
        use lensbench_combo::fig_edit::{fig_on_combo, fig_ops, new_id, FigEdit};
        let e = match a {
            crate::combo::FigAct::Lock(k) => {
                let Some(id) = self.d.doc.view().ids().get(k).cloned() else {
                    return;
                };
                let mut v = self.d.doc.gui_view().clone();
                let (l, p) = (v.is_locked(&id), v.place_locked(&id));
                v.set_lock(&id, !l, p);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Doc(r) => r.and_then(|ops| {
                if ops.is_empty() {
                    Ok(())
                } else {
                    self.apply_doc_ops(&ops)
                }
            }),
            crate::combo::FigAct::Port(e) => {
                use lensbench_combo::port_edit::{port_on_combo, port_ops};
                match self.d.doc.truth().and_then(|t| port_ops(&t, &e)) {
                    Some(ops) => ops.and_then(|ops| self.apply_doc_ops(&ops)),
                    // 操作にできない形（群の中の BS の分岐を作る・やめる）は前と同じく組合せの写しで
                    None => {
                        let mut c = self.d.doc.combo().clone();
                        port_on_combo(&mut c, &e);
                        self.apply_combo(c)
                    }
                }
            }
            crate::combo::FigAct::State(st) => {
                let mut v = self.d.doc.gui_view().clone();
                v.state = st;
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Bar(e) => {
                use lensbench_combo::bar_edit::{bar_ops, BarEdit};
                // 経路を変えたら、選んでいた要素を新しい経路の中で探し直す（無ければ外す）
                let path = matches!(e, BarEdit::Path { .. });
                let sel = self
                    .d
                    .p
                    .combo_view
                    .sel()
                    .and_then(|k| self.d.doc.view().ids().get(k).cloned());
                let ops = match self.d.doc.truth_ref() {
                    Some(t) => bar_ops(t, &e),
                    None => return,
                };
                let r = self.apply_doc_ops(&ops);
                if path && r.is_ok() {
                    let k =
                        sel.and_then(|id| self.d.doc.view().ids().iter().position(|x| *x == id));
                    self.d.p.combo_view.reselect(k);
                }
                r
            }
            crate::combo::FigAct::Edit(e) => {
                let t = self.d.doc.truth();
                let st = self.d.doc.gui_view().state.clone();
                // 足した・入れ替えた要素は、当てた後に id で選び直す
                let sel = match &e {
                    FigEdit::Insert { pick, .. } => t.as_ref().map(|t| new_id(t, pick)),
                    FigEdit::MakeStop => t
                        .as_ref()
                        .map(|t| new_id(t, &Pick::new(lensbench_combo::combo::ElemKind::Stop))),
                    FigEdit::Swap { k, .. } => self.d.doc.view().ids().get(*k).cloned(),
                    _ => None,
                };
                let r = match t.and_then(|t| fig_ops(&t, st.as_deref(), &e)) {
                    Some(ops) => ops.and_then(|ops| self.apply_doc_ops(&ops)),
                    None => {
                        let mut c = self.d.doc.combo().clone();
                        fig_on_combo(&mut c, &e);
                        self.apply_combo(c)
                    }
                };
                if let (Ok(()), Some(id)) = (&r, sel) {
                    let k = self.d.doc.view().ids().iter().position(|x| *x == id);
                    if let Some(k) = k {
                        self.d.p.combo_view.select(k);
                    }
                }
                r
            }
        };
        if let Err(e) = e {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// カタログのパネルの編集を当てる: 玉を足すのは図の編集（[`Core::apply_fig`]、足した要素を選ぶ）、機構部品は
    /// 並びの差の操作、差し替えは要素のブロックの置き換え（`replace_block`、id を型番から付け直すなら
    /// `rename_block`）。文書で指せない要素（id の無い要素）の差し替えは組合せの写しで
    pub(super) fn apply_cat(&mut self, e: crate::combo_doc::CatEdit) {
        use crate::combo_doc::CatEdit;
        match e {
            CatEdit::Fig { edits, refocus } => {
                if !self.apply_figs(edits) {
                    return;
                }
                if refocus {
                    self.d.doc.refocus = true;
                }
            }
            CatEdit::Mechanics(ms) => {
                if let Err(e) = self.combo_edit(crate::catalog::ComboEdit::Mechanics(ms)) {
                    self.fail(e);
                }
            }
            CatEdit::Replace(k, p) => {
                if let Err(e) = self.replace_elem(k, *p) {
                    self.fail(format!("{}: {e}", tr("The change could not be applied")));
                }
            }
        }
    }

    /// 図の編集の並び edits を全部当てるか、何も当てない。どれも文書の操作にできれば、当てた文書に順に積んだ操作を
    /// 1 回で当てる（元に戻すの段も 1 つ）。できない形が混じれば 1 つずつ当て（[`Core::apply_fig`]）、途中で
    /// 断られたら前の文書に戻す。足した要素は id で選ぶ。当てたら true
    fn apply_figs(&mut self, edits: Vec<lensbench_combo::fig_edit::FigEdit>) -> bool {
        use lensbench_combo::fig_edit::{fig_ops, new_id, FigEdit};
        let st = self.d.doc.gui_view().state.clone();
        let seq = self.d.doc.truth().and_then(|t| {
            let sel = edits.iter().find_map(|e| match e {
                FigEdit::Insert { pick, .. } => Some(new_id(&t, pick)),
                _ => None,
            });
            let (mut d, mut all) = (t, Vec::new());
            for e in &edits {
                let ops = fig_ops(&d, st.as_deref(), e)?;
                let r = ops.and_then(|ops| {
                    d = lensbench_project::doc_ops::apply(&d, &ops)?;
                    all.extend(ops);
                    Ok(())
                });
                if let Err(e) = r {
                    return Some(Err(e));
                }
            }
            Some(Ok((all, sel)))
        });
        match seq {
            Some(Ok((ops, sel))) => match self.apply_doc_ops(&ops) {
                Ok(()) => {
                    let k =
                        sel.and_then(|id| self.d.doc.view().ids().iter().position(|x| *x == id));
                    if let Some(k) = k {
                        self.d.p.combo_view.select(k);
                    }
                    true
                }
                Err(e) => {
                    self.fail(format!("{}: {e}", tr("The change could not be applied")));
                    false
                }
            },
            Some(Err(e)) => {
                self.fail(format!("{}: {e}", tr("The change could not be applied")));
                false
            }
            None => {
                let (mark, fails) = (self.d.doc.mark(), self.fails);
                for e in edits {
                    self.apply_fig(crate::combo::FigAct::Edit(e));
                    if self.fails != fails {
                        if let Err(e) = self.back_to_doc(mark) {
                            self.fail(e);
                        }
                        return false;
                    }
                }
                true
            }
        }
    }

    /// 経路の k 番目の要素を p に差し替える（[`crate::combo_doc::CatEdit::Replace`]）
    pub(super) fn replace_elem(
        &mut self,
        k: usize,
        p: lensbench_combo::combo::Pick,
    ) -> Result<(), String> {
        use lensbench_project::doc_ops::{apply, DocOp};
        let id = self
            .d
            .doc
            .view()
            .span_ids()
            .get(k)
            .cloned()
            .unwrap_or_default();
        let t = self.d.doc.truth().filter(|_| !id.is_empty());
        let Some(t) = t else {
            return self.edit_combo(|c| {
                let x = c
                    .el_mut(k)
                    .ok_or_else(|| tr("This value cannot be changed here"))?;
                *x = p;
                Ok(())
            });
        };
        let mut ops = vec![DocOp::ReplaceBlock {
            block: id.clone(),
            with: Box::new(p.out_block(&id)),
        }];
        // 型番を id にしていた玉は、新しい品の型番（使われていれば `型番#2`…）に付け直す
        if p.id().is_empty() && p.part_no() != id {
            let d = apply(&t, &ops)?;
            let to = lensbench_combo::fig_edit::new_id(&d, &p);
            if to != id {
                ops.push(DocOp::RenameBlock { block: id, to });
            }
        }
        self.apply_doc_ops(&ops)
    }

    /// 要素の欄で変えた下書き（前, 後）を当てる: 中身・状態の値・空気・群の道は文書の操作で、ロックは見え方で
    pub(super) fn apply_elem(&mut self, (before, after): crate::combo::ElemChange) {
        let Some(t) = self.d.doc.truth() else {
            return;
        };
        let mut v = self.d.doc.gui_view().clone();
        let r = after.ops(&before, &t, v.state.as_deref()).and_then(|ops| {
            let id = &after.id;
            v.set_lock(id, after.pick.locked(), after.pick.lock_place());
            self.apply_doc_view(&ops, v)
        });
        if let Err(e) = r {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// 前に写した文書 m に戻す（今の正から m の正への差の操作と、m の見え方で）。写したときに正が無かった（組合せが
    /// 文書に書けなかった）か、途中の段が組合せの写しの道（[`Core::apply_combo`]）で正を失っていれば、m の組合せを
    /// 丸ごと当て直す
    pub(super) fn back_to_doc(&mut self, m: crate::combo_doc::DocMark) -> Result<(), String> {
        let Some(t) = m.truth else {
            return self.apply_combo(m.combo);
        };
        let Some(now) = self.d.doc.truth() else {
            return self.apply_combo(m.combo);
        };
        let ops = lensbench_project::doc_ops::diff(&now, &t)?;
        self.apply_doc_view(&ops, m.view)
    }

    /// 文書の操作 ops と見え方 v を当てる（どちらかが変わらなければその分は何もしない）
    pub(super) fn apply_doc_view(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        v: crate::gui_view::GuiView,
    ) -> Result<(), String> {
        let same = v == *self.d.doc.gui_view();
        if ops.is_empty() && same {
            return Ok(());
        }
        // Web 版の別の窓は操作を元のタブへ送る。見え方だけは組合せの写しで送る
        if self.d.popup_doc.copies.follower {
            if !ops.is_empty() {
                self.msgs.push(Msg::DocOps(ops.to_vec()));
            }
            if !same {
                let mut c = self.d.doc.combo().clone();
                v.apply_to(&mut c);
                self.apply_combo(c)?;
            }
            return Ok(());
        }
        self.d
            .doc
            .apply_ops(ops, None, &self.d.work, |c| v.apply_to(c))
    }
}
