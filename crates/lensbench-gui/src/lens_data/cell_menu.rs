//! セルの右クリック・[...] の欄（ソルブ・ピックアップ・屈折率の追加設定・最適化の変数・組合せの上書きを外す）

use super::*;

/// セルの右クリックの欄の「上書きを外す」（組合せの系で、面の上書きのあるセル）
pub(super) fn override_item(ui: &mut Ui, c: &Ctx, j: usize, col: Col) -> Option<Act> {
    if !(c.overridden)(j, col) {
        return None;
    }
    let b = ui
        .button(tr("Remove override"))
        .on_hover_text(tr("Back to the value of the element"));
    ui.separator();
    if b.clicked() {
        ui.close();
        return Some(Act::DropOverride { j, col });
    }
    None
}

/// 円錐係数・半直径・機械半径・面タイプのパラメータのマクロのソルブ（今のものを外す・マクロを選んで置く）。
/// プロジェクトにマクロが無く、今のソルブも無ければ出さない
#[allow(clippy::too_many_arguments)]
fn macro_solve_ui(
    ui: &mut Ui,
    m: &mut CellMenu,
    j: usize,
    r: &Row,
    w: &str,
    macros: &[String],
    ops: &mut Vec<Value>,
    acts: &mut Vec<Act>,
) {
    let now = r.solves.iter().find(|s| s.0 == w);
    if macros.is_empty() && now.is_none() {
        return;
    }
    let weak = theme::weak_text(ui.visuals());
    ui.label(RichText::new(tr("Macro solve")).strong());
    if let Some((_, t)) = now {
        ui.horizontal(|ui| {
            ui.label(t);
            if ui.small_button(tr("Remove")).clicked() {
                ops.push(json!({ "op": "remove_macro_solve", "surface": j, "what": w }));
            }
        });
    }
    if !macros.is_empty() {
        macro_pick(ui, &mut m.macro_name, macros, weak);
        if ui.button(tr("+ Make macro solve")).clicked() {
            match macro_solve_op(j, w, &m.macro_name, macros) {
                Ok(op) => ops.push(op),
                Err(why) => acts.push(Act::Refused(why)),
            }
        }
    }
    ui.separator();
}

/// ソルブのマクロを選ぶ（一覧は欄の中に。小窓にすると親の欄が閉じる）
pub(super) fn macro_pick(ui: &mut Ui, cur: &mut String, macros: &[String], weak: egui::Color32) {
    ui.label(RichText::new(tr("Macro")).color(weak));
    if !macros.iter().any(|x| x.eq_ignore_ascii_case(cur)) {
        *cur = macros.first().cloned().unwrap_or_default();
    }
    ui.horizontal_wrapped(|ui| {
        for x in macros {
            if ui
                .selectable_label(x.eq_ignore_ascii_case(cur), x)
                .clicked()
            {
                *cur = x.clone();
            }
        }
    });
}

/// セルの右クリック・[...] の欄: その値のソルブ・ピックアップ（OpticStudio のソルブの小欄のように）。ガラスは
/// 屈折率の追加設定（dn・disp・複屈折）も。bire は面の複屈折の値（読んでいなければ None）
#[allow(clippy::too_many_arguments)]
pub(super) fn cell_menu(
    ui: &mut Ui,
    m: &mut CellMenu,
    j: usize,
    col: Col,
    r: &Row,
    bire: Option<&Value>,
    (macros, vars): (&[String], &[Vec<String>]),
) -> Vec<Act> {
    let mut ops: Vec<Value> = Vec::new();
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    if m.cell != Some((j, col)) {
        m.cell = Some((j, col));
        m.kind_open = false;
        m.dn = lensbench_gui_base::text::edit_num(r.dn);
        m.disp = lensbench_gui_base::text::edit_num(r.disp);
    }
    // 固定のクリア半径・機械半径を自動に戻す（"auto" と打つのと同じ）
    let fixed = match col {
        Col::Semi => !r.semi_auto,
        Col::Mech => !r.mech_auto,
        _ => false,
    };
    if fixed {
        if ui
            .button(tr("Make automatic"))
            .on_hover_text(tr("Same as typing auto in the cell"))
            .clicked()
        {
            ui.close();
            acts.push(Act::Edit {
                j,
                col,
                value: json!("auto"),
            });
        }
        ui.separator();
    }
    let field = |ui: &mut Ui, label: &str, s: &mut String, hint: &str, w: f32| {
        let lbl = ui.label(RichText::new(label).color(weak));
        ui.add(
            egui::TextEdit::singleline(s)
                .hint_text(hint)
                .desired_width(w),
        )
        .labelled_by(lbl.id)
    };
    if let Some(w) = col.solve_what() {
        ui.label(RichText::new(tr("Solves")).strong());
        if let Some((_, t)) = r.solves.iter().find(|s| s.0 == w) {
            ui.horizontal(|ui| {
                ui.label(t);
                if ui.small_button(tr("Remove")).clicked() {
                    ops.push(json!({ "op": "remove_solve", "surface": j, "what": w }));
                }
            });
        }
        let kinds = solve_kinds(w, macros);
        if !kinds.contains(&m.kind.as_str()) {
            m.kind = kinds.first().copied().unwrap_or_default().into();
        }
        // 種類の一覧は同じ欄の中に開く。menu_button の小窓は親の欄（[...] の欄）の外と見なされ、選ぶと親が閉じて
        // 一覧だけが残っていた
        let arrow = if m.kind_open { "⏶" } else { "⏷" };
        if ui
            .button(format!(
                "{} {arrow}",
                trf("Kind: {}", &[&solve_name(&m.kind)])
            ))
            .clicked()
        {
            m.kind_open = !m.kind_open;
        }
        if m.kind_open {
            egui::ScrollArea::vertical()
                .id_salt("solve_kinds")
                .max_height(220.0)
                .show(ui, |ui| {
                    for k in &kinds {
                        // 名前はプロジェクトファイル・CLI で書く鍵も分かるように
                        let r = ui.selectable_label(m.kind == *k, solve_name(k));
                        if r.on_hover_text(*k).clicked() {
                            m.kind = k.to_string();
                            m.kind_open = false;
                        }
                    }
                });
        }
        if is_macro_kind(w, &m.kind) {
            macro_pick(ui, &mut m.macro_name, macros, weak);
        } else {
            ui.horizontal(|ui| {
                field(ui, tr("Value"), &mut m.val, "0", 60.0);
                field(ui, "param", &mut m.param, "", 50.0);
                field(ui, tr("Other surface"), &mut m.other, "", 40.0);
            });
        }
        if ui.button(tr("+ Make solve")).clicked() {
            let t = SolveText {
                kind: &m.kind,
                value: &m.val,
                param: &m.param,
                other: &m.other,
                macro_name: &m.macro_name,
            };
            match solve_op(j, w, &t, macros) {
                Ok(op) => ops.push(op),
                Err(why) => acts.push(Act::Refused(why)),
            }
        }
        ui.separator();
    }
    if let Some(w) = col.macro_what(&r.typ) {
        macro_solve_ui(ui, m, j, r, &w, macros, &mut ops, &mut acts);
    }
    let picked_mat = r.pickups.iter().any(|p| p.0 == "dn");
    if let Some(w) = col.pick_what(&r.typ) {
        ui.label(RichText::new(tr("Pickups")).strong());
        let now: Vec<&(String, String)> = r.pickups.iter().filter(|p| p.0 == w).collect();
        for (_, t) in &now {
            ui.horizontal(|ui| {
                ui.label(t);
                if ui.small_button(tr("Remove")).clicked() {
                    ops.extend(drop_pickup_ops(j, col, r));
                }
            });
        }
        // ガラス・膜は名前を写すだけ（倍率・オフセットは使わない）
        let named = picks_name(col);
        ui.horizontal(|ui| {
            field(ui, tr("Source surface"), &mut m.src, "", 40.0);
            if !named {
                field(ui, tr("Scale"), &mut m.scale, "1", 50.0);
                // 曲率半径のピックアップは曲率 × 倍率で、オフセットは無い（OpticStudio と同じ）
                if col != Col::R {
                    field(ui, tr("Offset"), &mut m.offset, "0", 50.0);
                }
            }
        });
        if col == Col::R {
            ui.label(
                RichText::new(tr(
                    "The scale multiplies the curvature (scale 2 halves the radius)",
                ))
                .small()
                .color(weak),
            );
        }
        if col == Col::Material {
            ui.label(
                RichText::new(tr("Follows the source surface's material (and dn, disp)"))
                    .small()
                    .color(weak),
            );
        }
        if ui.button(tr("+ Make pickup")).clicked() {
            let t = PickText {
                src: &m.src,
                scale: &m.scale,
                offset: &m.offset,
            };
            match pickup_ops(j, (col, &r.typ), &t) {
                Ok(v) => ops.extend(v),
                Err(why) => acts.push(Act::Refused(why)),
            }
        }
        ui.separator();
    }
    // ガラスの追加設定: 屈折率のずれ・分散の変化・複屈折（鏡・座標ブレークには無い）
    if col == Col::Material && !r.is_cb() && !r.material.eq_ignore_ascii_case("MIRROR") {
        ui.label(RichText::new(tr("Index")).strong());
        let mut fields = Map::new();
        ui.add_enabled_ui(!picked_mat, |ui| {
            egui::Grid::new(("ld_index", j))
                .num_columns(2)
                .show(ui, |ui| {
                    for (key, name, cur, buf) in [
                        ("dn", tr("Index offset dn"), r.dn, &mut m.dn),
                        ("disp", tr("Dispersion change disp"), r.disp, &mut m.disp),
                    ] {
                        let lbl = ui.label(RichText::new(name).color(weak));
                        let resp = ui
                            .add(egui::TextEdit::singleline(buf).desired_width(110.0))
                            .labelled_by(lbl.id);
                        if resp.lost_focus() {
                            match buf.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
                                Some(v) if v != cur => {
                                    fields.insert(key.into(), json!(v));
                                }
                                Some(_) => {}
                                None => acts
                                    .push(Act::Refused(trf("{} is not a number", &[&buf.trim()]))),
                            }
                        }
                        ui.end_row();
                    }
                });
        });
        if picked_mat {
            ui.label(
                RichText::new(tr(
                    "Material is picked up (dn and disp come from the source too)",
                ))
                .small()
                .color(weak),
            );
        }
        if !fields.is_empty() {
            acts.push(Act::Fields { j, fields });
        }
        // 複屈折材の板の入口・出口（今ある設定だけ。新しく付けるのは要素の波長板で）
        if bire.is_some_and(|b| !b.is_null()) {
            ui.label(RichText::new(tr("Birefringence")).color(weak));
            match bire {
                Some(b) => {
                    if let Some(nb) = crate::surf_edit::bire_ui(ui, j, b) {
                        let mut data = Map::new();
                        data.insert("bire".into(), nb);
                        acts.push(Act::Data { j, data });
                    }
                }
                None => {
                    ui.weak(tr("Reading the surface…"));
                }
            }
        }
        ui.separator();
    }
    for vars in vars {
        if ui
            .button(make_vars(vars))
            .on_hover_text(tr(
                "Adds the value to the Variables table of the Optimize panel. With several rows selected, adds the value of each",
            ))
            .clicked()
        {
            acts.push(Act::OptVar(vars.clone()));
        }
    }
    if !vars.is_empty() {
        ui.separator();
    }
    if !r.is_cb() && mc_field(r, col).is_some() {
        if ui
            .button(tr("Change per state"))
            .on_hover_text(tr(
                "Adds this value as a row of the States table, so each state can have its own value",
            ))
            .clicked()
        {
            acts.push(Act::ConfigRow { j, col });
        }
        ui.separator();
    }
    if !ops.is_empty() {
        acts.push(Act::Ops(ops));
    }
    if !acts.is_empty() {
        ui.close();
    }
    acts
}
