//! BS の残りの欄（形ごとの欄・面ごとの膜）と口 B・C・D の先の並び

use super::*;

/// BS の残りの項目（形ごとの欄・面ごとの膜）を要素 id の下書き p に。coats は選べる膜の名前
pub(crate) fn bs_fields(ui: &mut Ui, p: &mut Pick, id: &str, coats: &[String], weak: Color32) {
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
            num(ui, tr("Tilt y"), &mut b.bs_angle[1], "°");
        }
        if b.form == BsForm::Plate {
            num(ui, tr("Wedge x"), &mut b.wedge[0], "°");
            num(ui, tr("Wedge y"), &mut b.wedge[1], "°");
            ui.checkbox(&mut b.split_back, tr("Split at the back face"));
        }
        if b.form != BsForm::Ideal {
            ui.label(RichText::new(tr("Other faces' coating")).color(weak));
            crate::widgets::name_edit::name_edit(ui, &mut b.ar, 70.0, tr("no coating"), coats, |_| true, "")
                .on_hover_text(tr("Default coating of faces other than the splitting face (faces without their own coating)"));
            for f in b.form.faces() {
                let name = match *f {
                    "front" => tr("Table"),
                    "back" => tr("Back"),
                    x => x,
                };
                ui.label(RichText::new(trf("Surface {}", &[&name])).color(weak));
                let mut v = b.faces.get(*f).cloned().unwrap_or_default();
                if crate::widgets::name_edit::name_edit(ui, &mut v, 56.0, tr("Default"), coats, |_| true, "")
                    .on_hover_text(if b.form == BsForm::Cube {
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

/// 分岐の欄と、口 B・C・D の先の並び（組合せの写しの場所 loc の BS に）
pub(crate) fn bs_ports(ui: &mut Ui, combo: &mut Combo, loc: &[usize], weak: Color32) {
    let Some(p) = combo.get(loc) else {
        return;
    };
    let mut branched = p.is_branched();
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut branched, tr("Elements beyond ports (branch)"))
            .on_hover_text(tr("Place elements beyond port B (transmitted), C (reflected) and D (reflection of light returning from B), e.g. interferometer arms. The BS becomes the last in its row and the elements after it move beyond the current port"))
            .changed()
        {
            combo.set_branched(loc, branched);
        }
    });
    let bs_ids = join::splitter_ids(combo);
    let Some(p) = combo.get_mut(loc) else {
        return;
    };
    if !p.is_branched() {
        return;
    }
    let names = [
        tr("Beyond port B (transmitted)"),
        tr("Beyond port C (reflected)"),
        tr("Beyond port D (returning reflection)"),
    ];
    let mut del: Option<(usize, usize)> = None;
    for (port, name) in names.iter().enumerate() {
        let b = &mut p.ports_mut()[port];
        ui.horizontal_wrapped(|ui| {
            let lbl = ui.label(RichText::new(*name).color(weak));
            ui.add(
                crate::widgets::Num::new(b.air_mut())
                    .range(0.0..=1e5)
                    .max_decimals(4)
                    .prefix(format!("{} ", tr("air")))
                    .suffix(" mm"),
            )
            .on_hover_text(tr("From the port to the first element (to the image plane if there is none)")).labelled_by(lbl.id);
            for (j, e) in b.elems().iter().enumerate() {
                ui.label("→");
                let mut l = e.label();
                if e.kind() == ElemKind::Mirror && e.mirror().back {
                    l = trf("{} (returns)", &[&l]);
                }
                // 札は名前だけで、消すのは隣の ✖（札を押して消してしまわない）
                ui.label(&l);
                let x = ui.small_button("✖").accessible_name(trf("Remove {}", &[&l]));
                if x.on_hover_text(tr("Remove")).clicked() {
                    del = Some((port, j));
                }
            }
            crate::widgets::menu::menu_button(ui, "＋", |ui| join::add_menu(ui, b.elem_list_mut(), &bs_ids))
            .response
            .on_hover_text(tr(
                "Add an element at the end of this port's row (to select and edit it in the figure, set the path through this port)",
            ));
        });
    }
    if let Some((port, j)) = del {
        p.ports_mut()[port].elem_list_mut().remove(j);
    }
}
