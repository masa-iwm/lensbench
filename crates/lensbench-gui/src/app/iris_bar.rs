//! 絞りのスライダー（条件の帯の「絞り」で、帯の下に出す）。目盛りは [`lensbench_gui_model::iris`]、当てるのは [`super::pos_bar`]。
//! しまうと開放に戻す

use super::slide::{row, slide};
use super::*;
use lensbench_gui_kit::widgets::{plain_number, Num};
use lensbench_gui_model::iris::{self, Scale};

impl App {
    /// 絞りのスライダーの行
    pub(super) fn iris_bar(&mut self, ui: &mut Ui) {
        let mut add = false;
        let pos = &mut self.c.d.pos;
        let b = &mut pos.at;
        row(ui, |ui| {
            ui.weak(tr("Iris"));
            let Some(i) = &b.now else {
                ui.weak(tr("This system has no F-number (afocal)"));
                return;
            };
            let scale = Scale::new(i.open);
            let f = b.iris.unwrap_or(i.open).max(i.open);
            let mut x = f;
            let mut used = false;
            if ui
                .add_enabled(b.iris.is_some(), egui::Button::new(tr("Fully open")))
                .on_hover_text(iris::label(i.open))
                .clicked()
            {
                x = i.open;
                used = true;
            }
            let (moved, held) = slider(ui, &scale, &mut x);
            used |= moved;
            pos.held |= held;
            ui.add(
                Num::new(&mut x)
                    .range(i.open..=f64::MAX)
                    .custom_parser(|t| Some(iris::typed(i.open, plain_number(t)?)))
                    .prefix("F/")
                    .max_decimals(4),
            )
            .accessible_name(tr("F-number"));
            // 開放で止まっているときは、動かしても値は開放のまま（頼んだ値だけを外す）
            if used || x != f {
                b.iris = (x > i.open).then_some(x);
            }
            if let Some(t) = i.own_unit() {
                ui.weak(t);
            }
            add = ui
                .add_enabled(b.iris.is_some(), egui::Button::new(tr("Add as a state")))
                .on_hover_text(tr(
                    "Add a state with this aperture (and the vignetting factors and Gaussian apodization that go with it). Automatic clear semi-diameters and solves that depend on the aperture follow the stopped-down rays there",
                ))
                .clicked();
            let warn = ui.visuals().warn_fg_color;
            if let Some(t) = b.iris.and_then(|f| iris::clamped_note(i, f)) {
                ui.colored_label(warn, t);
            } else if !b.notes.is_empty() && !b.moving() {
                // 動きの位置を選んでいる間は、動きの行が出す
                ui.colored_label(warn, "⚠")
                    .on_hover_text(b.notes.join("\n"));
            }
        });
        if add {
            if let Err(e) = self.c.pos_to_state() {
                self.c.fail(e);
            }
        }
    }
}

/// F 値のつまみ。目盛りは対数で、1/3 段に吸い付く。1 段ごとに印と値を書く。← → で 1/3 段、PageUp・PageDown で 1 段。
/// 操作したかと、押しているかを返す
fn slider(ui: &mut Ui, scale: &Scale, f: &mut f64) -> (bool, bool) {
    let w = (ui.available_width() * 0.5).clamp(160.0, 520.0);
    let marks: Vec<(f64, String)> = std::iter::once(scale.open)
        .chain(scale.marks())
        .map(|m| (scale.t(m), lensbench_core::text::fmt_sig(m, 3)))
        .collect();
    let (s, _) = slide(
        ui,
        w,
        Some(scale.t(*f)),
        &marks,
        (tr("Iris slider"), *f),
        true,
    );
    if let Some(t) = s.to {
        *f = scale.at(t);
    }
    let n = s.arrows + 3 * s.pages;
    if n != 0 {
        *f = scale.step(*f, n);
    }
    (s.to.is_some() || n != 0, s.held)
}
