//! レイアウトの上に並べる見張る数: 結果の区画が見えていない間（1 区画ずつの画面・図だけの見せ方・F11）も、値を変えた
//! 結果がその場で分かるように、焦点距離・F 数と、最初のスポットのカードの視野ごとの RMS を出す。RMS には変更前との差を
//! 添える（比較の基準が「変更前」のとき。カードと同じ）。計算し直すまで古い結果のカードの RMS は、今の焦点距離と並べて読み違えるので値を出さない

use super::*;
use lensbench_docedit::board::Compare;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::key_numbers::{field_rms, watch, SpotNow, Watched};

impl Core {
    fn key_lines(&self, card: Option<(u64, bool)>) -> Vec<Watched> {
        let fields = card.filter(|c| !c.1).and_then(|(id, _)| {
            let r = self.d.results.get(&id)?;
            // 誤りの間に残っているのは前の結果
            let v = r.value.as_ref().filter(|_| r.error.is_none())?;
            let before = self.d.p.board.compare == Compare::Before;
            Some(field_rms(v, r.prev.as_ref().filter(|_| before)))
        });
        let spot = match (card, &fields) {
            (Some((_, true)), _) => SpotNow::Old,
            (_, Some(l)) => SpotNow::Fields(l),
            _ => SpotNow::None,
        };
        watch(self.d.sys.info.as_ref(), spot)
    }

    /// 図の上の行に並べる（図に重ねると光線・要素の名前が隠れる）。1 組の幅は値の桁に依らず、値を変えている間に
    /// 行の数が変わって図が動くことはない
    pub(super) fn key_values_ui(&self, ui: &mut Ui) {
        let Some(card) = self.key_values else { return };
        let vis = ui.visuals().clone();
        let lines = self.key_lines(card);
        if lines.is_empty() {
            return;
        }
        const GAP: f32 = 6.0;
        let small = |t: &str| RichText::new(t).small();
        let width = |t: &str| fields::text_width(ui, small(t), egui::TextStyle::Small);
        let widest = |t: &mut dyn Iterator<Item = &str>| t.map(width).fold(0.0, f32::max);
        let name_w = widest(&mut lines.iter().map(|l| l.name.as_str()));
        let value_w = widest(
            &mut lines
                .iter()
                .map(|l| l.value.as_str())
                .chain(["-0000.000 mm"]),
        );
        // 差の分は、まだ差が無くても空けておく
        let before = self.d.p.board.compare == Compare::Before;
        let room = before.then_some("-0.0000");
        let delta_w = widest(
            &mut lines
                .iter()
                .filter_map(|l| Some(l.change.as_ref()?.text.as_str()))
                .chain(room),
        );
        let cell_w = name_w + value_w + delta_w + 3.0 * GAP;
        let cols = ((ui.available_width() / cell_w) as usize).max(1);
        let h = ui.text_style_height(&egui::TextStyle::Small);
        let rows = lines.len().div_ceil(cols);
        let size = egui::vec2(ui.available_width(), rows as f32 * h);
        let (_, area) = ui.allocate_space(size);
        for (i, l) in lines.iter().enumerate() {
            let at = egui::vec2((i % cols) as f32 * cell_w, (i / cols) as f32 * h);
            let mut put = |x: f32, w: f32, t: RichText| {
                let r =
                    egui::Rect::from_min_size(area.min + at + egui::vec2(x, 0.0), egui::vec2(w, h));
                let label = egui::Label::new(t).selectable(false).extend();
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(left), |ui| {
                    ui.add(label)
                });
            };
            put(0.0, name_w, small(&l.name).color(theme::weak_text(&vis)));
            put(name_w + GAP, value_w, small(&l.value));
            if let Some(c) = &l.change {
                put(
                    name_w + value_w + 2.0 * GAP,
                    delta_w,
                    small(&c.text).color(plots::change_color(&vis, c)),
                );
            }
        }
    }
}
