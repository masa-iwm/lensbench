//! セルの右クリック・[...] の欄（ソルブ・ピックアップ・屈折率の追加設定・最適化の変数・組合せの上書きを外す）

use super::*;

/// ソルブの種類が曲率のものか
fn curv_kind(k: &str) -> bool {
    lensbench_core::solves::solve_kind_parse(k, 0.0, 0.0, Some(0)).is_ok_and(|x| x.is_curv())
}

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

/// マクロのソルブで使うマクロの名前（None はマクロのソルブでない）。選んでいなければ断る
fn macro_solve_op(is_macro: bool, name: &str, macros: &[String]) -> Option<Result<String, String>> {
    is_macro.then(|| {
        macros
            .iter()
            .find(|x| x.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| tr("Choose the macro of the solve").to_string())
    })
}

/// マクロ以外のソルブを置く操作（値・param・別の面は書いたものだけ）
fn plain_solve_op(m: &CellMenu, j: usize) -> Value {
    let mut op = json!({ "op": "add_solve", "surface": j, "kind": m.kind });
    let f = |s: &str| s.trim().parse::<f64>().ok();
    if let Some(x) = f(&m.val) {
        op["value"] = json!(x);
    }
    if let Some(x) = f(&m.param) {
        op["param"] = json!(x);
    }
    if let Ok(o) = m.other.trim().parse::<usize>() {
        op["other"] = json!(o);
    }
    op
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
            match macro_solve_op(true, &m.macro_name, macros) {
                Some(Ok(name)) => ops.push(json!({
                    "op": "add_macro_solve", "surface": j, "macro": name, "what": w,
                })),
                Some(Err(why)) => acts.push(Act::Refused(why)),
                None => {}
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
    macros: &[String],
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
        let mut kinds: Vec<&str> = lensbench_core::solves::SOLVE_KINDS
            .iter()
            .copied()
            .filter(|k| curv_kind(k) == (w == "c"))
            .collect();
        // ZPL マクロのソルブ（プロジェクトにマクロがあるときだけ）
        let mk = if w == "c" {
            "macro_curv"
        } else {
            "macro_thick"
        };
        if !macros.is_empty() {
            kinds.push(mk);
        }
        if !kinds.contains(&m.kind.as_str()) {
            m.kind = kinds.first().copied().unwrap_or_default().into();
        }
        // 種類の一覧は同じ欄の中に開く。menu_button の小窓は親の欄（[...] の欄）の外と見なされ、選ぶと親が閉じて
        // 一覧だけが残っていた
        let arrow = if m.kind_open { "⏶" } else { "⏷" };
        if ui
            .button(format!("{} {arrow}", trf("Kind: {}", &[&m.kind])))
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
                        if ui.selectable_label(m.kind == *k, *k).clicked() {
                            m.kind = k.to_string();
                            m.kind_open = false;
                        }
                    }
                });
        }
        let is_macro = m.kind == mk;
        if is_macro {
            macro_pick(ui, &mut m.macro_name, macros, weak);
        } else {
            ui.horizontal(|ui| {
                field(ui, tr("Value"), &mut m.val, "0", 60.0);
                field(ui, "param", &mut m.param, "", 50.0);
                field(ui, tr("Other surface"), &mut m.other, "", 40.0);
            });
        }
        if ui.button(tr("+ Make solve")).clicked() {
            match macro_solve_op(is_macro, &m.macro_name, macros) {
                Some(Ok(name)) => ops.push(json!({
                    "op": "add_solve", "surface": j, "kind": mk, "macro": name,
                })),
                Some(Err(why)) => acts.push(Act::Refused(why)),
                None => ops.push(plain_solve_op(m, j)),
            }
        }
        ui.separator();
    }
    if let Some(w) = col.macro_what() {
        macro_solve_ui(ui, m, j, r, &w, macros, &mut ops, &mut acts);
    }
    let picked_mat = r.pickups.iter().any(|p| p.0 == "dn");
    if let Some(w) = col.pick_what() {
        let set = lensbench_gui_base::links::pickup_set(&w);
        ui.label(RichText::new(tr("Pickups")).strong());
        let now: Vec<&(String, String)> = r.pickups.iter().filter(|p| p.0 == w).collect();
        for (_, t) in &now {
            ui.horizontal(|ui| {
                ui.label(t);
                if ui.small_button(tr("Remove")).clicked() {
                    // ガラスは dn・disp の組を外す
                    for p in r.pickups.iter().filter(|p| set.contains(&p.0.as_str())) {
                        ops.push(json!({ "op": "remove_pickup", "dst": j, "what": p.0 }));
                    }
                }
            });
        }
        // ガラス・膜は名前を写すだけ（倍率・オフセットは使わない）
        let named = matches!(col, Col::Material | Col::Coating);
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
            match m.src.trim().parse::<usize>() {
                Ok(src) => {
                    let f = |x: &str, d: f64| x.trim().parse::<f64>().unwrap_or(d);
                    let (sc, off) = if named {
                        (1.0, 0.0)
                    } else {
                        let off = if col == Col::R { "" } else { &m.offset };
                        (f(&m.scale, 1.0), f(off, 0.0))
                    };
                    for w in &set {
                        ops.push(json!({
                            "op": "add_pickup", "dst": j, "src": src, "what": w,
                            "scale": sc, "offset": off,
                        }));
                    }
                }
                Err(_) => acts.push(Act::Refused(
                    tr("A pickup needs the source surface number").into(),
                )),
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
    if let Some(name) = config_param(r, j, col) {
        // 最適化の変数にする（ガラスの dn は除く）
        if col != Col::Material
            && ui
                .button(trf("Make an optimization variable ({})", &[&name]))
                .on_hover_text(tr(
                    "Adds it to the Variables table of the Optimize panel and shows the panel",
                ))
                .clicked()
        {
            acts.push(Act::OptVar(name.clone()));
        }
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
