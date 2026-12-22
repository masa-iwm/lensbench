//! 条件の帯の BS の経路を選ぶ欄

use super::*;

/// BS の経路（T・R の並び）を選ぶ欄（BS が無ければ出さない）。変えたら編集（文書の操作にする）
/// 経路を持つ光束を選んでいれば、その光束の経路を変える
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
    // 選んでいる光束（経路を持つものだけ。持たなければ状態か基本の経路のまま）
    let beam = (w.v.beam.as_deref()).and_then(|n| {
        w.p.beams
            .iter()
            .position(|b| b.name == n && b.path.is_some())
    });
    let mut path = match &st {
        _ if beam.is_some() => {
            let b = beam.and_then(|i| w.p.beams[i].path.clone());
            b.unwrap_or_default()
        }
        Some(n) => state_path(n).unwrap_or(base.clone()),
        None => base.clone(),
    };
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
                ui.add(
                    egui::TextEdit::singleline(&mut path)
                        .desired_width(64.0)
                        .hint_text("TR…"),
                )
                .labelled_by(lbl.id);
            });
            // どこの経路を変えるか
            if let Some(i) = beam {
                let t = trf("Path of the beam {}", &[&w.p.beams[i].name]);
                ui.label(RichText::new(t).small().color(weak));
            } else if let Some(n) = &st {
                if state_path(n).is_some() {
                    own = ui
                        .small_button(tr("Use the base path"))
                        .on_hover_text(trf("Drop the path changed in state {}", &[n]))
                        .clicked();
                    if own {
                        ui.close();
                    }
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
    if let Some(i) = beam {
        return (path != was).then(|| {
            let mut v = w.p.beams.clone();
            v[i].path = (!path.is_empty()).then_some(path);
            FigAct::Doc(lensbench_docedit::beam_doc::beam_ops(w.p, &v))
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
