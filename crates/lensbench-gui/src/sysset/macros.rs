//! ZPL マクロの欄（決まりは [`lensbench_gui_model::macros`]）

use egui::{RichText, Ui};
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::macros;

/// 欄を描く。変えたら true
pub(crate) fn ui<C: SysParts + SysHead>(ui: &mut Ui, c: &mut C, weak: egui::Color32) -> bool {
    let mut changed = false;
    ui.label(RichText::new(macros::about()).small().color(weak));
    let mut drop = None;
    let mut rename = None;
    for i in 0..c.sys().macros.len() {
        let name = c.sys().macros[i].name.clone();
        let mut src = c.sys().macros[i].source.clone();
        ui.add_space(4.0);
        let used = macros::uses(c, i);
        let lbl = ui.label(RichText::new(format!("{}. {name}", i + 1)).strong());
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Macro name")).color(weak));
            if let Some(n) = name_field(ui, &name) {
                rename = Some((i, n));
            }
            let b = ui
                .add_enabled(used == 0, egui::Button::new("🗑").small())
                .on_hover_text(tr("Delete the macro"))
                .on_disabled_hover_text(macros::in_use(used).unwrap_or_default());
            if b.clicked() {
                drop = Some(i);
            }
        });
        let r = ui
            .add(
                egui::TextEdit::multiline(&mut src)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(lbl.id);
        if let Some(e) = macros::problem(&src) {
            ui.colored_label(lensbench_gui_kit::theme::error(ui.visuals()), e);
        }
        if r.changed() {
            macros::set_source(c, i, &src);
            changed = true;
        }
    }
    if let Some((i, n)) = rename {
        match macros::rename(c, i, &n) {
            Ok(()) => changed = true,
            Err(e) => {
                ui.colored_label(lensbench_gui_kit::theme::error(ui.visuals()), e);
            }
        }
    }
    if let Some(i) = drop {
        changed |= macros::remove(c, i);
    }
    ui.add_space(4.0);
    if ui.button(tr("+ Add macro")).clicked() {
        macros::add(c);
        changed = true;
    }
    changed
}

/// 名前の欄。決めた名前（変わったときだけ）
fn name_field(ui: &mut Ui, name: &str) -> Option<String> {
    let mut t = name.to_string();
    let hint = tr("Macro name");
    lensbench_gui_kit::widgets::word(ui, &mut t, |e| e.desired_width(160.0).hint_text(hint))
        .on_hover_text(hint);
    Some(t.trim().to_string()).filter(|n| n != name)
}
