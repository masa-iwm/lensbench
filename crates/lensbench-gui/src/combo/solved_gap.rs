//! ソルブ・ピックアップで決まるレイアウト図の寸法（[`SolvedGap`]）の、フレームごとの写しと欄

use egui::Ui;
use lensbench_docedit::figure::{gap_before, SolvedGap};
use lensbench_gui_kit::widgets::fields;
use std::sync::Arc;

/// フレームごとの寸法の写し（要素の欄・システムの設定は View を持たないので、egui の文脈から引く）
fn key() -> egui::Id {
    egui::Id::unique("lensbench-solved-gaps")
}

/// 今のフレームの寸法を置く（App がフレームの始めに）
pub(crate) fn store(ctx: &egui::Context, all: Vec<SolvedGap>) {
    ctx.data_mut(|d| d.insert_temp(key(), Arc::new(all)));
}

/// 今のフレームの寸法 g（置いていなければ無い）
pub(crate) fn current(ctx: &egui::Context, g: usize) -> Option<SolvedGap> {
    let all = ctx.data(|d| d.get_temp::<Arc<Vec<SolvedGap>>>(key()))?;
    SolvedGap::find(&all, g).cloned()
}

/// 入力欄の代わりに、今の値（印付き）と変えられない理由を出す
pub(crate) fn show(sv: &SolvedGap, ui: &mut Ui, label: &str) {
    fields::row(ui, label, |ui, _| {
        ui.label(format!(
            "{} mm {}",
            crate::json_view::fmt_num((sv.value * 1e4).round() / 1e4),
            sv.mark
        ))
        .on_hover_text(sv.reason());
    });
}

impl super::View {
    /// 要素 k の前の間隔がソルブで決まる（光軸に沿って動かすと、後の間隔だけ変わって後ろの要素がずれる）
    pub(crate) fn before_solved(&self, k: usize) -> bool {
        SolvedGap::find(&self.solved, gap_before(k)).is_some()
    }
}

impl super::View {
    /// 図の拡大（対数）と移動（画面の pt）。試験用の口 test_state が見る（combo.rs が大きいのでここに置く）
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn zoom_pan(&self) -> (f32, egui::Vec2) {
        (self.zoom.log, crate::draw_egui::vec(self.zoom.pan))
    }
}
