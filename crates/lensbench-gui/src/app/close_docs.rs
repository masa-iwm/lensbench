//! 文書のタブをまとめて閉じる（すべて・ほかを）: 保存していない文書があれば 1 回だけ聞き、保存は 1 つずつ順に。
//! やめたとき・保存できなかったときは 1 枚も閉じない

use super::*;

/// まとめて閉じる途中
pub(super) struct Closing {
    /// 閉じる文書（頼んだときに開いていたもの、タブの順）
    ids: Vec<u64>,
    step: Step,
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
    /// 番号 keep のほかの文書を（None なら全部）閉じる。保存していない変更があれば聞く
    pub(super) fn ask_close_docs(&mut self, keep: Option<u64>) {
        let c = &mut self.c;
        // 1 枚・窓を閉じる確かめの途中なら、こちらに替える
        (c.closing_doc, c.closing_pending) = (None, None);
        (c.close_ask, c.close_pending) = (false, false);
        let ids: Vec<u64> = (c.order.iter().copied())
            .filter(|&id| Some(id) != keep)
            .collect();
        let step = if c.unsaved(&ids).is_empty() || self.unattended() {
            Step::Close
        } else {
            Step::Ask
        };
        self.c.closing_many = Some(Closing { ids, step });
        self.close_docs_step();
    }

    /// まとめて閉じるのを 1 段進める（フレームの始め。前のフレームの操作と作用を当て終えてから呼ぶ）
    pub(super) fn close_docs_step(&mut self) {
        let Some(Closing { ids, mut step }) = self.c.closing_many.take() else {
            return;
        };
        if let Step::Saving(id) = step {
            if self.c.saving() {
                self.c.closing_many = Some(Closing { ids, step });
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
            match self.c.unsaved(&ids).first() {
                None => step = Step::Close,
                Some(&id) => {
                    // どの文書の保存先かが分かるように、その文書のタブに切り替える
                    self.c.switch_doc(id);
                    if self.c.saving() {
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
            for id in ids {
                self.c.close_doc_now(id);
            }
            return;
        }
        self.c.closing_many = Some(Closing { ids, step });
    }

    /// まとめて閉じる前の確かめの窓
    pub(super) fn close_docs_window(&mut self, ctx: &egui::Context) {
        let Some(Closing {
            ids,
            step: Step::Ask,
        }) = &self.c.closing_many
        else {
            return;
        };
        let names: Vec<String> = (ids.iter())
            .filter_map(|&id| self.c.doc_label(id))
            .filter_map(|(name, dirty)| dirty.then_some(name))
            .collect();
        // Some(None) はやめる
        let mut choice = None;
        egui::Window::new(tr("Unsaved changes"))
            .id(egui::Id::unique("docs-close-ask"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(tr(
                    "These documents have unsaved changes. Save before closing them?",
                ));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for n in &names {
                            ui.label(format!("● {n}"));
                        }
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new(tr("Save all and close")).strong())
                        .clicked()
                    {
                        choice = Some(Some(Step::Save));
                    }
                    if ui.button(tr("Close without saving")).clicked() {
                        choice = Some(Some(Step::Close));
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
                    m.step = step;
                }
                ctx.request_repaint();
            }
        }
    }
}

impl Core {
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
