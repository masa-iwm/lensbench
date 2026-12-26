//! 条件の帯の BS の経路を選ぶ欄

use super::*;

/// 自分の経路を捨てて基本に従うボタン。押したら一覧を閉じて true
fn base_button(ui: &mut Ui, hint: String) -> bool {
    let b = ui.small_button(tr("Use the base path")).on_hover_text(hint);
    if b.clicked() {
        ui.close();
    }
    b.clicked()
}

/// BS の経路（T・R の並び）を選ぶ欄（BS が無ければ出さない）。変えたら編集（文書の操作にする）
/// 光束を選んでいれば、その光束だけの経路を変える
pub(crate) fn path_select(ui: &mut Ui, w: Win, paths: &[String]) -> Option<FigAct> {
    if !w.rows.has_bs() {
        return None;
    }
    let st = w.state().map(str::to_string);
    let base = w.p.path.clone().unwrap_or_default();
    // 状態の経路（状態の系の値の `path`）
    let state_path = |n: &str| {
        let s = w.p.states.iter().find(|s| s.name == n)?;
        let x = s.system.get("path")?;
        Some(x.as_str().unwrap_or_default().to_string())
    };
    let beam = (w.v.beam.as_deref()).and_then(|n| w.p.beam(n));
    // 経路を持たない光束は、状態か基本の経路に沿う
    let mut path = (beam.and_then(|b| b.path.clone()))
        .or_else(|| state_path(st.as_deref()?))
        .unwrap_or(base);
    let was = path.clone();
    let shown = if path.is_empty() {
        tr("Default").to_string()
    } else {
        path.clone()
    };
    let shown = trf("Path: {}", &[&shown]);
    let mut own = false;
    let weak = theme::weak_text(ui.visuals());
    // 中に打つ欄があるので、選ぶか外を押すまで開いておく
    egui::ComboBox::from_id_salt("combo_path")
        .selected_text(shown)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let list = std::iter::once("").chain(paths.iter().map(String::as_str));
            for p in list {
                let label = if p.is_empty() { tr("Default") } else { p };
                if ui.selectable_label(path == p, label).clicked() {
                    path = p.to_string();
                    ui.close();
                }
            }
            ui.horizontal(|ui| {
                let lbl = ui.label(tr("Other"));
                lensbench_gui_kit::widgets::word(ui, &mut path, |t| {
                    t.desired_width(64.0).hint_text("TR…")
                })
                .labelled_by(lbl.id);
            });
            // どこの経路を変えるか
            if let Some(b) = beam {
                let t = trf("Path of the beam {}", &[&b.name]);
                ui.label(RichText::new(t).small().color(weak));
                if b.path.is_some() {
                    own = base_button(ui, trf("Drop the path of the beam {}", &[&b.name]));
                }
            } else if let Some(n) = &st {
                if state_path(n).is_some() {
                    own = base_button(ui, trf("Drop the path changed in state {}", &[n]));
                } else {
                    let t = trf("Changing it makes a path for state {} only", &[n]);
                    ui.label(RichText::new(t).small().color(weak));
                }
            }
        })
        .response
        .accessible_name(tr("Path"))
        .on_hover_text(tr("Transmit T / reflect R at each BS in the order passed (missing letters use each BS's default port). The figure and analyses use this path; other paths can be drawn over it from the display settings of the figure"));
    path = path
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'T' | 'R'))
        .collect();
    if let Some(b) = beam {
        return (own || path != was).then(|| {
            FigAct::Bar(BarEdit::BeamPath {
                beam: b.name.clone(),
                path: (!own).then_some(path),
            })
        });
    }
    if own {
        return Some(FigAct::Bar(BarEdit::Path {
            state: st,
            path: None,
        }));
    }
    (path != was).then_some(FigAct::Bar(BarEdit::Path {
        state: st,
        path: Some(path),
    }))
}
