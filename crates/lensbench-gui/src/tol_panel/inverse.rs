//! 公差のパネルの結果の、逆感度で締めた公差の表と代理モデルの確かめ

use crate::json_view::fmt_num;
use egui::{RichText, Ui};
use lensbench_design::tolerance::ToleranceReport;
use lensbench_gui_base::i18n::{tr, trf};

/// 逆感度で締めた公差の表（締めた公差だけ。元の範囲 → 締めた範囲）
pub(super) fn table(
    ui: &mut Ui,
    inv: &lensbench_design::tol_report::InverseInfo,
    weak: egui::Color32,
) {
    let head = if inv.mode == "increment" {
        trf(
            "Inverse sensitivity: increment {} (criterion limit {}), {} tolerances tightened",
            &[
                &fmt_num(inv.value),
                &fmt_num(inv.limit),
                &inv.tightened.to_string(),
            ],
        )
    } else {
        trf(
            "Inverse sensitivity: limit {}, {} tolerances tightened",
            &[&fmt_num(inv.limit), &inv.tightened.to_string()],
        )
    };
    ui.label(RichText::new(head).strong());
    let rows: Vec<_> = inv
        .tolerances
        .iter()
        .filter(|t| t.tightened_lo || t.tightened_hi)
        .collect();
    if rows.is_empty() {
        ui.label(
            RichText::new(tr(
                "No tolerance reaches the criterion; the limits are unchanged",
            ))
            .small()
            .color(weak),
        );
        return;
    }
    egui::Grid::new("tol_inverse_grid")
        .striped(true)
        .show(ui, |ui| {
            ui.label(RichText::new(tr("Tolerance")).strong());
            ui.label(RichText::new(tr("Min")).strong());
            ui.label(RichText::new(tr("Max")).strong());
            ui.end_row();
            let side = |ui: &mut Ui, v0: f64, v: f64, t: bool| {
                if t {
                    ui.label(format!("{} → {}", fmt_num(v0), fmt_num(v)));
                } else {
                    ui.label(RichText::new(fmt_num(v)).color(weak));
                }
            };
            for t in rows {
                ui.label(&t.label);
                side(ui, t.lo0, t.lo, t.tightened_lo);
                side(ui, t.hi0, t.hi, t.tightened_hi);
                ui.end_row();
            }
        });
}

/// 結果の代理モデルの確かめ（差の最大と、全追跡に戻したか）
pub(super) fn surrogate_note(ui: &mut Ui, r: &ToleranceReport, weak: egui::Color32) {
    let Some(s) = &r.surrogate else {
        return;
    };
    ui.label(
        RichText::new(trf(
            "Surrogate model: largest difference {} in {} full-trace checks",
            &[&fmt_num(s.max_err), &s.checks.len()],
        ))
        .small()
        .color(weak),
    );
    if s.fell_back {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            tr("The surrogate model differed by more than the allowed value, so every trial was traced fully"),
        );
    }
}
