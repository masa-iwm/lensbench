//! レンズデータの表の上の 1 行の帯（見せ方・面を足す・列・「…」・「?」）と、ブロックの右クリックの欄

use lensbench_gui_kit::widgets::{help, menu};

use super::prefs::columns_menu;
use super::*;

/// 帯で決めたこと（[`ui`] が後でまとめて当てる）
#[derive(Default)]
pub(super) struct BarOut {
    pub(super) export: bool,
    /// CSV で保存する（true）・CSV を開いて貼る（false）
    pub(super) csv: Option<bool>,
    pub(super) fx: RowMenu,
}

/// 表の上の帯。面の挿入・削除・複製は右クリックとキーで、面の詳細は面を選ぶと右の設定に出る
pub(super) fn bar_ui(ui: &mut Ui, st: &mut LensData, pf: &mut LensTable, c: &Ctx) -> BarOut {
    let mut out = BarOut::default();
    ui.horizontal(|ui| {
        for (v, t, hint) in [
            (
                Show::Blocks,
                tr("Blocks"),
                tr("One row per lens or group. ▶ opens it in place, and choosing a surface selects the whole block"),
            ),
            (
                Show::Surfaces,
                tr("All surfaces"),
                tr("Every surface on its own row. Choosing a surface highlights only that surface"),
            ),
        ] {
            ui.selectable_value(&mut pf.show, v, t).on_hover_text(hint);
        }
        ui.separator();
        if ui
            .button(tr("+ Surface"))
            .on_hover_text(tr(
                "Add a surface after the selected row, or before the image if nothing is selected (Alt+Insert; Insert adds before the row)",
            ))
            .clicked()
        {
            out.fx.insert = true;
        }
        let hidden = pf.hide.len();
        let label = if hidden == 0 {
            tr("Columns").to_string()
        } else {
            trf("Columns ({} hidden)", &[&hidden])
        };
        menu::menu_button(ui, label, |ui| columns_menu(ui, pf))
            .response
            .on_hover_text(tr("Choose the columns to show (also by right-clicking a heading)"));
        menu::menu_button(ui, "…", |ui| more_menu(ui, st, pf, c, &mut out))
            .response
            .on_hover_text(tr("More lens data actions"))
            .accessible_name(tr("More lens data actions"));
        if let Some(note) = c.note {
            help::mark(ui, tr("About the lens data"), note);
        }
    });
    out
}

/// 「…」: たまに使う操作
fn more_menu(ui: &mut Ui, st: &mut LensData, pf: &mut LensTable, c: &Ctx, out: &mut BarOut) {
    if pf.show == Show::Blocks && !c.blocks.is_empty() {
        if ui.button(tr("Expand all")).clicked() {
            st.open.extend(c.blocks.iter().map(|b| b.name.clone()));
            ui.close();
        }
        if ui.button(tr("Collapse all")).clicked() {
            st.open.clear();
            ui.close();
        }
        ui.separator();
    }
    if ui
        .button(tr("Export the selected surfaces…"))
        .on_hover_text(tr(
            "Export only the selected surface range (lens/group) to a system file… (Shift selects a range; save the whole system with File → Save)",
        ))
        .clicked()
    {
        out.export = true;
        ui.close();
    }
    if ui
        .button(tr("Save table as CSV…"))
        .on_hover_text(tr(
            "All surfaces with headings. Solves and pickups are written in columns of their own",
        ))
        .clicked()
    {
        out.csv = Some(true);
        ui.close();
    }
    if ui
        .button(tr("Load CSV…"))
        .on_hover_text(tr(
            "Columns are matched by name and rows by order from the object surface, as when pasting with headings",
        ))
        .clicked()
    {
        out.csv = Some(false);
        ui.close();
    }
    if ui
        .add_enabled(
            !pf.widths.is_empty(),
            egui::Button::new(tr("Reset column widths")),
        )
        .clicked()
    {
        pf.widths.clear();
        ui.close();
    }
}

/// ブロックの名前・たたんだ行の右クリックの欄
pub(super) fn block_menu(ui: &mut Ui, c: &Ctx, i: usize, fold: Option<bool>) -> RowMenu {
    let mut m = RowMenu::default();
    let name = &c.blocks[i].name;
    // fold は「ブロック」の見せ方で開いているか（「面」の見せ方では開閉が無い）
    if let Some(open) = fold {
        let t = if open { tr("Collapse") } else { tr("Expand") };
        if ui.button(t).clicked() {
            m.toggle = Some(name.clone());
        }
        ui.separator();
    }
    if ui.button(tr("Rename")).clicked() {
        m.acts.push(Act::Rename(name.clone()));
    }
    match c.groups.iter().find(|g| &g.0 == name) {
        Some((_, lost)) => {
            let r = ui.button(trf("Ungroup {}", &[name]));
            let r = match lost {
                Some(l) => r.on_hover_text(trf(
                    "The elements and inner groups stay. Also removes: {}",
                    &[l],
                )),
                None => r.on_hover_text(tr("The elements and inner groups stay")),
            };
            if r.clicked() {
                m.acts.push(Act::Ungroup(name.clone()));
            }
        }
        None => {
            let mut lock = c.locked.contains(name);
            if ui
                .checkbox(&mut lock, tr("Lock"))
                .on_hover_text(tr(
                    "Surfaces of a locked block (and its inner blocks) cannot be changed (Ctrl+L also toggles)",
                ))
                .changed()
            {
                m.acts.push(Act::Lock(name.clone(), lock));
            }
            if ui.button(tr("Duplicate")).clicked() {
                m.acts.push(Act::Duplicate(name.clone()));
            }
            if ui.button(tr("Remove")).clicked() {
                m.acts.push(Act::Remove(name.clone()));
            }
        }
    }
    if !m.acts.is_empty() || m.toggle.is_some() {
        ui.close();
    }
    m
}
