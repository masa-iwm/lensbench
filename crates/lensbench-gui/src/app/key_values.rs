//! レイアウトの隅に重ねる見張る数: 結果の区画が見えていない間（1 区画ずつの画面・図だけの見せ方・F11）も、値を変えた
//! 結果がその場で分かるように、焦点距離・F 数と、最初のスポットのカードの視野ごとの RMS を出す。RMS には変更前との差を
//! 添える（比較の基準が「変更前」のとき。カードと同じ）

use super::*;
use lensbench_core::text::fmt_sig;
use lensbench_docedit::board::Compare;

/// 出す視野の数の上限（低い画面で図を隠さない）
const MAX_FIELDS: usize = 6;

/// 1 行（名前・値・変更前との差）
type Line = (String, String, Option<(String, Color32)>);

impl Core {
    fn key_lines(&self, vis: &egui::Visuals, card: Option<u64>) -> Vec<Line> {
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
        let Some(r) = card.and_then(|id| self.d.results.get(&id)) else {
            return out;
        };
        // 誤りの間に残っているのは前の結果
        let Some(v) = r.value.as_ref().filter(|_| r.error.is_none()) else {
            return out;
        };
        let before = self.d.p.board.compare == Compare::Before;
        let prev = r.prev.as_ref().filter(|_| before);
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

    /// 図の矩形 fig の左上に重ねる。押す・つまむのは下の図（字はポインタを受けない）
    pub(super) fn key_values_ui(&self, ui: &mut Ui, fig: egui::Rect) {
        let Some(card) = self.key_values else { return };
        let vis = ui.visuals().clone();
        let lines = self.key_lines(&vis, card);
        if lines.is_empty() {
            return;
        }
        let at = egui::UiBuilder::new()
            .id_salt("key-values")
            .max_rect(fig.shrink(6.0))
            .layout(egui::Layout::top_down(egui::Align::Min));
        let mut ui = ui.new_child(at);
        ui.shrink_clip_rect(fig);
        ui.spacing_mut().interact_size.y = 0.0;
        egui::Frame::new()
            .fill(vis.window_fill().gamma_multiply(0.8))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(&mut ui, |ui| {
                egui::Grid::new("key-values")
                    .spacing([8.0, 1.0])
                    .min_col_width(0.0)
                    .show(ui, |ui| {
                        let small = |t: RichText| egui::Label::new(t.small()).selectable(false);
                        for (name, v, d) in &lines {
                            ui.add(small(RichText::new(name).color(theme::weak_text(&vis))));
                            ui.add(small(RichText::new(v)));
                            if let Some((t, c)) = d {
                                ui.add(small(RichText::new(t).color(*c)));
                            }
                            ui.end_row();
                        }
                    });
            });
    }
}
