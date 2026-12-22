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
pub(super) fn prism_fields(ui: &mut Ui, p: &mut Block, k: usize, coats: &[String]) {
    if p.prism_source().is_some() {
        bs_fields::detach_row(
            ui,
            ("prism", p.id().to_string()),
            tr("The shape comes from the catalog item"),
            tr("Copy the catalog item's kind, size and glass into this element so they can be edited (the system does not change)"),
            || p.detach_prism(),
        );
    }
    let Some(mut s) = p.prism() else {
        return;
    };
    let lock = p.prism_source().is_some();
    let len = |ui: &mut Ui, name: &str, hint: &str, v: &mut f64, min: f64| {
        fields::row_marked(
            ui,
            name,
            hint,
            |_| (),
            |ui, lbl| {
                value_num(ui, lbl, v, " mm", min);
            },
        );
    };
    // 形（カタログのプリズムでは品の値）
    ui.add_enabled_ui(!lock, |ui| {
        let before = s.kind;
        choice_row(
            ui,
            ("prism_kind", k),
            tr("Prism kind"),
            &mut s.kind,
            &KINDS,
            kind_label,
        );
        if s.kind != before {
            fit_kind(&mut s);
        }
        if s.kind == PrismKind::CornerCube {
            len(
                ui,
                tr("Size"),
                tr("Diameter of the entrance circle"),
                &mut s.size,
                0.001,
            );
            let hint = tr("From the entrance face to the apex. 0 is size/√2 (the shallowest)");
            len(ui, tr("Depth"), hint, &mut s.depth, 0.0);
        } else {
            let hint = tr("Width of a leg face (from the ridge to the edge)");
            len(ui, tr("Size"), hint, &mut s.size, 0.001);
            let hint = tr("0 is the same as the size");
            len(ui, tr("Ridge length"), hint, &mut s.length, 0.0);
        }
        match s.kind {
            PrismKind::RightAngle => glass_row(ui, &mut s.glass, "", ""),
            PrismKind::CornerCube => glass_row(
                ui,
                &mut s.glass,
                tr("Hollow"),
                tr("Empty is a hollow corner cube (three mirrors)"),
            ),
            PrismKind::Roof | PrismKind::KnifeEdge | PrismKind::HypotenuseMirror => {}
        }
    });
    // 使い方・置き方（カタログのプリズムでも書ける）
    if s.kind == PrismKind::RightAngle {
        let before = s.use_mode();
        let mut mode = before;
        let all = [RightUse::Fold, RightUse::Retro];
        choice_row(
            ui,
            ("prism_mode", k),
            tr("Prism use"),
            &mut mode,
            &all,
            use_label,
        );
        if mode != before {
            s.mode = Some(mode);
            fit_kind(&mut s);
        }
    }
    // 形の置き方（光軸が従う）。取り付けのずれ（偏心・チルト、光軸は従わない）は「置き方」の節
    let hint = tr(
        "Turns and shifts the prism shape about the point where the axis enters it; the optical axis of the following elements follows the light through the turned shape. Decenter and tilt under Placement are mounting errors that the axis does not follow",
    );
    let [rx, ry] = &mut s.rotate;
    let [ox, oy] = &mut s.offset;
    for (name, v, unit) in [
        (tr("Roll"), &mut s.roll, "°"),
        (tr("Rotate x"), rx, "°"),
        (tr("Rotate y"), ry, "°"),
        (tr("Offset x"), ox, " mm"),
        (tr("Offset y"), oy, " mm"),
    ] {
        fields::row_marked(
            ui,
            name,
            hint,
            |_| (),
            |ui, lbl| {
                value_num(ui, lbl, v, unit, f64::NEG_INFINITY);
            },
        );
    }
    let orders = !matches!(s.kind, PrismKind::KnifeEdge | PrismKind::HypotenuseMirror)
        && !(s.kind == PrismKind::RightAngle && s.use_mode() == RightUse::Fold);
    if orders {
        fields::row(ui, tr("Face order"), |ui, lbl| {
            ui.add(
                egui::TextEdit::singleline(&mut s.order)
                    .desired_width(60.0)
                    .hint_text(tr("Auto")),
            )
            .on_hover_text(tr(
                "Reflecting faces in the order they are hit (e.g. bca). Empty follows the optical axis",
            ))
            .labelled_by(lbl);
        });
        fields::check(ui, &mut s.clip, tr("Clip to the faces")).on_hover_text(tr(
            "Cut the reflecting faces to their real shape so only light through this order's section remains",
        ));
    }
    if !lock {
        let about = tr(
            "Empty is total internal reflection for a solid prism and an ideal mirror for a hollow one",
        );
        let name = tr("Reflecting faces' coating");
        coat_row(ui, name, &mut s.coat, coats, tr("Default"), about);
        if s.kind == PrismKind::RightAngle || !s.glass.trim().is_empty() {
            let name = tr("Other faces' coating");
            coat_row(ui, name, &mut s.ar, coats, tr("no coating"), "");
        }
    }
    p.set_prism(&s);
}
