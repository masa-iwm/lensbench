//! 動きの位置が決めている量（群の移動・物体距離）の、フレームごとの写しと、欄の代わりに出す値

use egui::Ui;
use lensbench_docedit::figure::MOVED;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::position::{moved_reason, Moved, Positions};
use std::collections::BTreeMap;
use std::sync::Arc;

fn key() -> egui::Id {
    egui::Id::unique("lensbench-moved-values")
}

/// 今のフレームの量を置く（App がフレームの始めに。要素の欄・システムの設定は位置を持たないので、egui の文脈から引く）
pub(crate) fn store(ctx: &egui::Context, at: &Positions) {
    ctx.data_mut(|d| d.insert_temp(key(), Arc::new(at.all_moved().clone())));
}

/// 量 at（`G2.shift`・`object_distance`）を動きの位置が決めていれば、欄の代わりに値と理由を出して true
pub(crate) fn row(ui: &mut Ui, label: &str, at: &str) -> bool {
    let all = ui.data(|d| d.get_temp::<Arc<BTreeMap<String, Moved>>>(key()));
    let Some(m) = all.as_ref().and_then(|a| a.get(at)) else {
        return false;
    };
    let v = m.value.map_or("∞".into(), |x| {
        format!("{} mm", crate::json_view::fmt_num((x * 1e4).round() / 1e4))
    });
    fields::row(ui, label, |ui, _| {
        ui.label(format!("{v} {MOVED}"))
            .on_hover_text(moved_reason());
    });
    let weak = lensbench_gui_kit::theme::weak_text(ui.visuals());
    ui.label(egui::RichText::new(moved_reason()).small().color(weak));
    true
}
