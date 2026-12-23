//! 小さい画面: 1 区画ずつの段（[`Tier::One`]）の下のタブと、中くらいの幅（[`Tier::Mid`]）で中央に図と結果のどちらを
//! 出すかの切り替え。段の境と並べ方は [`lensbench_gui_base::frame`]

use super::frame_ui::{AreasUi, TO_WINDOW};
use super::*;
use crate::layout::Area;
use lensbench_gui_base::frame::{Frame, Tier, View};

/// これより狭い（論理ピクセル）タッチの画面では、上の帯を横に送る 1 列にし、ワークスペースの列を出さない
const PHONE_W: f32 = 720.0;

/// 携帯の幅か。Web 版だけ（デスクトップの窓は 640 までで、題の帯の役も持つ上の帯が入る）。試験はネイティブで回すので
/// 試験でも見る
pub(super) fn phone(ctx: &egui::Context) -> bool {
    #[cfg(test)]
    if ctx.data(|d| d.get_temp(desktop_id())).unwrap_or(false) {
        return false;
    }
    cfg!(any(target_arch = "wasm32", test)) && ctx.content_rect().width() < PHONE_W
}

/// 試験で、携帯の幅でもデスクトップの窓として描く印（true を置く）
#[cfg(test)]
pub(super) fn desktop_id() -> egui::Id {
    egui::Id::unique("desktop-narrow")
}

/// 今の窓の段
pub(super) fn tier(ctx: &egui::Context) -> Tier {
    Tier::of(ctx.content_rect().width())
}

/// 1 区画ずつの段の下のタブ（区画の名前）。押した区画を返す
pub(super) fn area_tabs(
    ui: &mut Ui,
    frame: &Frame,
    st: &mut AreasUi,
    space: Space,
) -> Option<Area> {
    let mut to = None;
    st.tabs.clear();
    let style = ui.ctx().global_style();
    let r = egui::Panel::bottom("area-tabs")
        .frame(
            egui::Frame::side_top_panel(&style).inner_margin(egui::Margin {
                left: 4,
                right: 4,
                top: 3,
                bottom: 3,
            }),
        )
        .show(ui, |ui| {
            // 携帯の幅でも区画の名前が切れないように、間と余白を詰める
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.x = 2.0;
            ui.columns(Area::ALL.len(), |cols| {
                for (ui, a) in cols.iter_mut().zip(Area::ALL) {
                    let name = lensbench_gui_model::menu::area_title(a, space);
                    let on = match st.drawer {
                        Some(d) => d == a,
                        None => st.placed.as_ref().is_some_and(|p| p.center == Some(a)),
                    };
                    let mut text = name.to_string();
                    if st.marks.contains(&a) {
                        text = format!("● {text}");
                    }
                    if frame.is_away(a) {
                        text = format!("{text} {TO_WINDOW}");
                    }
                    let size = egui::vec2(ui.available_width(), 40.0);
                    let b = egui::Button::selectable(on, text).truncate().min_size(size);
                    let mid = egui::Layout::top_down_justified(egui::Align::Center);
                    let r = ui.with_layout(mid, |ui| ui.add(b)).inner;
                    let r = r
                        .accessible_name(trf("Show {}", &[&name]))
                        .on_hover_text(trf("Show {}", &[&name]));
                    st.tabs.push((a, r.rect));
                    if r.clicked() {
                        to = Some(a);
                    }
                }
            });
        });
    st.bar = Some(r.response.rect);
    to
}

/// 中くらいの幅の見出しに出す、図・半分ずつ・結果の切り替え（字のフォントに依らないよう、形を線で描く）。右から並べる
pub(super) fn view_switch(ui: &mut Ui, frame: &mut Frame) {
    let now = frame.mid_view();
    for v in View::ALL.into_iter().rev() {
        let on = v == now;
        let name = lensbench_gui_model::menu::view_name(v);
        let b = ui
            .add(
                egui::Button::selectable(on, "")
                    .min_size(egui::vec2(22.0, 16.0))
                    .corner_radius(2.0),
            )
            .accessible_name(name)
            .on_hover_text(format!("{name} (F8)"));
        let color = ui.style().interact_selectable(&b, on).text_color();
        let r = egui::Rect::from_center_size(b.rect.center(), egui::vec2(12.0, 9.0));
        let (left, right) = r.split_left_right_at_fraction(0.5);
        let line = egui::Stroke::new(1.0_f32, color);
        let p = ui.painter();
        // 図だけは枠、半分ずつは右半分、結果だけは全部を塗る
        match v {
            View::Figure => {}
            View::Both => {
                p.rect_filled(right, 0.0, color);
                p.vline(left.right(), r.y_range(), line);
            }
            View::Results => {
                p.rect_filled(r, 1.0, color);
            }
        }
        p.rect_stroke(r, 1.0, line, egui::StrokeKind::Inside);
        if b.clicked() {
            frame.set_view(v);
        }
    }
}
