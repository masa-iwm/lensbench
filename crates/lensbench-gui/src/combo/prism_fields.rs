//! プリズムの要素の欄（種類・寸法・ガラス・使い方・置き方・膜・反射の順）

use lensbench_project::prism::{PrismKind, PrismSpec, RightUse};

use super::*;

const KINDS: [PrismKind; 5] = [
    PrismKind::RightAngle,
    PrismKind::Roof,
    PrismKind::CornerCube,
    PrismKind::KnifeEdge,
    PrismKind::HypotenuseMirror,
];

pub(crate) fn kind_label(k: PrismKind) -> &'static str {
    match k {
        PrismKind::RightAngle => tr("Right-angle prism"),
        PrismKind::Roof => tr("Roof (hollow)"),
        PrismKind::CornerCube => tr("Corner cube"),
        PrismKind::KnifeEdge => tr("Knife-edge mirror"),
        PrismKind::HypotenuseMirror => tr("Hypotenuse mirror"),
    }
}

pub(crate) fn use_label(m: RightUse) -> &'static str {
    match m {
        RightUse::Fold => tr("Fold 90°"),
        RightUse::Retro => tr("Retro (enter the hypotenuse)"),
    }
}

/// 種類を変えたときに、その種類で書けない項目を消し、要る項目に初めの値を入れる
fn fit_kind(s: &mut PrismSpec) {
    match s.kind {
        PrismKind::RightAngle => {
            s.depth = 0.0;
            if s.glass.trim().is_empty() {
                s.glass = "N-BK7".into();
            }
        }
        PrismKind::Roof | PrismKind::KnifeEdge | PrismKind::HypotenuseMirror => {
            s.depth = 0.0;
            s.glass.clear();
            s.mode = None;
        }
        PrismKind::CornerCube => {
            s.length = 0.0;
            s.mode = None;
        }
    }
    if matches!(s.kind, PrismKind::KnifeEdge | PrismKind::HypotenuseMirror)
        || (s.kind == PrismKind::RightAngle && s.use_mode() == RightUse::Fold)
    {
        // 順を選べない形
        s.order.clear();
        s.clip = false;
    }
}

/// プリズムの欄。カタログのプリズムは形の欄を品の値で見せて変えさせず、「カタログから外す」で自作にする
pub(super) fn prism_fields(ui: &mut Ui, p: &mut Block, k: usize, weak: Color32, coats: &[String]) {
    let Some(mut s) = p.prism() else {
        return;
    };
    let lock = p.prism_source().is_some();
    if lock {
        let err_id = egui::Id::unique(("prism_detach_err", k));
        ui.label(
            RichText::new(tr("The shape comes from the catalog item"))
                .small()
                .color(weak),
        );
        if ui
            .button(tr("Detach from catalog"))
            .on_hover_text(tr(
                "Copy the catalog item's kind, size and glass into this element so they can be edited (the system does not change)",
            ))
            .clicked()
        {
            let e = p.detach_prism().err();
            ui.data_mut(|d| match e {
                Some(e) => {
                    d.insert_temp(err_id, e);
                }
                None => d.remove::<String>(err_id),
            });
        }
        if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }
    // 形（カタログのプリズムでは品の値）
    ui.add_enabled_ui(!lock, |ui| {
        let before = s.kind;
        egui::ComboBox::from_id_salt(("prism_kind", k))
            .selected_text(kind_label(s.kind))
            .show_ui(ui, |ui| {
                for x in KINDS {
                    ui.selectable_value(&mut s.kind, x, kind_label(x));
                }
            })
            .response
            .accessible_name(tr("Prism kind"));
        if s.kind != before {
            fit_kind(&mut s);
        }
        let size_hint = if s.kind == PrismKind::CornerCube {
            tr("Diameter of the entrance circle")
        } else {
            tr("Width of a leg face (from the ridge to the edge)")
        };
        let lbl = ui.label(RichText::new(tr("Size")).color(weak));
        ui.add(
            lensbench_gui_kit::widgets::Num::new(&mut s.size)
                .max_decimals(4)
                .range(0.001..=f64::INFINITY)
                .suffix(" mm"),
        )
        .on_hover_text(size_hint)
        .labelled_by(lbl.id);
        if s.kind == PrismKind::CornerCube {
            let lbl = ui.label(RichText::new(tr("Depth")).color(weak));
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut s.depth)
                    .max_decimals(4)
                    .range(0.0..=f64::INFINITY)
                    .suffix(" mm"),
            )
            .on_hover_text(tr(
                "From the entrance face to the apex. 0 is size/√2 (the shallowest)",
            ))
            .labelled_by(lbl.id);
        } else {
            let lbl = ui.label(RichText::new(tr("Ridge length")).color(weak));
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut s.length)
                    .max_decimals(4)
                    .range(0.0..=f64::INFINITY)
                    .suffix(" mm"),
            )
            .on_hover_text(tr("0 is the same as the size"))
            .labelled_by(lbl.id);
        }
        match s.kind {
            PrismKind::RightAngle => {
                ui.label(RichText::new(tr("Glass")).color(weak));
                crate::glass_edit::glass_edit(ui, &mut s.glass, 70.0, "", false);
            }
            PrismKind::CornerCube => {
                ui.label(RichText::new(tr("Glass")).color(weak));
                crate::glass_edit::glass_edit(ui, &mut s.glass, 70.0, tr("Hollow"), false)
                    .on_hover_text(tr("Empty is a hollow corner cube (three mirrors)"));
            }
            PrismKind::Roof | PrismKind::KnifeEdge | PrismKind::HypotenuseMirror => {}
        }
    });
    // 使い方・置き方（カタログのプリズムでも書ける）
    if s.kind == PrismKind::RightAngle {
        let before = s.use_mode();
        let mut mode = before;
        egui::ComboBox::from_id_salt(("prism_mode", k))
            .selected_text(use_label(mode))
            .show_ui(ui, |ui| {
                for m in [RightUse::Fold, RightUse::Retro] {
                    ui.selectable_value(&mut mode, m, use_label(m));
                }
            })
            .response
            .accessible_name(tr("Prism use"));
        if mode != before {
            s.mode = Some(mode);
            fit_kind(&mut s);
        }
    }
    // 形の置き方（光軸が従う）。取り付けのずれ（偏心・チルト、光軸は従わない）は置き方の欄
    ui.label(RichText::new(tr("Shape placement")).color(weak))
        .on_hover_text(tr(
            "Turns and shifts the prism shape about the point where the axis enters it; the optical axis of the following elements follows the light through the turned shape. Decenter and tilt below are mounting errors that the axis does not follow",
        ));
    num(ui, tr("Roll"), &mut s.roll, "°");
    num(ui, tr("Rotate x"), &mut s.rotate[0], "°");
    num(ui, tr("Rotate y"), &mut s.rotate[1], "°");
    num(ui, tr("Offset x"), &mut s.offset[0], " mm");
    num(ui, tr("Offset y"), &mut s.offset[1], " mm");
    let orders = !matches!(s.kind, PrismKind::KnifeEdge | PrismKind::HypotenuseMirror)
        && !(s.kind == PrismKind::RightAngle && s.use_mode() == RightUse::Fold);
    if orders {
        let lbl = ui.label(RichText::new(tr("Face order")).color(weak));
        ui.add(
            egui::TextEdit::singleline(&mut s.order)
                .desired_width(40.0)
                .hint_text(tr("Auto")),
        )
        .on_hover_text(tr(
            "Reflecting faces in the order they are hit (e.g. bca). Empty follows the optical axis",
        ))
        .labelled_by(lbl.id);
        ui.checkbox(&mut s.clip, tr("Clip to the faces")).on_hover_text(tr(
            "Cut the reflecting faces to their real shape so only light through this order's section remains",
        ));
    }
    if !lock {
        ui.label(RichText::new(tr("Reflecting faces' coating")).color(weak));
        lensbench_gui_kit::widgets::name_edit::name_edit(ui, &mut s.coat, 70.0, tr("Default"), coats, |_| true, "")
            .on_hover_text(tr(
                "Empty is total internal reflection for a solid prism and an ideal mirror for a hollow one",
            ));
        if s.kind == PrismKind::RightAngle || !s.glass.trim().is_empty() {
            ui.label(RichText::new(tr("Other faces' coating")).color(weak));
            lensbench_gui_kit::widgets::name_edit::name_edit(
                ui,
                &mut s.ar,
                70.0,
                tr("no coating"),
                coats,
                |_| true,
                "",
            );
        }
    }
    p.set_prism(&s);
}
