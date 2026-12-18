//! 組合せの機構部品の寸法の欄（外形・保持・両端のねじ・穴の表）。カタログの品は読むだけで、
//! 「カタログから外す」で寸法を部品の `mech` に写して編む（BS と同じ型）

use super::*;
use crate::combo::{MechExt, MechPlacement};
use lensbench_gui_kit::widgets::Num;
use lensbench_project::{BoreSpec, HoldSpec, MechOutline, MechSpec, ThreadEnd};

/// 部品 m の寸法の折りたたみ（k は部品の番号）
pub(super) fn dims_ui(ui: &mut Ui, m: &mut MechPlacement, k: usize) {
    egui::CollapsingHeader::new(tr("Dimensions"))
        .id_salt(("mech-dims", k))
        .show(ui, |ui| body(ui, m));
}

fn body(ui: &mut Ui, m: &mut MechPlacement) {
    let lock = m.source.is_some();
    if lock {
        let err_id = ui.scope_id().with("detach-err");
        // ボタンを先に（狭いパネルでも左の見える所に出る）
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("Detach from catalog"))
                .on_hover_text(tr(
                    "Copy the catalog item's dimensions into this part so they can be edited (the system does not change)",
                ))
                .clicked()
            {
                let e = m.detach().err();
                ui.data_mut(|d| match e {
                    Some(e) => {
                        d.insert_temp(err_id, e);
                    }
                    None => d.remove::<String>(err_id),
                });
            }
            ui.weak(tr("The dimensions come from the catalog item"));
        });
        if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }
    let lock = m.source.is_some();
    let spec = match (&m.source, &m.mech) {
        (None, Some(x)) => x.clone(),
        _ => match m.lookup().map(|it| it.mech().cloned()) {
            Ok(Some(x)) => x,
            _ => return,
        },
    };
    let mut s = spec.clone();
    ui.add_enabled_ui(!lock, |ui| spec_fields(ui, &mut s));
    if !lock && s != spec {
        m.mech = Some(s.clone());
    }
    // 検査は展開と同じもの（寸法の誤り）と、mech-check の収まりの注意
    if let Err(e) = s.validate() {
        ui.colored_label(ui.visuals().error_fg_color, format!("⚠ {e}"));
    }
    // 結果は部品を選んでいる間だけ新しくなる（選ぶのをやめても前の値が残る）ので、選んでいる部品の欄にだけ出す
    let selected = crate::combo::mech::selected(ui.ctx()).as_deref() == Some(m.name.as_str());
    if let Some(v) = crate::combo::mech::check(ui.ctx()).filter(|_| selected) {
        for t in crate::combo::mech::fit_lines(&m.name, &v) {
            ui.label(RichText::new(t).small());
        }
    }
}

/// 数の欄（札 label、単位 mm、0 以上）
fn mm(ui: &mut Ui, label: &str, v: &mut f64) -> egui::Response {
    let lbl = ui.label(label);
    ui.add(Num::new(v).range(0.0..=1e5).suffix(" mm"))
        .labelled_by(lbl.id)
}

/// 寸法の欄（外形・保持・両端のねじ・穴の表）
fn spec_fields(ui: &mut Ui, s: &mut MechSpec) {
    // 外形
    ui.horizontal_wrapped(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let square = s.outline == MechOutline::Square;
        egui::ComboBox::from_id_salt("outline")
            .selected_text(if square { tr("Square") } else { tr("Round") })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.outline, MechOutline::Round, tr("Round"));
                ui.selectable_value(&mut s.outline, MechOutline::Square, tr("Square"));
            })
            .response
            .accessible_name(tr("Outline"))
            .on_hover_text(tr(
                "Shape of the simple outline drawn in the layout, 3D and exports",
            ));
        mm(ui, tr("Length"), &mut s.length).on_hover_text(tr(
            "Outline from z 0 to this length (0 uses the bores' z range)",
        ));
        let od = if square {
            tr("Side")
        } else {
            tr("Outer diameter")
        };
        mm(ui, od, &mut s.outer_diameter);
        let lbl = ui.label(tr("Thread"));
        ui.add(egui::TextEdit::singleline(&mut s.thread).desired_width(50.0))
            .labelled_by(lbl.id)
            .on_hover_text(tr(
                "Thread series (e.g. SM1), used to find spacer rings of the same series",
            ));
        mm(ui, tr("Rod spacing"), &mut s.rod_spacing)
            .on_hover_text(tr("Spacing of the cage rods (0 for no cage)"));
    });
    // 保持
    ui.horizontal_wrapped(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let mut on = s.holds.is_some();
        if ui
            .checkbox(&mut on, tr("Holds an element"))
            .on_hover_text(tr("The part holds an optical element (checks protrusion and hold diameter)"))
            .changed()
        {
            let d = s.bores.iter().map(|b| b.diameter).fold(0.0, f64::max);
            s.holds = on.then_some(HoldSpec {
                diameter: if d > 0.0 { d } else { 25.4 },
                seat_z: 0.0,
                max_diameter: 0.0,
            });
        }
        if let Some(h) = &mut s.holds {
            mm(ui, tr("Holding diameter"), &mut h.diameter);
            let lbl = ui.label(tr("Seat z"));
            ui.add(Num::new(&mut h.seat_z).suffix(" mm"))
                .labelled_by(lbl.id)
                .on_hover_text(tr("z of the seat the front of the held element rests on"));
            mm(ui, tr("Max diameter"), &mut h.max_diameter).on_hover_text(tr(
                "Largest element diameter for holders that clamp any diameter from the holding diameter up to this (0 for a fixed diameter)",
            ));
        }
    });
    // 両端のねじ
    thread_end(ui, tr("Front thread"), "front", &mut s.front_thread);
    thread_end(ui, tr("Back thread"), "back", &mut s.back_thread);
    bores_ui(ui, &mut s.bores, s.length);
}

/// 端のねじの行（名前・オスかメス・長さ・引っ込み）
fn thread_end(ui: &mut Ui, label: &str, salt: &str, t: &mut Option<ThreadEnd>) {
    ui.horizontal_wrapped(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let mut on = t.is_some();
        if ui
            .checkbox(&mut on, label)
            .on_hover_text(tr(
                "Thread at this end, checked when parts are connected (the male thread screws into the female one by its length)",
            ))
            .changed()
        {
            *t = on.then(|| ThreadEnd {
                thread: String::new(),
                male: false,
                length: 0.0,
                recess: 0.0,
            });
        }
        let Some(t) = t else {
            return;
        };
        let lbl = ui.label(tr("Name"));
        ui.add(egui::TextEdit::singleline(&mut t.thread).desired_width(50.0))
            .labelled_by(lbl.id)
            .on_hover_text(tr("Thread name (e.g. SM1); mates with the same name"));
        egui::ComboBox::from_id_salt(("thread-sex", salt))
            .selected_text(if t.male { tr("Male") } else { tr("Female") })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut t.male, true, tr("Male"));
                ui.selectable_value(&mut t.male, false, tr("Female"));
            })
            .response
            .accessible_name(trf("{} male or female", &[&label]));
        mm(ui, tr("Thread length"), &mut t.length);
        mm(ui, tr("Recess"), &mut t.recess)
            .on_hover_text(tr("From the end of the part to where the thread starts"));
    });
}

/// 穴の表（1 行 1 つの穴: z0・z1・内径、✖ で消す、＋で足す）
fn bores_ui(ui: &mut Ui, bores: &mut Vec<BoreSpec>, length: f64) {
    ui.label(tr(
        "Bores (z from the part's reference end along the light)",
    ));
    let mut remove = None;
    egui::Grid::new("bores").num_columns(4).show(ui, |ui| {
        let z0 = ui.weak("z0");
        let z1 = ui.weak("z1");
        let d = ui.weak(tr("Inner diameter"));
        ui.end_row();
        for (i, b) in bores.iter_mut().enumerate() {
            ui.push_id((i, "z0"), |ui| {
                ui.add(Num::new(&mut b.z0).suffix(" mm")).labelled_by(z0.id);
            });
            ui.push_id((i, "z1"), |ui| {
                ui.add(Num::new(&mut b.z1).suffix(" mm")).labelled_by(z1.id);
            });
            ui.push_id((i, "d"), |ui| {
                ui.add(Num::new(&mut b.diameter).range(0.0..=1e5).suffix(" mm"))
                    .labelled_by(d.id);
            });
            if ui
                .small_button("✖")
                .accessible_name(trf("Remove bore {}", &[&(i + 1)]))
                .on_hover_text(tr("Remove"))
                .clicked()
            {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        bores.remove(i);
    }
    if ui
        .button(tr("+ Add bore"))
        .on_hover_text(tr("Adds a bore after the last one"))
        .clicked()
    {
        let last = bores.last().copied();
        let z0 = last.map_or(0.0, |b| b.z1);
        bores.push(BoreSpec {
            z0,
            z1: if length > z0 { length } else { z0 + 1.0 },
            diameter: last.map_or(10.0, |b| b.diameter),
        });
    }
}
