//! 公差のパネルの補償のしかた・評価のしかた・逆感度の欄と、結果の締めた公差の表・代理モデルの確かめ

use egui::{RichText, Ui};
use serde_json::Value;

use super::TolPanel;
use crate::i18n::{tr, trf};
use crate::json_view::fmt_num;
use crate::optim_panel::small_edit;
use lensbench_design::tolerance::ToleranceReport;
use serde_json::Map;

/// 補償のしかたと逆感度の欄
pub(super) fn settings(ui: &mut Ui, p: &mut TolPanel) {
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(tr("Compensation"));
        let modes = [
            ("optimize", tr("Optimize (DLS)")),
            ("paraxial", tr("Paraxial focus")),
            ("none", tr("None")),
        ];
        egui::ComboBox::from_id_salt("tol_comp_mode")
            .selected_text(
                modes
                    .iter()
                    .find(|m| m.0 == p.comp_mode)
                    .map_or(p.comp_mode.clone(), |m| m.1.to_string()),
            )
            .show_ui(ui, |ui| {
                for (k, l) in &modes {
                    ui.selectable_value(&mut p.comp_mode, k.to_string(), *l);
                }
            })
            .response
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "Paraxial focus keeps the paraxial image distance by the thickness before the image (the compensators are not used); None evaluates without compensation",
            ));
    });
    method_ui(ui, p);
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(tr("Inverse sensitivity"));
        let kinds = [
            ("none", tr("Off")),
            ("limit", tr("Limit (criterion value)")),
            ("increment", tr("Increment (change from nominal)")),
        ];
        let before = p.inverse.clone();
        egui::ComboBox::from_id_salt("tol_inverse")
            .selected_text(
                kinds
                    .iter()
                    .find(|m| m.0 == p.inverse)
                    .map_or(p.inverse.clone(), |m| m.1.to_string()),
            )
            .show_ui(ui, |ui| {
                for (k, l) in &kinds {
                    ui.selectable_value(&mut p.inverse, k.to_string(), *l);
                }
            })
            .response
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "Tightens each tolerance limit (each side separately) until the criterion reaches the value; limits are never widened. Monte Carlo then uses the tightened limits",
            ));
        if p.inverse != before {
            // 欄で選び直したら、欄で表せなかった読んだ値は捨てる
            p.extra.remove("inverse");
        }
        if p.inverse != "none" {
            small_edit(ui, &mut p.inverse_value, 90.0, "0.02");
            let lbl = ui.label(tr("Do not adjust"));
            small_edit(ui, &mut p.inverse_skip, 160.0, "lens1 dx, 3.t").labelled_by(lbl.id);
        }
    });
}

/// 逆感度の設定 {"limit" か "increment", "skip"} を欄（種類, 値, 締めない名前）に。欄で表せなければ None
pub(super) fn fields(x: &Value) -> Option<(String, String, String)> {
    let o = x.as_object()?;
    let mut kind = None;
    let mut skip = String::new();
    for (k, v) in o {
        match k.as_str() {
            "limit" | "increment" if kind.is_none() => {
                kind = Some((k.clone(), fmt_num(v.as_f64()?)))
            }
            "skip" => {
                skip = v
                    .as_array()?
                    .iter()
                    .map(|t| t.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()?
                    .join(", ")
            }
            _ => return None,
        }
    }
    let (k, v) = kind?;
    Some((k, v, skip))
}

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

/// 代理モデルの確かめで許す差の既定（lensbench-design の tolerance の surrogate_tol と同じ）
pub(super) const SURROGATE_TOL: f64 = 0.2;

/// 評価のしかた（method）と許す差（surrogate_tol）を設定に書く。既定の値は書かない
pub(super) fn put_method(p: &TolPanel, m: &mut Map<String, Value>) {
    if p.method == "surrogate" {
        m.remove("method");
        if (p.surrogate_tol - SURROGATE_TOL).abs() < 1e-12 {
            m.remove("surrogate_tol");
        } else {
            m.insert(
                "surrogate_tol".into(),
                crate::tol_catalog::num_val(p.surrogate_tol),
            );
        }
    } else {
        m.insert("method".into(), Value::String(p.method.clone()));
        m.remove("surrogate_tol");
    }
}

/// 評価のしかたの欄（代理モデルなら許す差も）
fn method_ui(ui: &mut Ui, p: &mut TolPanel) {
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(tr("Evaluation"));
        let modes = [
            ("surrogate", tr("Surrogate model")),
            ("full", tr("Full trace of each trial")),
        ];
        egui::ComboBox::from_id_salt("tol_method")
            .selected_text(
                modes
                    .iter()
                    .find(|m| m.0 == p.method)
                    .map_or(p.method.clone(), |m| m.1.to_string()),
            )
            .show_ui(ui, |ui| {
                for (k, l) in &modes {
                    ui.selectable_value(&mut p.method, k.to_string(), *l);
                }
            })
            .response
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "The surrogate model evaluates the trials and sensitivities from first-order sensitivities at the nominal system, checks some of them by full traces, and traces every trial fully when the difference exceeds the allowed value",
            ));
        if p.method == "surrogate" {
            let lbl = ui.label(tr("Allowed difference"));
            ui.add(
                crate::widgets::Num::new(&mut p.surrogate_tol)
                    .range(1e-6..=100.0)
                    .max_decimals(6),
            )
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "Largest difference between the surrogate model and full traces, relative to the increase of the merit function (surrogate_tol)",
            ));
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
