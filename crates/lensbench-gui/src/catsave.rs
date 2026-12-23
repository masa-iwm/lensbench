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
use lensbench_engine::{CatalogAddReq, CatalogEditReq};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_model::catalog::LensRow;
use lensbench_project::catalog_spec::ItemKind;

/// カタログの項目（一覧の 1 行）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub name: String,
    pub description: String,
    pub blocks: usize,
    /// 名前・説明を書き換え中の値
    pub new_name: String,
    pub new_desc: String,
}

/// 窓の状態
#[derive(Debug, Default)]
pub(crate) struct CatSave {
    pub open: bool,
    /// 範囲（要素の番号、両端を含む）
    pub from: usize,
    pub to: usize,
    pub catalog: String,
    pub name: String,
    pub description: String,
    pub vendor: String,
    pub replace: bool,
    /// 機構部品を保存する（部品の名前。None は要素の範囲）
    pub mech: Option<String>,
    /// 機構部品の品の種類
    pub kind: Option<ItemKind>,
    /// 読んだカタログの項目（catalog の一覧）
    pub items: Vec<Item>,
    /// items を読んだカタログ
    pub listed: String,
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
        self.from = k;
        self.to = k;
        self.confirm_delete = None;
        self.mech = None;
        let v = doc.view();
        if k < v.len() {
            self.name = v.label(k);
        }
    }

    /// 組合せの機構部品 name を品として保存する窓を開く（種類 kind は今の品の種類）
    pub(crate) fn open_for_mech(&mut self, name: &str, kind: Option<ItemKind>) {
        self.open = true;
        self.confirm_delete = None;
        self.mech = Some(name.to_string());
        self.kind = kind;
        self.name = name.to_string();
    }

    /// serve の一覧・保存・変更の結果（`catalog_items` と同じ形）を受け取る
    pub(crate) fn take(&mut self, v: &Value) {
        self.listed = v["catalog"].as_str().unwrap_or_default().to_string();
        if let Some(x) = v["vendor"].as_str() {
            self.vendor = x.to_string();
        }
        self.items = v["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| {
                        let name = x["name"].as_str().unwrap_or_default().to_string();
                        let description = x["description"].as_str().unwrap_or_default().to_string();
                        Item {
                            new_name: name.clone(),
                            new_desc: description.clone(),
                            name,
                            description,
                            blocks: x["blocks"].as_u64().unwrap_or(0) as usize,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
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
        self.from = self.from.min(n - 1);
        self.to = self.to.clamp(self.from, n - 1);
        let label = |k: usize| format!("{}. {}", k + 1, view.label(k));
        let mut req = None;
        egui::Grid::new("catsave")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                if let Some(m) = &self.mech {
                    ui.label(RichText::new(tr("Mechanical part")).color(weak));
                    ui.label(m);
                    ui.end_row();
                    let lbl = ui.label(RichText::new(tr("Kind")).color(weak));
                    kind_combo(ui, &mut self.kind).labelled_by(lbl.id);
                    ui.end_row();
                } else {
                ui.label(RichText::new(tr("Elements")).color(weak));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("catsave_from")
                        .selected_text(label(self.from))
                        .show_ui(ui, |ui| {
                            for k in 0..n {
                                ui.selectable_value(&mut self.from, k, label(k));
                            }
                        }).response.accessible_name(tr("From element"));
                    ui.label("〜");
                    egui::ComboBox::from_id_salt("catsave_to")
                        .selected_text(label(self.to.max(self.from)))
                        .show_ui(ui, |ui| {
                            for k in self.from..n {
                                ui.selectable_value(&mut self.to, k, label(k));
                            }
                        }).response.accessible_name(tr("To element"));
                });
                ui.end_row();
                }
                let lbl = ui.label(RichText::new(tr("Catalog")).color(weak));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.catalog)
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
                                    if ui.selectable_label(self.catalog == c, c).clicked() {
                                        self.catalog = c.to_string();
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
                        if self.catalog.trim().is_empty() {
                            self.catalog =
                                format!("{}/my_catalog.json", crate::web_store::USER_CATALOGS);
                        }
                        let cat = std::path::PathBuf::from(self.catalog.trim());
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
                                let _ = lensbench_core::vfs::write(
                                    std::path::Path::new(crate::files::DOWNLOADS).join(n),
                                    b,
                                );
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
                            self.catalog = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
                ui.label(RichText::new(tr("Name")).color(weak));
                ui.text_edit_singleline(&mut self.name);
                ui.end_row();
                ui.label(RichText::new(tr("Description")).color(weak));
                ui.text_edit_singleline(&mut self.description);
                ui.end_row();
                let lbl = ui
                    .label(RichText::new(tr("Vendor")).color(weak))
                    .on_hover_text(tr(
                        "Vendor shown in the catalog browser (empty: the name of the folder of the file)",
                    ));
                ui.text_edit_singleline(&mut self.vendor).labelled_by(lbl.id);
                ui.end_row();
            });
        let cat = self.catalog.trim().to_string();
        let exists = self.listed == cat && self.items.iter().any(|i| i.name == self.name.trim());
        ui.horizontal(|ui| {
            if exists {
                ui.checkbox(&mut self.replace, tr("Replace the item with the same name"));
            }
            let ok = ready
                && !cat.is_empty()
                && !self.name.trim().is_empty()
                && (!exists || self.replace);
            let ids = view.ids();
            let blocks: Vec<&String> = if self.mech.is_some() {
                Vec::new()
            } else if self.from == self.to {
                vec![&ids[self.from]]
            } else {
                vec![&ids[self.from], &ids[self.to]]
            };
            if ui
                .add_enabled(ok, egui::Button::new(tr("💾 Save")))
                .on_hover_text(if self.mech.is_some() {
                    tr("Saves the part's dimensions as a mechanical part item")
                } else {
                    tr("Values changed in the surface table are baked into the lens surfaces")
                })
                .clicked()
            {
                req = Some((
                    CatOp::Add,
                    Call::CatalogAdd(Box::new(CatalogAddReq {
                        catalog: cat.clone(),
                        name: self.name.trim().to_string(),
                        blocks: blocks.into_iter().cloned().collect(),
                        description: self.description.clone(),
                        replace: self.replace,
                        vendor: Some(self.vendor.trim().to_string()),
                        mech: self.mech.clone(),
                        kind: self.kind.filter(|_| self.mech.is_some()),
                    })),
                ));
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
        let view = doc.view();
        let edits: usize = (self.from..=self.to)
            .filter(|_| self.mech.is_none())
            .map(|k| view.base_edits(k).len())
            .sum();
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
        if self.listed == cat && !cat.is_empty() {
            ui.separator();
            ui.label(RichText::new(trf("Items of {} ({})", &[&cat, &self.items.len()])).strong());
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height(220.0)
                .show(ui, |ui| {
                    for it in &mut self.items {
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
                            let changed =
                                it.new_name.trim() != it.name || it.new_desc != it.description;
                            if ui
                                .add_enabled(
                                    changed && !it.new_name.trim().is_empty(),
                                    egui::Button::new(tr("Change")),
                                )
                                .clicked()
                            {
                                req = Some((
                                    CatOp::Edit,
                                    Call::CatalogEdit(Box::new(CatalogEditReq {
                                        catalog: cat.clone(),
                                        name: it.name.clone(),
                                        rename: Some(it.new_name.trim().to_string()),
                                        description: Some(it.new_desc.clone()),
                                        ..Default::default()
                                    })),
                                ));
                            }
                            if self.confirm_delete.as_deref() == Some(it.name.as_str()) {
                                if ui
                                    .button(
                                        RichText::new(tr("Really delete"))
                                            .color(ui.visuals().error_fg_color),
                                    )
                                    .clicked()
                                {
                                    req = Some((
                                        CatOp::Edit,
                                        Call::CatalogEdit(Box::new(CatalogEditReq {
                                            catalog: cat.clone(),
                                            name: it.name.clone(),
                                            delete: true,
                                            ..Default::default()
                                        })),
                                    ));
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

/// 機構部品の品の種類を選ぶ（None は種類なし）
fn kind_combo(ui: &mut Ui, kind: &mut Option<ItemKind>) -> egui::Response {
    let name = |k: Option<ItemKind>| match k {
        None => tr("(none)"),
        Some(k) => lensbench_gui_model::catalog::CATEGORIES
            .iter()
            .find(|(c, _)| *c == k.as_str())
            .map_or(k.as_str(), |(_, n)| tr(n)),
    };
    egui::ComboBox::from_id_salt("catsave_kind")
        .selected_text(name(*kind))
        .show_ui(ui, |ui| {
            ui.selectable_value(kind, None, name(None));
            for k in ItemKind::ALL.into_iter().filter(|k| k.is_mech()) {
                ui.selectable_value(kind, Some(k), name(Some(k)));
            }
        })
        .response
        .on_hover_text(tr("Kind of the item in the catalog browser"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_listing() {
        let mut c = CatSave::default();
        c.take(
            &serde_json::json!({ "catalog": "a.json", "vendor": "MY", "items": [
            { "name": "L1", "description": "d", "blocks": 1 }] }),
        );
        assert_eq!(c.listed, "a.json");
        assert_eq!(c.vendor, "MY");
        assert_eq!(c.items[0].new_name, "L1");
        assert_eq!(c.items[0].blocks, 1);
    }
}
