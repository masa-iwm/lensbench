//! 組合せの機構部品の寸法の欄（外形・保持・両端のねじ・穴の表）。カタログの品は読むだけで、
//! 「カタログから外す」で寸法を部品の `mech` に写して編む（BS と同じ型）

use super::*;
use crate::combo::{MechExt, MechPlacement};
use lensbench_gui_kit::widgets::Num;
use lensbench_project::{BoreSpec, HoldSpec, MechOutline, MechSpec, ThreadEnd};

/// 部品 m の寸法の折りたたみ（k は部品の番号）。「品として保存…」を押したら true
pub(super) fn dims_ui(ui: &mut Ui, m: &mut MechPlacement, k: usize) -> bool {
    egui::CollapsingHeader::new(tr("Dimensions"))
        .id_salt(("mech-dims", k))
        .show(ui, |ui| body(ui, m))
        .body_returned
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
    section(ui, &spec);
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
    ui.add_enabled(!m.name.is_empty(), egui::Button::new(tr("Save as a catalog item…")))
        .on_hover_text(tr(
            "Saves these dimensions to a user catalog as a mechanical part item, to use in other projects",
        ))
        .on_disabled_hover_text(tr("Give the part a name to save it"))
        .clicked()
}

/// 断面図: 軸を含む面の断面（横が z、縦が半径。上下に対称）。外形の壁を塗り、穴は抜く。座は保持径の縦の線、
/// 端のねじはオスなら外形の縁、メスなら穴の縁の太い線
fn section(ui: &mut Ui, s: &MechSpec) {
    let len = if s.length > 0.0 {
        s.length
    } else {
        s.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
    };
    let z0 = s.bores.iter().map(|b| b.z0).fold(0.0, f64::min);
    let z1 = s.bores.iter().map(|b| b.z1).fold(len, f64::max);
    let r_out = s.outer_diameter / 2.0;
    let r_max = s
        .bores
        .iter()
        .map(|b| b.diameter / 2.0)
        .chain(s.holds.map(|h| h.diameter.max(h.max_diameter) / 2.0))
        .fold(r_out, f64::max);
    let size = egui::vec2(ui.available_width().clamp(120.0, 320.0), 110.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    resp.on_hover_text(tr(
        "Section through the axis: light goes left to right; walls are filled, bores are open, the seat is the vertical line and end threads are the thick lines",
    ));
    if !(z1 > z0 && r_max > 0.0 && r_max.is_finite() && z1.is_finite()) {
        return;
    }
    let pad = 6.0;
    let inner = rect.shrink(pad);
    let k = (inner.width() as f64 / (z1 - z0)).min(inner.height() as f64 / (2.0 * r_max));
    let cx = inner.center().x - ((z1 - z0) * k / 2.0) as f32;
    let cy = inner.center().y;
    let x = |z: f64| cx + ((z - z0) * k) as f32;
    let y = |r: f64| cy - (r * k) as f32;
    let p = ui.painter_at(rect);
    let v = ui.visuals();
    let wall = v.widgets.inactive.bg_fill;
    let edge = egui::Stroke::new(1.0, v.text_color());
    let bg = v.extreme_bg_color;
    p.rect_filled(rect, 2.0, bg);
    // 外形（0〜長さ、外径）。外径が無ければ穴の外側だけ細く描く
    let outer = |sign: f64| {
        egui::Rect::from_two_pos(
            egui::pos2(x(0.0), y(0.0)),
            egui::pos2(x(len), y(sign * r_out)),
        )
    };
    // 壁を塗って縁取ってから穴を抜く（縁の端の縦の辺と光軸の側の辺は、穴の所では穴の塗りで消える）
    if r_out > 0.0 && len > 0.0 {
        for sg in [1.0, -1.0] {
            p.rect_filled(outer(sg), 0.0, wall);
            p.rect_stroke(outer(sg), 0.0, edge, egui::StrokeKind::Inside);
        }
    }
    // 穴は抜く（背景で塗る）
    for b in &s.bores {
        let r = b.diameter / 2.0;
        p.rect_filled(
            egui::Rect::from_two_pos(egui::pos2(x(b.z0), y(r)), egui::pos2(x(b.z1), y(-r))),
            0.0,
            bg,
        );
        for sg in [1.0, -1.0] {
            p.line_segment(
                [
                    egui::pos2(x(b.z0), y(sg * r)),
                    egui::pos2(x(b.z1), y(sg * r)),
                ],
                edge,
            );
        }
    }
    // 光軸
    p.line_segment(
        [egui::pos2(rect.left(), cy), egui::pos2(rect.right(), cy)],
        egui::Stroke::new(1.0, v.weak_text_color()),
    );
    // 座（保持する要素が当たる位置、保持径）
    let accent = v.selection.bg_fill;
    if let Some(h) = &s.holds {
        let r = h.diameter / 2.0;
        p.line_segment(
            [
                egui::pos2(x(h.seat_z), y(r)),
                egui::pos2(x(h.seat_z), y(-r)),
            ],
            egui::Stroke::new(2.0, accent),
        );
    }
    // 端のねじ: 前は 0 から奥へ、後ろは長さから手前へ（引っ込みの分ずらす）
    let warn = v.warn_fg_color;
    let bore_at = |z: f64| {
        s.bores
            .iter()
            .filter(|b| b.z0 <= z && z <= b.z1)
            .map(|b| b.diameter / 2.0)
            .fold(f64::NAN, f64::min)
    };
    for (t, front) in [(&s.front_thread, true), (&s.back_thread, false)] {
        let Some(t) = t else { continue };
        let (a, b) = if front {
            (t.recess, t.recess + t.length)
        } else {
            (len - t.recess - t.length, len - t.recess)
        };
        let r = if t.male {
            r_out
        } else {
            bore_at((a + b) / 2.0)
        };
        if !(r.is_finite() && r > 0.0 && b > a) {
            continue;
        }
        for sg in [1.0, -1.0] {
            p.line_segment(
                [egui::pos2(x(a), y(sg * r)), egui::pos2(x(b), y(sg * r))],
                egui::Stroke::new(3.0, warn),
            );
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
                seat_back: false,
                max_diameter: 0.0,
            });
        }
        if let Some(h) = &mut s.holds {
            mm(ui, tr("Holding diameter"), &mut h.diameter);
            let lbl = ui.label(tr("Seat z"));
            ui.add(Num::new(&mut h.seat_z).suffix(" mm"))
                .labelled_by(lbl.id)
                .on_hover_text(tr("z of the seat the front of the held element rests on"));
            ui.checkbox(&mut h.seat_back, tr("Seat takes the back"))
                .on_hover_text(tr(
                    "The seat is a fixed lip the back of the element rests on, pressed by a retaining ring on the light-entering side (the front of the element is the seat z minus its thickness)",
                ));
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
