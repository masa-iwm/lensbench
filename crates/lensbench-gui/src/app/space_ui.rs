//! 作業の場（[`Space`]）の画面: 左端の縦の列（押すと場を替える。Ctrl+1〜6）と、組むのほかの場で左の区画に出す一覧。
//! 一覧の項目はメニューと同じ行（[`lensbench_gui_model::menu::space_rows`]）から作る。場ごとのカードは [`Core::set_space`]

use super::*;
use lensbench_gui_base::frame::Tier;
use lensbench_gui_model::menu::{space_tip, Row};

/// 縦の列の幅
pub(super) const RAIL: f32 = 60.0;

/// 縦の列のボタンの高さ
const TAB: f32 = 44.0;

/// 左端の縦の列
pub(super) fn rail(ui: &mut Ui, now: Space) -> Option<Msg> {
    let mut to = None;
    let fill = egui_dock::Style::from_egui(ui.style()).tab_bar.bg_fill;
    let frame = egui::Frame::NONE.fill(fill);
    egui::Panel::left("spaces")
        .resizable(false)
        .exact_size(RAIL)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, s) in Space::ALL.into_iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(RAIL, TAB), egui::Sense::click());
                let name = tr(s.name());
                let on = s == now;
                let v = ui.visuals();
                let weak = theme::weak_text(v);
                let (text, accent) = (v.strong_text_color(), v.selection.stroke.color);
                if on {
                    ui.painter().rect_filled(r, 0.0, v.panel_fill);
                    let bar = egui::Rect::from_min_size(r.min, egui::vec2(3.0, TAB));
                    ui.painter().rect_filled(bar, 0.0, accent);
                } else if resp.hovered() || resp.has_focus() {
                    ui.painter()
                        .rect_filled(r, 0.0, v.widgets.hovered.weak_bg_fill);
                }
                let at = |dy: f32| r.center() + egui::vec2(1.0, dy);
                let font = egui::FontId::proportional;
                let center = egui::Align2::CENTER_CENTER;
                let color = if on { text } else { v.text_color() };
                let p = ui.painter();
                p.text(at(-7.0), center, name, font(12.0), color);
                p.text(at(10.0), center, format!("Ctrl+{}", k + 1), font(9.0), weak);
                let label = trf("Workspace: {}", &[&name]);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &label)
                });
                if resp.on_hover_text(space_tip(s)).clicked() {
                    to = Some(Msg::Space(s));
                }
            }
        });
    to
}

impl App {
    /// 次（前）の開いている区画へキーのフォーカスを移す（中の欄へは Tab で）
    /// 1 区画ずつの段では、次の区画に替える
    pub(super) fn next_area(&mut self, back: bool) {
        let one = self.areas_ui.tier == Tier::One;
        let open: Vec<_> = {
            let frame = &self.c.s.frame;
            let placed = self.areas_ui.placed.as_ref().filter(|_| !one);
            (layout::Area::ALL.into_iter())
                .filter(|&a| match placed {
                    Some(p) => p.in_main(a),
                    None => (one || !frame.is_folded(a)) && !frame.is_away(a),
                })
                .collect()
        };
        let n = open.len();
        let at = |a| open.iter().position(|&x| Some(x) == a);
        let from = self.areas_ui.keyed.or(self.areas_ui.last.filter(|_| one));
        let next = match at(from) {
            _ if n == 0 => return,
            Some(k) if back => (k + n - 1) % n,
            Some(k) => (k + 1) % n,
            None => 0,
        };
        self.areas_ui.last = Some(open[next]);
        if one {
            self.fold_area(open[next], false);
        }
        self.areas_ui.keyed = Some(open[next]);
        self.areas_ui.key_to = true;
    }
}

/// 左の区画の一覧と、実行のある場なら履歴
pub(super) fn list_ui(ui: &mut Ui, rows: &[Row], c: &mut Core) {
    ui.painter().rect_filled(
        ui.available_rect_before_wrap(),
        0.0,
        ui.visuals().panel_fill,
    );
    egui::Frame::NONE
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("space", c.s.space))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    rows_ui(ui, rows, c);
                    let s = c.s.space;
                    if lensbench_gui_model::menu::run_kinds().any(|k| Space::of_run(k) == s) {
                        ui.separator();
                        c.runs_list(ui, |k| Space::of_run(k) == s);
                    }
                });
        });
}

fn rows_ui(ui: &mut Ui, rows: &[Row], c: &mut Core) {
    for r in rows {
        match r {
            Row::Sep => drop(ui.separator()),
            Row::Head(t) => {
                ui.add_space(4.0);
                ui.label(RichText::new(*t).small().weak());
            }
            Row::Sub(name, rows) => {
                egui::CollapsingHeader::new(name.as_str())
                    .default_open(true)
                    .show(ui, |ui| rows_ui(ui, rows, c));
            }
            Row::Item(e) => {
                let on = e.mark.state() == Some(true);
                let b = egui::Button::selectable(on, e.label.as_str())
                    .truncate()
                    .min_size(egui::vec2(ui.available_width(), 0.0));
                let mut b = ui.add_enabled(e.on, b);
                if !e.tip.is_empty() {
                    b = b.on_hover_text(e.tip.as_str());
                }
                if b.clicked() {
                    let m = c.menu_msg(e.cmd.clone());
                    c.msgs.push(m);
                }
            }
            Row::Own(_) => {}
        }
    }
}

/// 左の区画の見出し: 組むの場のほかは場の名前
pub(super) fn head_name(a: layout::Area, s: Space) -> &'static str {
    match (a, s) {
        (_, Space::Build) => tr(a.name()),
        (layout::Area::Structure, s) => tr(s.name()),
        _ => tr(a.name()),
    }
}
