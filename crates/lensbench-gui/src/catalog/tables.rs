//! カタログの品とガラスの一覧の表（行を押して選ぶ、ダブルクリック・ドラッグで足す。キーは [`lensbench_gui_kit::widgets::pick_rows::PickRows`]）

use super::*;

/// 品の一覧の表に残す高さ（見出しと 5 行。低いパネルでも行が見える）
pub(super) const MIN_TABLE_H: f32 = 22.0 + 5.0 * 24.0;

impl Browser {
    /// 品の一覧の表（idx は絞り込み・並べ替えの後の並び）
    pub(super) fn lens_table(&mut self, ui: &mut Ui, doc: &ComboDoc, idx: &[usize]) {
        let mut clicked = None;
        let mut add = None;
        let sel = self.lens_sel;
        let nav = &mut self.lens_nav;
        if let Some(p) = nav.keys(ui, idx.len(), || idx.iter().position(|&i| Some(i) == sel)) {
            self.lens_sel = Some(idx[p]);
        }
        let sort = &mut self.lens_sort;
        let desc = &mut self.lens_desc;
        let rows = &self.lenses;
        let sel = self.lens_sel;
        let header =
            |ui: &mut Ui, label: &str, key: LensSort, sort: &mut LensSort, desc: &mut bool| {
                let mark = if *sort == key {
                    if *desc {
                        " ▼"
                    } else {
                        " ▲"
                    }
                } else {
                    ""
                };
                if ui.button(format!("{label}{mark}")).clicked() {
                    if *sort == key {
                        *desc = !*desc;
                    } else {
                        *sort = key;
                        *desc = false;
                    }
                }
            };
        let cols = shown_cols(&self.lens_hide);
        // 長い項目は折り返さず列の幅で切る（全体はマウスを載せると出る）。列が収まらなければ横にスクロール
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        // 横のスクロールバーが最後の行に重ならないよう、表の高さからバーの分を引き、表の下に同じだけ空ける
        // （レンズデータの表・汎用の表と同じ）
        let gap = {
            let s = ui.spacing().scroll;
            s.bar_width + s.bar_inner_margin + s.bar_outer_margin + 2.0
        };
        let table_h = (ui.available_height() - 22.0 - gap).max(MIN_TABLE_H - 22.0);
        let out = egui::ScrollArea::horizontal()
            .id_salt("lens_table_h")
            .show(ui, |ui| {
                let mut tb = TableBuilder::new(ui)
                    .edge_margin(false)
                    .striped(true)
                    .resizable(true)
                    .max_scroll_height(table_h)
                    // 低いパネルでもパネルの中に収める（既定の最低 200 だとはみ出し、最後の行までスクロールできない）
                    .min_scrolled_height(0.0)
                    .sense(Sense::click_and_drag());
                tb = nav.table(tb);
                for c in &cols {
                    tb = tb.column(c.column());
                }
                tb.header(22.0, |mut h| {
                    for &c in &cols {
                        h.col(|ui| match c.sort() {
                            Some(k) => header(ui, c.label(), k, sort, desc),
                            None => {
                                ui.strong(c.label());
                            }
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
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                        if resp.double_clicked() {
                            add = Some(i);
                        }
                        // レイアウト図へドラッグして差し込む
                        // 機構部品は要素でないので図・表へは落とさない（ダブルクリック・「組合せに足す」で機構部品に足す）
                        if resp.drag_started() && r.placeable() && r.kind != RowKind::Mech {
                            let (p, air, lock) = pick_from(r);
                            let drop = crate::combo::DropPick(p, air, lock);
                            egui::DragAndDrop::set_payload(&resp.ctx, drop);
                            clicked = Some(i);
                        }
                    });
                });
                lensbench_gui_kit::widgets::scroll_gap(ui);
            });
        nav.after(ui, out.inner_rect, 22.0, 20.0, clicked.is_some());
        if let Some(i) = clicked {
            self.lens_sel = Some(i);
        }
        if let Some(i) = add {
            let r = self.lenses[i].clone();
            self.add_pick(doc, &r);
        }
    }

    /// ガラスの一覧の表（idx は絞り込みの後の並び）
    pub(super) fn glass_table(&mut self, ui: &mut Ui, idx: &[usize]) {
        let sel = self.glass_sel;
        let nav = &mut self.glass_nav;
        if let Some(p) = nav.keys(ui, idx.len(), || idx.iter().position(|&i| Some(i) == sel)) {
            self.glass_sel = Some(idx[p]);
        }
        let (rows, sel) = (&self.glasses, self.glass_sel);
        let mut clicked = None;
        ui.style_mut().interaction.selectable_labels = false;
        // 狭いパネルで残りの列（波長）が細くなっても折り返さない（折り返すと行が高くなり、表が間延びした）
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        // 表の場所（表の外を押したらキーを放す）
        let rect = ui
            .scope(|ui| {
                nav.table(TableBuilder::new(ui))
                    .edge_margin(false)
                    .striped(true)
                    .resizable(true)
                    // 低いパネルでもパネルの中に収める（既定の最低 200 だとはみ出し、最後の行までスクロールできない）
                    .min_scrolled_height(0.0)
                    .sense(Sense::click())
                    .column(Column::initial(110.0))
                    .column(Column::initial(80.0))
                    .column(Column::initial(70.0))
                    .column(Column::initial(60.0))
                    .column(Column::remainder())
                    .header(22.0, |mut h| {
                        for t in [
                            tr("Glass"),
                            tr("Catalog"),
                            "nd",
                            "νd",
                            tr("Wavelengths [µm]"),
                        ] {
                            h.col(|ui| {
                                ui.strong(t);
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
                            row.col(|ui| num_cell(ui, (g.nd * 1e5).round() / 1e5 + 0.0));
                            row.col(|ui| num_cell(ui, (g.vd * 1e2).round() / 1e2));
                            row.col(|ui| {
                                if let Some(r) = g.range {
                                    ui.label(format!("{}–{}", fmt_num(r[0]), fmt_num(r[1])));
                                }
                            });
                            let resp = row.response();
                            // 読み上げ・試験で行を探せるように（品の一覧と同じ）
                            let on = sel == Some(i);
                            let name = format!("{} {}", g.catalog, g.name);
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::Row, true, on, &name)
                            });
                            if resp.clicked() {
                                clicked = Some(i);
                            }
                        });
                    });
            })
            .response
            .rect;
        nav.after(ui, rect, 22.0, 20.0, clicked.is_some());
        if let Some(i) = clicked {
            self.glass_sel = Some(i);
        }
    }
}
