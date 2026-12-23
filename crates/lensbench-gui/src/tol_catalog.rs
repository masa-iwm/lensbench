//! 公差の設定の `catalog_tols`（メーカーごとのカタログの玉の公差）の欄。メーカーごとに、玉の公差の項目の値と、
//! 外径・焦点距離・貼り合わせの条件つきの上書き（`rules`、前から順に、条件が合うものを当てる）を書く。
//! 形は lensbench_design::tolerance::catalog_rule。

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_model::run_set::tol::catalog::{Rule, VendorTol, FIELDS, HI_OPS, LO_OPS};

fn cell(ui: &mut Ui, s: &mut String) {
    ui.add(
        egui::TextEdit::singleline(s)
            .desired_width(42.0)
            .hint_text("—"),
    );
}

fn bound(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    b: &mut (String, String),
    ops: &[&str; 2],
) {
    if b.0.is_empty() {
        b.0 = ops[0].into();
    }
    let sym = |o: &str| match o {
        "ge" => "≥",
        "gt" => ">",
        "lt" => "<",
        _ => "≤",
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(sym(&b.0))
        .width(28.0)
        .show_ui(ui, |ui| {
            for o in ops {
                ui.selectable_value(&mut b.0, o.to_string(), sym(o));
            }
        })
        .response
        .accessible_name(tr("Comparison"));
    cell(ui, &mut b.1);
}

/// 欄を描く。presets は組の（名前, 表示名）
pub(crate) fn ui(
    ui: &mut Ui,
    v: &mut Vec<VendorTol>,
    presets: &[(&str, &'static str)],
    weak: egui::Color32,
) {
    ui.label(
        RichText::new(tr(
            "Catalog lens tolerances by vendor (catalog_tols). A name matches if the block's vendor contains it (case-insensitive; * is any other). Empty cells use the defaults. Condition rows apply in order; each match overrides the values.",
        ))
        .small()
        .color(weak),
    );
    let mut del = None;
    for (i, t) in v.iter_mut().enumerate() {
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut t.vendor)
                    .desired_width(90.0)
                    .hint_text(tr("Vendor")),
            );
            egui::ComboBox::from_id_salt(("tc_preset", i))
                .selected_text(if t.preset.is_empty() {
                    tr("By item").to_string()
                } else {
                    presets
                        .iter()
                        .find(|p| p.0 == t.preset)
                        .map_or(t.preset.clone(), |p| tr(p.1).to_string())
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut t.preset, String::new(), tr("By item"));
                    for (k, l) in presets.iter().filter(|p| !p.0.is_empty()) {
                        ui.selectable_value(&mut t.preset, k.to_string(), tr(l));
                    }
                })
                .response
                .accessible_name(tr("Preset"));
            if ui.small_button("✖").on_hover_text(tr("Delete")).clicked() {
                del = Some(i);
            }
        });
        if !t.preset.is_empty() {
            continue;
        }
        let mut rdel = None;
        egui::Grid::new(("tc_grid", i))
            .num_columns(FIELDS.len() + 2)
            .spacing([4.0, 2.0])
            .show(ui, |ui| {
                ui.label("");
                for (_, l, u) in FIELDS {
                    ui.label(
                        RichText::new(if u.is_empty() {
                            tr(l).to_string()
                        } else {
                            format!("{} [{}]", tr(l), tr(u))
                        })
                        .small(),
                    );
                }
                ui.end_row();
                ui.label(tr("Default"));
                for f in t.fields.iter_mut() {
                    cell(ui, f);
                }
                ui.end_row();
                for (j, r) in t.rules.iter_mut().enumerate() {
                    ui.label(trf("Condition {}", &[&(j + 1)]));
                    for f in r.fields.iter_mut() {
                        cell(ui, f);
                    }
                    if ui.small_button("✖").clicked() {
                        rdel = Some(j);
                    }
                    ui.end_row();
                }
            });
        for (j, r) in t.rules.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(trf("Condition {}", &[&(j + 1)]))
                        .small()
                        .color(weak),
                );
                ui.label(tr("Diameter"));
                bound(ui, ("tc_dl", i, j), &mut r.dia_lo, &LO_OPS);
                bound(ui, ("tc_dh", i, j), &mut r.dia_hi, &HI_OPS);
                ui.label(tr("|Focal length|"));
                bound(ui, ("tc_el", i, j), &mut r.efl_lo, &LO_OPS);
                bound(ui, ("tc_eh", i, j), &mut r.efl_hi, &HI_OPS);
                egui::ComboBox::from_id_salt(("tc_cem", i, j))
                    .selected_text(match r.cemented {
                        None => tr("Any lens type"),
                        Some(true) => tr("Cemented"),
                        Some(false) => tr("Singlet"),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut r.cemented, None, tr("Any lens type"));
                        ui.selectable_value(&mut r.cemented, Some(true), tr("Cemented"));
                        ui.selectable_value(&mut r.cemented, Some(false), tr("Singlet"));
                    })
                    .response
                    .accessible_name(tr("Cemented"));
            });
        }
        if let Some(j) = rdel {
            t.rules.remove(j);
        }
        if ui.small_button(tr("＋ Condition")).clicked() {
            t.rules.push(Rule::default());
        }
    }
    if let Some(i) = del {
        v.remove(i);
    }
    if ui.button(tr("＋ Vendor")).clicked() {
        v.push(VendorTol::default());
    }
}
