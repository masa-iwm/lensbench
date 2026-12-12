//! 組合せの欄（要素の並び・空気・反転・群・状態）。catalog.rs から分けた

use super::*;

impl Browser {
    pub(super) fn combo_ui(&mut self, ui: &mut Ui, doc: &ComboDoc) -> Option<Action> {
        let mut act = None;
        let mut edit = None;
        let c = doc.combo();
        ui.heading(tr("Combination"));
        ui.label(tr("Double-click a row in the list (or \"Add to combination\") to add it right after the element selected in the layout figure (or at the end). The list is in the order light travels (indented rows are behind a BS branch)."));
        ui.horizontal(|ui| {
            let lbl = ui.label(tr("Name"));
            // 欄はパネルの幅に合わせる（既定の幅だと狭いパネルで中身全体が広がる）
            let mut name = c.name.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width()))
                .labelled_by(lbl.id)
                .changed()
            {
                act = Some(Action::Edit(ComboEdit::Name(name)));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(tr("⚙ System settings"))
                .on_hover_text(tr(
                    "Aperture, fields, wavelengths and weights, ray aiming, object distance, stop position, and more",
                ))
                .clicked()
            {
                act = Some(Action::SysSettings);
            }
            ui.label(RichText::new(c.settings_summary()).small().weak());
        });
        for p in c.settings_problems() {
            ui.label(RichText::new(format!("⚠ {p}")).color(theme::error(ui.visuals())));
        }
        ui.separator();
        let ids: Vec<String> = c.ids().into_iter().filter(|x| !x.is_empty()).collect();
        // 図・要素の設定と同じ経路に沿った並び（分岐の先も）。ロック・状態・分岐を尊重する
        let chain = c.chain();
        let n = chain.len();
        let st = c.active_state().map(str::to_string);
        let st = st.as_deref();
        let mut op: Option<(usize, i32)> = None; // (行, -1 上へ / +1 下へ / 0 消す)
        let can: Vec<(bool, bool)> = (0..n)
            .map(|k| (c.can_swap(k, -1), c.can_swap(k, 1)))
            .collect();
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 40.0)
            .show(ui, |ui| {
                egui::Grid::new("picks")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        for (k, step) in chain.iter().enumerate() {
                            let air_gap =
                                matches!(step.after, Some(crate::combo_tree::Gap::Air(_)));
                            let Some(p) = c.get(&step.loc) else {
                                continue;
                            };
                            let indent = "  ".repeat(step.loc.len().saturating_sub(1));
                            ui.label(if p.is_branched() {
                                // 分岐の先は組合せの図・要素の設定で
                                trf(
                                    "{}. {} (branched)",
                                    &[&format!("{indent}{}", k + 1), &p.label()],
                                )
                            } else {
                                format!("{indent}{}. {}", k + 1, p.label())
                            });
                            if matches!(
                                p.kind(),
                                crate::combo::ElemKind::Catalog
                                    | crate::combo::ElemKind::Lens
                                    | crate::combo::ElemKind::Zmx
                            ) && !p.is_user_item()
                            {
                                let mut rev = p.reversed();
                                if ui
                                    .add_enabled(
                                        !p.locked(),
                                        egui::Checkbox::new(&mut rev, tr("Reverse")),
                                    )
                                    .on_hover_text(tr("Place the lens reversed"))
                                    .changed()
                                {
                                    edit = Some(ComboEdit::Reverse(k, rev));
                                }
                            } else {
                                ui.label("");
                            }
                            let fixed = c.get(&step.loc).is_some_and(|p| p.fixed());
                            ui.horizontal(|ui| {
                                if air_gap {
                                    let lbl = ui.label(if k + 1 == n {
                                        tr("To image")
                                    } else {
                                        tr("Air after")
                                    });
                                    let was = c.air_at(&step.loc, st);
                                    let mut t = was;
                                    ui.add_enabled(
                                        !fixed,
                                        crate::widgets::Num::new(&mut t)
                                            .range(0.0..=f64::INFINITY)
                                            .suffix(" mm"),
                                    )
                                    .labelled_by(lbl.id);
                                    if t != was {
                                        edit = Some(ComboEdit::Air(k, t));
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui.add_enabled(can[k].0, egui::Button::new("↑")).clicked() {
                                    op = Some((k, -1));
                                }
                                if ui.add_enabled(can[k].1, egui::Button::new("↓")).clicked() {
                                    op = Some((k, 1));
                                }
                                if ui
                                    .button("✖")
                                    .on_hover_text(tr("Remove (Ctrl+Z to undo)"))
                                    .clicked()
                                {
                                    op = Some((k, 0));
                                }
                            });
                            ui.end_row();
                        }
                    });
                if !c.sys.mechanics.is_empty() {
                    ui.separator();
                    let held = mech_rows::held_diameters(c, &ids, &self.lenses);
                    // 間隔環を置ける空気（id のあるもの）
                    let airs: Vec<String> = c.air_ids().into_iter().map(|x| x.1).collect();
                    // 写しに描き、変えたら編集にする（組合せを直接書かない）
                    let mut ms = c.sys.mechanics.clone();
                    mech_ui(ui, &mut ms, &ids, &airs, &self.lenses, &held);
                    if ms != c.sys.mechanics {
                        edit = Some(ComboEdit::Mechanics(ms));
                    }
                }
            });
        match op {
            Some((k, 0)) => edit = Some(ComboEdit::Remove(k)),
            Some((k, d)) => edit = Some(ComboEdit::Swap(k, d)),
            None => {}
        }
        if let Some(e) = edit {
            act = Some(Action::Edit(e));
        }
        ui.horizontal_wrapped(|ui| {
            let ok = !c.elems().is_empty() && c.settings_problems().is_empty();
            if ui
                .add_enabled(
                    ok,
                    egui::Button::new(
                        RichText::new(tr("▶ Build a system from this combination")).strong(),
                    ),
                )
                .on_hover_text(tr("Writes a project file (.json) and loads it"))
                .clicked()
            {
                act = Some(Action::Build(c.project()));
            }
            if ui
                .add_enabled(!c.elems().is_empty(), egui::Button::new(tr("Clear")))
                .on_hover_text(tr("Same as New (Ctrl+N). Ctrl+Z to undo"))
                .clicked()
            {
                act = Some(Action::New);
            }
        });
        act
    }
}
