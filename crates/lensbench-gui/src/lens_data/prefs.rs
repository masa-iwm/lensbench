//! 出す列を選ぶ欄

use egui::Ui;

use super::{Col, LensTable};

/// 出す列を選ぶ欄
pub(super) fn columns_menu(ui: &mut Ui, pf: &mut LensTable) {
    let par = lensbench_gui_base::i18n::tr("Parameters").to_string();
    for c in Col::all(1) {
        let label = match c {
            Col::Par(_) => par.clone(),
            c => c.header(None),
        };
        let mut on = pf.shown(c);
        if ui
            .add_enabled(c.can_hide(), egui::Checkbox::new(&mut on, label))
            .changed()
        {
            pf.hide.retain(|h| h != c.field());
            if !on {
                pf.hide.push(c.field().to_string());
            }
        }
    }
}
