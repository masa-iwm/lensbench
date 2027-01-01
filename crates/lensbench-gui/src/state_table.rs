//! 組合せの状態の表（OpticStudio のマルチコンフィグのエディタに当たる表）の egui の描き。行・値・編集の決まりは
//! [`lensbench_gui_model::state_table`]。ここは「+ 状態」「+ 行」の帯・名前の欄・表の部品への渡しと、見出し・セルの右クリックの欄

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_kit::widgets::menu::{context_menu, menu_button, menu_button_stay};
use lensbench_gui_kit::widgets::sheet::{SheetState, SheetUi};
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::run_apply::motion;
use lensbench_gui_model::run_set::gap;
use lensbench_gui_model::state_table::{
    about, add, CellMenu, HeadAct, Item, McRead, McSheet, PartChoice, Source, View,
};
use lensbench_project::motions::MotionRole;

pub(crate) mod mark;

/// 状態の表。文書は読むだけで、変える所は編集（[`View::pending`]）にする。表の欄で値を変えたら true
pub(crate) fn ui(ui: &mut Ui, view: &mut View, sheet: &mut SheetState, src: Source) -> bool {
    let c = src.read;
    ui.horizontal_wrapped(|ui| {
        let states = c.states();
        let hint = match c.active().filter(|n| states.contains(n)) {
            Some(n) => trf("Add a state copied from {}", &[&n]),
            None => tr("Add a state with the base values").to_string(),
        };
        if ui.button(tr("+ State")).on_hover_text(hint).clicked() {
            view.add_state(c);
        }
        add_row_menu(ui, &src, view);
        menu_button_stay(ui, "…", |ui| {
            ui.checkbox(&mut view.all, tr("Show values not changed in any state"));
            ui.separator();
            motion_items(ui, &c.states(), view);
        })
        .response
        .on_hover_text(tr("More state table actions"))
        .accessible_name(tr("More state table actions"));
        lensbench_gui_kit::widgets::help::mark(ui, tr("About the states"), &about());
        rename_ui(ui, c, view);
        if let Some(e) = &view.rename_err {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
    if c.states().is_empty() {
        ui.add_space(8.0);
        ui.label(tr(
            "No states yet. Click the mark next to a value in the properties to change it per state, or add a state with + State.",
        ));
        return false;
    }
    let devs = crate::catalog::devices::get(ui);
    let parts = |camera: bool| PartChoice::of(&devs, camera);
    let mut sh = McUi(view.sheet(src, &parts));
    if let Some((row, col)) = sh.0.aim() {
        sheet.go_to(row, col);
    }
    let changed = lensbench_gui_kit::widgets::sheet::show(ui, "state_table", sheet, &mut sh);
    let done = sh.0.done();
    // 行を動かしただけでは選び直さない（番号が変わるだけで、同じ物を見ている）
    if let Some(i) = sheet.aimed_row() {
        view.picked = done.pick(i, c);
    }
    view.apply(c, done);
    changed
}

/// 状態 states から動きを作る項目
fn motion_items(ui: &mut Ui, states: &[String], view: &mut View) {
    let on = motion::enough(states, view);
    for role in [MotionRole::Zoom, MotionRole::Focus] {
        let b = ui.add_enabled(on, egui::Button::new(motion::label(role)));
        if b.on_hover_text(motion::tip(role)).clicked() {
            view.make = Some(role);
            ui.close();
        }
    }
    if !states.is_empty() {
        menu_button(ui, motion::used_label(), |ui| {
            for n in states {
                let mut used = !view.unused.contains(n);
                if ui.checkbox(&mut used, n).changed() {
                    view.toggle_used(n);
                }
            }
        });
    }
    let (name, tip) = motion::solve_label();
    let mut solve = !view.interpolate;
    ui.checkbox(&mut solve, name).on_hover_text(tip);
    view.interpolate = !solve;
    // 補間だけなら、間隔は状態の値で決まる
    ui.add_enabled_ui(solve, |ui| {
        ui.horizontal(|ui| {
            let name = ui.label(gap::label());
            let num = ui.add(Num::new(&mut view.min_gap).range(gap::RANGE));
            num.labelled_by(name.id).on_hover_text(gap::tip());
        });
    });
}

/// 「+ 行」のメニュー: 系の値（波長・開口・視野・その他）、絞りの面、要素ごと（ON/OFF・後の空気・偏心と傾き・
/// 面ごとの値）、群の移動をグループの下の欄で選ぶ
fn add_row_menu(ui: &mut Ui, src: &Source, view: &mut View) {
    let c = src.read;
    let mut chosen: Option<Item> = None;
    let mut comment = false;
    menu_button(ui, tr("+ Row"), |ui| {
        // 表にある行（欄を開いているときだけ求める）
        let shown = add::shown_rows(c, view);
        // まだ表に無い行の欄（押すとその行を足す）
        let mut pick = |ui: &mut Ui, rows: Vec<(Item, String)>| {
            for (it, label) in rows {
                if !shown.contains(&it) && ui.button(label).clicked() {
                    chosen = Some(it);
                    ui.close();
                }
            }
        };
        for (name, rows) in add::sys_rows(c) {
            menu_button(ui, name, |ui| pick(ui, rows));
        }
        pick(ui, vec![(Item::Stop, tr("Stop surface").to_string())]);
        if ui.button(tr("Comment row")).clicked() {
            comment = true;
            ui.close();
        }
        ui.separator();
        let elems = add::elem_rows(c, src.refused);
        if elems.is_empty() {
            ui.weak(tr("No elements"));
        }
        let mut face = None;
        for (id, name, rows) in elems {
            menu_button(ui, name, |ui| {
                pick(ui, rows);
                if c.locked(&id) {
                    ui.weak(tr("The contents of the element are locked"));
                    return;
                }
                // 面の値を書けない要素（BS・プリズムなど）には、面の欄を出さない
                if !c.faced(&id) {
                    return;
                }
                ui.separator();
                face_menu(ui, &id, src, &mut face);
            });
        }
        for rows in [add::group_rows(c), add::part_rows(c)] {
            if !rows.is_empty() {
                ui.separator();
                pick(ui, rows);
            }
        }
        if face.is_some() {
            chosen = face;
        }
    });
    if comment {
        view.add_comment();
    } else if let Some(it) = chosen {
        view.add_row(c, it);
    }
}

/// 要素 id の面ごとの値の欄（面は今の系から読めた面。今の系に無い要素は面の数も今の値も分からないので、
/// 足せる状態を案内する）。選んだ面の値を out へ
fn face_menu(ui: &mut Ui, id: &str, src: &Source, out: &mut Option<Item>) {
    let (now, surf_no) = (src.now, src.surf_no);
    let mut fields = |ui: &mut Ui, rows: Vec<(lensbench_gui_model::state_table::Face, String)>| {
        for (f, label) in rows {
            if ui.button(label).clicked() {
                *out = Some(Item::Face(f));
                ui.close();
            }
        }
    };
    let faces = add::faces(src.read, id, now, src.sign);
    let breaks = add::cb_count(src.read, id, now);
    if faces.is_empty() && breaks == 0 {
        ui.weak(tr(
            "The current system does not have this element. To add its surface values, switch to a state that has it",
        ));
        return;
    }
    for (i, label) in faces.into_iter().enumerate() {
        menu_button(ui, label, |ui| {
            fields(ui, add::face_rows_of(id, i, surf_no, src.refused))
        });
    }
    // 座標ブレーク（座標ブレークだけを数えた番号）: 無視と偏心・傾き
    for i in 0..breaks {
        menu_button(ui, trf("Coordinate break {}", &[&(i + 1)]), |ui| {
            fields(ui, add::cb_rows_of(id, i));
        });
    }
}

/// 名前を変えている構成の欄（Enter で決める、Esc でやめる）
fn rename_ui(ui: &mut Ui, c: &dyn McRead, view: &mut View) {
    let Some((from, to)) = view.renaming.as_mut() else {
        return;
    };
    let lbl = ui.label(trf("Rename {}", &[&from.as_str()]));
    let r = ui
        .add(egui::TextEdit::singleline(to).desired_width(100.0))
        .labelled_by(lbl.id);
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    if r.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            view.rename(c);
        }
        view.renaming = None;
    }
}

/// 状態の表に egui の右クリックの欄を足した物（表の部品に渡す）
struct McUi<'a>(McSheet<'a>);

impl SheetUi for McUi<'_> {
    fn sheet(&self) -> &dyn Sheet {
        &self.0
    }
    fn sheet_mut(&mut self) -> &mut dyn Sheet {
        &mut self.0
    }
    fn header_ui(&self, resp: &egui::Response, col: usize) {
        let Some(st) = self.0.state(col) else { return };
        // 切り替えはダブルクリック（クリックは列を選ぶのに残す）
        if resp.double_clicked() {
            self.0.make_current(col);
        }
        let Some(n) = st else { return };
        context_menu(resp, |ui| {
            let item = |ui: &mut Ui, label: &str, act: fn(String) -> HeadAct| {
                if ui.button(label).clicked() {
                    self.0.head(act(n.to_string()));
                    ui.close();
                }
            };
            item(ui, tr("Copy to a new state"), HeadAct::Copy);
            item(
                ui,
                tr("Insert a state with the base values"),
                HeadAct::NewBase,
            );
            item(ui, tr("Insert a state with pickups"), HeadAct::WithPicks);
            ui.separator();
            item(ui, tr("Move left"), |n| HeadAct::Move(n, -1));
            item(ui, tr("Move right"), |n| HeadAct::Move(n, 1));
            ui.separator();
            item(ui, tr("Rename"), HeadAct::Rename);
            item(ui, tr("Delete"), HeadAct::Remove);
        });
    }
    fn cell_menu(&self, ui: &mut Ui, row: usize, col: usize) {
        let Some(m) = self.0.cell_menu(row, col) else {
            return;
        };
        if m.can_clear && ui.button(tr("Use base value")).clicked() {
            m.clear();
            ui.close();
        }
        if m.pickable {
            pick_menu(ui, &m);
        }
        ui.separator();
    }
}

/// セルの右クリックのピックアップの項目: 元の構成を選ぶ（同じ行か、同じ持ち主の別の行）・倍率とオフセットを変える・やめる
fn pick_menu(ui: &mut Ui, m: &CellMenu) {
    // 行 row の元にできる構成の欄
    let confs = |ui: &mut Ui, row: &str| {
        for (from, on) in m.sources(row) {
            if ui
                .selectable_label(on, from.unwrap_or_else(|| tr("Base")))
                .clicked()
            {
                m.pick_from(row, from);
                ui.close();
            }
        }
    };
    menu_button(ui, tr("Pick up from"), |ui| confs(ui, ""));
    if !m.rows.is_empty() {
        menu_button(ui, tr("Pick up from another row"), |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for (label, key) in &m.rows {
                        let label = if m.pick.as_ref().is_some_and(|p| p.row == *key) {
                            RichText::new(label).strong()
                        } else {
                            RichText::new(label)
                        };
                        menu_button(ui, label, |ui| confs(ui, key));
                    }
                });
        });
    }
    if let Some(p) = &m.pick {
        let (mut k, mut o) = (p.scale, p.offset);
        ui.horizontal(|ui| {
            ui.label("×");
            let a = ui
                .add(Num::new(&mut k).max_decimals(6))
                .accessible_name(tr("Scale"));
            ui.label("+");
            let b = ui
                .add(Num::new(&mut o).max_decimals(6))
                .accessible_name(tr("Offset"));
            if a.changed() || b.changed() {
                m.scale(k, o);
            }
        });
        if ui.button(tr("Remove pickup")).clicked() {
            m.unpick();
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests;
