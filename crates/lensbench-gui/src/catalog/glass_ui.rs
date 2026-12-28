//! ガラスのパネル（下の表の区画）: 一覧とガラスマップ。右の設定のガラスの欄へ選んだ名前を返す。catalog.rs から分けた

use super::*;

/// パネルから GUI に頼むこと
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GlassAct {
    /// 選んだガラスを欄に入れる
    Use(String),
    /// カタログのフォルダを開く
    Folders,
    /// モデルガラスをまとめて一番近いガラスに替える窓を出す
    SwapModels,
}

impl Browser {
    /// 名前 name のガラスを選んで見せる（欄から開いたとき。無ければそのまま）
    pub(crate) fn pick_glass(&mut self, name: &str) {
        self.list.glass_want = Some(name.trim().to_string());
    }

    /// まだ見せていない頼み（[`Self::pick_glass`]）を取り出す（ガラスのパネルを描く別の窓へ送る）
    pub(crate) fn take_glass_want(&mut self) -> Option<String> {
        self.list.glass_want.take()
    }

    /// 頼まれたガラス（[`Self::pick_glass`]）を選び、一覧の行が見える所まで送る。読み込み中は待つ
    fn show_wanted(&mut self) {
        if self.glasses_pending {
            return;
        }
        if let Some(p) = self.list.show_wanted() {
            self.glass_nav.show(p);
        }
    }

    /// models はモデルガラスの面の数。target は選んだガラスの行き先の欄（ボタンの字と、欄の今のガラスのカタログを付けた名前）
    pub(crate) fn glasses_ui(
        &mut self,
        ui: &mut Ui,
        (n_dirs, models): (usize, usize),
        target: Option<(&str, &str)>,
    ) -> Option<GlassAct> {
        let mut act = None;
        self.show_wanted();
        if !self.glasses_pending && n_dirs == 0 && self.list.glasses.is_empty() {
            ui.label(tr("No glass catalog yet. Add a folder of .AGF files (LENSBENCH_GLASSCAT is also used)."));
            if ui.button(tr("Catalog folders…")).clicked() {
                act = Some(GlassAct::Folders);
            }
        }
        if let Some(e) = self
            .glasses_error
            .as_ref()
            .filter(|_| !self.glasses_pending)
        {
            super::item_ui::read_error(ui, e);
        }
        let cats = self.list.glass_cats();
        let pending = self.glasses_pending;
        let (shown, total) = (self.list.glass_idx().len(), self.list.glasses.len());
        let q = &mut self.list.glass_q;
        // 低い区画でも一覧が見えるように、探す欄と選んだガラスは 1 行ずつ
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut q.text)
                    .hint_text(tr("Glass name"))
                    .desired_width(110.0),
            );
            lensbench_gui_kit::widgets::name_field(&r, tr("Glass name"), &q.text);
            egui::ComboBox::from_id_salt("glass_cat")
                .selected_text(if q.catalog.is_empty() {
                    tr("All catalogs")
                } else {
                    &q.catalog
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut q.catalog, String::new(), tr("All catalogs"));
                    for v in cats.iter() {
                        ui.selectable_value(&mut q.catalog, v.clone(), v);
                    }
                })
                .response
                .accessible_name(tr("Glass catalog"));
            let n = [&q.nd, &q.vd]
                .iter()
                .filter(|r| r.min.is_some() || r.max.is_some())
                .count();
            let text = if n > 0 {
                trf("Filters ({})", &[&n])
            } else {
                tr("Filters").to_string()
            };
            let b = (ui.add(egui::Button::new(text).selected(n > 0))).on_hover_text("nd, νd");
            egui::Popup::from_toggle_button_response(&b)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.horizontal(|ui| range_ui(ui, "nd", &mut q.nd, (1.5, 1.8)));
                    ui.horizontal(|ui| range_ui(ui, "νd", &mut q.vd, (30.0, 60.0)));
                });
            if pending {
                ui.weak(tr("Loading…"));
            } else {
                ui.weak(format!("{shown} / {total}"))
                    .on_hover_text(tr("Glasses shown / in the catalogs"));
            }
            if models > 0 {
                let b = (ui.button(tr("Replace all model glasses…"))).on_hover_text(tr(
                    "Lists the closest catalog glass for every model glass (nd, νd) before replacing them together",
                ));
                if b.clicked() {
                    act = Some(GlassAct::SwapModels);
                }
            }
        });
        self.near_line(ui);
        super::item_ui::progress_line(ui, pending);
        let idx = self.list.glass_idx();
        let picked = self.list.glass_picked();
        ui.horizontal(|ui| {
            let Some(g) = picked else {
                let t = tr("nd and νd come from the dispersion formula at the catalog temperature. Click a row or a point on the map to select");
                ui.add(egui::Label::new(RichText::new(t).weak()).truncate());
                return;
            };
            if let Some((text, cur)) = target {
                let b = ui
                    .add_enabled(
                        !g.full().eq_ignore_ascii_case(cur),
                        egui::Button::new(text),
                    )
                    .on_hover_text(trf(
                        "Puts this glass into the glass field in the settings (now {}). Double-clicking a row does the same",
                        &[&if cur.is_empty() { "—" } else { cur }],
                    ));
                if b.clicked() {
                    act = Some(GlassAct::Use(g.full()));
                }
            }
            if ui.button(tr("Copy name")).clicked() {
                ui.ctx().copy_text(g.name.clone());
            }
            ui.label(RichText::new(g.title()).strong());
            ui.add(egui::Label::new(g.values()).truncate());
        });
        let near = self.list.near.as_ref();
        if near.map(Near::nums) != self.glass_near && !idx.is_empty() {
            self.glass_near = near.map(Near::nums);
            let pts = idx.iter().map(|&i| &self.list.glasses[i]);
            let pts = pts.map(|g| (g.vd, g.nd)).chain(near.and_then(Near::at));
            self.glass_view = match near {
                Some(_) => MapView::around(pts),
                None => MapView::FULL,
            };
        }
        let mut twice = None;
        // 目盛りも入らない低さでは表だけにする
        if ui.available_height() < 80.0 {
            twice = self.glass_table(ui, &idx);
        } else {
            // 左に表、右にガラスマップ（狭ければ下に）
            let w = ui.available_width();
            let wide = w >= 640.0 || w >= 1.5 * ui.available_height();
            // 一覧の最低の高さは、低い区画ではパネルの高さの 6 割まで（下の硝材マップがパネルの外へ押し出されない）
            let low = (0.6 * ui.available_height()).max(0.0);
            let builder = StripBuilder::new(ui).size(Size::remainder().at_least(160f32.min(low)));
            let builder = if wide {
                builder.size(Size::exact((w * 0.35).clamp(150.0, 420.0)))
            } else {
                builder.size(Size::relative(0.45))
            };
            let mut cells = |mut strip: egui_extras::Strip| {
                strip.cell(|ui| twice = self.glass_table(ui, &idx));
                strip.cell(|ui| {
                    if let Some(i) = glass_map(
                        ui,
                        &mut self.glass_view,
                        &self.list.glasses,
                        &idx,
                        self.list.glass_sel,
                        self.list.near.as_ref(),
                    ) {
                        self.list.glass_sel = Some(i);
                    }
                });
            };
            if wide {
                builder.horizontal(&mut cells);
            } else {
                builder.vertical(cells);
            }
        }
        if let Some(g) = twice
            .filter(|_| target.is_some())
            .and_then(|i| self.list.glasses.get(i))
        {
            act = Some(GlassAct::Use(g.full()));
        }
        act
    }

    /// 近い順の候補のときの行: 的・評価関数の今の値・注意と、いつもの一覧に戻すボタン
    fn near_line(&mut self, ui: &mut Ui) {
        let Some(n) = &self.list.near else { return };
        let mut off = false;
        ui.horizontal(|ui| {
            ui.strong(n.title());
            off = (ui.small_button("×"))
                .on_hover_text(tr("Show all the glasses"))
                .accessible_name(tr("Show all the glasses"))
                .clicked();
            let t = n.state();
            ui.add(egui::Label::new(RichText::new(&t).weak()).truncate())
                .on_hover_text(t);
        });
        if off {
            self.list.near = None;
        }
    }
}

/// ガラスマップ（横 νd（右ほど小さい）、縦 nd）。クリックした点に一番近いガラスを返す。
/// ホイールで拡大・縮小、ドラッグで移動、ダブルクリック・Home で全体表示
fn glass_map(
    ui: &mut Ui,
    view: &mut MapView,
    rows: &[GlassRow],
    idx: &[usize],
    sel: Option<usize>,
    near_to: Option<&Near>,
) -> Option<usize> {
    let size = egui::vec2(
        ui.available_width(),
        (0.8 * ui.available_width()).min(ui.available_height()),
    );
    let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
    lensbench_gui_kit::widgets::name_figure(&resp, || trf("Glass map ({} glasses)", &[&idx.len()]));
    let rect = lensbench_draw::glass_map::plot_rect(de::rect2(resp.rect));
    // 操作（描く前に範囲を決める）。操作はほかの図と同じ（widgets::pan_zoom）。左ドラッグでも移動する
    map_view::navigate(view, ui, &resp, de::rect(rect));
    let vis = ui.visuals();
    painter.rect_filled(resp.rect, 2.0, vis.extreme_bg_color);
    let style = lensbench_draw::glass_map::Style {
        axis: de::rgba(vis.weak_text_color()),
        dot: de::rgba(vis.selection.bg_fill),
        highlight: colors::highlight(vis.dark_mode),
    };
    de::paint2(
        &painter,
        view.axes(rect, style.axis, tr("Double-click for full view")),
    );
    let pts = || idx.iter().map(|&i| (rows[i].vd, rows[i].nd));
    let sel = sel.and_then(|i| rows.get(i)).map(|g| (g.vd, g.nd));
    // 点は軸の内側だけに描く
    de::paint2(
        &painter.with_clip_rect(de::rect(rect.expand(3.0))),
        view.points(rect, pts(), sel, style),
    );
    if let Some(at) = near_to.and_then(Near::at) {
        let clip = painter.with_clip_rect(de::rect(rect));
        de::paint2(&clip, view.target(rect, at, style));
    }
    lensbench_gui_kit::widgets::paint_zoom_tools(ui, &resp);
    let near = |p: egui::Pos2| view.near(rect, pts(), de::v(p)).map(|k| idx[k]);
    if let Some(p) = lensbench_gui_kit::image_util::pointed(&resp) {
        if !resp.dragged() {
            if let Some(i) = near(p) {
                let g = &rows[i];
                resp.clone().on_hover_text(format!(
                    "{}\nnd {:.5}, νd {:.2}",
                    g.title(),
                    g.nd,
                    g.vd
                ));
            }
        }
    }
    if resp.clicked() {
        return resp.interact_pointer_pos().and_then(near);
    }
    None
}
