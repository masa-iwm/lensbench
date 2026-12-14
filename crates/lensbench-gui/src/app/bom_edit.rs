//! 部品表の利用者の欄（プロジェクトの `parts`: 価格・通貨・納期・メモ）を、部品表の解析のパネルから入れる・直す。
//! 変更は系の値の操作（`set_project` の `parts`）で当てる

use super::*;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::PartInfo;

/// 部品表の行のうち、欄を出す品（同じ品が状態ごとに出ても 1 つ）
#[derive(Debug, Clone, PartialEq)]
pub(super) struct BomItem {
    pub vendor: String,
    pub part: String,
    pub title: String,
    /// 置いた所（1 か所で、木の中の位置でないときだけ。置いた所で書ける）
    pub at: Option<String>,
    /// カタログの品（型番で書ける）
    pub catalog: bool,
}

impl BomItem {
    /// 部品表の結果の行から（型番でも置いた所でも書けない行は出さない）
    pub(super) fn of_result(v: &Value) -> Vec<BomItem> {
        let mut out: Vec<BomItem> = Vec::new();
        for r in v["rows"].as_array().into_iter().flatten() {
            let s = |k: &str| r[k].as_str().unwrap_or_default().to_string();
            let at = s("at");
            // 位置で指す名前（「#3」「G1/#2」）は、ブロックを動かすと別の品を指すので書かない
            let at = (!at.is_empty() && !at.contains(',') && !at.contains('#')).then_some(at);
            let it = BomItem {
                vendor: s("vendor"),
                part: s("part"),
                title: s("title"),
                at,
                catalog: r["origin"] == "catalog" && !s("part").is_empty(),
            };
            if (it.catalog || it.at.is_some()) && !out.contains(&it) {
                out.push(it);
            }
        }
        out
    }

    /// 行の名前（型番か置いた所）
    fn label(&self) -> String {
        match (&self.at, self.catalog) {
            (Some(at), true) => format!("{} {} ({at})", self.vendor, self.part),
            (None, _) => format!("{} {}", self.vendor, self.part),
            (Some(at), false) if self.title.is_empty() => at.clone(),
            (Some(at), false) => format!("{at} ({})", self.title),
        }
    }

    /// 書く先が置いた所の欄か（置いた所の欄が既にあるか、型番で書けない品）
    fn by_place(&self, parts: &[PartInfo]) -> bool {
        match &self.at {
            Some(at) => !self.catalog || parts.iter().any(|p| &p.at == at),
            None => false,
        }
    }

    /// parts の中で、この品の書く先の欄の番号
    fn slot(&self, parts: &[PartInfo], by_place: bool) -> Option<usize> {
        parts.iter().position(|p| match (&self.at, by_place) {
            (Some(at), true) => &p.at == at,
            _ => {
                p.at.is_empty()
                    && p.part.eq_ignore_ascii_case(&self.part)
                    && (p.vendor.is_empty() || p.vendor.eq_ignore_ascii_case(&self.vendor))
            }
        })
    }

    /// 書く先の欄の値（無ければ空）
    pub(super) fn info(&self, parts: &[PartInfo], by_place: bool) -> PartInfo {
        self.slot(parts, by_place)
            .map(|i| parts[i].clone())
            .unwrap_or_default()
    }

    /// 書く先の欄を `f` で変えた parts（値が全部空になった欄は消す）
    pub(super) fn edit(
        &self,
        parts: &[PartInfo],
        by_place: bool,
        f: impl FnOnce(&mut PartInfo),
    ) -> Vec<PartInfo> {
        let mut out = parts.to_vec();
        let i = self.slot(&out, by_place).unwrap_or_else(|| {
            out.push(match (&self.at, by_place) {
                (Some(at), true) => PartInfo {
                    at: at.clone(),
                    ..Default::default()
                },
                _ => PartInfo {
                    vendor: self.vendor.clone(),
                    part: self.part.clone(),
                    ..Default::default()
                },
            });
            out.len() - 1
        });
        f(&mut out[i]);
        let p = &out[i];
        if p.price.is_none() && p.currency.is_empty() && p.lead_time.is_empty() && p.note.is_empty()
        {
            out.remove(i);
        }
        out
    }

    /// 書く先を替えた parts（今の欄の値を、替えた先の欄に移す）
    pub(super) fn switch(&self, parts: &[PartInfo], to_place: bool) -> Vec<PartInfo> {
        let cur = self.info(parts, !to_place);
        let mut out = self.edit(parts, !to_place, |p| {
            p.price = None;
            p.currency.clear();
            p.lead_time.clear();
            p.note.clear();
        });
        out = self.edit(&out, to_place, |p| {
            p.price = cur.price;
            p.currency = cur.currency;
            p.lead_time = cur.lead_time;
            p.note = cur.note;
        });
        out
    }
}

/// parts を系の値にする操作
pub(super) fn parts_ops(parts: &[PartInfo]) -> Vec<DocOp> {
    let v = if parts.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(parts).unwrap_or(Value::Null)
    };
    let mut fields = Map::new();
    fields.insert("parts".into(), v);
    vec![DocOp::SetProject { fields }]
}

/// 入力欄（Enter・フォーカスを外したときに、今の値と違えば新しい文字を返す）。打っている間の字は egui の記憶に置く
pub(super) fn text_cell(
    ui: &mut Ui,
    key: egui::Id,
    name: &str,
    cur: &str,
    width: f32,
) -> Option<String> {
    let mut buf = ui
        .data(|d| d.get_temp::<String>(key))
        .unwrap_or_else(|| cur.to_string());
    let r = ui
        // Grid のセルは使える幅で入力欄を縮めるので、幅は大きさで決める（desired_width だけだと 40 px ほどになる）
        .add_sized(
            [width, ui.spacing().interact_size.y],
            egui::TextEdit::singleline(&mut buf),
        )
        .accessible_name(name);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, buf.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    (r.lost_focus() && buf.trim() != cur.trim()).then(|| buf.trim().to_string())
}

impl Core {
    /// 部品表のパネルの「価格・メモ」の欄（解析の結果の品ごとに、プロジェクトの `parts` の値を入れる）
    pub(super) fn bom_edit_ui(&mut self, ui: &mut Ui, id: u64) {
        let Some(v) = self
            .d
            .results
            .get(&id)
            .filter(|r| r.cmd == "bom")
            .and_then(|r| r.value.clone())
        else {
            return;
        };
        let items = BomItem::of_result(&v);
        if items.is_empty() {
            return;
        }
        let parts = self
            .d
            .doc
            .truth_ref()
            .map(|p| p.parts.clone())
            .unwrap_or_default();
        let mut new: Option<Vec<PartInfo>> = None;
        let mut bad = None;
        egui::CollapsingHeader::new(tr("Prices and notes"))
            .id_salt(("bom-edit", id))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Saved in the project's parts: by part number (every place of the part) or by place (that place only)",
                    ))
                    .small()
                    .color(theme::weak_text(ui.visuals())),
                );
                egui::Grid::new(("bom-edit-grid", id))
                    .striped(true)
                    .show(ui, |ui| {
                        for h in [
                            tr("Item"),
                            tr("For"),
                            tr("Price"),
                            tr("Currency"),
                            tr("Lead time"),
                            tr("Note"),
                        ] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for (k, it) in items.iter().enumerate() {
                            let cur = new.as_deref().unwrap_or(&parts);
                            match Self::bom_item_row(ui, (id, k), it, cur) {
                                Some(Ok(p)) => new = Some(p),
                                Some(Err(e)) => bad = Some(e),
                                None => {}
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(e) = bad {
            self.fail(e);
        }
        if let Some(p) = new {
            self.msgs.push(Msg::DocOps(parts_ops(&p)));
            self.msgs.push(Msg::Analyze(id));
        }
    }

    /// 品 1 つの欄の行。変えたら新しい parts（価格が数でなければ誤り）
    fn bom_item_row(
        ui: &mut Ui,
        key: (u64, usize),
        it: &BomItem,
        parts: &[PartInfo],
    ) -> Option<Result<Vec<PartInfo>, String>> {
        let mut out = None;
        ui.label(it.label());
        let by_place = it.by_place(parts);
        if it.catalog && it.at.is_some() {
            let mut b = by_place;
            egui::ComboBox::from_id_salt(("bom-for", key))
                .selected_text(if b {
                    tr("This place")
                } else {
                    tr("Part number")
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut b, false, tr("Part number"));
                    ui.selectable_value(&mut b, true, tr("This place"));
                })
                .response
                .accessible_name(tr("For"));
            if b != by_place {
                out = Some(Ok(it.switch(parts, b)));
            }
        } else {
            ui.label(if by_place {
                tr("This place")
            } else {
                tr("Part number")
            });
        }
        let info = it.info(parts, by_place);
        let id = |f: &str| egui::Id::unique(("bom-cell", key, f));
        let price = info.price.map(fmt_num).unwrap_or_default();
        if let Some(t) = text_cell(ui, id("price"), tr("Price"), &price, 70.0) {
            out = Some(
                crate::widgets::parse_num(&t, tr("Price"))
                    .map(|x| it.edit(parts, by_place, |p| p.price = x)),
            );
        }
        let text = |ui: &mut Ui, f: &str, name: &str, cur: &str, w: f32| {
            text_cell(ui, id(f), name, cur, w)
        };
        if let Some(t) = text(ui, "currency", tr("Currency"), &info.currency, 50.0) {
            out = Some(Ok(it.edit(parts, by_place, |p| p.currency = t)));
        }
        if let Some(t) = text(ui, "lead", tr("Lead time"), &info.lead_time, 80.0) {
            out = Some(Ok(it.edit(parts, by_place, |p| p.lead_time = t)));
        }
        if let Some(t) = text(ui, "note", tr("Note"), &info.note, 160.0) {
            out = Some(Ok(it.edit(parts, by_place, |p| p.note = t)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens(at: Option<&str>) -> BomItem {
        BomItem {
            vendor: "Thorlabs".into(),
            part: "LA1131".into(),
            title: String::new(),
            at: at.map(Into::into),
            catalog: true,
        }
    }

    #[test]
    fn edits_go_by_part_number_then_move_to_the_place() {
        let it = lens(Some("L1"));
        let p = it.edit(&[], false, |p| p.price = Some(30.0));
        assert_eq!(
            (p[0].part.as_str(), p[0].at.as_str(), p[0].price),
            ("LA1131", "", Some(30.0))
        );
        // 型番の欄は大文字小文字を問わず、メーカーを省いた欄にも当たる
        let q = lens(None).edit(
            &[PartInfo {
                part: "la1131".into(),
                note: "a".into(),
                ..Default::default()
            }],
            false,
            |p| p.currency = "JPY".into(),
        );
        assert_eq!(
            (q.len(), q[0].currency.as_str(), q[0].note.as_str()),
            (1, "JPY", "a")
        );
        // 置いた所へ移すと型番の欄は消え、置いた所の欄が書く先になる
        let s = it.switch(&p, true);
        assert_eq!(
            (s.len(), s[0].at.as_str(), s[0].price),
            (1, "L1", Some(30.0))
        );
        assert!(it.by_place(&s));
        // 値を全部消した欄は残さない
        assert!(it.edit(&s, true, |p| p.price = None).is_empty());
    }

    #[test]
    fn rows_without_a_part_number_or_a_single_place_are_left_out() {
        let v = json!({"rows": [
            {"origin": "catalog", "vendor": "Thorlabs", "part": "LA1131", "at": "L1, L2"},
            {"origin": "catalog", "vendor": "Thorlabs", "part": "LA1131", "at": "L1, L2", "state": "b"},
            {"origin": "custom", "at": "G1/#2"},
            {"origin": "custom", "at": "W1", "title": "window"},
        ]});
        let it = BomItem::of_result(&v);
        assert_eq!(it.len(), 2, "{it:?}");
        assert_eq!(
            (it[0].at.clone(), it[1].at.clone()),
            (None, Some("W1".into()))
        );
        assert!(it[1].by_place(&[]));
        // 特注の品の名前は、題があれば括弧に、無ければ置いた所だけ（空の括弧を出さない）
        assert_eq!(it[1].label(), "W1 (window)");
        let bare = BomItem {
            title: String::new(),
            ..it[1].clone()
        };
        assert_eq!(bare.label(), "W1");
    }
}
