//! カタログの品とガラスの一覧の表（行を押して選ぶ、ダブルクリック・ドラッグで足す。キーは [`lensbench_gui_kit::widgets::pick_rows::PickRows`]）

use super::*;

/// 見出し・行の高さ（行の間を含む）と、横のスクロールバーに空ける高さ
const HEAD_H: f32 = 26.0;
const ROW_H: f32 = 24.0;
const BAR_H: f32 = 14.0;

/// 品の一覧の表で n 行が見える高さ
pub(super) const fn table_height(n: usize) -> f32 {
    HEAD_H + n as f32 * ROW_H + BAR_H
}

impl Browser {
    /// 品の一覧の表（idx は絞り込み・並べ替えの後の並び）
    pub(super) fn lens_table(&mut self, ui: &mut Ui, doc: &ComboDoc, idx: &[usize]) {
        let mut clicked = None;
        let mut add = None;
        let sel = self.list.parts.sel;
        let nav = &mut self.lens_nav;
        if let Some(p) = nav.keys(ui, idx.len(), || idx.iter().position(|&i| Some(i) == sel)) {
            self.list.parts.sel = Some(idx[p]);
        }
        let sort = &mut self.list.parts.sort;
        let desc = &mut self.list.parts.desc;
        let rows = &self.list.lenses;
        let sel = self.list.parts.sel;
        let header = |ui: &mut Ui,
                      label: &str,
                      key: LensSort,
                      sort: &mut LensSort,
                      desc: &mut bool|
         -> egui::Response {
            let mark = if *sort == key {
                if *desc {
                    " ▼"
                } else {
                    " ▲"
                }
            } else {
                ""
            };
            let r = ui.button(format!("{label}{mark}"));
            if r.clicked() {
                if *sort == key {
                    *desc = !*desc;
                } else {
                    *sort = key;
                    *desc = false;
                }
            }
            r
        };
        let hide = &mut self.list.parts.prefs.hide;
        let cols = shown_cols(hide);
        // 長い項目は折り返さず列の幅で切る（全体はマウスを載せると出る）。列が収まらなければ横にスクロール
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        // 横のスクロールバーが最後の行に重ならないよう、表の高さからバーの分を引き、表の下に同じだけ空ける
        // （レンズデータの表・汎用の表と同じ）
        let gap = {
            let s = ui.spacing().scroll;
            s.bar_width + s.bar_inner_margin + s.bar_outer_margin + 2.0
        };
        let table_h = (ui.available_height() - 22.0 - gap).max(0.0);
        let widths = LensCol::widths(&cols, ui.available_width(), ui.spacing().item_spacing.x);
        let out = egui::ScrollArea::horizontal()
            .id_salt("lens_table_h")
            .show(ui, |ui| {
                let list = ui.clip_rect();
                let mut tb = lensbench_gui_kit::widgets::table(ui)
                    .edge_margin(false)
                    .striped(true)
                    .resizable(true)
                    .max_scroll_height(table_h)
                    // 低いパネルでもパネルの中に収める（既定の最低 200 だとはみ出し、最後の行までスクロールできない）
                    .min_scrolled_height(0.0)
                    .sense(Sense::click_and_drag());
                tb = nav.table(tb);
                for w in widths {
                    tb = tb.column(Column::initial(w).at_least(36.0).clip(true));
                }
                tb.header(22.0, |mut h| {
                    for &c in &cols {
                        h.col(|ui| {
                            let r = match c.sort() {
                                Some(k) => header(ui, c.label(), k, sort, desc),
                                None => ui.add(
                                    egui::Label::new(RichText::new(c.label()).strong())
                                        .sense(Sense::click()),
                                ),
                            };
                            lensbench_gui_kit::widgets::menu::context_menu(&r, |ui| {
                                item_ui::columns_menu(ui, hide)
                            });
                        });
                    }
                })
                .body(|body| {
                    body.rows(20.0, idx.len(), |mut row| {
                        let i = idx[row.index()];
                        let r = &rows[i];
                        row.set_selected(sel == Some(i));
                        for &c in &cols {
                            row.col(|ui| lens_cell(ui, c, r));
                        }
                        let resp = row.response();
                        // 読み上げ・試験で行を探せるように（セルの文字は木に出ない）
                        let on = sel == Some(i);
                        let name = format!("{} {}", r.vendor, r.part);
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Row, true, on, &name)
                        });
                        item_ui::row_tip(&resp, list, r);
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                        if resp.double_clicked() {
                            add = Some(i);
                        }
                        // 図・木・面の表へドラッグして足す
                        if resp.drag_started() && r.placeable() {
                            let drop = crate::combo::DropPart(r.clone());
                            egui::DragAndDrop::set_payload(&resp.ctx, drop);
                            clicked = Some(i);
                        }
                    });
                });
                lensbench_gui_kit::widgets::scroll_gap(ui);
            });
        nav.after(ui, out.inner_rect, 22.0, 20.0, clicked.is_some());
        if let Some(i) = clicked {
            self.list.parts.sel = Some(i);
        }
        if self.lens_nav.enter(ui) {
            add = self.list.parts.sel;
        }
        if let Some(i) = add {
            let r = self.list.lenses[i].clone();
            self.add_pick(doc, &r);
        }
    }

    /// ガラスの一覧の表（idx は絞り込みの後の並び）。ダブルクリックした行を返す
    pub(super) fn glass_table(&mut self, ui: &mut Ui, idx: &[usize]) -> Option<usize> {
        // 近い順の候補は列が違うので、列の幅を別に覚える
        ui.push_id(self.list.near.is_some(), |ui| self.glass_rows(ui, idx))
            .inner
    }

    fn glass_rows(&mut self, ui: &mut Ui, idx: &[usize]) -> Option<usize> {
        let sel = self.list.glass_sel;
        let nav = &mut self.glass_nav;
        if let Some(p) = nav.keys(ui, idx.len(), || idx.iter().position(|&i| Some(i) == sel)) {
            self.list.glass_sel = Some(idx[p]);
        }
        let (rows, sel) = (&self.list.glasses, self.list.glass_sel);
        let near = self.list.near.as_ref();
        let (mut clicked, mut twice) = (None, None);
        // 細い所では波長の列を出さない（選んだガラスの行に出る。列がはみ出すとマップが隠れる）
        let room = ui.available_width();
        let (wide, full) = (
            room >= 370.0,
            room >= if near.is_some() { 550.0 } else { 370.0 },
        );
        ui.style_mut().interaction.selectable_labels = false;
        // 狭いパネルで残りの列（波長）が細くなっても折り返さない（折り返すと行が高くなり、表が間延びした）
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        // 表の場所（表の外を押したらキーを放す）
        let rect = ui
            .scope(|ui| {
                let table = nav
                    .table(lensbench_gui_kit::widgets::table(ui))
                    .edge_margin(false)
                    .striped(true)
                    .resizable(true)
                    // 低いパネルでもパネルの中に収める（既定の最低 200 だとはみ出し、最後の行までスクロールできない）
                    .min_scrolled_height(0.0)
                    .sense(Sense::click())
                    .column(Column::initial(if wide { 110.0 } else { 88.0 }))
                    .column(Column::initial(if wide { 80.0 } else { 72.0 }))
                    .column(Column::initial(if wide { 70.0 } else { 54.0 }));
                let table = match (near, full) {
                    // 差・評価関数の列と、広ければ nd・νd
                    (Some(_), true) => table
                        .columns(Column::initial(66.0), 3)
                        .column(Column::remainder()),
                    (Some(_), false) => {
                        (table.column(Column::initial(54.0))).column(Column::remainder())
                    }
                    (None, true) => {
                        (table.column(Column::initial(60.0))).column(Column::remainder())
                    }
                    (None, false) => table.column(Column::remainder()),
                };
                table
                    .header(22.0, |mut h| {
                        let mut heads = vec![tr("Glass"), tr("Catalog")];
                        if near.is_some() {
                            heads.extend(near_heads());
                        }
                        if full || near.is_none() {
                            heads.extend(["nd", "νd"]);
                        }
                        if full && near.is_none() {
                            heads.push(tr("Wavelengths [µm]"));
                        }
                        for t in heads {
                            h.col(|ui| {
                                let r = ui.strong(t);
                                if t == near_heads()[2] {
                                    r.on_hover_text(near_merit_hint());
                                }
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(20.0, idx.len(), |mut row| {
                            let i = idx[row.index()];
                            let g = &rows[i];
                            row.set_selected(sel == Some(i));
                            row.col(|ui| {
                                ui.label(&g.name);
                            });
                            row.col(|ui| {
                                ui.label(&g.catalog);
                            });
                            for t in near.into_iter().flat_map(|n| n.cells(g)) {
                                row.col(|ui| right(ui, t.into()));
                            }
                            let [nd, vd, range] = g.cells();
                            if near.is_none() || full {
                                row.col(|ui| right(ui, nd.into()));
                                row.col(|ui| right(ui, vd.into()));
                            }
                            if full && near.is_none() {
                                row.col(|ui| {
                                    if !range.is_empty() {
                                        ui.label(range);
                                    }
                                });
                            }
                            let resp = row.response();
                            let resp = match near {
                                Some(n) => resp.on_hover_text(n.detail(g)),
                                None => resp,
                            };
                            // 読み上げ・試験で行を探せるように（品の一覧と同じ）
                            let on = sel == Some(i);
                            let name = format!("{} {}", g.catalog, g.name);
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::Row, true, on, &name)
                            });
                            if resp.clicked() {
                                clicked = Some(i);
                            }
                            if resp.double_clicked() {
                                twice = Some(i);
                            }
                        });
                    });
            })
            .response
            .rect;
        nav.after(ui, rect, 22.0, 20.0, clicked.is_some());
        if let Some(i) = clicked {
            self.list.glass_sel = Some(i);
        }
        if self.glass_nav.enter(ui) {
            twice = self.list.glass_sel;
        }
        twice
    }
}

/// 品の一覧の 1 マス。ツールチップはマスでなく行に出す（[`item_ui::row_tip`]）
fn lens_cell(ui: &mut Ui, c: LensCol, r: &LensRow) {
    let cell = c.cell(r);
    let mut t = RichText::new(cell.text);
    match cell.tone {
        Tone::Plain => {}
        Tone::Warn => t = t.color(ui.visuals().warn_fg_color),
        Tone::Error => t = t.color(theme::error(ui.visuals())),
    }
    if cell.right {
        right(ui, t);
    } else {
        cell_label(ui, t);
    }
}

/// 右に寄せたマス（数）
fn right(ui: &mut Ui, t: RichText) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cell_label(ui, t);
    });
}

/// 一覧のマスの文字。切れても、その文字だけのツールチップは出さない（行のツールチップに全部の欄が出る）
fn cell_label(ui: &mut Ui, t: RichText) {
    ui.add(egui::Label::new(t).show_tooltip_when_elided(false));
}
