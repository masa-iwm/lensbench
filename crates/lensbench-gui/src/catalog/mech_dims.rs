//! 組合せの機構部品の寸法の欄（外形・保持・両端のねじ・穴の表）。カタログの品は読むだけで、
//! 「カタログから外す」で寸法を部品の `mech` に写して編む（BS と同じ型）

use super::*;
use crate::combo::{MechExt, MechPlacement};
use crate::draw_egui as de;
use lensbench_gui_kit::widgets::fields::{check, row, row_marked, section};
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::mech_section;
use lensbench_project::{BoreSpec, HoldSpec, MechOutline, MechSpec, ThreadEnd};

/// 部品 m の寸法の折りたたみ（k は部品の番号）。「品として保存…」を押したら true
pub(super) fn dims_ui(ui: &mut Ui, m: &mut MechPlacement, k: usize) -> bool {
    let id = ("mech-dims", k);
    ui.push_id(id, |ui| {
        section(ui, "mech-dims", tr("Dimensions"), false, |ui| body(ui, m))
    })
    .inner
    .unwrap_or(false)
}

fn body(ui: &mut Ui, m: &mut MechPlacement) -> bool {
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
            _ => return false,
        },
    };
    let mut s = spec.clone();
    // 断面図（z と半径。外形・穴・座・端のねじ）を欄の上に
    section_view(ui, &spec);
    ui.add_enabled_ui(!lock, |ui| spec_fields(ui, &mut s));
    if !lock && s != spec {
        m.mech = Some(s.clone());
    }
    for t in lensbench_gui_model::mech::closed_lines(&s) {
        ui.label(RichText::new(t).small());
    }
    // 検査は展開と同じもの（寸法の誤り）と、mech-check の収まりの注意
    if let Err(e) = s.validate() {
        ui.colored_label(ui.visuals().error_fg_color, format!("⚠ {e}"));
    }
    // 結果は部品を選んでいる間だけ新しくなる（選ぶのをやめても前の値が残る）ので、選んでいる部品の欄にだけ出す
    let selected = crate::combo::mech::selected(ui.ctx()).as_deref() == Some(m.name.as_str());
    if let Some(v) = crate::combo::mech::check(ui.ctx()).filter(|_| selected) {
        for t in lensbench_gui_model::mech::fit_lines(&m.name, &v) {
            ui.label(RichText::new(t).small());
        }
    }
    ui.add_enabled(!m.name.is_empty(), egui::Button::new(tr("Save as a catalog item…")))
        .on_hover_text(tr(
            "Saves these dimensions to a user catalog as a mechanical part item, to use in other projects",
        ))
        .on_disabled_hover_text(tr("Give the part a name to save it"))
        .clicked()
}

/// 断面図の枠（形は [`mech_section::paint`]）
fn section_view(ui: &mut Ui, s: &MechSpec) {
    let size = egui::vec2(ui.available_width().clamp(120.0, 320.0), 110.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    resp.on_hover_text(tr(
        "Section through the axis: light goes left to right; walls are filled, bores are open, the seat is the vertical line and end threads are the thick lines",
    ));
    let v = ui.visuals();
    let look = mech_section::Look {
        back: de::rgba(v.extreme_bg_color),
        wall: de::rgba(v.widgets.inactive.bg_fill),
        edge: de::rgba(v.text_color()),
        axis: de::rgba(v.weak_text_color()),
        seat: de::rgba(v.selection.bg_fill),
        thread: de::rgba(v.warn_fg_color),
    };
    let prims = mech_section::paint(de::rect2(rect), s, &look);
    if prims.is_empty() {
        return;
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, v.extreme_bg_color);
    de::paint2(&p, prims);
}

/// 数の欄（名前 label と説明 hint、単位 mm、0 以上）
fn mm(ui: &mut Ui, label: &str, v: &mut f64, hint: &str) {
    row_marked(
        ui,
        label,
        hint,
        |_| (),
        |ui, lbl| {
            ui.add(Num::new(v).range(0.0..=1e5).suffix(" mm"))
                .labelled_by(lbl)
                .on_hover_text(hint);
        },
    );
}

/// 短い文字の欄
fn text(ui: &mut Ui, label: &str, v: &mut String, hint: &str) {
    row_marked(
        ui,
        label,
        hint,
        |_| (),
        |ui, lbl| {
            lensbench_gui_kit::widgets::word(ui, v, |t| t.desired_width(60.0))
                .labelled_by(lbl)
                .on_hover_text(hint);
        },
    );
}

/// 寸法の欄（外形・保持・両端のねじ・穴の表）
fn spec_fields(ui: &mut Ui, s: &mut MechSpec) {
    // 外形
    let square = s.outline == MechOutline::Square;
    row(ui, tr("Outline"), |ui, lbl| {
        egui::ComboBox::from_id_salt("outline")
            .selected_text(if square { tr("Square") } else { tr("Round") })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.outline, MechOutline::Round, tr("Round"));
                ui.selectable_value(&mut s.outline, MechOutline::Square, tr("Square"));
            })
            .response
            .labelled_by(lbl)
            .on_hover_text(tr(
                "Shape of the simple outline drawn in the layout, 3D and exports",
            ));
    });
    let hint = tr("Outline from z 0 to this length (0 uses the bores' z range)");
    mm(ui, tr("Length"), &mut s.length, hint);
    let od = if square {
        tr("Side")
    } else {
        tr("Outer diameter")
    };
    mm(ui, od, &mut s.outer_diameter, "");
    let hint = tr("Thread series (e.g. SM1), used to find spacer rings of the same series");
    text(ui, tr("Thread"), &mut s.thread, hint);
    let hint = tr("Spacing of the cage rods (0 for no cage)");
    mm(ui, tr("Rod spacing"), &mut s.rod_spacing, hint);
    // 保持
    let mut on = s.holds.is_some();
    if check(ui, &mut on, tr("Holds an element"))
        .on_hover_text(tr(
            "The part holds an optical element (checks protrusion and hold diameter)",
        ))
        .changed()
    {
        let d = s.bores.iter().map(|b| b.diameter).fold(0.0, f64::max);
        s.holds = on.then_some(HoldSpec {
            diameter: if d > 0.0 { d } else { 25.4 },
            seat_z: 0.0,
            seat_back: false,
            max_diameter: 0.0,
            seat_unverified: false,
        });
    }
    if let Some(h) = &mut s.holds {
        let seat = (h.seat_z, h.seat_back);
        mm(ui, tr("Holding diameter"), &mut h.diameter, "");
        row(ui, tr("Seat z"), |ui, lbl| {
            ui.add(Num::new(&mut h.seat_z).suffix(" mm"))
                .labelled_by(lbl)
                .on_hover_text(tr("z of the seat the front of the held element rests on"));
        });
        check(ui, &mut h.seat_back, tr("Seat takes the back")).on_hover_text(tr(
            "The seat is a fixed lip the back of the element rests on, pressed by a retaining ring on the light-entering side (the front of the element is the seat z minus its thickness)",
        ));
        // 座を自分で決めたら「座は未確認」の印を外す
        if (h.seat_z, h.seat_back) != seat {
            h.seat_unverified = false;
        }
        let hint = tr("Largest element diameter for holders that clamp any diameter from the holding diameter up to this (0 for a fixed diameter)");
        mm(ui, tr("Max diameter"), &mut h.max_diameter, hint);
    }
    // 両端のねじ
    thread_end(ui, tr("Front thread"), "front", &mut s.front_thread);
    thread_end(ui, tr("Back thread"), "back", &mut s.back_thread);
    bores_ui(ui, &mut s.bores, s.length);
}

/// 端のねじの欄（名前・オスかメス・長さ・引っ込み）
fn thread_end(ui: &mut Ui, label: &str, salt: &str, t: &mut Option<ThreadEnd>) {
    let mut on = t.is_some();
    if check(ui, &mut on, label)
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
    ui.indent(("thread-end", salt), |ui| {
        let hint = tr("Thread name (e.g. SM1); mates with the same name");
        text(ui, tr("Name"), &mut t.thread, hint);
        row(ui, tr("Side of the thread"), |ui, _| {
            egui::ComboBox::from_id_salt(("thread-sex", salt))
                .selected_text(if t.male { tr("Male") } else { tr("Female") })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut t.male, true, tr("Male"));
                    ui.selectable_value(&mut t.male, false, tr("Female"));
                })
                .response
                .accessible_name(trf("{} male or female", &[&label]));
        });
        mm(ui, tr("Thread length"), &mut t.length, "");
        let hint = tr("From the end of the part to where the thread starts");
        mm(ui, tr("Recess"), &mut t.recess, hint);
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
