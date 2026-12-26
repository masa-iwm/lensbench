//! 組合せの要素・範囲か機構部品をユーザーカタログ（lensbench 形式の .json）に保存する窓と、カタログの項目の
//! 名前・説明の変更・削除。
//!
//! 保存は serve の `catalog_add`（読み込んだ組合せのプロジェクトのブロックか機構部品の寸法を項目にする。面の表の
//! 変更は焼き込む）、
//! 一覧・変更は `catalog_items`・`catalog_edit`。カタログをレンズカタログのフォルダに置けば、カタログブラウザに
//! 品として並ぶ。

use egui::{RichText, Ui};
use serde_json::Value;

use crate::combo_doc::ComboDoc;
use crate::worker::{Call, CatOp};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_model::catalog::save::{kind_text, mech_kinds, SaveDraft};
use lensbench_gui_model::catalog::LensRow;
use lensbench_project::catalog_spec::ItemKind;

/// 窓の状態
#[derive(Debug, Default)]
pub(crate) struct CatSave {
    pub open: bool,
    /// 欄と、読んだカタログの項目
    pub draft: SaveDraft,
    /// 消す前の確かめ（項目の名前）
    confirm_delete: Option<String>,
    /// 最後の操作の結果（誤りなら true）
    pub note: Option<(String, bool)>,
}

/// ウィンドウから頼む操作と params
pub(crate) type Req = (CatOp, Call);

impl CatSave {
    /// 要素 k を選んで開く
    pub(crate) fn open_for(&mut self, k: usize, doc: &ComboDoc) {
        self.open = true;
        self.confirm_delete = None;
        self.draft.element(k, &doc.view());
    }

    /// 組合せの機構部品 name を品として保存する窓を開く（種類 kind は今の品の種類）
    pub(crate) fn open_for_mech(&mut self, name: &str, kind: Option<ItemKind>) {
        self.open = true;
        self.confirm_delete = None;
        self.draft.part(name, kind);
    }

    /// 窓を描く。`ready` は読み込んだ系が今の組合せ（保存できる）か。頼む操作を返す
    pub(crate) fn window(
        &mut self,
        ctx: &egui::Context,
        doc: &ComboDoc,
        rows: &[LensRow],
        ready: bool,
    ) -> Option<Req> {
        let mut open = self.open;
        let mut req = None;
        egui::Window::new(tr("Save to a user catalog"))
            .open(&mut open)
            .default_width(480.0)
            .show(ctx, |ui| req = self.ui(ui, doc, rows, ready));
        self.open = open;
        req
    }

    fn ui(&mut self, ui: &mut Ui, doc: &ComboDoc, rows: &[LensRow], ready: bool) -> Option<Req> {
        let weak = theme::weak_text(ui.visuals());
        let view = doc.view();
        // 保存できるのは最上位の並び（BS の口の先は除く）
        let n = view.top_len();
        if n == 0 {
            ui.weak(tr("The system has no elements"));
            return None;
        }
        let d = &mut self.draft;
        d.clamp(n);
        let label = |k: usize| format!("{}. {}", k + 1, view.label(k));
        let mut req = None;
        egui::Grid::new("catsave")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                if let Some(m) = &d.mech {
                    ui.label(RichText::new(tr("Mechanical part")).color(weak));
                    ui.label(m);
                    ui.end_row();
                    let lbl = ui.label(RichText::new(tr("Kind")).color(weak));
                    kind_combo(ui, &mut d.kind).labelled_by(lbl.id);
                    ui.end_row();
                } else {
                ui.label(RichText::new(tr("Elements")).color(weak));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("catsave_from")
                        .selected_text(label(d.from))
                        .show_ui(ui, |ui| {
                            for k in 0..n {
                                ui.selectable_value(&mut d.from, k, label(k));
                            }
                        }).response.accessible_name(tr("From element"));
                    ui.label("〜");
                    egui::ComboBox::from_id_salt("catsave_to")
                        .selected_text(label(d.to.max(d.from)))
                        .show_ui(ui, |ui| {
                            for k in d.from..n {
                                ui.selectable_value(&mut d.to, k, label(k));
                            }
                        }).response.accessible_name(tr("To element"));
                });
                ui.end_row();
                }
                let lbl = ui.label(RichText::new(tr("Catalog")).color(weak));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut d.catalog)
                            .hint_text(tr("User catalog .json"))
                            .desired_width(260.0),
                    )
                    .labelled_by(lbl.id);
                    // レンズカタログのフォルダにある lensbench 形式のカタログ
                    let mut known: Vec<&str> =
                        rows.iter().filter_map(|r| r.source.as_deref()).collect();
                    known.sort();
                    known.dedup();
                    if !known.is_empty() {
                        egui::ComboBox::from_id_salt("catsave_known")
                            .selected_text("⏷")
                            .width(24.0)
                            .show_ui(ui, |ui| {
                                for c in known {
                                    if ui.selectable_label(d.catalog == c, c).clicked() {
                                        d.catalog = c.to_string();
                                    }
                                }
                            })
                            .response
                            .accessible_name(tr("Catalogs in the lens catalog folder"))
                            .on_hover_text(tr("User catalogs listed in the catalog browser"));
                    }
                    // Web 版: ユーザーカタログはブラウザに残すフォルダ（/user/catalogs）に置く
                    #[cfg(target_arch = "wasm32")]
                    {
                        if d.catalog.trim().is_empty() {
                            d.catalog =
                                format!("{}/my_catalog.json", crate::web_store::USER_CATALOGS);
                        }
                        let cat = std::path::PathBuf::from(d.catalog.trim());
                        if ui
                            .add_enabled(
                                lensbench_core::vfs::is_file(&cat),
                                egui::Button::new("⬇").small(),
                            )
                            .on_hover_text(tr("Download the catalog file"))
                            .clicked()
                        {
                            if let (Ok(b), Some(n)) =
                                (lensbench_core::vfs::read(&cat), cat.file_name())
                            {
                                let to = lensbench_gui_base::browser_files::Places::default()
                                    .download(&n.to_string_lossy());
                                let _ = lensbench_core::vfs::write(to, b);
                            }
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let start = ui
                            .small_button("…")
                            .on_hover_text(tr("Choose a new or an existing catalog"))
                            .clicked();
                        // 窓は別のスレッドで出すので、選んだパスは後のフレームで受ける
                        if let Some(p) = crate::files::save("catsave-catalog", start, || {
                            crate::files::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .set_file_name("my_catalog.json")
                        }) {
                            d.catalog = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
                ui.label(RichText::new(tr("Name")).color(weak));
                ui.text_edit_singleline(&mut d.name);
                ui.end_row();
                ui.label(RichText::new(tr("Description")).color(weak));
                ui.text_edit_singleline(&mut d.description);
                ui.end_row();
                let lbl = ui
                    .label(RichText::new(tr("Vendor")).color(weak))
                    .on_hover_text(tr(
                        "Vendor shown in the catalog browser (empty: the name of the folder of the file)",
                    ));
                ui.text_edit_singleline(&mut d.vendor).labelled_by(lbl.id);
                ui.end_row();
            });
        let cat = d.file().to_string();
        ui.horizontal(|ui| {
            if d.exists() {
                ui.checkbox(&mut d.replace, tr("Replace the item with the same name"));
            }
            let add = d.request(&view.ids()).filter(|_| ready);
            if ui
                .add_enabled(add.is_some(), egui::Button::new(tr("💾 Save")))
                .on_hover_text(if d.mech.is_some() {
                    tr("Saves the part's dimensions as a mechanical part item")
                } else {
                    tr("Values changed in the surface table are baked into the lens surfaces")
                })
                .clicked()
            {
                let add = add.and_then(|v| serde_json::from_value(v).ok());
                req = add.map(|v| (CatOp::Add, Call::CatalogAdd(Box::new(v))));
            }
            if !cat.is_empty() && ui.button(tr("List items")).clicked() {
                req = Some((
                    CatOp::Items,
                    Call::CatalogItems {
                        catalog: cat.clone(),
                    },
                ));
            }
        });
        if let Some((t, err)) = &self.note {
            let c = if *err {
                ui.visuals().error_fg_color
            } else {
                weak
            };
            ui.colored_label(c, t);
        }
        if !ready {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr("Update the system before saving (Auto update or the Update button in the status bar)"),
            );
        }
        let edits = d.baked(&view);
        if edits > 0 {
            ui.label(
                RichText::new(trf(
                    "{} values changed in the surface table will be baked in (lenses only)",
                    &[&edits],
                ))
                .small()
                .color(weak),
            );
        }
        // 読んだカタログの項目: 名前・説明の変更と削除
        if d.is_listed() {
            ui.separator();
            ui.label(RichText::new(trf("Items of {} ({})", &[&cat, &d.items.len()])).strong());
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height(220.0)
                .show(ui, |ui| {
                    for it in &mut d.items {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [130.0, 20.0],
                                egui::TextEdit::singleline(&mut it.new_name),
                            )
                            .on_hover_text(tr("Name"));
                            ui.add_sized(
                                [170.0, 20.0],
                                egui::TextEdit::singleline(&mut it.new_desc)
                                    .hint_text(tr("Description")),
                            );
                            ui.label(
                                RichText::new(trf("{} blocks", &[&it.blocks]))
                                    .small()
                                    .color(weak),
                            );
                            if ui
                                .add_enabled(it.changed(), egui::Button::new(tr("Change")))
                                .clicked()
                            {
                                req = edit(it.change(&cat));
                            }
                            if self.confirm_delete.as_deref() == Some(it.name.as_str()) {
                                if ui
                                    .button(
                                        RichText::new(tr("Really delete"))
                                            .color(ui.visuals().error_fg_color),
                                    )
                                    .clicked()
                                {
                                    req = edit(it.delete(&cat));
                                }
                            } else if ui
                                .button("🗑")
                                .on_hover_text(tr("Delete the item"))
                                .clicked()
                            {
                                self.confirm_delete = Some(it.name.clone());
                            }
                        });
                    }
                });
        }
        if req.is_some() {
            self.confirm_delete = None;
            self.note = None;
        }
        req
    }
}

/// 項目の変更・削除（`catalog_edit`）
fn edit(v: Value) -> Option<Req> {
    let v = serde_json::from_value(v).ok()?;
    Some((CatOp::Edit, Call::CatalogEdit(Box::new(v))))
}

/// 機構部品の品の種類を選ぶ（None は種類なし）
fn kind_combo(ui: &mut Ui, kind: &mut Option<ItemKind>) -> egui::Response {
    egui::ComboBox::from_id_salt("catsave_kind")
        .selected_text(kind_text(*kind))
        .show_ui(ui, |ui| {
            for k in mech_kinds() {
                ui.selectable_value(kind, k, kind_text(k));
            }
        })
        .response
        .on_hover_text(tr("Kind of the item in the catalog browser"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 頼みの JSON は serve の型でそのまま読める（読めないと、押しても何も頼まない）
    #[test]
    fn requests_fit_the_engine() {
        let mut d = SaveDraft {
            catalog: "a.json".into(),
            name: "L1".into(),
            ..Default::default()
        };
        let ids = ["e1".to_string()];
        let add = |d: &SaveDraft| -> lensbench_engine::CatalogAddReq {
            serde_json::from_value(d.request(&ids).unwrap()).unwrap()
        };
        assert_eq!(add(&d).blocks, ["e1"]);
        d.part("T1", Some(ItemKind::Tube));
        let r = add(&d);
        assert_eq!(
            (r.mech.as_deref(), r.kind),
            (Some("T1"), Some(ItemKind::Tube))
        );
        d.take(&serde_json::json!({ "catalog": "a.json", "items": [{ "name": "T1" }] }));
        assert!(edit(d.items[0].change("a.json")).is_some());
        assert!(edit(d.items[0].delete("a.json")).is_some());
    }
}
