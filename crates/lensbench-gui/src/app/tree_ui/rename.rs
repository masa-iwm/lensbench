//! 要素・群・状態の名前を変える窓（木とレンズデータの表の F2・右クリック、表のブロック名とプロパティの頭の名前のダブルクリック）。
//! 使えない名前は、打っている間に理由を出す

use super::super::*;
use lensbench_docedit::elem_doc::rename_ops;
use lensbench_gui_model::state_table::rename_state_ops;
use lensbench_project::doc_ops::DocOp;

pub(in crate::app) struct RenameDlg {
    id: String,
    /// 状態の名前（ほかは要素・群）
    state: bool,
    to: String,
    /// 出したばかり（欄へ移り、全部を選ぶ）
    fresh: bool,
}

impl RenameDlg {
    /// 打った名前にする操作（使えない名前は理由）
    fn ops(&self, p: &lensbench_project::Project) -> Result<Vec<DocOp>, String> {
        match self.state {
            true => rename_state_ops(p, &self.id, &self.to),
            false => rename_ops(p, &self.id, &self.to),
        }
    }
}

impl Core {
    /// 要素・群 `id` の名前を変える窓を出す（文書の要素・群でなければ理由を出す）
    pub(in crate::app) fn ask_rename(&mut self, id: &str) {
        if rename_ops(self.d.doc.truth_ref(), id, id).is_err() {
            return self.fail(tr("Only elements and groups can be renamed here"));
        }
        self.show_rename(id, false);
    }

    /// 状態 `name` の名前を変える窓を出す
    pub(in crate::app) fn ask_rename_state(&mut self, name: &str) {
        self.show_rename(name, true);
    }

    fn show_rename(&mut self, id: &str, state: bool) {
        self.d.p.rename = Some(RenameDlg {
            id: id.to_owned(),
            state,
            to: id.to_owned(),
            fresh: true,
        });
        self.fx.push(msg::Effect::LeaveMenus);
    }

    /// 名前を変える窓（すべてのパネルを描いた後に出す）
    pub(in crate::app) fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.d.p.rename.take() else {
            return;
        };
        let ops = dlg.ops(self.d.doc.truth_ref());
        let mut open = true;
        let mut ok = false;
        let fresh = std::mem::take(&mut dlg.fresh);
        egui::Window::new(trf("Rename {}", &[&dlg.id]))
            .id(egui::Id::unique("lensbench-rename"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                let mut e = egui::TextEdit::singleline(&mut dlg.to)
                    .desired_width(240.0)
                    .show(ui);
                let r = e.response.response.accessible_name(tr("New name"));
                if fresh {
                    let all = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(dlg.to.chars().count()),
                    );
                    e.state.cursor.set_char_range(Some(all));
                    e.state.store(ui.ctx(), r.id);
                }
                r.request_focus();
                match &ops {
                    Err(why) => ui.colored_label(theme::error(ui.visuals()), why),
                    Ok(_) => ui.weak(tr(
                        "Everything that refers to it by name follows (states, variables, mechanical parts, …)",
                    )),
                };
                let enter = !fresh && ui.input(|i| i.key_pressed(Key::Enter));
                let b = ui.add_enabled(ops.is_ok(), egui::Button::new(tr("Rename")));
                ok = b.clicked() || (enter && ops.is_ok());
            });
        if let (true, Ok(ops)) = (ok, ops) {
            if let Err(e) = self.apply_doc_ops(&ops) {
                self.fail(e);
            }
        } else if open && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.d.p.rename = Some(dlg);
        }
    }
}
