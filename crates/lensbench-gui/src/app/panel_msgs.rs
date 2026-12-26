//! パネルの操作を当てる（パネルは描くときに操作を出すだけで、ここで状態を変えて計算を頼む）

use super::*;

impl Core {
    /// 組合せのレイアウト図の操作
    pub(super) fn on_combo(&mut self, act: combo::Act) {
        match act {
            combo::Act::Build => {
                let p = self.d.doc.project();
                self.build_combo(p)
            }
            combo::Act::Focus(how) => self.focus_image(how),
            combo::Act::SaveToCatalog(k) => {
                self.p.cat_save.open_for(k, &self.d.doc);
                self.list_cat_save();
            }
            combo::Act::Open(k) => {
                if let Some(id) = self.d.doc.view().ids().get(k) {
                    // 面の表のその要素の面を見える所へ
                    self.d.p.ld.reveal = Some(id.clone());
                    self.d
                        .p
                        .sel
                        .set_pick(lensbench_docedit::selection::Pick::Element(id.clone()));
                }
                self.msgs.push(Msg::FocusKind(Kind::LensData));
            }
        }
    }

    /// 保存の窓のカタログの項目を（まだ読んでいなければ）読む
    pub(super) fn list_cat_save(&mut self) {
        let c = self.p.cat_save.draft.file().to_string();
        if !c.is_empty() && self.p.cat_save.draft.listed != c {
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
            catalog::Action::Notice(t) => self.info(t),
            catalog::Action::Fail(e) => self.fail(e),
            catalog::Action::UseDevice {
                vendor,
                part,
                camera,
            } => self.use_device(&vendor, &part, camera),
        }
    }

    /// レンズデータの表の操作
    pub(super) fn on_ld(&mut self, a: lens_data::Act) {
        use lens_data::Act;
        self.sync_names();
        // 行の番号から文書を書く操作は、行が今の文書のものでない間は、値の変更なら待たせ、ほかは断る。まとめた操作は最初に 1 回だけ見る
        // （途中は自分の変更で文書が進む）
        let writes = matches!(
            a,
            Act::Batch(_)
                | Act::Paste { .. }
                | Act::Edit { .. }
                | Act::Fields { .. }
                | Act::Data { .. }
                | Act::Ops(_)
                | Act::ConfigRow { .. }
                | Act::DropOverride { .. }
                | Act::MakeGroup { .. }
                | Act::DropPick { .. }
                | Act::Duplicate(_)
                | Act::Remove(_)
                | Act::OptVar(_)
        );
        if writes {
            // 前に打った値が待っていれば、順に当たるように後ろに並べる
            let ready = self.rows_ready();
            let first = self.d.sys.held_rows.is_empty();
            if !(ready.is_ok() && first) {
                // 組めない系は待っても行が新しくならない
                let waits = ready.is_ok() || self.rebuilding();
                if waits && self.hold_rows(&a) {
                    return;
                }
                self.d.p.ld.rows_refused();
                let busy = || tr("The system is being rebuilt. Try again when it is done").into();
                return self.refuse_rows(ready.err().unwrap_or_else(busy));
            }
            return self.write_rows(a);
        }
        self.do_ld(a);
    }

    /// 行から文書を書く操作 a を当てる（行は今の文書のもの、[`Core::rows_ready`]）
    pub(super) fn write_rows(&mut self, mut a: lens_data::Act) {
        let glasses = self.doc_glasses();
        let named = lens_data::name_glasses(&mut a, &glasses, &self.d.sys.ld_rows);
        // 候補をまだ読んでいない（欄を開かずに貼り付けたなど）: 次に書くときのために読む
        if named && glasses.is_empty() && !self.browser.loaded {
            self.refresh_catalog();
        }
        self.row_edit(|c| c.do_ld(a));
    }

    /// [`Self::on_ld`] の本体
    pub(super) fn do_ld(&mut self, a: lens_data::Act) {
        use lens_data::Act;
        let ids = self.d.doc.view().ids();
        let lead = self.d.doc.view().lead_stop;
        let live = self.d.doc.view().span_ids();
        let spans =
            lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        match a {
            Act::Select(name) => {
                // 選ばないとき（ブロックの外の面）は図の要素も外す。残すと次のフレームで表に戻る
                {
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
            // 今のセルはブロックの最初の行へ動くが、右の設定はブロックの欄のまま
            Act::Block(name) => {
                self.do_ld(Act::Select(Some(name)));
                self.d.p.sel.show_pick();
            }
            Act::Rename(name) => self.ask_rename(&name),
            Act::Duplicate(name) => match ids.iter().position(|i| *i == name) {
                Some(k) => self.duplicate_elem(k, &name),
                None => self.fail(tr("Only whole elements can be duplicated or removed here")),
            },
            Act::Remove(name) => match ids.iter().position(|i| *i == name) {
                Some(k) => self.remove_elem(k),
                None => self.fail(tr("Only whole elements can be duplicated or removed here")),
            },
            Act::Lock(name, _) if !ids.contains(&name) => {
                self.fail(tr("In a system built from elements, lock whole elements"));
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
            Act::Refused(why) => {
                // 一緒に送った変更で組み直しても、理由は残す
                self.fail(why);
                self.keep_refusal(self.d.status.text.clone());
            }
            Act::Batch(acts) => {
                // 1 つでも当てられなければ全部やめる（組合せを前に戻し、最初の理由を出す）
                // 自動で組み直さない設定でも、組み直すのは全部を当てた後の 1 回だけ
                let before = self.d.doc.mark();
                let fails = self.fails;
                let auto = std::mem::replace(&mut self.s.auto_build, true);
                self.typed_batch(true);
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
                self.typed_batch(false);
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
                Ok(true) => self.d.p.ld.rows_taken(),
                Ok(false) => {
                    self.d.p.ld.rows_taken();
                    if !self.s.auto_build {
                        {
                            let p = self.d.doc.project();
                            self.build_combo(p);
                        }
                    }
                }
                Err(e) => {
                    self.d.p.ld.rows_refused();
                    self.fail(e);
                }
            },
            Act::Paste { ops, then } => self.paste_links(&spans, &ids, &ops, then),
            Act::ConfigRow { j, col } => {
                let mc = self.d.doc.mc_doc();
                match self.sys_faces().item(&self.d.sys.ld_rows, &*mc, j, col) {
                    Ok(it) => self.vary_by_state(it),
                    Err(why) => self.fail(why),
                }
            }
            Act::DropOverride { j, col } => {
                if let Some((k, i)) = self.combo_face(&spans, j) {
                    let names = lens_data::override_fields(col);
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
                    None => Err(trf("{} is not a group of the system", &[&name])),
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
                let at = lens_data::insert_after_face(&spans, after);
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
                        None => self
                            .d
                            .p
                            .opt
                            .vars
                            .push(lensbench_gui_model::run_set::opt::VarRow {
                                name: name.clone(),
                                ..Default::default()
                            }),
                    }
                }
                self.msgs.push(Msg::FocusKind(Kind::Run(RunKind::Optimize)));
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
