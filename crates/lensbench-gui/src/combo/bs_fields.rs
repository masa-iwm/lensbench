//! BS の残りの欄（形ごとの欄・面ごとの膜）と口 B・C・D の先の並び

use super::*;
use lensbench_docedit::port_edit::PortEdit;

/// BS の残りの項目（形ごとの欄・面ごとの膜）を要素 id の下書き p に。coats は選べる膜の名前
pub(crate) fn bs_fields(ui: &mut Ui, p: &mut Block, id: &str, coats: &[String], weak: Color32) {
    // カタログの BS: 中身の欄は品の値（変えられない）。「カタログから外す」で中身をブロックに写して自作の BS にする
    if p.splitter_source().is_some() {
        let err_id = egui::Id::unique(("bs_detach_err", id.to_string()));
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr("The contents come from the catalog item"))
                    .small()
                    .color(weak),
            );
            if ui
                .button(tr("Detach from catalog"))
                .on_hover_text(tr(
                    "Copy the catalog item's form, size, glass, split and coatings into this element so they can be edited (the system does not change)",
                ))
                .clicked()
            {
                let e = p.detach_splitter().err();
                ui.data_mut(|d| match e {
                    Some(e) => {
                        d.insert_temp(err_id, e);
                    }
                    None => d.remove::<String>(err_id),
                });
            }
        });
        if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }
    let (mut b, lock) = (p.bs(), p.splitter_source().is_some());
    ui.horizontal_wrapped(|ui| {
        if lock {
            ui.disable();
        }
        if b.form != BsForm::Cube {
            num(ui, tr("Splitting face tilt x"), &mut b.bs_angle[0], "°");
        }
        // 六角柱の分ける面は 1 軸のチルト（x）だけ
        if !matches!(b.form, BsForm::Cube | BsForm::Hex) {
            num(ui, tr("Tilt y"), &mut b.bs_angle[1], "°");
        }
        if b.form == BsForm::Plate {
            num(ui, tr("Wedge x"), &mut b.wedge[0], "°");
            num(ui, tr("Wedge y"), &mut b.wedge[1], "°");
            ui.checkbox(&mut b.split_back, tr("Split at the back face"));
        }
        if b.form != BsForm::Ideal {
            ui.label(RichText::new(tr("Other faces' coating")).color(weak));
            lensbench_gui_kit::widgets::name_edit::name_edit(ui, &mut b.ar, 70.0, tr("no coating"), coats, |_| true, "")
                .on_hover_text(tr("Default coating of faces other than the splitting face (faces without their own coating)"));
            for f in b.form.faces() {
                let name = match *f {
                    "front" => tr("Table"),
                    "back" => tr("Back"),
                    x => x,
                };
                ui.label(RichText::new(trf("Surface {}", &[&name])).color(weak));
                let mut v = b.faces.get(*f).cloned().unwrap_or_default();
                if lensbench_gui_kit::widgets::name_edit::name_edit(ui, &mut v, 56.0, tr("Default"), coats, |_| true, "")
                    .on_hover_text(if matches!(b.form, BsForm::Cube | BsForm::Hex) {
                        tr("Coating of cube face a (port A), b (B), c (C), d (D). Empty uses the other faces' coating")
                    } else {
                        tr("Coating of the plate's front/back (not applied to the splitting face). Empty uses the other faces' coating")
                    })
                    .changed()
                {
                    if v.trim().is_empty() {
                        b.faces.remove(*f);
                    } else {
                        b.faces.insert(f.to_string(), v);
                    }
                }
            }
        }
    });
    p.set_bs(&b);
}

/// 分岐の欄と、口 B・C・D の先の並び（文書 t の BS id を描き、変えたら編集）
pub(crate) fn bs_ports(
    ui: &mut Ui,
    t: &lensbench_project::Project,
    id: &str,
    weak: Color32,
) -> Option<PortEdit> {
    use lensbench_project::Block;
    let Some(Block::Splitter { spec, .. }) = lensbench_docedit::doc_edit::find_block(&t.blocks, id)
    else {
        return None;
    };
    let mut edit = None;
    let mut branched = !spec.ports.is_empty();
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut branched, tr("Elements beyond ports (branch)"))
            .on_hover_text(tr("Place elements beyond port B (transmitted), C (reflected) and D (reflection of light returning from B), e.g. interferometer arms. The BS becomes the last in its row and the elements after it move beyond the current port"))
            .changed()
        {
            edit = Some(PortEdit::Branch {
                bs: id.to_string(),
                on: branched,
            });
        }
    });
    if spec.ports.is_empty() {
        return edit;
    }
    let bs_ids: Vec<String> = lensbench_docedit::beam_doc::elem_types(t)
        .into_iter()
        .filter(|(_, ty)| ty == "splitter")
        .map(|(id, _)| id)
        .collect();
    let names = [
        tr("Beyond port B (transmitted)"),
        tr("Beyond port C (reflected)"),
        tr("Beyond port D (returning reflection)"),
    ];
    let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
    for (port, name) in names.iter().enumerate() {
        let list = ports[port];
        ui.horizontal_wrapped(|ui| {
            let lbl = ui.label(RichText::new(*name).color(weak));
            let air0 = match list.first() {
                Some(Block::Air { t, .. }) => *t,
                _ => 0.0,
            };
            let mut air = air0;
            ui.add(
                lensbench_gui_kit::widgets::Num::new(&mut air)
                    .range(0.0..=1e5)
                    .max_decimals(4)
                    .prefix(format!("{} ", tr("air")))
                    .suffix(" mm"),
            )
            .on_hover_text(tr("From the port to the first element (to the image plane if there is none)")).labelled_by(lbl.id);
            if air != air0 {
                edit = Some(PortEdit::Air {
                    bs: id.to_string(),
                    port,
                    t: air,
                });
            }
            for b in list.iter().filter(|b| !matches!(b, Block::Air { .. })) {
                ui.label("→");
                let l = port_label(b);
                // 札は名前だけで、消すのは隣の ✖（札を押して消してしまわない）
                ui.label(&l);
                let x = ui.small_button("✖").accessible_name(trf("Remove {}", &[&l]));
                if x.on_hover_text(tr("Remove")).clicked() && !b.id().is_empty() {
                    edit = Some(PortEdit::Remove {
                        bs: id.to_string(),
                        port,
                        id: b.id().to_string(),
                    });
                }
            }
            let back = matches!(list.last(), Some(Block::Mirror { back: true, .. }));
            let r = ui.add_enabled_ui(!back, |ui| {
                let m = lensbench_gui_kit::widgets::menu::menu_button(ui, "＋", |ui| {
                    join::add_menu(ui, lensbench_docedit::port_edit::ends(list), &bs_ids)
                });
                // 細い欄では行が折り返して、隣の行の ＋ と見分けにくい
                m.response.clone().accessible_name(trf("Add {}", &[name]));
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
            r.response.on_hover_text(if back {
                tr("The row ends with a mirror that sends the light back, so nothing can follow it")
            } else {
                tr("Add an element at the end of this port's row (to select and edit it in the figure, set the path through this port)")
            });
        });
    }
    edit
}

/// 口の先の要素の札（往路を戻る鏡は「戻る」を添える）
fn port_label(b: &lensbench_project::Block) -> String {
    let v = serde_json::to_value(b).unwrap_or_default();
    let mut p = match lensbench_docedit::doc_from::block_of(&v) {
        Ok(p) => p,
        Err(_) => return b.id().to_string(),
    };
    *p.id_mut() = b.id().to_string();
    let l = p.label();
    if matches!(b, lensbench_project::Block::Mirror { back: true, .. }) {
        trf("{} (returns)", &[&l])
    } else {
        l
    }
}
