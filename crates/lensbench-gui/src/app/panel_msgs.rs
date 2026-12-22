//! パネルの操作を当てる（パネルは描くときに操作を出すだけで、ここで状態を変えて計算を頼む）

use super::*;
use crate::optim_panel as op;
use crate::swap_panel as sp;
use crate::tol_panel as tp;

impl Core {
    /// 最適化のパネルの操作
    pub(super) fn on_opt(&mut self, a: op::Action) {
        use op::Action;
        match a {
            Action::Run(p) => {
                self.d.p.opt.running = true;
                self.d.p.opt.result = None;
                // 窓（Web 版の別の窓）から届いた「始める」でも、元のタブのパネルに同じ表を出す
                self.d.p.opt.error = None;
                self.d.p.opt.run_unit = op::merit_unit(&self.d.p.opt);
                self.d.p.opt.gen = self.d.sys_gen;
                // 構成の並び（問題の構成 i の状態。置き換えた材料を状態に当てる）
                self.d.p.opt.run_configs = (p["configs"].as_array().into_iter().flatten())
                    .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
                    .collect();
                self.calc(Tag::Optimize, p);
            }
            Action::Stop => crate::worker::progress::stop(&self.d.worker, "optimize"),
            Action::Apply => {
                let Some(r) = self.d.p.opt.result.clone() else {
                    return;
                };
                // 最適化の間・後に系が変わっていれば、古い系の値なので当てない
                if self.d.p.opt.gen != self.d.sys_gen || self.busy_core() {
                    self.d.p.opt.error = Some(
                        tr("The system changed after the optimization started, so the result was not applied (optimize again)")
                            .to_string(),
                    );
                    return;
                }
                if let Err(e) = self.rows_ready() {
                    return self.fail(e);
                }
                // 置き換えたガラスを先に（値の変更が面の並びを作り直す前に）
                let cfgs = self.d.p.opt.run_configs.clone();
                let glasses = op::result_glass_configs(&r, cfgs.len());
                if !glasses.is_empty() {
                    // 材料を当てられなければ値も当てない（ガラスを替えずに、替えた前提の値だけ入るのを防ぐ）
                    let Some(undo) =
                        self.apply_glass(&glasses, &cfgs, self.d.p.opt.glass_states_only)
                    else {
                        return;
                    };
                    self.d.p.opt.undo_glass = Some(undo);
                }
                // 置き換えた面の固定の dn・disp は 0 に（serve の apply と同じ）
                let mut vals = op::result_values(&r, false);
                vals.extend(op::result_resets(&r, false));
                if self.apply_values(&vals) {
                    let mut undo = op::result_values(&r, true);
                    undo.extend(op::result_resets(&r, true));
                    self.d.p.opt.undo = Some(undo);
                }
            }
            Action::Undo => {
                if let Err(e) = self.rows_ready() {
                    return self.fail(e);
                }
                if let Some(g) = self.d.p.opt.undo_glass.take() {
                    self.undo_glass(&g);
                }
                if let Some(m) = self.d.p.opt.undo_place.take() {
                    self.undo_motions(&m);
                }
                if let Some(u) = self.d.p.opt.undo.take() {
                    self.apply_values(&u);
                }
            }
            Action::Save(v) => {
                let txt = serde_json::to_string_pretty(&v).unwrap_or_default();
                let d = crate::files::FileDialog::new()
                    .add_filter(tr("Optimization settings"), &["json"])
                    .set_file_name("optimize.json");
                self.save_as(d, move |c, p| c.write_reported(&p, txt + "\n"));
            }
            Action::Load => self.dialog(
                "opt-load",
                crate::files::FileDialog::new().add_filter(tr("Optimization settings"), &["json"]),
            ),
        }
    }

    /// 公差のパネルの操作
    pub(super) fn on_tol(&mut self, a: tp::Action) {
        use tp::Action;
        match a {
            Action::Run(p) => {
                self.d.p.tol.running = true;
                self.d.p.tol.result = None;
                self.d.p.tol.error = None;
                self.calc(Tag::Tolerance, p);
            }
            Action::Stop => crate::worker::progress::stop(&self.d.worker, "tolerance"),
            Action::Save(v) => {
                let txt = lensbench_project::schema::pretty_with_schema(&v, "tolerance") + "\n";
                self.save_text(tr("Tolerance settings"), "json", "tolerance.json", txt);
            }
            Action::SaveResult(v) => {
                let txt = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
                self.save_text(
                    tr("Tolerance results"),
                    "json",
                    "tolerance_result.json",
                    txt,
                );
            }
            Action::SaveCsv(txt) => {
                self.save_text("CSV", "csv", "tolerance_compensators.csv", txt);
            }
            Action::Load => self.dialog(
                "tol-load",
                crate::files::FileDialog::new().add_filter(tr("Tolerance settings"), &["json"]),
            ),
        }
    }

    /// 差し替え探索のパネルの操作
    pub(super) fn on_swap(&mut self, a: sp::Action) {
        use sp::Action;
        let count = matches!(a, Action::Count(_));
        match a {
            Action::Run(_) | Action::Count(_) if self.d.p.swap.running => {}
            Action::Run(mut v) | Action::Count(mut v) => {
                if count {
                    v["count_only"] = json!(true);
                }
                let t = self.d.doc.truth_ref();
                v["project"] = sp::doc_project(t).0;
                v["top"] = json!(self.d.p.swap.top);
                self.d.p.swap.running = true;
                self.d.p.swap.result = None;
                self.d.p.swap.error = None;
                self.calc(Tag::Swap, v);
            }
            Action::Stop => crate::worker::progress::stop(&self.d.worker, "swap"),
            Action::Insert(i) => {
                let res = self
                    .d
                    .p
                    .swap
                    .result
                    .as_ref()
                    .and_then(|r| r.results.as_ref());
                let Some(row) = res.and_then(|r| r.get(i)).cloned() else {
                    return;
                };
                let before = self.d.doc.mark();
                // 文書の操作にして当てる（置く先の空気が前のブロックで指せない形は断る）
                let r = match sp::insert_row_ops(&self.d.doc.truth(), &row) {
                    Some(ops) => ops.and_then(|ops| self.apply_doc_ops(&ops)),
                    None => Err(tr("This value cannot be changed here").to_string()),
                };
                match r {
                    Ok(()) => {
                        if self.d.p.swap.undo.is_none() {
                            self.d.p.swap.undo = Some(before);
                        }
                        self.d.p.swap.inserted = Some(i);
                        if !self.s.auto_build {
                            {
                                let p = self.d.doc.project();
                                self.build_combo(p);
                            }
                        }
                    }
                    Err(e) => self.fail(e),
                }
            }
            Action::Undo => {
                if let Some(m) = self.d.p.swap.undo.take() {
                    if let Err(e) = self.back_to_doc(m) {
                        self.fail(e);
                    }
                    self.d.p.swap.inserted = None;
                    if !self.s.auto_build {
                        {
                            let p = self.d.doc.project();
                            self.build_combo(p);
                        }
                    }
                }
            }
            Action::Save(v) => {
                let txt = lensbench_project::schema::pretty_with_schema(&v, "swap");
                let d = crate::files::FileDialog::new()
                    .add_filter(tr("Swap search settings"), &["json"])
                    .set_file_name("swap.json");
                self.save_as(d, move |c, p| c.write_reported(&p, txt + "\n"));
            }
            Action::Load => self.dialog(
                "swap-load",
                crate::files::FileDialog::new().add_filter(tr("Swap search settings"), &["json"]),
            ),
        }
    }

    /// ズームのパネル: 軌跡を解く
    pub(super) fn on_zoom(&mut self, p: Value) {
        self.d.p.zoom.running = true;
        self.d.p.zoom.result = None;
        self.calc(Tag::Zoom, p);
    }

    /// 組合せのレイアウト図の操作
    pub(super) fn on_combo(&mut self, act: combo::Act) {
        match act {
            combo::Act::Catalog => self.msgs.push(Msg::FocusKind(Kind::Catalog)),
            combo::Act::Build => {
                let p = self.d.doc.project();
                self.build_combo(p)
            }
            combo::Act::Focus => self.request_focus(),
            combo::Act::SaveToCatalog(k) => {
                self.p.cat_save.open_for(k, &self.d.doc);
                self.list_cat_save();
            }
            combo::Act::Open(k) => {
                if let Some(id) = self.d.doc.view().ids().get(k) {
                    // 面の表がまだ前の系なら、木に無い名前は入れない（最上位で選ぶ）
                    self.d.p.ld.scope.clear();
                    self.d.p.ld.enter(&self.d.sys.ld_blocks, id);
                    if self.d.p.ld.scope.is_empty() {
                        self.d.p.ld.sel = Some(id.clone());
                        self.d
                            .p
                            .sel
                            .set_pick(lensbench_docedit::selection::Pick::Element(id.clone()));
                    }
                }
                self.msgs.push(Msg::FocusKind(Kind::LensData));
            }
        }
    }

    /// 保存の窓のカタログの項目を（まだ読んでいなければ）読む
    fn list_cat_save(&mut self) {
        let c = self.p.cat_save.catalog.trim().to_string();
        if !c.is_empty() && self.p.cat_save.listed != c {
            self.draft_call(
                Tag::UserCatalog(CatOp::Items),
                Call::CatalogItems { catalog: c },
            );
        }
    }

    /// カタログのパネルの操作
    pub(super) fn on_catalog(&mut self, a: catalog::Action) {
        match a {
            catalog::Action::Refresh => self.refresh_catalog(),
            catalog::Action::Settings => self.folders_open = true,
            catalog::Action::SysSettings => self.msgs.push(Msg::SystemSettings),
            catalog::Action::New => self.msgs.push(Msg::New),
            catalog::Action::Build(p) => self.build_combo(p),
            catalog::Action::Notice(t) => self.info(t),
            catalog::Action::Fail(e) => self.fail(e),
            catalog::Action::Edit(e) => {
                if let Err(e) = self.combo_edit(e) {
                    self.fail(e);
                }
            }
            catalog::Action::UseDevice {
                vendor,
                part,
                camera,
            } => self.use_device(&vendor, &part, camera),
            catalog::Action::SaveMech(name, kind) => {
                self.p.cat_save.open_for_mech(&name, kind);
                self.list_cat_save();
            }
        }
    }

    /// レンズデータの表の操作
    pub(super) fn on_ld(&mut self, a: lens_data::Act) {
        use lens_data::Act;
        // 行の番号から文書を書く操作は、行が今の文書のものでない間は断る。まとめた操作は最初に 1 回だけ見る
        // （途中は自分の変更で文書が進む）
        let writes = matches!(
            a,
            Act::Batch(_)
                | Act::Edit { .. }
                | Act::Fields { .. }
                | Act::Data { .. }
                | Act::Ops(_)
                | Act::ConfigRow { .. }
                | Act::DropOverride { .. }
                | Act::MakeGroup { .. }
                | Act::DropPick { .. }
                | Act::OptVar(_)
        );
        if writes {
            if let Err(e) = self.rows_ready() {
                return self.fail(e);
            }
        }
        self.do_ld(a);
    }

    /// [`Self::on_ld`] の本体
    fn do_ld(&mut self, a: lens_data::Act) {
        use lens_data::Act;
        let ids = self.d.doc.view().ids();
        let lead = self.d.doc.view().lead_stop;
        let live = self.d.doc.view().span_ids();
        let spans =
            lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        match a {
            Act::Select(name) => {
                // 選ばないとき（面単位の選択など）は図の要素も外す。残すと次のフレームで表に戻る
                if self.d.p.ld.scope.is_empty() {
                    let k = (name.as_ref()).and_then(|n| ids.iter().position(|i| i == n));
                    let groups = self.d.doc.view();
                    let group = name.filter(|n| groups.groups().iter().any(|g| g.id == *n));
                    // 表で面を押して選んだ要素が変わったときも、右の設定は押した面のまま（面の外のブロックの名前を
                    // 押したときは要素の欄）
                    let face = self.d.p.sel.shown_face().is_some();
                    match group {
                        Some(g) if k.is_none() => {
                            self.d
                                .p
                                .sel
                                .set_pick(lensbench_docedit::selection::Pick::Group(g));
                        }
                        _ => {
                            self.d.p.sel.set_elem_index(k, &ids);
                        }
                    }
                    let row = self.d.p.ld.cur.map(|c| c.0);
                    let inside = match k.and_then(|k| spans.get(k).copied().flatten()) {
                        Some(r) => row.is_some_and(|j| r[0] <= j && j <= r[1]),
                        None => row.is_some(),
                    };
                    if face && inside {
                        self.d.p.sel.show_face();
                    }
                }
            }
            Act::Lock(name, _) if !ids.contains(&name) => {
                self.fail(tr("In a combination, lock whole elements"));
            }
            // ロックは見え方（位置のロックはそのまま）
            Act::Lock(name, on) => {
                let mut v = self.d.doc.gui_view().clone();
                let place = v.place_locked(&name);
                v.set_lock(&name, on, place);
                if let Err(e) = self.apply_doc_view(&[], v) {
                    self.fail(e);
                }
            }
            Act::ExportRange([a, b]) => {
                let stem = self
                    .d
                    .loc
                    .file
                    .as_ref()
                    .and_then(|f| f.file_stem())
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "system".into());
                let d = crate::files::FileDialog::new()
                    .add_filter(tr("System file"), &["json"])
                    .set_file_name(format!("{stem}_{a}-{b}.json"));
                self.save_as(d, move |c, path| {
                    c.call(
                        Tag::SaveRange,
                        Call::SaveRange {
                            path,
                            from: a,
                            to: b,
                        },
                    );
                });
            }
            Act::Refused(why) => self.fail(why),
            Act::Batch(acts) => {
                // 1 つでも当てられなければ全部やめる（組合せを前に戻し、最初の理由を出す）
                // 自動で組み直さない設定でも、組み直すのは全部を当てた後の 1 回だけ
                let before = self.d.doc.mark();
                let fails = self.fails;
                let auto = std::mem::replace(&mut self.s.auto_build, true);
                for a in acts {
                    self.do_ld(a);
                    if self.fails != fails {
                        // 前の部分が当てた操作も、前の文書との差の操作と前の見え方で戻す
                        if let Err(e) = self.back_to_doc(before) {
                            self.fail(e);
                        }
                        break;
                    }
                }
                self.s.auto_build = auto;
                if !auto && self.fails == fails {
                    let p = self.d.doc.project();
                    self.build_combo(p);
                }
            }
            Act::Edit { j, col, value } => {
                let mut fields = Map::new();
                fields.insert(col.field().into(), value);
                self.surface_fields(&spans, j, fields);
            }
            Act::Fields { j, fields } => self.surface_fields(&spans, j, fields),
            Act::Data { j, data } => self.surface_fields(&spans, j, data),
            Act::Ops(ops) => match self.combo_ops(&spans, &ids, &ops) {
                // ソルブ・ピックアップは serve の返事で要素に当ててから組み直す
                Ok(true) => {}
                Ok(false) => {
                    if !self.s.auto_build {
                        {
                            let p = self.d.doc.project();
                            self.build_combo(p);
                        }
                    }
                }
                Err(e) => self.fail(e),
            },
            Act::ConfigRow { j, col } => {
                let field = self
                    .d
                    .sys
                    .ld_rows
                    .get(j)
                    .and_then(|r| lens_data::mc_field(r, col));
                let (Some((k, i)), Some((field, idx))) = (self.combo_face(&spans, j), field) else {
                    self.fail(tr(
                        "Only surfaces of combination elements can be multi-configuration rows",
                    ));
                    return;
                };
                let Some(id) = self.d.doc.view().span_ids().get(k).cloned() else {
                    return;
                };
                // ロックした要素の面の値は構成で変えない（add_row も足さない）
                if self.d.doc.gui_view().is_locked(&id) {
                    self.fail(tr("A locked element cannot be changed"));
                    return;
                }
                if id.is_empty() {
                    return;
                }
                let it = crate::state_table::Item::Face(crate::state_table::Face {
                    id,
                    surf: i,
                    field: field.to_string(),
                    idx,
                });
                // 表の「+ 行」と同じ編集（文書の操作で当てる）
                let st = &mut self.d.p.states;
                if !st.pinned.contains(&it) {
                    st.pinned.push(it.clone());
                }
                st.pending.push(crate::state_table::McEdit::AddRow(it));
                if !self.apply_mc_edits() {
                    return;
                }
                self.msgs.push(Msg::FocusKind(Kind::MultiConfig));
                if !self.s.auto_build {
                    {
                        let p = self.d.doc.project();
                        self.build_combo(p);
                    }
                }
            }
            Act::DropOverride { j, col } => {
                if let Some((k, i)) = self.combo_face(&spans, j) {
                    let names = ld_combo::override_fields(col);
                    if self.d.doc.view().locked(k) {
                        self.fail(tr("A locked element cannot be changed"));
                        return;
                    }
                    let id = self.d.doc.view().span_ids().get(k).cloned();
                    let ops = id.and_then(|id| {
                        lensbench_docedit::doc_edit::drop_override(
                            self.d.doc.truth_ref(),
                            &id,
                            i,
                            names,
                        )
                    });
                    let Some(ops) = ops else {
                        self.fail(tr("This value cannot be changed here"));
                        return;
                    };
                    if ops.is_empty() {
                        return;
                    }
                    if let Err(e) = self.apply_doc_ops(&ops) {
                        self.fail(e);
                        return;
                    }
                    if !self.s.auto_build {
                        {
                            let p = self.d.doc.project();
                            self.build_combo(p);
                        }
                    }
                }
            }
            Act::MakeGroup { span, name } => {
                // 範囲にすっかり入る要素（要素の途中で切れる範囲は断る。要素の外の行は見ない）
                let mut ks: Vec<usize> = Vec::new();
                for (k, s) in spans.iter().enumerate() {
                    let Some(s) = s else { continue };
                    let inside = span[0] <= s[0] && s[1] <= span[1];
                    let overlap = s[0] <= span[1] && span[0] <= s[1];
                    if overlap && !inside {
                        let id = ids.get(k).cloned().unwrap_or_default();
                        self.fail(trf(
                            "The range cuts element {} (select whole elements to make a group)",
                            &[&id],
                        ));
                        return;
                    }
                    if inside {
                        ks.push(k);
                    }
                }
                let (Some(&a), Some(&b)) = (ks.first(), ks.last()) else {
                    self.fail(tr("Select whole elements to make a group"));
                    return;
                };
                let r = {
                    let ids = self.d.doc.view().span_ids();
                    let id = |k: usize| ids.get(k).cloned().unwrap_or_default();
                    lensbench_docedit::doc_edit::group_ops(
                        self.d.doc.truth_ref(),
                        &id(a),
                        &id(b),
                        &name,
                    )
                };
                match r.and_then(|ops| self.apply_doc_ops(&ops)) {
                    Err(e) => self.fail(e),
                    Ok(()) if !self.s.auto_build => {
                        let p = self.d.doc.project();
                        self.build_combo(p);
                    }
                    Ok(()) => {}
                }
            }
            Act::Ungroup(name) => {
                let ops = lensbench_docedit::doc_edit::ungroup_ops(self.d.doc.truth_ref(), &name);
                let r = match ops {
                    Some(ops) => self.apply_doc_ops(&ops),
                    None => Err(trf("{} is not a group of the combination", &[&name])),
                };
                if let Err(e) = r {
                    self.fail(e);
                } else if !self.s.auto_build {
                    {
                        let p = self.d.doc.project();
                        self.build_combo(p);
                    }
                }
            }
            Act::DropPick {
                after,
                pick,
                air,
                lock,
            } => {
                // 面 after を持つ要素の後（要素の外の面なら、その面より前の要素の後）
                let at = spans
                    .iter()
                    .rposition(|s| s.is_some_and(|s| s[0] <= after))
                    .map_or(0, |k| k + 1);
                self.apply_fig(combo::FigAct::Edit(
                    lensbench_docedit::fig_edit::FigEdit::Insert {
                        at,
                        pick,
                        air,
                        split: true,
                        lock,
                    },
                ));
            }
            Act::NeedGlasses => {
                if !self.browser.glasses_pending {
                    self.refresh_catalog();
                }
            }
            Act::NeedCoatings => {
                // 系で使える膜は系（膜ファイル・フォルダ）と登録した一覧で変わるので、書き換え始めるたびに頼む
                self.calc(Tag::Coatings, serde_json::json!({ "cmd": "coatings" }));
            }
            Act::OptVar(name) => {
                if !self.d.p.opt.vars.iter().any(|v| v.name.trim() == name) {
                    // 空の行があればそこに入れる
                    match self
                        .d
                        .p
                        .opt
                        .vars
                        .iter_mut()
                        .find(|v| v.name.trim().is_empty())
                    {
                        Some(v) => v.name = name.clone(),
                        None => self.d.p.opt.vars.push(crate::optim_panel::VarRow {
                            name: name.clone(),
                            ..Default::default()
                        }),
                    }
                }
                self.msgs.push(Msg::FocusKind(Kind::Optimize));
                self.info(trf("Added {} to the optimization variables", &[&name]));
            }
            Act::NeedData(j) => {
                self.call(
                    Tag::SurfData(j),
                    Call::SurfaceData {
                        surface: lensbench_project::edit_spec::Ref::Index(j),
                    },
                );
            }
        }
    }
}
