//! 解析の題の行の道具（ボードのカードと、1 枚で出す解析で同じ）: 図の見方・注意の印・留めた視野と波長の札・図と表の切り替え・コピー。
//! ほかの操作は「…」（[`super::ana_menu`]）、図の見せ方の欄は設定（[`Core::figure_fields`]）に

use super::*;

/// 図の見方の選びの幅の上限
const VIEW_WIDTH: f32 = 110.0;
/// 留めた札があっても題に残す幅
const TITLE_MIN: f32 = 80.0;

impl Core {
    /// 題の行の右の道具（右から左へ並べる）: 「…」・コピー・図と表の切り替え・図の見方・注意の印・留めた札。設定を替えて計算し直すなら true
    pub(super) fn card_tools(
        &mut self,
        ui: &mut Ui,
        id: u64,
        cfg: &mut AnaCfg,
        card: Option<&mut board_ui::CardMenu>,
    ) -> bool {
        let rerun = self.ana_menu(ui, id, cfg, card);
        let ready =
            (self.d.results.get(&id)).is_some_and(|r| r.cmd == cfg.cmd && r.value.is_some());
        let fig = figures::has_figure(&cfg.cmd);
        let on = cfg.view == View::Figure && fig;
        // 粗い格子の下書きの間は写さない（止まると本来の結果になる）
        let coarse = self.coarse_shown(id);
        let off = if coarse {
            tr("Coarse grid while editing: copy, save and print wait for the full result")
        } else {
            tr("No result yet")
        };
        if copy_button(ui, (ready && !coarse).then_some(()).ok_or(off), |ui| {
            export_menu::copy_items(ui, &cfg.cmd, || Box::new(self.export_value(id, cfg)), on)
        }) {
            self.ask_card_shot(ui.ctx(), id, true, &cfg.cmd);
        }
        if fig {
            view_toggle(ui, &mut cfg.view);
        }
        if on {
            view_choice(ui, id, &cfg.cmd, &mut cfg.fig.view);
        }
        let rerun = self.card_notes(ui, id, cfg) || rerun;
        self.image_unused_mark(ui, cfg);
        let mut unpinned = false;
        if let Some(c) = cfg.pin.as_ref().map(|_| self.ana_conds(cfg)) {
            let c = lensbench_gui_model::ext::cond_text(&c, layout::takes(&cfg.cmd));
            let t = RichText::new(format!("📌 {c}")).small();
            // 題を押す・引く所が残るように、札を先に縮める
            let room = egui::vec2(
                (ui.available_width() - TITLE_MIN).max(24.0),
                ui.spacing().interact_size.y,
            );
            let right = egui::Layout::right_to_left(egui::Align::Center);
            let b = (ui.allocate_ui_with_layout(room, right, |ui| {
                ui.add(egui::Button::new(t).truncate().small())
            }))
            .inner
            .on_hover_text(tr(
                "This analysis keeps its own conditions. Click to follow the conditions bar again",
            ))
            .accessible_name(tr("Follow the conditions bar"));
            if b.clicked() {
                cfg.pin = None;
                unpinned = true;
            }
        }
        if let Some((f, tip)) = self.d.pos.at.iris_mark() {
            if ui.available_width() > TITLE_MIN {
                ui.label(RichText::new(f).small()).on_hover_text(tip);
            }
        }
        rerun || unpinned
    }

    /// パネル id が粗い格子の下書きを見せているか
    pub(super) fn coarse_shown(&self, id: u64) -> bool {
        (self.d.results.get(&id)).is_some_and(|r| r.coarse.shown.is_some())
    }

    /// 設定の中の、図の見せ方の欄（対数・干渉縞・スポット図の枠の幅）。図で見せていて欄があるときだけ
    pub(super) fn figure_fields(&self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        if cfg.view != View::Figure {
            return;
        }
        let Some(h) = crate::figure_view::head(ui.ctx(), id, &cfg.cmd) else {
            return;
        };
        if ui
            .push_id("figure-fields", |ui| {
                crate::figure_view::fields(ui, &h, &mut cfg.fig)
            })
            .inner
        {
            ui.separator();
        }
    }

    /// 「…」の「保存」: 保存先を選んで書く（図の画像は [`super::card_shot`] が描き直す）
    pub(super) fn save_result(&mut self, ctx: &egui::Context, id: u64, cmd: &str, out: ResOut) {
        match out {
            ResOut::Shot(copy) => {
                self.ask_card_shot(ctx, id, copy, cmd);
            }
            ResOut::Save(d, text) => self.save_as(d, move |c, p| c.write_reported(&p, text)),
        }
    }
}

/// 題の行の「コピー」の印（中の一覧は items）。押せないときは Err に理由。items が図の画像を頼んだら true
pub(super) fn copy_button(
    ui: &mut Ui,
    on: Result<(), &str>,
    items: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let glyph = lensbench_gui_kit::fonts::glyph_or(ui, "🗐", tr("Copy"));
    let copy = ui.add_enabled_ui(on.is_ok(), |ui| {
        lensbench_gui_kit::widgets::menu::menu_button(ui, glyph, items)
    });
    copy.inner
        .response
        .on_hover_text(tr("Copy the result"))
        .on_disabled_hover_text(on.err().unwrap_or_default())
        .accessible_name(tr("Copy the result"));
    copy.inner.inner.unwrap_or(false)
}

/// 題の行の、図と表の切り替え
pub(super) fn view_toggle(ui: &mut Ui, view: &mut View) {
    let (sym, name, to) = if *view == View::Figure {
        ("⊞", tr("Show as a table"), View::Table)
    } else {
        ("📈", tr("Show as a figure"), View::Figure)
    };
    let sym = lensbench_gui_kit::fonts::glyph_or(ui, sym, name);
    let b = ui.button(sym).on_hover_text(name).accessible_name(name);
    if b.clicked() {
        *view = to;
    }
}

/// 図の見方（視野・量など）が 2 つ以上なら、その選び
pub(super) fn view_choice(ui: &mut Ui, id: u64, cmd: &str, view: &mut usize) {
    let Some(h) = crate::figure_view::head(ui.ctx(), id, cmd) else {
        return;
    };
    let Some(now) = h.views.get(*view) else {
        return;
    };
    // 字の長い見方でも、題を押す・引く所を残す
    let w = VIEW_WIDTH.min((ui.available_width() - TITLE_MIN).max(80.0) * 0.6);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(w, ui.spacing().interact_size.y), layout, |ui| {
        egui::ComboBox::from_id_salt(("figure-view", id))
            .width(w)
            .truncate()
            .selected_text(now)
            .show_ui(ui, |ui| {
                for (i, v) in h.views.iter().enumerate() {
                    ui.selectable_value(view, i, v);
                }
            })
            .response
            .accessible_name(tr("Figure view"));
    });
}
