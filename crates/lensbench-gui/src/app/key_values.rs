//! レイアウトの上に並べる見張る数: 結果の区画が見えていない間（1 区画ずつの画面・図だけの見せ方・F11）も、値を変えた
//! 結果がその場で分かるように、焦点距離・F 数と、最初のスポットのカードの視野ごとの RMS を出す。RMS には変更前との差を
//! 添える（比較の基準が「変更前」のとき。カードと同じ）。計算し直すまで古い結果のカードの RMS は、今の焦点距離と並べて読み違えるので値を出さない

use super::*;
use lensbench_core::text::fmt_sig;
use lensbench_docedit::board::Compare;
use lensbench_gui_base::i18n::n_;
use lensbench_gui_kit::widgets::fields;

/// 出す視野の数の上限（低い画面で図を狭くしない）
const MAX_FIELDS: usize = 6;

/// 古い結果の RMS の代わりに出す文
const OLD: &str = n_("out of date (F5 computes it)");

/// 1 行（名前・値・変更前との差）
type Line = (String, String, Option<(String, Color32)>);

impl Core {
    fn key_lines(&self, vis: &egui::Visuals, card: Option<(u64, bool)>) -> Vec<Line> {
        let mut out = Vec::new();
        for (k, name, dec, unit) in [
            ("effl", tr("Focal length"), 1e3, " mm"),
            ("wfno", tr("Working F/#"), 1e2, ""),
        ] {
            if let Some(x) = self.info_num(k) {
                let v = format!("{}{unit}", fmt_num((x * dec).round() / dec));
                out.push((name.to_string(), v, None));
            }
        }
        let Some((id, old)) = card else { return out };
        if old {
            out.push((tr("RMS").into(), tr(OLD).into(), None));
            return out;
        }
        let Some(r) = self.d.results.get(&id) else {
            return out;
        };
        // 誤りの間に残っているのは前の結果
        let Some(v) = r.value.as_ref().filter(|_| r.error.is_none()) else {
            return out;
        };
        let before = self.d.p.board.compare == Compare::Before;
        // 単位の違う結果（アフォーカルに切り替えたときの長さと角度）とは、差を出さない
        let prev = (r.prev.as_ref()).filter(|p| before && p["unit"] == v["unit"]);
        let (k, unit) = match v["unit"].as_str() {
            Some("mm") | None => (1e3, "µm"),
            Some(u) => (1.0, u),
        };
        let rms = |v: &Value, f: u64| {
            let of = v["spot"].as_array()?.iter().find(|s| s["field"] == f)?;
            of["rms_centroid"].as_f64().map(|x| x * k)
        };
        let fields: Vec<u64> = (v["spot"].as_array().into_iter().flatten())
            .filter_map(|s| s["field"].as_u64())
            .collect();
        for &f in fields.iter().take(MAX_FIELDS) {
            let Some(now) = rms(v, f) else { continue };
            let d = plots::delta_text(vis, now, prev.and_then(|p| rms(p, f)));
            let name = trf("RMS, field {}", &[&f]);
            out.push((name, format!("{} {unit}", fmt_sig(now, 3)), d));
        }
        if fields.len() > MAX_FIELDS {
            out.push(("…".into(), String::new(), None));
        }
        out
    }

    /// 図の上の行に並べる（図に重ねると光線・要素の名前が隠れる）。1 組の幅は値の桁に依らず、値を変えている間に
    /// 行の数が変わって図が動くことはない
    pub(super) fn key_values_ui(&self, ui: &mut Ui) {
        let Some(card) = self.key_values else { return };
        let vis = ui.visuals().clone();
        let lines = self.key_lines(&vis, card);
        if lines.is_empty() {
            return;
        }
        const GAP: f32 = 6.0;
        let small = |t: &str| RichText::new(t).small();
        let width = |t: &str| fields::text_width(ui, small(t), egui::TextStyle::Small);
        let widest = |t: &mut dyn Iterator<Item = &str>| t.map(width).fold(0.0, f32::max);
        let name_w = widest(&mut lines.iter().map(|l| l.0.as_str()));
        let value_w = widest(&mut lines.iter().map(|l| l.1.as_str()).chain(["-0000.000 mm"]));
        // 差の分は、まだ差が無くても空けておく
        let before = self.d.p.board.compare == Compare::Before;
        let room = before.then_some("-0.0000");
        let delta_w = widest(
            &mut lines
                .iter()
                .filter_map(|l| Some(l.2.as_ref()?.0.as_str()))
                .chain(room),
        );
        let cell_w = name_w + value_w + delta_w + 3.0 * GAP;
        let cols = ((ui.available_width() / cell_w) as usize).max(1);
        let h = ui.text_style_height(&egui::TextStyle::Small);
        let rows = lines.len().div_ceil(cols);
        let size = egui::vec2(ui.available_width(), rows as f32 * h);
        let (_, area) = ui.allocate_space(size);
        for (i, (name, v, d)) in lines.iter().enumerate() {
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
            put(0.0, name_w, small(name).color(theme::weak_text(&vis)));
            put(name_w + GAP, value_w, small(v));
            if let Some((t, c)) = d {
                put(name_w + value_w + 2.0 * GAP, delta_w, small(t).color(*c));
            }
        }
    }
}
