//! コマンドパレット（Ctrl+K）: 操作を名前で探して実行する。キーボードだけで、↑↓ で選び Enter で実行、Esc で閉じる。
//! 行の絞り込みと並びは [`lensbench_gui_base::palette`]

use egui::{Key, RichText};

use lensbench_gui_base::i18n::tr;
use lensbench_gui_base::palette::{order, used, Item};

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    pub sel: usize,
    focus: bool,
    /// 開く欄（上の帯の「探す」）の場所。あればその真下に右をそろえて出す
    pub anchor: Option<egui::Rect>,
    /// 最近実行した行の名前（新しい順）。何も打っていないときは先頭に出す
    pub recent: Vec<String>,
}

/// パレットの左上。開く欄があればその真下に右端をそろえ（画面からはみ出さないように）、無ければ中央
fn pos_under(screen: egui::Rect, anchor: Option<egui::Rect>, width: f32) -> egui::Pos2 {
    match anchor {
        Some(a) => {
            let lo = screen.left() + 16.0;
            let hi = (screen.right() - 16.0 - width).max(lo);
            egui::pos2((a.right() - width).clamp(lo, hi), a.bottom() + 4.0)
        }
        None => egui::pos2(screen.center().x - width / 2.0, screen.top() + 70.0),
    }
}

impl Palette {
    pub fn show(&mut self) {
        self.open = true;
        self.query.clear();
        self.sel = 0;
        self.focus = true;
    }

    /// 表示して、選ばれたコマンドを返す
    pub fn ui<C: Clone>(&mut self, ctx: &egui::Context, items: &[Item<C>]) -> Option<C> {
        if !self.open {
            return None;
        }
        let hits = order(items, &self.query, &self.recent);
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        if esc {
            self.open = false;
            return None;
        }
        if down && !hits.is_empty() {
            self.sel = (self.sel + 1) % hits.len();
        }
        if up && !hits.is_empty() {
            self.sel = (self.sel + hits.len() - 1) % hits.len();
        }
        self.sel = self.sel.min(hits.len().saturating_sub(1));
        let mut chosen = None;
        let mut chosen_label = None;
        if enter {
            chosen = hits.get(self.sel).map(|i| i.cmd.clone());
            chosen_label = hits.get(self.sel).map(|i| i.label.clone());
        }
        let screen = ctx.content_rect();
        let width = (screen.width() - 32.0).clamp(240.0, 640.0);
        egui::Area::new(egui::Id::unique("palette"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(pos_under(screen, self.anchor, width))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(tr("Search actions, analyses, panels, workspaces"))
                            .desired_width(f32::INFINITY),
                    );
                    if self.focus {
                        r.request_focus();
                        self.focus = false;
                    }
                    if r.changed() {
                        self.sel = 0;
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(360f32.min(crate::widgets::menu::list_height(ui)))
                        .show(ui, |ui| {
                            if hits.is_empty() {
                                ui.weak(tr("Nothing found"));
                            }
                            for (k, it) in hits.iter().enumerate() {
                                let on = k == self.sel;
                                let resp = ui.selectable_label(on, RichText::new(&it.label));
                                if on && (up || down) {
                                    resp.scroll_to_me(None);
                                }
                                if resp.clicked() {
                                    chosen = Some(it.cmd.clone());
                                    chosen_label = Some(it.label.clone());
                                }
                            }
                        });
                    ui.weak(tr("↑↓ select · Enter run · Esc close"));
                });
            });
        if chosen.is_some() {
            self.open = false;
            if let Some(l) = chosen_label {
                used(&mut self.recent, l);
            }
        }
        chosen
    }
}

#[cfg(test)]
mod pos_tests {
    use super::*;

    /// 欄の真下に右端をそろえ、狭い画面でははみ出さない
    #[test]
    fn under_anchor() {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(2000.0, 900.0));
        let a = egui::Rect::from_min_max(egui::pos2(1500.0, 10.0), egui::pos2(1800.0, 38.0));
        let p = pos_under(screen, Some(a), 640.0);
        assert_eq!(p, egui::pos2(1160.0, 42.0));
        let narrow = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(500.0, 900.0));
        let a = egui::Rect::from_min_max(egui::pos2(100.0, 10.0), egui::pos2(400.0, 38.0));
        let p = pos_under(narrow, Some(a), 468.0);
        assert_eq!(p.x, 16.0);
        assert_eq!(pos_under(screen, None, 640.0).x, 680.0);
    }
}
