//! 文書のタブ: 上の帯の下のタブの並び、切り替え・新しいタブ・閉じる（保存の確かめ）と、裏の文書の処理
//! （順番待ちの返事の受け取り・別の窓のパネル）。裏の文書は今の文書と入れ替えて同じ処理を回す（[`Core::with_doc`]）

use super::doc::DocAct;
use super::*;

impl App {
    /// フレームの始め: 前のフレームで頼んだタブの操作を当てる。その前に、今の文書に向けて残っている操作と作用を
    /// 当て終える（替えた後の文書に当てない）
    pub(super) fn doc_frame_start(&mut self, ctx: &egui::Context) {
        let req = self.c.doc_req.take();
        if req.is_none() && self.c.closing_many.is_none() {
            return;
        }
        self.dispatch_queued(ctx);
        self.flush_fx(ctx);
        let Some(a) = req else {
            self.close_docs_step();
            // 保存先の窓を待つ間は間を空けて見る
            let wait = if self.c.closing_many.is_some() {
                100
            } else {
                0
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(wait));
            return;
        };
        match a {
            DocAct::New => {
                self.c.add_doc(Session::default());
            }
            DocAct::Switch(id) => self.c.switch_doc(id),
            DocAct::Cycle(back) => {
                if let Some(id) = self.c.cycle_doc(back) {
                    self.c.switch_doc(id);
                }
            }
            DocAct::Close(id) => {
                self.c.closing_many = None;
                self.ask_close_doc(id);
            }
            DocAct::CloseAll => self.ask_close_docs(None),
            DocAct::CloseOthers(id) => self.ask_close_docs(Some(id)),
            // 今のタブに開くは窓を出すだけ（Msg の処理で済む）
            DocAct::OpenHere => {}
        }
        ctx.request_repaint();
    }

    /// 文書を閉じる。保存していない変更があれば、その文書に切り替えて確かめる
    fn ask_close_doc(&mut self, id: u64) {
        // タブは閉じると戻せないので、保存先の無い文書も中身があれば聞く（タブの印と同じ基準）
        let loses = self.c.with_doc(id, |c| {
            c.d.doc.sync();
            c.d.dirty()
        });
        match loses {
            None => {}
            Some(true) if !self.unattended() => {
                self.c.switch_doc(id);
                self.c.closing_doc = Some(id);
            }
            Some(_) => self.c.close_doc_now(id),
        }
    }

    /// 裏の文書を 1 つずつ今の文書にして、順番待ちの返事を受け取り（系が変われば解析を回し直す）、別の窓に出した
    /// パネルを描く。操作と作用はその文書の中で当て終える。今の文書に残っている操作・作用は裏の文書に当てない
    pub(super) fn background_docs(&mut self, ctx: &egui::Context) {
        if self.c.others.is_empty() {
            return;
        }
        let msgs = std::mem::take(&mut self.c.msgs);
        let fx = self.c.fx.take();
        let me = self.c.d.id;
        // 裏の文書を回す間に、控えの裏の文書が増減することがある（番号で引く）
        let ids: Vec<u64> = self.c.others.iter().map(|d| d.id).collect();
        for id in ids {
            let Some(i) = self.c.other_index(id) else {
                continue;
            };
            self.c.swap_doc(i);
            self.take_replies(ctx);
            self.c.build_kept();
            self.c.send_undo();
            self.c.follow_serve();
            self.c.auto_build();
            self.os_windows(ctx);
            // Web 版: この文書の別の窓から届いたことを当て、写しを送る
            #[cfg(target_arch = "wasm32")]
            self.web_tabs_later(ctx);
            self.dispatch_queued(ctx);
            self.flush_fx(ctx);
            if let Some(i) = self.c.other_index(me) {
                self.c.swap_doc(i);
            }
        }
        self.c.msgs = msgs;
        for e in fx {
            self.c.fx.push(e);
        }
    }

    /// 文書のタブの帯（上の帯の下）。押すと切り替え、× で閉じる、＋で新しいタブ
    pub(super) fn doc_tabs(&mut self, ui: &mut Ui) {
        let mut act = None;
        let weak = theme::weak_text(ui.visuals());
        egui::ScrollArea::horizontal()
            .id_salt("doc-tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for &id in &self.c.order {
                        let Some((name, dirty)) = self.c.doc_label(id) else {
                            continue;
                        };
                        let cur = id == self.c.d.id;
                        let text = if dirty { format!("● {name}") } else { name };
                        let mut text = RichText::new(text);
                        if cur {
                            text = text.strong();
                        }
                        let r = ui.selectable_label(cur, text);
                        let path = self
                            .c
                            .doc_by_id(id)
                            .and_then(|d| d.loc.shown())
                            .map(|p| p.display().to_string());
                        let r = match path {
                            Some(p) => r.on_hover_text(p),
                            None => r,
                        };
                        if r.clicked() && !cur {
                            act = Some(DocAct::Switch(id));
                        }
                        if r.middle_clicked() {
                            act = Some(DocAct::Close(id));
                        }
                        lensbench_gui_kit::widgets::menu::context_menu(&r, |ui| {
                            if ui.button(tr("Close all (Ctrl+Shift+W)")).clicked() {
                                ui.close();
                                act = Some(DocAct::CloseAll);
                            }
                            let others = egui::Button::new(tr("Close others"));
                            if ui.add_enabled(self.c.order.len() > 1, others).clicked() {
                                ui.close();
                                act = Some(DocAct::CloseOthers(id));
                            }
                        });
                        let x = ui
                            .add(egui::Button::new(RichText::new("×").color(weak)).frame(false))
                            .on_hover_text(tr("Close this document (Ctrl+W)"));
                        if x.clicked() {
                            act = Some(DocAct::Close(id));
                        }
                        ui.add_space(6.0);
                    }
                    if ui
                        .small_button("+")
                        .on_hover_text(tr("New document tab (Ctrl+T)"))
                        .clicked()
                    {
                        act = Some(DocAct::New);
                    }
                });
            });
        if let Some(a) = act {
            self.c.doc_req = Some(a);
        }
    }

    /// 文書を閉じる前の「保存 / 保存しない / やめる」と、保存してから閉じるのを待つ
    pub(super) fn doc_close_guard(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.c.closing_pending {
            if self.c.d.id != id || self.c.d.status.error {
                self.c.closing_pending = None;
            } else if !self.c.dirty() && !self.c.busy() {
                self.c.closing_pending = None;
                self.c.close_doc_now(id);
            } else if !self.c.busy() && !self.c.saving() {
                // 保存の窓をやめた
                self.c.closing_pending = None;
            }
        }
        let Some(id) = self.c.closing_doc else {
            return;
        };
        if self.c.d.id != id {
            self.c.closing_doc = None;
            return;
        }
        let name = self.c.doc_label(id).map(|l| l.0).unwrap_or_default();
        let mut choice = None;
        egui::Window::new(tr("Unsaved changes"))
            .id(egui::Id::unique("doc-close-ask"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(trf(
                    "{} has unsaved changes. Save before closing it?",
                    &[&name],
                ));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(tr("Save and close")).strong())
                        .clicked()
                    {
                        choice = Some(0);
                    }
                    if ui.button(tr("Close without saving")).clicked() {
                        choice = Some(1);
                    }
                    if ui.button(tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(2);
                    }
                });
            });
        match choice {
            Some(0) => {
                self.c.closing_doc = None;
                self.c.d.status.error = false;
                self.c.save(false);
                self.c.closing_pending = Some(id);
            }
            Some(1) => {
                self.c.closing_doc = None;
                self.c.close_doc_now(id);
            }
            Some(2) => self.c.closing_doc = None,
            _ => {}
        }
    }
}

impl App {
    /// 窓を閉じる前に、保存していない変更があれば「保存 / 保存しない / やめる」を聞く
    pub(super) fn close_guard(&mut self, ctx: &egui::Context) {
        if cfg!(target_arch = "wasm32") || self.unattended() {
            return;
        }
        // 未保存の変更は版で見るので、この画面で変えた分も数える
        self.c.d.doc.sync();
        // どれかのタブの文書が変更を失うなら、その文書に切り替えて聞く（今の文書を先に）
        if ctx.input(|i| i.viewport().close_requested()) && !self.c.close_ok {
            if let Some(id) = self.c.losing_doc() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.c.switch_doc(id);
                self.c.close_ask = true;
                self.c.closing_many = None;
            }
        }
        // 保存してから閉じる: 保存が終わって変更が無くなったら閉じる（失敗したらやめる）
        if self.c.close_pending {
            if self.c.d.status.error {
                self.c.close_pending = false;
            } else if !self.c.dirty() && !self.c.busy() {
                self.c.close_pending = false;
                // ほかのタブにも失う変更があれば、続けて聞く（閉じるを頼み直すと上で切り替える）
                self.c.close_ok = self.c.losing_doc().is_none();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !self.c.busy() && !self.c.saving() {
                // 保存の窓をやめた
                self.c.close_pending = false;
            }
        }
        if !self.c.close_ask {
            return;
        }
        let name = (self.c.doc_count() > 1)
            .then(|| self.c.doc_label(self.c.d.id).map(|l| l.0))
            .flatten();
        let mut choice = None;
        egui::Window::new(tr("Unsaved changes"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                // タブが 2 つ以上なら、どの文書か
                match name.as_ref() {
                    Some(n) => {
                        ui.label(trf("{} has unsaved changes. Save before closing it?", &[n]))
                    }
                    None => ui.label(tr("There are unsaved changes. Save before closing?")),
                };
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(tr("Save and close")).strong())
                        .clicked()
                    {
                        choice = Some(0);
                    }
                    if ui.button(tr("Close without saving")).clicked() {
                        choice = Some(1);
                    }
                    if ui.button(tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(2);
                    }
                });
            });
        match choice {
            Some(0) => {
                self.c.close_ask = false;
                self.c.d.status.error = false;
                self.c.save(false);
                // 保存の窓を選び終わるのと、開いた系の保存が計算のスレッドで終わるのを待つ（窓をやめたら閉じない）
                self.c.close_pending = true;
            }
            Some(1) => {
                self.c.close_ask = false;
                self.c.close_ok = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(2) => {
                // 保存して閉じるのを待っている間にやめた: 保存が終わっても閉じない
                self.c.close_ask = false;
                self.c.close_pending = false;
            }
            _ => {}
        }
    }
}

impl Core {
    /// 今の文書の開いていた様子（作業の保存。パネルの並び・設定・レンズデータの見せ方も）
    pub(super) fn doc_session(&self) -> Session {
        Session {
            combo: self.d.doc.mark_ref(),
            area_panes: Some(self.d.lay.clone()),
            params: self.d.ses.params.clone(),
            view_plane: self.d.ses.view_plane,
            conds: self.d.ses.conds,
            ld_tree: self.d.p.ld.tree,
            ld_by_surface: self.d.p.ld.by_surface,
            panels: self.panels_value(),
            board: self.board_now().0.to_value(),
            keeps_unsaved: self.d.p.keeps_unsaved,
            others: Vec::new(),
            at: 0,
            doc_path: self
                .d
                .loc
                .doc_path
                .as_ref()
                .map(|p| p.display().to_string()),
            doc_from: self
                .d
                .loc
                .doc_from
                .as_ref()
                .map(|p| p.display().to_string()),
            saved: self.d.loc.saved_combo.get().cloned(),
        }
    }

    /// 作業の保存: 今の文書の様子に、ほかのタブの文書の様子（タブの並び）と今のタブの位置を入れる
    pub(super) fn all_sessions(&mut self) -> Session {
        let mut ses = self.doc_session();
        let ids: Vec<u64> = self.order.clone();
        for &id in &ids {
            if id == self.d.id {
                continue;
            }
            if let Some(s) = self.with_doc(id, |c| c.doc_session()) {
                ses.others.push(s);
            }
        }
        ses.at = ids.iter().position(|&i| i == self.d.id).unwrap_or(0);
        ses
    }

    /// 起動: 作業の保存のほかのタブの文書を開き直し（組合せから系を作る）、前の今のタブに戻す
    pub(super) fn restore_docs(&mut self, others: Vec<Session>, at: usize) {
        if others.is_empty() {
            return;
        }
        let first = self.d.id;
        let mut ids = Vec::new();
        for s in others {
            ids.push(self.add_doc(s));
        }
        // 保存した並び: 今のタブを at に置き、ほかは保存の順
        let mut order = ids;
        order.insert(at.min(order.len()), first);
        self.order = order;
        self.switch_doc(first);
    }
}
