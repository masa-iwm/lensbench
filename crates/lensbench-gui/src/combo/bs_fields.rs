//! BS の残りの欄（形ごとの欄・面ごとの膜）と口 B・C・D の先の並び

use super::*;
use lensbench_docedit::port_edit::PortEdit;

/// カタログの品の中身を自作の値に写す行: 断り書き about と「カタログから外す」。外せなければ誤りを下に出す（key ごとに覚える）
pub(super) fn detach_row(
    ui: &mut Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    about: &str,
    hint: &str,
    detach: impl FnOnce() -> Result<(), String>,
) {
    let err_id = egui::Id::unique(("detach_err", key));
    ui.horizontal_wrapped(|ui| {
        let weak = theme::weak_text(ui.visuals());
        ui.label(RichText::new(about).small().color(weak));
        if ui
            .button(tr("Detach from catalog"))
            .on_hover_text(hint)
            .clicked()
        {
            let e = detach().err();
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

/// BS の形・寸法・分け方と、経路の向き（k は欄の id）。カタログの BS は形から分け方までを変えられない
pub(super) fn split_fields(ui: &mut Ui, p: &mut Block, k: usize, coats: &[String]) {
    if p.splitter_source().is_some() {
        detach_row(
            ui,
            ("bs", p.id().to_string()),
            tr("The contents come from the catalog item"),
            tr("Copy the catalog item's form, size, glass, split and coatings into this element so they can be edited (the system does not change)"),
            || p.detach_splitter(),
        );
    }
    let mut b = p.bs();
    ui.add_enabled_ui(p.splitter_source().is_none(), |ui| {
        let was = b.form;
        let forms = [BsForm::Cube, BsForm::Plate, BsForm::Ideal, BsForm::Hex];
        let name = tr("Beam splitter form");
        choice_row(ui, ("bs_form", k), name, &mut b.form, &forms, |f| f.label());
        if b.form != was {
            // 形を変えたら寸法を形の初めの値に
            if b.form != BsForm::Ideal {
                b.size = if b.form == BsForm::Plate { 1.0 } else { 12.7 };
            }
            // 六角柱の分ける面の傾きは 45° より大きい（初めは反射の振れ 67.5° の 56.25°）
            if b.form == BsForm::Hex {
                b.bs_angle = [56.25, 0.0];
            } else if was == BsForm::Hex {
                b.bs_angle = [45.0, 0.0];
            }
        }
        match b.form {
            BsForm::Cube | BsForm::Hex => num_in(ui, tr("Size"), &mut b.size, " mm", 0.001),
            BsForm::Plate => num_in(ui, tr("Thickness"), &mut b.size, " mm", 0.0),
            BsForm::Ideal => {}
        }
        if b.form != BsForm::Ideal {
            glass_row(ui, &mut b.glass, "", "");
        }
        if !matches!(b.form, BsForm::Cube | BsForm::Hex) {
            num_in(ui, tr("Semi-diameter"), &mut b.semi, " mm", 0.001);
        }
        let was = b.split_mode();
        let mut mode = was;
        let all = [BsSplit::Ratio, BsSplit::Coat, BsSplit::Pbs];
        choice_row(ui, ("bs_split", k), tr("Split"), &mut mode, &all, |m| {
            m.label()
        });
        if mode != was {
            b.split = Some(mode);
        }
        let ratio = |ui: &mut Ui, name: &str, v: &mut f64| {
            fields::row(ui, name, |ui, lbl| {
                ui.add(lensbench_gui_kit::widgets::Num::new(v).range(0.0..=1.0))
                    .labelled_by(lbl);
            });
        };
        match mode {
            BsSplit::Ratio => ratio(ui, tr("Transmittance"), &mut b.ratio),
            BsSplit::Coat => crate::coat_defs::coat_edit(ui, &mut b.coat, coats),
            BsSplit::Pbs => {
                ratio(ui, "Tp", &mut b.pbs[0]);
                ratio(ui, "Ts", &mut b.pbs[1]);
            }
        }
    });
    fields::check(ui, &mut b.arm_r, tr("Follow reflected arm")).on_hover_text(tr(
        "Port to take when the path has no letter for this BS (default: transmitted)",
    ));
    fields::check(ui, &mut b.bs_flip, tr("Flip reflection")).on_hover_text(tr(
        "Swap the split face so the reflection goes to the other side (F key)",
    ));
    p.set_bs(&b);
}

/// BS の残りの項目（分ける面の傾き・くさび・ほかの面の膜）を下書き p に。coats は選べる膜の名前
pub(crate) fn bs_fields(ui: &mut Ui, p: &mut Block, coats: &[String]) {
    let mut b = p.bs();
    ui.add_enabled_ui(p.splitter_source().is_none(), |ui| {
        if b.form != BsForm::Cube {
            num(ui, tr("Splitting face tilt x"), &mut b.bs_angle[0], "°");
        }
        // 六角柱の分ける面は 1 軸のチルト（x）だけ
        if !matches!(b.form, BsForm::Cube | BsForm::Hex) {
            num(ui, tr("Splitting face tilt y"), &mut b.bs_angle[1], "°");
        }
        if b.form == BsForm::Plate {
            num(ui, tr("Wedge x"), &mut b.wedge[0], "°");
            num(ui, tr("Wedge y"), &mut b.wedge[1], "°");
            fields::check(ui, &mut b.split_back, tr("Split at the back face"));
        }
        if b.form != BsForm::Ideal {
            coat_row(ui, tr("Other faces' coating"), &mut b.ar, coats, tr("no coating"),
                tr("Default coating of faces other than the splitting face (faces without their own coating)"));
            let about = if matches!(b.form, BsForm::Cube | BsForm::Hex) {
                tr("Coating of cube face a (port A), b (B), c (C), d (D). Empty uses the other faces' coating")
            } else {
                tr("Coating of the plate's front/back (not applied to the splitting face). Empty uses the other faces' coating")
            };
            for f in b.form.faces() {
                let name = match *f {
                    "front" => tr("Table"),
                    "back" => tr("Back"),
                    x => x,
                };
                let mut v = b.faces.get(*f).cloned().unwrap_or_default();
                if coat_row(ui, &trf("Surface {}", &[&name]), &mut v, coats, tr("Default"), about) {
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
pub(crate) fn bs_ports(ui: &mut Ui, t: &lensbench_project::Project, id: &str) -> Option<PortEdit> {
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
        fields::row(ui, name, |ui, lbl| {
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
            .on_hover_text(tr(
                "From the port to the first element (to the image plane if there is none)",
            ))
            .labelled_by(lbl);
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
                let x = ui
                    .small_button("✖")
                    .accessible_name(trf("Remove {}", &[&l]));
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
