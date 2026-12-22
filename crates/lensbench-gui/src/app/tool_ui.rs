//! 最適化・ズーム・公差・差し替え・系の設定のパネル（app.rs から分けた）

use super::*;
use lensbench_docedit::elem::prelude::*;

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
        let t = self.d.doc.truth_ref();
        let (_, mut cands) = sp::doc_project(t);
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
            if let Err(e) = self.ask_write_back(ops) {
                self.fail(e);
                return false;
            }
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
    /// 材料も基本の構成の状態の新しいガラスにする（書き方は [`crate::optim_panel::plan_glass`]）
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
        use crate::state_table::McRead;
        let names = self.d.doc.mc_doc().states();
        // 問題の構成の状態（状態の無い文書・基本を開いて構成を並べなかったときは面の材料だけ）
        let probs: Vec<String> = match (states, &self.d.doc.gui_view().state) {
            _ if names.is_empty() => Vec::new(),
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
                .filter(|(n, _, _)| names.contains(n))
                .collect();
            if hits.is_empty() {
                continue;
            }
            let Some((k, face)) = self.combo_face(&spans, j) else {
                self.fail(tr("This value cannot be changed here"));
                return None;
            };
            // 前の面に書いた状態の上書きの後の文書から読む
            let mc = self.d.doc.mc_doc();
            let id = view.rows.get(k)?.id.clone();
            let own = |n: &str| mc.face(&id, n, face, "material");
            // 基本の .zmx の構成（取り込みは状態に従わない基本の番号、.zmx の玉はブロックの構成）
            let zmx = mc
                .config(&id, None)
                .unwrap_or_else(|| zmx_lens_config(&view.rows[k].block));
            // 面の材料に従う状態と、その .zmx の構成
            let users: Vec<(String, usize)> = names
                .iter()
                .filter(|n| own(n).is_none())
                .map(|n| (n.clone(), mc.config(&id, Some(n)).unwrap_or(zmx)))
                .collect();
            let hits: Vec<(String, String, String)> = hits
                .into_iter()
                .map(|(n, a, b)| (n.clone(), a.clone(), b.clone()))
                .collect();
            let plan = crate::optim_panel::plan_glass(&users, &hits, zmx, states_only);
            if plan.base_kept {
                kept.push(j);
            }
            let olds: Vec<Option<Value>> = plan.writes.iter().map(|(n, _)| own(n)).collect();
            if let Some((from, m)) = plan.base {
                base.push((j, m));
                base_old.push((j, from));
            }
            if !plan.writes.is_empty() {
                let writes: Vec<(String, Option<Value>)> = plan
                    .writes
                    .iter()
                    .map(|(n, m)| (n.clone(), Some(json!(m))))
                    .collect();
                match self.state_materials(&id, face, &writes) {
                    Ok(id) => {
                        undo.extend(plan.writes.into_iter().zip(olds).map(|((n, _), old)| {
                            GlassUndo::State {
                                id: id.clone(),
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
                GlassUndo::State { id, face, .. } => {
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
                    if let Err(e) = self.state_materials(id, *face, &w) {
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

    /// 要素 id の面 face の、状態ごとの材料の上書き writes（状態, 値。None は上書きをやめる）を文書の操作で当てる。
    /// 当てた要素の id を返す（元に戻すときはその id で指す）。id の無い要素（開いた文書の要素はいつも id を持つ）は断る
    pub(super) fn state_materials(
        &mut self,
        id: &str,
        face: usize,
        writes: &[(String, Option<Value>)],
    ) -> Result<String, String> {
        use lensbench_docedit::elem::state_face_ops;
        let ops = (!id.is_empty()).then(|| self.d.doc.truth()).and_then(|t| {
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
        Err(tr("This value cannot be changed here").to_string())
    }

    /// 組合せの系の設定
    pub(super) fn sysset_ui(&mut self, ui: &mut Ui) {
        self.ask_folders();
        self.doc_name_ui(ui);
        self.sysset_doc_ui(ui);
        if std::mem::take(&mut self.d.p.sys_tables.want) {
            self.calc(
                Tag::Coatings,
                serde_json::json!({ "cmd": "coatings", "table_rows": true }),
            );
        }
        if let Some(p) = self.d.p.sys_tables.waves.want.take() {
            self.calc(Tag::SourceWaves, p);
        }
        if let Some(p) = self.d.p.sys_tables.waves.ap.want.take() {
            self.calc(Tag::SourceAperture, p);
        }
        if let Some(p) = self.d.p.sys_tables.waves.cam.want.take() {
            self.calc(Tag::FitCamera, p);
        }
        // ボタンで合わせた値が今の光源・カメラに合っているか: 合わせた印がある間、文書が変わるたびに 1 回
        // （系の設定の窓を開いているときだけ。配置図・編集の画面の時間は変えない）。確かめは系を変える要求を
        // 待たずに回るので、文書の変更が場に届いてから頼む（先に回ると前の系の答えが残る）
        let rev = self.d.doc.rev;
        // 場の系がまだ今の文書でない（組み直しを待つ・読み込み中）
        let behind =
            self.busy_core() || self.d.load_stale || !self.d.loc.built_combo.same(&self.d.doc);
        let w = &mut self.d.p.sys_tables.waves;
        if self.d.doc.truth_ref().fitted.is_empty() {
            w.check = None;
            w.check_rev = None;
        } else if w.check_rev != Some(rev) && !behind {
            w.check_rev = Some(rev);
            self.calc(Tag::FitCheck, serde_json::json!({}));
        }
    }

    /// 文書の名前（プロジェクトの `name`。システムを作るファイル・レポートの名前になる）
    fn doc_name_ui(&mut self, ui: &mut Ui) {
        let mut name = self.d.doc.name().to_string();
        let r = ui.horizontal(|ui| {
            let lbl = ui.label(tr("Name"));
            let w = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).clamp(60.0, 260.0);
            ui.add(egui::TextEdit::singleline(&mut name).desired_width(w))
                .labelled_by(lbl.id)
        });
        if r.inner.changed() {
            let fields = serde_json::Map::from_iter([("name".to_string(), name.into())]);
            let op = lensbench_project::doc_ops::DocOp::SetProject { fields };
            if let Err(e) = self.apply_doc_ops(&[op]) {
                self.fail(e);
            }
        }
    }

    /// 系の設定の窓を文書の写し（[`SysDoc`]）に描き、変えたら正との差を文書の操作で当てる。写しは文書の版が
    /// 進むまで持つ（条件の視野の打ちかけの面は、読めるまで写しの下書きにだけある）
    ///
    /// [`SysDoc`]: lensbench_docedit::sys_doc::SysDoc
    fn sysset_doc_ui(&mut self, ui: &mut Ui) {
        use lensbench_docedit::sys_doc::SysDoc;
        let rev = self.d.doc.rev;
        let t = self.d.doc.truth_ref();
        let v = self.d.doc.gui_view();
        let mut sd = match self.d.p.sys_doc.take() {
            Some((r, sd)) if r == rev => sd,
            old => {
                let mut sd =
                    SysDoc::new(t, v.state.as_deref(), &v.sys_own).on_beam(v.beam.as_deref());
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
        // 右の設定の中（設定の欄がまとめて送る）
        crate::sysset::ui(ui, &mut sd, cats, tables);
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
        sd: &lensbench_docedit::sys_doc::SysDoc,
    ) -> Result<(), String> {
        let t = self.d.doc.truth_ref();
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

    /// 図・キーの編集を当てる: 文書の操作で、ロックは見え方で
    pub(super) fn apply_fig(&mut self, a: crate::combo::FigAct) {
        use lensbench_docedit::elem::Block;
        use lensbench_docedit::fig_edit::{fig_ops, new_id, FigEdit};
        let cant = || tr("This value cannot be changed here").to_string();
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
            // 当てる先が無い（BS が無い）編集は断る
            crate::combo::FigAct::Port(e) => {
                lensbench_docedit::port_edit::port_ops(self.d.doc.truth_ref(), &e)
                    .ok_or_else(cant)
                    .and_then(|ops| ops.and_then(|ops| self.apply_doc_ops(&ops)))
            }
            crate::combo::FigAct::State(st) => {
                let mut v = self.d.doc.gui_view().clone();
                v.set_state(st);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Beam(n) => {
                let mut v = self.d.doc.gui_view().clone();
                v.set_beam(self.d.doc.truth_ref(), &n);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Pick(p) => {
                // 前の編集（足した光束など）が当たってから選ぶ
                self.msgs.push(Msg::Pick(p));
                Ok(())
            }
            crate::combo::FigAct::Bar(e) => {
                use lensbench_docedit::bar_edit::bar_ops;
                // 経路を変えたら、選んでいた要素を新しい経路の中で探し直す（無ければ外す）
                // 経路を変えても選択は id のまま（新しい経路に無ければ描く前に外れる）
                let ops = bar_ops(self.d.doc.truth_ref(), &e);
                self.apply_doc_ops(&ops)
            }
            crate::combo::FigAct::Edit(e) => {
                let t = self.d.doc.truth();
                let st = self.d.doc.gui_view().state.clone();
                // 足した・入れ替えた要素は、当てた後に id で選び直す
                let sel = match &e {
                    FigEdit::Insert { pick, .. } => Some(new_id(&t, pick)),
                    FigEdit::MakeStop => Some(new_id(
                        &t,
                        &Block::new(lensbench_docedit::elem::ElemKind::Stop),
                    )),
                    FigEdit::Swap { k, .. } => self.d.doc.view().ids().get(*k).cloned(),
                    _ => None,
                };
                // カタログの玉を足したら中身をロックする（見え方）
                let locks: Vec<String> = match &e {
                    FigEdit::Insert { lock: true, .. } => sel.iter().cloned().collect(),
                    _ => Vec::new(),
                };
                let v = self.d.doc.gui_view().locking(&locks);
                // 当てる先が無い（行が無い・間隔の無い所）編集は断る
                let r = fig_ops(&v.on_path(&t), st.as_deref(), &e)
                    .ok_or_else(cant)
                    .and_then(|ops| ops.and_then(|ops| self.apply_doc_view(&ops, v)));
                if let (Ok(()), Some(id)) = (&r, sel) {
                    self.select_id(id);
                }
                r
            }
        };
        if let Err(e) = e {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// カタログのパネルの編集を当てる（[`crate::combo_doc::ComboDoc::cat_ops`] の操作を 1 回で、元に戻すの段も 1 つ）。
    /// 足した要素は id で選ぶ
    pub(super) fn apply_cat(&mut self, e: crate::combo_doc::CatEdit) {
        use crate::combo_doc::CatEdit;
        // 足した機構部品（前に無い名前）
        let new_mech = match &e {
            CatEdit::Mechanics(ms) => {
                let old = &self.d.doc.truth_ref().mechanics;
                (ms.iter().find(|m| old.iter().all(|o| o.name != m.name))).map(|m| m.name.clone())
            }
            _ => None,
        };
        let r = self.d.doc.cat_ops(&e).and_then(|(ops, sel, locks)| {
            let v = self.d.doc.gui_view().locking(&locks);
            self.apply_doc_view(&ops, v)?;
            // 右の設定にその欄を出す。要素の選びは残す（続けて足すと同じ要素に置く）
            if let Some(n) = &new_mech {
                self.d.p.sel.set_mech(Some(n));
            }
            if let Some(id) = sel {
                self.select_id(id);
            }
            Ok(())
        });
        match r {
            Ok(()) => {
                if let CatEdit::Fig { refocus: true, .. } = e {
                    self.d.doc.refocus = true;
                }
            }
            Err(e) => self.fail(format!("{}: {e}", tr("The change could not be applied"))),
        }
    }

    /// 要素の欄で変えた下書き（前, 後）を当てる: 中身・状態の値・空気・群の道は文書の操作で、ロックは見え方で
    pub(super) fn apply_elem(&mut self, (before, after): crate::combo::ElemChange) {
        let t = self.d.doc.truth();
        let mut v = self.d.doc.gui_view().clone();
        let r = after.ops(&before, &t, v.state.as_deref()).and_then(|ops| {
            let id = &after.id;
            v.set_lock(id, after.locked, after.lock_place);
            self.apply_doc_view(&ops, v)
        });
        if let Err(e) = r {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// 前に写した文書 m に戻す（今の正から m の正への差の操作と、m の見え方で）
    pub(super) fn back_to_doc(&mut self, m: crate::combo_doc::DocMark) -> Result<(), String> {
        let ops = lensbench_project::doc_ops::diff(self.d.doc.truth_ref(), &m.truth)?;
        self.apply_doc_view(&ops, m.view)
    }

    /// 文書の操作 ops と見え方 v を当てる（どちらかが変わらなければその分は何もしない）
    pub(super) fn apply_doc_view(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        v: lensbench_docedit::gui_view::GuiView,
    ) -> Result<(), String> {
        let same = v == *self.d.doc.gui_view();
        if ops.is_empty() && same {
            return Ok(());
        }
        // Web 版の別の窓は操作と見え方を元のタブへ送る
        if self.d.popup_doc.copies.follower {
            self.msgs.push(Msg::Edit(super::edit::Edit {
                ops: ops.to_vec(),
                view: (!same).then_some(v),
            }));
            return Ok(());
        }
        self.d.doc.apply_ops(ops, Some(&v))
    }
}

/// .zmx の玉のブロックの構成の番号（1 始まり。ほかのブロックは 1）
pub(super) fn zmx_lens_config(b: &lensbench_project::Block) -> usize {
    match b {
        lensbench_project::Block::Lens {
            source: lensbench_project::LensSource::Zmx { config, .. },
            ..
        } => (*config).max(1),
        _ => 1,
    }
}
