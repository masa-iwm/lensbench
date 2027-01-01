//! BS の分岐の欄（口 B・C・D の先の並び）

use super::*;
use lensbench_docedit::port_edit::PortEdit;
use lensbench_gui_base::num::Step;

/// 分岐の欄と、口 B・C・D の先の並び（文書 t の BS id を描き、変えたら編集）
pub(crate) fn bs_ports(ui: &mut Ui, t: &lensbench_project::Project, id: &str) -> Option<PortEdit> {
    use lensbench_project::Block;
    let Some(Block::Splitter { spec, .. }) = lensbench_docedit::doc_edit::find_block(&t.blocks, id)
    else {
        return None;
    };
    let mut edit = None;
    let mut branched = !spec.ports.is_empty();
    if fields::check(ui, &mut branched, tr("Elements beyond ports (branch)"))
            .on_hover_text(tr("Place elements beyond port B (transmitted), C (reflected) and D (reflection of light returning from B), e.g. interferometer arms. The BS becomes the last in its row and the elements after it move beyond the current port"))
            .changed()
        {
            edit = Some(PortEdit::Branch {
                bs: id.to_string(),
                on: branched,
            });
    }
    if spec.ports.is_empty() {
        return edit;
    }
    let bs_ids = ef::splitters(t);
    let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
    for (port, name) in ef::PORT_NAMES.into_iter().enumerate() {
        let (name, p) = (tr(name), ef::port_of(ports[port]));
        fields::row(ui, name, |ui, lbl| {
            let mut air = p.air;
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut air)
                    .step(Step::Gap)
                    .range(-1e5..=1e5)
                    .max_decimals(4)
                    .prefix(format!("{} ", tr("air")))
                    .suffix(" mm"),
            )
            .on_hover_text(tr(
                "From the port to the first element (to the image plane if there is none)",
            ))
            .labelled_by(lbl);
            if air != p.air {
                edit = Some(PortEdit::Air {
                    bs: id.to_string(),
                    port,
                    t: air,
                });
            }
            // 口の先の 1 つ（→ 名前 ✖）は途中で折らず、入らなければ組ごと次の行へ
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let s = ui.spacing();
            let gaps = 2.0 * (s.item_spacing.x + s.button_padding.x);
            for (l, to) in &p.items {
                let text = fields::text_width(ui, format!("→{l}✖"), egui::TextStyle::Body);
                fields::keep(ui, text + gaps);
                ui.label("→");
                // 札は名前だけで、消すのは隣の ✖（札を押して消してしまわない）
                // 1 行に入らない長い名前は終わりを「…」に
                ui.add(egui::Label::new(l).truncate());
                let x = ui.small_button("✖").accessible_name(trf("Remove {}", &[l]));
                if x.on_hover_text(tr("Remove")).clicked() && !to.is_empty() {
                    edit = Some(PortEdit::Remove {
                        bs: id.to_string(),
                        port,
                        id: to.clone(),
                    });
                }
            }
            if p.back {
                let end = tr("Ends at a mirror");
                fields::keep(
                    ui,
                    fields::text_width(ui, end.to_owned(), egui::TextStyle::Body),
                );
                ui.weak(end).on_hover_text(tr("The row ends with a mirror that sends the light back, so nothing can follow it"));
                return;
            }
            let r = ui.scope(|ui| {
                let m = lensbench_gui_kit::widgets::menu::menu_button(ui, "＋", |ui| {
                    join::add_menu(ui, p.ends, &bs_ids)
                });
                // 細い欄では行が折り返して、隣の行の ＋ と見分けにくい
                m.response.clone().accessible_name(trf("Add {}", &[&name]));
                m
            });
            if let Some(pick) = r.inner.inner.flatten() {
                edit = Some(PortEdit::Add {
                    bs: id.to_string(),
                    port,
                    air: pick.kind().new_air(),
                    pick: Box::new(pick),
                });
            }
            r.response.on_hover_text(tr("Add an element at the end of this port's row (to select and edit it in the figure, set the path through this port)"));
        });
    }
    edit
}
