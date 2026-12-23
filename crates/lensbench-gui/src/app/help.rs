//! ヘルプの窓（キーの一覧など。app.rs から分けた）

use super::*;
use lensbench_gui_model::keys::{self, Group};

impl Core {
    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.help_open;
        // 画面の中央に、高さは画面の 8 割まで（上の帯に重ねず、下が切れない。中はスクロール）
        let screen = ctx.content_rect();
        egui::Window::new(tr("Keyboard shortcuts"))
            .open(&mut open)
            .default_width(460.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .max_height(screen.height() * 0.8)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("keys").striped(true).show(ui, |ui| {
                    for (k, v) in keys::app() {
                        ui.label(RichText::new(k).monospace().strong());
                        ui.label(v);
                        ui.end_row();
                    }
                });
                for Group { title, keys } in keys::groups() {
                    ui.separator();
                    ui.strong(title);
                    egui::Grid::new(("keys", title)).striped(true).show(ui, |ui| {
                        for (k, v) in keys {
                            ui.label(RichText::new(k).monospace().strong());
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                }
                ui.separator();
                ui.label(
                    RichText::new(tr("Drag a tab to reorder, split or float panels. Right-click a tab to move it to a separate window (another monitor).")).small(),
                );
                });
            });
        self.help_open = open;
    }
}
