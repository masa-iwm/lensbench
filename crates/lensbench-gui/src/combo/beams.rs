//! 光束の組（プロジェクトの `beams`）の描き: 状態・光束の一覧（条件の帯）と、光束 1 つの欄（右の設定、
//! `app/beam_ui.rs`）。名前の検査・足す光束・折り返しの並びの選び方は [`lensbench_gui_model::beams`]

use egui::{RichText, Ui};
use lensbench_project::{Beam, Project};

use super::FigAct;

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields::{check, row};
use lensbench_gui_model::beams::{path_of, role_label, TurnPlaces, ROLES};

/// 状態・光束の選びの名前（光束があれば光束も選べる）
pub(crate) fn state_label(p: &Project) -> &'static str {
    if p.beams.is_empty() {
        tr("State")
    } else {
        tr("State or beam")
    }
}

/// 状態か光束を 1 つ選ぶ一覧（条件の帯）。光束を選ぶと図も解析も光束の経路・状態・折り返しの系になる。
/// 選び直したら操作
pub(crate) fn state_combo(
    ui: &mut Ui,
    salt: &str,
    p: &Project,
    v: &lensbench_docedit::gui_view::GuiView,
) -> (egui::Response, Option<FigAct>) {
    let mut act = None;
    // 状態の表の今の列と同じ色（光束を選んでいる間はふつうの字）
    let mut shown = RichText::new(v.shown().unwrap_or(tr("Base")));
    if v.beam.is_none() {
        shown = shown.color(theme::state(ui.visuals()));
    }
    let r = egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(v.shown().is_none(), tr("Base"))
                .clicked()
            {
                act = Some(FigAct::State(None));
            }
            for s in &p.states {
                let on = v.beam.is_none() && v.state.as_ref() == Some(&s.name);
                if ui.selectable_label(on, s.name.as_str()).clicked() && !on {
                    act = Some(FigAct::State(Some(s.name.clone())));
                }
            }
            if !p.beams.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(tr("Beams"))
                        .small()
                        .color(theme::weak_text(ui.visuals())),
                );
            }
            for b in &p.beams {
                let on = v.beam.as_ref() == Some(&b.name);
                if ui.selectable_label(on, b.name.as_str()).clicked() && !on {
                    act = Some(FigAct::Beam(b.name.clone()));
                }
            }
        })
        .response;
    (r, act)
}

/// 光束 b の欄（経路・状態・役割・折り返し・解析の既定の組に入れるか）。名前と光源は呼ぶ側
pub(crate) fn fields(ui: &mut Ui, p: &Project, b: &mut Beam) {
    let places = TurnPlaces::of(p);
    row(ui, tr("BS path"), |ui, _| {
        let mut path = b.path.clone().unwrap_or_default();
        lensbench_gui_kit::widgets::word(ui, &mut path, |t| {
            t.desired_width(120.0).hint_text(tr("Default"))
        })
        .accessible_name(tr("BS path"))
        .on_hover_text(tr(
            "T (transmit) and R (reflect) at each BS in the order passed. Empty uses the path of the state or the system",
        ));
        b.path = path_of(&path);
    });
    row(ui, tr("State"), |ui, _| {
        let shown = b.state.clone().unwrap_or_else(|| tr("(none)").to_string());
        egui::ComboBox::from_id_salt("beam_state")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut b.state, None, tr("(none)"));
                for s in &p.states {
                    ui.selectable_value(&mut b.state, Some(s.name.clone()), s.name.as_str());
                }
            })
            .response
            .accessible_name(tr("State of the beam"));
    });
    row(ui, tr("Role"), |ui, _| {
        egui::ComboBox::from_id_salt("beam_role")
            .selected_text(role_label(b.role))
            .show_ui(ui, |ui| {
                for r in ROLES {
                    ui.selectable_value(&mut b.role, r, role_label(r));
                }
            })
            .response
            .accessible_name(tr("Role"));
    });
    row(ui, tr("Turn back at"), |ui, _| turn_cell(ui, b, &places));
    check(ui, &mut b.analyze, tr("Analyze"))
        .on_hover_text(tr("Include the beam in the default set of the analyses"));
}

/// 折り返す面の欄: 折り返しごとに玉か BS・面・前の折り返しから何回目か。「＋」で次の折り返しを足す
fn turn_cell(ui: &mut Ui, b: &mut Beam, places: &TurnPlaces) {
    ui.vertical(|ui| {
        let mut to = None;
        let n = b.turn.len();
        for k in 0..n.max(1) {
            ui.horizontal(|ui| {
                let now = b.turn.get(k).map(|t| t.block.clone());
                let mut block = now.clone();
                egui::ComboBox::from_id_salt(("beam_turn", k))
                    .selected_text(now.clone().unwrap_or_else(|| tr("(none)").to_string()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut block, None, tr("(none)"));
                        for id in places.choices(&b.turn, k) {
                            ui.selectable_value(&mut block, Some(id.to_string()), id);
                        }
                    })
                    .response
                    .accessible_name(if k == 0 {
                        tr("Turn back at").to_string()
                    } else {
                        trf("Turn {} at", &[&(k + 1).to_string()])
                    })
                    .on_hover_text(tr(
                        "The lens or BS whose surface partly reflects the beam back along its way (ghost paths, back reflections in interferometers)",
                    ));
                if block != now {
                    to = Some((k, block));
                }
                if let Some(t) = b.turn.get_mut(k) {
                    let on_bs = t.face.is_some();
                    if let Some(f) = t.face.as_mut() {
                        let list = places.faces(&t.block).unwrap_or_default();
                        egui::ComboBox::from_id_salt(("beam_turn_face", k))
                            .selected_text(f.name())
                            .show_ui(ui, |ui| {
                                for x in list {
                                    ui.selectable_value(f, *x, x.name());
                                }
                            })
                            .response
                            .accessible_name(tr("BS face"))
                            .on_hover_text(tr(
                                "The face of the BS that partly reflects the beam (a to d of a cube, front or back of a plate). After a reflection inside the BS, the next letter of the path chooses the port",
                            ));
                    } else {
                        let mut s = t.surface.unwrap_or(0);
                        ui.add(
                            lensbench_gui_kit::widgets::Num::new(&mut s)
                                .range(0..=99)
                                .prefix(format!("{} ", tr("Surface"))),
                        )
                        .on_hover_text(tr("Surface of the lens from 0"));
                        t.surface = Some(s);
                    }
                    ui.add(
                        lensbench_gui_kit::widgets::Num::new(&mut t.pass)
                            .range(0..=9)
                            .prefix(format!("{} ", tr("Pass"))),
                    )
                    .on_hover_text(if on_bs {
                        tr("Which pass through the BS since the last turn, in either direction (from 0)")
                    } else {
                        tr("Which pass through the lens since the last turn (from 0)")
                    });
                }
            });
        }
        if let Some((k, id)) = to {
            places.choose(&mut b.turn, k, id);
        }
        if let Some(t) = places.next(&b.turn) {
            if ui
                .small_button("+")
                .on_hover_text(tr(
                    "Turn back again at another surface (the direction alternates: out, back, out…)",
                ))
                .clicked()
            {
                b.turn.push(t);
            }
        }
    });
}
