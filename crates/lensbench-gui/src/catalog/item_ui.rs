//! 部品のパネル: 探す（検索・種類の札・絞り込み）、一覧、選んだ品の 3 段。catalog.rs から分けた

use super::filter::{filter_popup, fits_chip, kind_chips, kind_menu};
use super::*;
use lensbench_gui_base::parts::{self, Split, SplitSizes};
use lensbench_gui_kit::widgets::menu;

/// 高さの決まり: 一覧に見出しと 3 行、選んだ品の欄は名前・ボタン・断面が見える分
const SIZES: SplitSizes = SplitSizes {
    gap: crate::split::GAP,
    list: super::tables::table_height(3),
    item: 150.0,
    line: 28.0,
};

/// 選んだ品の欄の様子
#[derive(Clone, Copy, PartialEq)]
enum Fold {
    /// 1 行（押すと開く）
    Line,
    /// 開いている（押すとたたむ）
    Open,
    /// 一覧の横にあり、たたまない
    Never,
}

/// 種類の札を並べる幅。これより狭ければ 1 つのボタンにする
const KINDS_WIDTH: f32 = 200.0;
/// 断面の高さ
const FIGURE_H: f32 = 120.0;

/// 一覧が読めなかった理由（最初の行だけ。全部は状態の行と注意に出る）
pub(super) fn read_error(ui: &mut Ui, e: &str) {
    let color = lensbench_gui_kit::theme::error(ui.visuals());
    let e = e.lines().next().unwrap_or_default();
    ui.colored_label(color, trf("Cannot read the catalog: {}", &[&e]));
}

impl Browser {
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        doc: &ComboDoc,
        n_glass_dirs: usize,
        n_lens_dirs: usize,
    ) -> Option<Action> {
        let mut act = self.find_ui(ui, doc, (n_glass_dirs, n_lens_dirs));
        if !self.lenses_pending && n_lens_dirs == 0 && self.lenses.is_empty() {
            ui.label(tr("No lens catalog yet. Add a folder of .zmx files (the folder name is the vendor, the file name the part number) or of lensbench catalogs."));
            if ui.button(tr("Catalog folders…")).clicked() {
                act = Some(Action::Settings);
            }
        }
        if let Some(e) = self.lenses_error.as_ref().filter(|_| !self.lenses_pending) {
            read_error(ui, e);
            if ui.button(tr("Read again")).clicked() {
                act = Some(Action::Refresh);
            }
        }
        let idx = self.lens_idx();
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let (list, item, fold) = if parts::beside(rect.width()) {
            let (l, r) = self.side_boundary(ui, rect);
            (l, r, Fold::Never)
        } else {
            let s = self.boundary(ui, rect);
            let at = |y0: f32, h: f32| {
                egui::Rect::from_min_size(egui::pos2(rect.left(), y0), egui::vec2(rect.width(), h))
            };
            let below = rect.top() + s.list + SIZES.gap;
            (
                at(rect.top(), s.list),
                at(below, s.item),
                if s.line { Fold::Line } else { Fold::Open },
            )
        };
        let part = |ui: &mut Ui, r: egui::Rect, salt: &str| {
            let mut c = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(salt)
                    .max_rect(r)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            c.set_clip_rect(r.intersect(ui.clip_rect()));
            c
        };
        let mut list = part(ui, list, "parts_list");
        // 表の文字を選べないようにする（行のクリック・ダブルクリックを文字が奪わない）
        list.style_mut().interaction.selectable_labels = false;
        self.lens_table(&mut list, doc, &idx);
        let mut item = part(ui, item, "parts_item");
        if self.item_ui(&mut item, doc, fold) {
            self.parts.toggle_item(&SIZES, rect.height());
        }
        act.or(self.pending.take())
    }

    /// 幅があるときの一覧（左）と選んだ品（右）の場所。境はドラッグで動かし、ダブルクリックで既定に戻す
    fn side_boundary(&mut self, ui: &Ui, rect: egui::Rect) -> (egui::Rect, egui::Rect) {
        let (w, gap) = (rect.width(), SIZES.gap);
        let share = &mut self.parts.prefs.side;
        let split = |share: Option<f32>| {
            let x = rect.right() - parts::side_item(w, gap, share);
            (
                rect.with_max_x(x - gap),
                rect.with_min_x(x - gap).with_max_x(x),
                rect.with_min_x(x),
            )
        };
        let id = ui.scope_id().with("parts_side");
        let r = crate::split::handle(ui, id, split(*share).1, true);
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let x = rect.right() - p.x - 0.5 * gap;
            *share = Some(parts::side_item(w, gap, Some(x / w)) / w);
        }
        if r.double_clicked() {
            *share = None;
        }
        let (l, _, r) = split(*share);
        (l, r)
    }

    /// 一覧と選んだ品の境。ドラッグで動かし、ダブルクリックで既定に戻す（低くて開けないときは線だけ）
    fn boundary(&mut self, ui: &Ui, rect: egui::Rect) -> Split {
        let h = rect.height();
        let s = self.parts.split(&SIZES, h);
        let bar = |s: Split| {
            egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.top() + s.list),
                egui::vec2(rect.width(), SIZES.gap),
            )
        };
        if !SIZES.roomy(h) {
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            ui.painter().hline(rect.x_range(), bar(s).center().y, line);
            return s;
        }
        let share = &mut self.parts.prefs.split;
        let r = crate::split::handle(ui, ui.scope_id().with("parts_split"), bar(s), false);
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            *share = Some(SIZES.dragged(h, rect.bottom() - p.y - 0.5 * SIZES.gap));
        }
        if r.double_clicked() {
            *share = None;
        }
        SIZES.split(h, *share)
    }

    /// 探す: 検索の 1 行、種類の札の 1 行（件数と「…」つき）、効いている条件の札
    fn find_ui(&mut self, ui: &mut Ui, doc: &ComboDoc, dirs: (usize, usize)) -> Option<Action> {
        let mut act = None;
        let picked = self.picked_element(doc);
        let (vendors, kinds) = self.lens_meta();
        let total = self.lenses.len();
        let n = (!self.lenses_pending).then(|| self.lens_idx().len());
        let q = &mut self.parts.filter;
        let mut filters_open = false;
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let active = q.active().len();
            let text = if active == 0 {
                tr("Filters").to_owned()
            } else {
                trf("Filters ({})", &[&active])
            };
            // 欄の幅は、右の「絞り込み」を除いた残り
            let font = egui::TextStyle::Button.resolve(ui.style());
            let b = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font, egui::Color32::WHITE));
            let pad = 2.0 * ui.spacing().button_padding.x;
            let w = ui.available_width() - b.size().x - pad - gap - pad;
            let r = ui.add(
                egui::TextEdit::singleline(&mut q.text)
                    .hint_text(tr("Part, vendor, glass"))
                    .desired_width(w.max(60.0)),
            );
            lensbench_gui_kit::widgets::name_field(&r, tr("Part, vendor, glass"), &q.text);
            let b = ui
                .add(egui::Button::new(text).selected(active > 0))
                .on_hover_text(tr(
                    "Kind, vendor, sign, lens count, focal length, diameter, specs",
                ));
            filters_open = filter_popup(&b, q, &vendors, &kinds);
        });
        progress_line(ui, self.lenses_pending);
        ui.horizontal(|ui| {
            match n {
                None => ui.weak(tr("Loading…")).on_hover_text(tr(
                    "Loading catalog lenses (tens of thousands of lenses take tens of seconds)",
                )),
                Some(n) => ui
                    .weak(format!("{n} / {total}"))
                    .on_hover_text(tr("Parts shown / in the catalogs")),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                act = self.more_menu(ui, dirs);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    let q = &mut self.parts.filter;
                    // 札が 1 つ 2 つしか見えない幅では、選べると分からない。名前のボタンから選ぶ
                    let narrow = ui.available_width() < KINDS_WIDTH;
                    line_scroll(ui, "parts_kinds", |ui| {
                        if narrow {
                            kind_menu(ui, q, &kinds);
                        }
                        if let Some((id, d)) = picked.as_ref().filter(|_| kinds.has_mech) {
                            fits_chip(ui, q, id, *d);
                        }
                        if !narrow {
                            kind_chips(ui, q, &kinds)
                        }
                    });
                });
            });
        });
        let q = &mut self.parts.filter;
        let active = q.active();
        if !active.is_empty() {
            line_scroll(ui, "parts_conds", |ui| {
                for (c, t) in active {
                    if ui
                        .small_button(format!("{t}  ✖"))
                        .on_hover_text(tr("Remove this filter"))
                        .clicked()
                    {
                        q.clear(c);
                    }
                }
            });
        }
        // 欄を開いている間は、欄の中に出る
        let bad = parse_spec_filters(&q.spec).err().filter(|_| !filters_open);
        if let Some(e) = bad {
            ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(&e));
        }
        act
    }

    /// 選んだ品: 名前と「足す」は送らずに見え、断面・仕様・合う部品はその下を縦に送る。名前を押すと開く・たたむ（true）
    fn item_ui(&mut self, ui: &mut Ui, doc: &ComboDoc, fold: Fold) -> bool {
        let Some(r) = self.lens_picked() else {
            ui.weak(tr(
                "Click a row to select it, double-click to add it to the system",
            ));
            // 選んだ品が一覧から無くなっても、開いたままで一覧を隠さない
            self.parts.full = false;
            return false;
        };
        let name = format!("{} {}", r.vendor, r.part);
        let title = |ui: &mut Ui| {
            if fold == Fold::Never {
                ui.add(egui::Label::new(RichText::new(&name).strong()).truncate());
                return false;
            }
            let (mark, does) = if fold == Fold::Line {
                ("⏵", trf("Show the details of {}", &[&name]))
            } else {
                ("⏷", trf("Hide the details of {}", &[&name]))
            };
            let t = RichText::new(format!("{mark} {name}")).strong();
            ui.add(egui::Button::new(t).frame(false).truncate())
                .on_hover_text(&does)
                .accessible_name(&does)
                .clicked()
        };
        if fold == Fold::Line {
            return ui
                .horizontal(|ui| {
                    self.add_button(ui, doc, &r);
                    title(ui)
                })
                .inner;
        }
        let fold = title(ui);
        ui.horizontal_wrapped(|ui| {
            self.add_button(ui, doc, &r);
            if let Some(a) = replace::replace_ui(ui, doc, &r, &self.lenses, &mut self.edits) {
                self.pending = Some(a);
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("parts_item_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.preview_ui(ui, FIGURE_H);
                if let Some(e) = &r.error {
                    ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e));
                } else if r.is_incomplete() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        trf(
                            "Incomplete part: cannot be placed without {}",
                            &[&r.missing_text()],
                        ),
                    );
                }
                ui.label(row_detail(&r));
                ui.horizontal_wrapped(|ui| {
                    self.fit_ui(ui, doc, &r);
                    link_button(ui, r.url());
                });
                self.cad.ui(ui, &r);
                spec_table(ui, &r, f32::INFINITY);
            });
        fold
    }

    /// 選んだ品を足すボタン（未完の品は補う、カメラ・光源は検出器・光源に使う）
    fn add_button(&mut self, ui: &mut Ui, doc: &ComboDoc, r: &LensRow) {
        let hit = if r.is_incomplete() {
            ui.button(tr("🌐 Complete from product page…"))
                .on_hover_text(tr("Opens the product page and fills the missing values from the spec table or STEP (also by double-click)"))
                .clicked()
        } else if r.is_device() {
            devices::use_button(ui, r)
        } else {
            ui.button(tr("➕ Add"))
                .on_hover_text(place_hint(doc, r))
                .clicked()
        };
        if hit {
            self.add_pick(doc, r);
        }
    }

    /// 選んだ品の断面（平行光が集まる様子）
    fn preview_ui(&self, ui: &mut Ui, h: f32) {
        match &self.preview {
            // 機構部品だけの断面は玉が無い（solids が空）ので、部品の壁があれば描く
            Some((j, d)) if Some(*j) == self.parts.sel => {
                if !d.solids.is_empty() || !d.mechs.is_empty() {
                    let accent = ui.visuals().selection.stroke.color;
                    crate::combo::view_only(ui, d, h, accent);
                }
            }
            _ => {
                ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                    ui.centered_and_justified(|ui| ui.weak(tr("Building the cross-section…")));
                });
            }
        }
    }

    /// 玉と機構部品の対応: 素子の行は「入る機構部品」、機構部品の行は「入る素子」
    fn fit_ui(&mut self, ui: &mut Ui, doc: &ComboDoc, r: &LensRow) {
        if r.kind == RowKind::Mech {
            let Some(h) = hold_diameter(r) else { return };
            let n = self.lens_fit(self.parts.sel.unwrap_or(usize::MAX), r).len();
            if ui
                .add_enabled(n > 0, egui::Button::new(trf("Filter fitting optics ({})", &[&n])))
                .on_hover_text(if hold_max(r) > 0.0 {
                    trf(
                        "Show only lenses, mirrors etc. whose diameter is {}–{} mm (the range this holder clamps)",
                        &[&fmt_num(h), &fmt_num(hold_max(r))],
                    )
                } else {
                    trf(
                        "Show only lenses, mirrors etc. whose diameter fits the holding diameter {} mm (down to {} mm smaller)",
                        &[
                            &fmt_num(h),
                            &fmt_num(lensbench_catalog::spec::FIT_TOL),
                        ],
                    )
                })
                .clicked()
            {
                self.parts.filter.fit = Some(FitFilter {
                    mode: FitMode::OpticsFor,
                    d: h,
                    max: hold_max(r),
                    label: r.part.clone(),
                });
                self.parts.filter.category = None;
                self.parts.filter.kind_group = None;
            }
            return;
        }
        if r.is_incomplete() || r.diameter.is_nan() || r.diameter <= 0.0 {
            return;
        }
        let fit: Vec<&LensRow> = self
            .lens_fit(self.parts.sel.unwrap_or(usize::MAX), r)
            .iter()
            .filter_map(|&i| self.lenses.get(i))
            .collect();
        if fit.is_empty() {
            ui.weak(tr("No fitting mechanics")).on_hover_text(tr(
                "No catalog mechanics has a holding diameter this item fits",
            ));
            return;
        }
        let mut add = None;
        let mut filter = false;
        lensbench_gui_kit::widgets::menu::menu_button(ui, trf("Fitting mechanical parts ({})…", &[&fit.len()]), |ui| {
            if ui
                .button(tr("🔍 Show only these in the list"))
                .on_hover_text(tr("Show only the mechanics this item fits (remove the filter with its ✖ above the list)"))
                .clicked()
            {
                filter = true;
                ui.close();
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for m in &fit {
                    if ui
                        .button(format!("{} {}", m.vendor, m.part))
                        .on_hover_text(format!("{}\n{}", row_detail(m), m.description))
                        .clicked()
                    {
                        add = Some((*m).clone());
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text(tr("Tubes, mounts and cage plates that this item's diameter fits. Picking one adds it to the system's mechanical parts (if this item is in the system, it holds it and seats it)"));
        if filter {
            self.parts.filter.fit = Some(FitFilter {
                mode: FitMode::MechFor,
                d: r.diameter,
                max: 0.0,
                label: r.part.clone(),
            });
            self.parts.filter.category = None;
            self.parts.filter.kind_group = None;
        }
        if let Some(m) = add {
            self.add_mech_for(doc, &m, r);
        }
    }
}

/// 1 行で横に送る欄（狭い区画で行を増やさない。バーは出さず、端で切れた札で続きが分かる）
fn line_scroll(ui: &mut Ui, salt: &str, add: impl FnOnce(&mut Ui)) {
    // ふつうのホイールでも横に送る
    let style = ui.style_mut();
    let was = std::mem::replace(&mut style.always_scroll_the_only_direction, true);
    egui::ScrollArea::horizontal()
        .id_salt(salt)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true])
        .show(ui, |ui| ui.horizontal(add));
    ui.style_mut().always_scroll_the_only_direction = was;
}

/// 読み込み中の細い線（読み終わっても高さは変えない）
pub(super) fn progress_line(ui: &mut Ui, on: bool) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 2.0), Sense::hover());
    if !on {
        return;
    }
    let t = ui.input(|i| i.time * 0.6).fract() as f32;
    let x0 = r.left() + (1.3 * t - 0.3) * r.width();
    let bar = egui::Rect::from_x_y_ranges(x0..=x0 + 0.3 * r.width(), r.y_range());
    let c = ui.visuals().selection.bg_fill;
    ui.painter().rect_filled(bar.intersect(r), 1.0, c);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(50));
}

/// 一覧の列の選び（見出しの右クリックと「…」）
pub(super) fn columns_menu(ui: &mut Ui, hide: &mut Vec<String>) {
    for c in LensCol::ALL {
        let mut on = !hide.iter().any(|h| h == c.key());
        let r = ui.add_enabled(c != LensCol::Part, egui::Checkbox::new(&mut on, c.label()));
        if r.changed() {
            hide.retain(|h| h != c.key());
            if !on {
                hide.push(c.key().to_string());
            }
        }
    }
}

impl Browser {
    /// 「…」: たまに使う操作
    pub(super) fn more_menu(&mut self, ui: &mut Ui, dirs: (usize, usize)) -> Option<Action> {
        let mut act = None;
        let r = menu::menu_button(ui, "…", |ui| {
            if ui.button(tr("⟳ Reload")).clicked() {
                act = Some(Action::Refresh);
                ui.close();
            }
            let t = trf("Catalog folders… (glass {}, lens {})", &[&dirs.0, &dirs.1]);
            if ui.button(t).clicked() {
                act = Some(Action::Settings);
                ui.close();
            }
            if let Some(r) = self.lens_picked().filter(|r| r.is_incomplete()) {
                if ui.button(tr("🌐 Complete from product page…")).clicked() {
                    self.fill_req = Some((*r).clone());
                    ui.close();
                }
            }
            ui.separator();
            ui.weak(tr("Columns"));
            columns_menu(ui, &mut self.parts.prefs.hide);
        });
        (r.response.on_hover_text(tr("More catalog actions")))
            .accessible_name(tr("More catalog actions"));
        act
    }
}

/// 製品ページを開くボタン（既定のブラウザ。右クリックでリンクを写す）
fn link_button(ui: &mut Ui, url: &str) {
    if url.is_empty() {
        return;
    }
    let b = ui.button(tr("🔗 Product page")).on_hover_text(url);
    if b.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    lensbench_gui_kit::widgets::menu::context_menu(&b, |ui| {
        if ui.button(tr("Copy link")).clicked() {
            ui.ctx().copy_text(url.to_string());
            ui.close();
        }
    });
}

/// 一覧の行 resp のツールチップ: 見えていない列も含めた品の中身（出すときに作る）。ほかの行を隠さないよう、一覧の見えている
/// 所 list の横に出す
pub(super) fn row_tip(resp: &egui::Response, list: egui::Rect, r: &LensRow) {
    let mut tip = egui::Tooltip::for_enabled(resp);
    tip.popup = (tip.popup)
        .anchor(resp.rect.intersect(list))
        .align(egui::RectAlign::RIGHT_START);
    tip.width(360.0).show(|ui| {
        ui.strong(format!("{} {}", r.vendor, r.part));
        if let Some((_, n)) = CATEGORIES.iter().find(|(c, _)| *c == r.category) {
            ui.weak(tr(n));
        }
        let warn = ui.visuals().warn_fg_color;
        if let Some(e) = &r.error {
            ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e));
        } else if r.is_incomplete() {
            ui.colored_label(warn, trf("⚠ Incomplete ({})", &[&r.missing_text()]));
            ui.label(tr("Double-click to complete it from the product page"));
        } else if !r.is_device() {
            // カメラ・光源の寸法の行は仕様の写しなので、下の表だけ
            ui.label(row_detail(r));
        }
        if r.assumed(&["diameter", "clear_aperture", "thickness"]) {
            let t = tr("Estimate, not a vendor value (analyses show a warning)");
            ui.colored_label(warn, format!("≈ {t}"));
        }
        spec_table(ui, r, 230.0);
    });
}

/// 品の説明・仕様・出典の表（名前は呼ぶ側が出す）。仕様の値は幅 wrap で折り返す
pub(super) fn spec_table(ui: &mut Ui, r: &LensRow, wrap: f32) {
    if !r.description.is_empty() {
        ui.label(&r.description);
    }
    egui::Grid::new(("specs", &r.vendor, &r.part))
        .striped(true)
        .max_col_width(wrap)
        .show(ui, |ui| {
            for (k, v) in r.specs() {
                ui.label(k);
                ui.label(spec_text(k, v));
                ui.end_row();
            }
        });
    if let Some(t) = r.raw["tags"].as_array().filter(|a| !a.is_empty()) {
        let t: Vec<&str> = t.iter().filter_map(Value::as_str).collect();
        ui.label(trf("Tags {}", &[&t.join(", ")]));
    }
    // 枠付きの品: 置くと枠が機構部品として付く
    if let Some(f) = Some(&r.rest["frame"]).filter(|f| f.is_object()) {
        let num = |v: &Value| v.as_f64().map_or("—".to_string(), fmt_num);
        let clear = f["bores"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| b["diameter"].as_f64())
                    .fold(f64::INFINITY, f64::min)
            })
            .filter(|x| x.is_finite());
        ui.label(trf(
            "Mounted: mount length {} mm, outer diameter {} mm, smallest bore {} mm (added as a mechanical part when placed)",
            &[
                &num(&f["length"]),
                &num(&f["outer_diameter"]),
                &clear.map_or("—".to_string(), fmt_num),
            ],
        ));
    }
    let (src, checked) = (s(&r.rest["spec_source"]), s(&r.rest["checked"]));
    if !src.is_empty() || !checked.is_empty() {
        ui.weak(trf("Source {} ({})", &[&src, &checked]));
    }
}

/// 品 r を足すとどこに入るか（「足す」のホバー）
fn place_hint(doc: &ComboDoc, r: &LensRow) -> String {
    use lensbench_docedit::selection::Place;
    let v = doc.view();
    match doc.place {
        Place::After(k) if r.kind == RowKind::Mech => trf("Places it at {}", &[&v.label(k)]),
        Place::After(k) => trf("Adds it after {}", &[&v.label(k)]),
        Place::Front if r.kind != RowKind::Mech => tr("Adds it before the first element").into(),
        _ if r.kind == RowKind::Mech => tr("Places it at the first element").into(),
        _ => tr("Adds it at the end").into(),
    }
}
