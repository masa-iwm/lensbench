//! 文書のタブをまとめて閉じる（すべて・ほかを）・窓を閉じる: 保存していない文書か計算中の文書があれば名前を並べて 1 回だけ聞き、
//! 保存は 1 つずつ順に。やめたとき・保存できなかったときは 1 枚も閉じない（窓も閉じない）

use super::*;
use docs::Losing;

/// まとめて閉じる途中
pub(super) struct Closing {
    /// 閉じる文書（頼んだときに開いていたもの、タブの順）
    ids: Vec<u64>,
    /// 聞く文書（保存していないか、実行を計算している）
    ask: Vec<Losing>,
    step: Step,
    /// タブではなく窓を閉じる（タブは閉じずに作業の保存へ残し、次に開いたときに戻す）
    quit: bool,
}

/// まとめて閉じる段。聞く以外は次のフレームの始めに進める（[`App::close_docs_step`]）
enum Step {
    /// 「すべて保存して閉じる / 保存せずに閉じる / やめる」を聞いている
    Ask,
    /// 保存していない次の文書を保存する。無ければ閉じる
    Save,
    /// この文書の保存（保存先の窓）を待っている
    Saving(u64),
    /// 閉じる
    Close,
}

impl App {
    /// 窓を閉じる頼みを、書きかけの値か失う変更があれば止める（[`eframe::App::logic`] で呼ぶ）。最小化している・
    /// 描画が遅れている間、eframe は画面を描かずに logic だけを回し、ここで止めないと聞かずに閉じる
    pub(super) fn hold_close(&mut self, ctx: &egui::Context) {
        if cfg!(target_arch = "wasm32") || self.unattended() || self.c.close_ok {
            return;
        }
        let (asked, hidden) = ctx.input(|i| {
            let v = i.viewport();
            (v.close_requested(), v.minimized == Some(true))
        });
        if !asked || !(self.typing(ctx) && !self.quit_again || !self.c.quit_asks().is_empty()) {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.close_held = true;
        if hidden {
            // 聞く窓が見えるように
            frame::to_front(ctx);
        }
    }

    /// 窓を閉じる前に、閉じると失う変更がある文書がどのタブかにあれば聞く
    pub(super) fn close_guard(&mut self, ctx: &egui::Context) {
        let held = std::mem::take(&mut self.close_held);
        if cfg!(target_arch = "wasm32") || self.unattended() || self.c.close_ok {
            return;
        }
        if !held && !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        // 欄に書いている途中なら、値を決めてから閉じ直す
        let waiting = self.held_keys.waiting();
        let ask = if waiting {
            Vec::new()
        } else {
            self.c.quit_asks()
        };
        // 閉じるのを止めるのは 1 回だけ頼む（同じフレームの操作で変わった分は、ここで初めて分かる）
        if !held && (waiting || !ask.is_empty()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if waiting {
            return;
        }
        if ask.is_empty() {
            // 止めた後に失う変更が無くなった（計算が元の値に戻したなど）
            if held {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        self.c.closing_many = Some(Closing {
            ids: self.c.losing(),
            ask,
            step: Step::Ask,
            quit: true,
        });
        (self.c.closing_doc, self.c.closing_pending) = (None, None);
    }

    /// 番号 keep のほかの文書を（None なら全部）閉じる。保存していない変更か計算中の実行があれば聞く
    pub(super) fn ask_close_docs(&mut self, ctx: &egui::Context, keep: Option<u64>) {
        let c = &mut self.c;
        // 1 枚を閉じる確かめの途中なら、こちらに替える
        (c.closing_doc, c.closing_pending) = (None, None);
        let ids: Vec<u64> = (c.order.iter().copied())
            .filter(|&id| Some(id) != keep)
            .collect();
        let dirty = c.unsaved(&ids);
        let ask = c.asks(&dirty, &ids);
        let step = if ask.is_empty() || self.unattended() {
            Step::Close
        } else {
            Step::Ask
        };
        self.c.closing_many = Some(Closing {
            ids,
            ask,
            step,
            quit: false,
        });
        self.close_docs_step(ctx);
    }

    /// まとめて閉じるのを 1 段進める（フレームの始め。前のフレームの操作と作用を当て終えてから呼ぶ）
    pub(super) fn close_docs_step(&mut self, ctx: &egui::Context) {
        let Some(Closing {
            ids,
            ask,
            mut step,
            quit,
        }) = self.c.closing_many.take()
        else {
            return;
        };
        if let Step::Saving(id) = step {
            if self.c.saving() {
                self.c.closing_many = Some(Closing {
                    ids,
                    ask,
                    step,
                    quit,
                });
                return;
            }
            // 保存先の窓をやめた・書けなかった: 1 枚も閉じない（理由は下の行に出ている）
            if self.c.unsaved(&[id]) == [id] {
                return;
            }
            step = Step::Save;
        }
        if let Step::Save = step {
            // 待つ間に変えた文書も数え直す
            let left = if quit {
                self.c.losing()
            } else {
                self.c.unsaved(&ids)
            };
            match left.first() {
                None => step = Step::Close,
                Some(&id) => {
                    // どの文書の保存先かが分かるように、その文書のタブに切り替える
                    self.c.switch_doc(id);
                    if self.c.save_dialog_open() {
                        // 別の保存の窓がもう出ている
                        self.c.d.status = save_as::busy_status();
                        return;
                    }
                    self.c.save(false);
                    step = Step::Saving(id);
                }
            }
        }
        if let Step::Close = step {
            if quit {
                self.c.close_ok = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            for id in ids {
                self.c.close_doc_now(id);
            }
            return;
        }
        self.c.closing_many = Some(Closing {
            ids,
            ask,
            step,
            quit,
        });
    }

    /// まとめて閉じる前の確かめの窓
    pub(super) fn close_docs_window(&mut self, ctx: &egui::Context) {
        let Some(Closing {
            ask,
            step: Step::Ask,
            quit,
            ..
        }) = &self.c.closing_many
        else {
            return;
        };
        let ask = docs::ask_close(ask, false);
        // Some(None) はやめる
        let mut choice = None;
        let mut discard = false;
        egui::Window::new(ask.title)
            .id(egui::Id::unique("docs-close-ask"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(ask.text);
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for n in &ask.names {
                            ui.label(n);
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let Some(save) = ask.save {
                        if ui.button(RichText::new(save).strong()).clicked() {
                            choice = Some(Some(Step::Save));
                        }
                    }
                    if ui.button(ask.discard).clicked() {
                        choice = Some(Some(Step::Close));
                        discard = *quit;
                    }
                    if ui.button(tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(None);
                    }
                });
            });
        match choice {
            None => {}
            Some(None) => self.c.closing_many = None,
            Some(Some(step)) => {
                if let Some(m) = &mut self.c.closing_many {
                    if discard {
                        self.c.discarded.clone_from(&m.ids);
                    }
                    m.step = step;
                }
                ctx.request_repaint();
            }
        }
    }
}

impl Core {
    /// 窓を閉じる前に聞く文書
    fn quit_asks(&mut self) -> Vec<Losing> {
        let dirty = self.losing();
        let ids = self.order.clone();
        self.asks(&dirty, &ids)
    }

    /// ids のうち、閉じる前に聞く文書: 失う変更がある（dirty）か、実行を計算している
    fn asks(&self, dirty: &[u64], ids: &[u64]) -> Vec<Losing> {
        let of = |id: &u64| {
            let (dirty, running) = (dirty.contains(id), self.doc_by_id(*id)?.running());
            (dirty || running).then(|| Losing {
                name: self.doc_label(*id).map(|l| l.0).unwrap_or_default(),
                dirty,
                running,
            })
        };
        ids.iter().filter_map(of).collect()
    }

    /// 窓を閉じると失う変更がある文書（タブの順。裏の文書も、この画面で変えた分を数えてから見る）
    fn losing(&mut self) -> Vec<u64> {
        let ids = self.order.clone();
        (ids.into_iter())
            .filter(|&id| {
                self.with_doc(id, |c| {
                    c.d.doc.sync();
                    c.d.close_loses()
                })
                .unwrap_or(false)
            })
            .collect()
    }

    /// ids のうち、閉じると戻せない変更がある文書（タブの印と同じ基準）
    fn unsaved(&mut self, ids: &[u64]) -> Vec<u64> {
        (ids.iter().copied())
            .filter(|&id| {
                self.with_doc(id, |c| {
                    c.d.doc.sync();
                    c.d.dirty()
                })
                .unwrap_or(false)
            })
            .collect()
    }
}
