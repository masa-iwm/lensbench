//! 文書のタブ: 上の帯の下のタブの並び、切り替え・新しいタブ・閉じる（保存の確かめ）と、裏の文書の処理
//! （順番待ちの返事の受け取り・別の窓のパネル）。裏の文書は今の文書と入れ替えて同じ処理を回す（[`Core::with_doc`]）

use super::doc::DocAct;
use super::*;
use lensbench_gui_kit::widgets::menu;
use lensbench_gui_model::menu as model;

/// タブの間
const TAB_GAP: f32 = 6.0;

/// 字の幅
fn text_width(ui: &Ui, t: &str, font: &egui::FontId) -> f32 {
    let g = ui
        .painter()
        .layout_no_wrap(t.to_owned(), font.clone(), egui::Color32::WHITE);
    g.size().x
}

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
            self.close_docs_step(ctx);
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
            DocAct::CloseAll => self.ask_close_docs(ctx, None),
            DocAct::CloseOthers(id) => self.ask_close_docs(ctx, Some(id)),
            // 窓を出す・聞くだけの操作は（Msg の処理で済む）
            DocAct::OpenHere | DocAct::OpenAll(_) | DocAct::AddStates | DocAct::FromTable => {}
        }
        ctx.request_repaint();
    }

    /// 文書を閉じる。保存していない変更か計算中の実行があれば、その文書に切り替えて確かめる
    fn ask_close_doc(&mut self, id: u64) {
        // タブは閉じると戻せないので、保存先の無い文書も中身があれば聞く（タブの印と同じ基準）
        let loses = self.c.with_doc(id, |c| {
            c.d.doc.sync();
            c.d.dirty() || c.d.running()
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

    /// 文書のタブの帯（上の帯の下）。押すと切り替え、× で閉じる、＋で新しいタブ、▾ で一覧。あふれたら長い名前を縮め、
    /// それでも入らなければホイールで横に送る（スクロールバーはタブに重なるので出さない）。今のタブは見える所まで送る
    pub(super) fn doc_tabs(&mut self, ui: &mut Ui) {
        let docs = model::Host::open_docs(self);
        let several = docs.len() > 1;
        // ＋（と▾）は送らずに、いつも出しておく
        let gap = ui.spacing().item_spacing.x;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let pad = 2.0 * ui.spacing().button_padding.x;
        let button = |t: &str| text_width(ui, t, &font) + pad + gap;
        let list = if several { button("▼") } else { 0.0 };
        let room = ui.available_width() - button("+") - list;
        let close = text_width(ui, "×", &font);
        let wide = |t: &str| text_width(ui, t, &font) + pad + close + 2.0 * gap + TAB_GAP;
        let names = docs.iter().map(|d| d.text.clone()).collect();
        let names = docs::tab_names(names, room, wide);
        let mut act = None;
        // 今のタブ・数・名前の縮め方・幅が変わったら送る
        let key = (self.c.d.id, names.clone(), room as i32);
        let seen = egui::Id::unique("doc-tab-shown");
        let bring = ui.data(|d| d.get_temp(seen)) != Some(key.clone());
        ui.horizontal(|ui| {
            // 横にしか送らないので、縦のホイールでも送る
            let was = std::mem::replace(&mut ui.style_mut().always_scroll_the_only_direction, true);
            egui::ScrollArea::horizontal()
                .id_salt("doc-tabs")
                .max_width(room.max(0.0))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.style_mut().always_scroll_the_only_direction = was;
                    ui.horizontal(|ui| {
                        for (d, name) in docs.iter().zip(&names) {
                            let r = ui.scope(|ui| self.doc_tab(ui, d, name, several, &mut act));
                            if d.now && bring {
                                ui.scroll_to_rect(r.response.rect, None);
                            }
                            ui.add_space(TAB_GAP);
                        }
                    });
                });
            ui.style_mut().always_scroll_the_only_direction = was;
            let new = ui.small_button("+");
            if new.on_hover_text(tr("New document tab (Ctrl+T)")).clicked() {
                act = Some(DocAct::New);
            }
            if several {
                let ctx = ui.ctx().clone();
                let mut cmd = None;
                let list = menu::menu_button(ui, "▼", |ui| {
                    self.rows_ui(&ctx, ui, model::doc_rows(self), &mut cmd);
                });
                let list = list.response.on_hover_text(tr("Open documents"));
                list.accessible_name(tr("Open documents"));
                self.c.msgs.extend(cmd);
            }
        });
        ui.data_mut(|d| d.insert_temp(seen, key));
        if let Some(a) = act {
            self.c.doc_req = Some(a);
        }
    }

    /// タブ 1 つ（`name` は出す名前）と、閉じる ×
    fn doc_tab(
        &self,
        ui: &mut Ui,
        d: &model::OpenDoc,
        name: &str,
        several: bool,
        act: &mut Option<DocAct>,
    ) {
        let mut text = RichText::new(name);
        if d.now {
            text = text.strong();
        }
        let r = ui.selectable_label(d.now, text);
        // 縮めた名前でも、読み上げは全部
        let r = r.accessible_name(d.text.clone());
        let doc = self.c.doc_by_id(d.id);
        let path = doc.and_then(|d| d.loc.shown());
        let r = match path {
            Some(p) => r.on_hover_text(p.display().to_string()),
            None => r,
        };
        let r = match doc.and_then(|d| d.p.runs.running_text()) {
            Some(t) => r.on_hover_text(t),
            None => r,
        };
        if r.clicked() && !d.now {
            *act = Some(DocAct::Switch(d.id));
        }
        if r.middle_clicked() {
            *act = Some(DocAct::Close(d.id));
        }
        menu::context_menu(&r, |ui| {
            if ui.button(tr("Close all (Ctrl+Shift+W)")).clicked() {
                ui.close();
                *act = Some(DocAct::CloseAll);
            }
            let others = egui::Button::new(tr("Close others"));
            if ui.add_enabled(several, others).clicked() {
                ui.close();
                *act = Some(DocAct::CloseOthers(d.id));
            }
        });
        let weak = theme::weak_text(ui.visuals());
        let x = ui
            .add(egui::Button::new(RichText::new("×").color(weak)).frame(false))
            .on_hover_text(tr("Close this document (Ctrl+W)"));
        if x.clicked() {
            *act = Some(DocAct::Close(d.id));
        }
    }

    /// 文書を閉じる前の「保存 / 保存しない / やめる」と、保存してから閉じるのを待つ
    pub(super) fn doc_close_guard(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.c.closing_pending {
            if self.c.d.id != id || self.c.d.status.error {
                self.c.closing_pending = None;
            } else if !self.c.dirty() && !self.c.busy_short() {
                // 実行の計算は待たない（閉じると止まる）
                self.c.closing_pending = None;
                self.c.close_doc_now(id);
            } else if !self.c.busy_short() && !self.c.saving() {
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
        let (name, dirty) = self.c.doc_label(id).unwrap_or_default();
        let running = self.c.d.running();
        if !dirty && !running {
            // 聞いている間に計算が終わった（結果を見てから閉じられるように残す）か、変更が無くなった
            self.c.closing_doc = None;
            return;
        }
        let losing = docs::Losing {
            name,
            dirty,
            running,
        };
        let ask = docs::ask_close(&[losing], true);
        let mut choice = None;
        egui::Window::new(ask.title)
            .id(egui::Id::unique("doc-close-ask"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(ask.text);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let Some(save) = ask.save {
                        if ui.button(RichText::new(save).strong()).clicked() {
                            choice = Some(0);
                        }
                    }
                    if ui.button(ask.discard).clicked() {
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

impl Core {
    /// 今の文書の開いていた様子（作業の保存。パネルの並び・設定も）
    pub(super) fn doc_session(&self) -> Session {
        let saved = self.d.loc.saved_combo.get();
        // 「保存しないで閉じる」を選んだ文書は、最後に保存した形で戻す
        let last = saved.filter(|_| self.discarded.contains(&self.d.id));
        let mut board = self.board_now().0;
        let keeps_unsaved = self.d.p.keeps_unsaved && last.is_none();
        let mut panels = self.panels_value();
        let mut params = self.d.ses.params.clone();
        let mut saved_sets = (self.d.sets_changed()).then(|| self.d.loc.saved_sets.clone());
        let mut filed_cards = false;
        if let Some(last) = last {
            let (filed, design) = super::board_doc::filed(self.d.loc.doc_path.as_deref());
            filed_cards = self.d.cards_changed();
            if filed_cards {
                board = filed;
                // カードを書いていないファイルは、最初のカード
                if board.cards.is_empty() && board.spaces.is_empty() {
                    board.cards = Space::Build.first_cards(&last.project);
                }
            } else if self.d.p.keeps_unsaved {
                (board.compare, board.keeps) = (filed.compare, filed.keeps);
            }
            // 公差などの設定は、捨てた変更の要素や面の番号を指していることがある
            panels = design;
            if let Some(s) = saved_sets.take() {
                params = s.params;
            }
        }
        Session {
            combo: last.cloned().unwrap_or_else(|| self.d.doc.mark_ref()),
            area_tabs: Some(self.d.lay.clone()),
            params,
            view_plane: self.d.ses.view_plane,
            // 像面を置く所は今の見方で、次に開いたときは像面に戻す（動き・絞りの位置と同じ）
            conds: Conds {
                image: None,
                ..self.d.ses.conds.clone()
            },
            panels,
            board: board.to_value(),
            filed_cards,
            keeps_unsaved,
            saved_sets,
            others: Vec::new(),
            at: 0,
            doc_path: self
                .d
                .loc
                .doc_path
                .as_ref()
                .map(|p| p.display().to_string()),
            doc_mark: self.d.loc.doc_mark.clone(),
            doc_from: self
                .d
                .loc
                .doc_from
                .as_ref()
                .map(|p| p.display().to_string()),
            saved: saved.cloned(),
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
