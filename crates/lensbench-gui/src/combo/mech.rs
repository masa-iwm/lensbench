//! 組合せに置く機構部品（[`MechPlacement`]）

use serde_json::Value;

pub(crate) use lensbench_docedit::elem::{MechExt, MechPlacement};

/// レイアウト図で選んだ部品の札の行（[`lensbench_gui_model::mech::card`]。注意は置いてある mech-check の結果から）
pub(crate) fn card(ctx: &egui::Context, m: &MechPlacement) -> Vec<String> {
    let v = check(ctx).unwrap_or_default();
    lensbench_gui_model::mech::card(m, &v)
}

/// 選んだ機構部品の名前（egui のメモリ。文書の選択を描く前に写す）
pub(crate) fn sel_id() -> egui::Id {
    egui::Id::unique("lensbench-mech-sel")
}

/// 選んでいる部品の名前
pub(crate) fn selected(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(sel_id()))
}

/// 部品を選ぶ（None で外す）
pub(crate) fn select(ctx: &egui::Context, name: Option<&str>) {
    ctx.data_mut(|d| match name {
        Some(n) => {
            d.insert_temp(sel_id(), n.to_string());
        }
        None => {
            d.remove::<String>(sel_id());
        }
    });
}

/// 選んだ部品の札と設定に出す mech-check の結果（app が毎フレーム置く。値が Null なら計算中）
fn check_id() -> egui::Id {
    egui::Id::unique("lensbench-mech-check")
}

/// 札に出す mech-check の結果を置く（None は計算中）
pub(crate) fn put_check(ctx: &egui::Context, v: Option<std::sync::Arc<Value>>) {
    let v = v.unwrap_or_else(|| std::sync::Arc::new(Value::Null));
    ctx.data_mut(|d| d.insert_temp(check_id(), v));
}

/// 札に出す mech-check の結果（まだ置かれていなければ None）
pub(crate) fn check(ctx: &egui::Context) -> Option<std::sync::Arc<Value>> {
    ctx.data(|d| d.get_temp(check_id()))
}
