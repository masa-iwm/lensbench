//! 解析の結果の注意の見せ方: カードには題の行の印「⚠ 件数」だけを出し（図の高さを取らない）、印に乗ると初めの注意、
//! 押すと全文を出す。同じ注意は注意の一覧（[`super::notices_ui`]）にも、カードを指す行で並ぶ

use super::*;
use crate::run_data::RunResult;
use lensbench_core::i18n::tr as tr_core;
use lensbench_gui_model::notices::{off_cards, result_notes};

/// 全文の欄の幅
const WIDTH: f32 = 420.0;

impl Core {
    /// 解析のカード id の題の行の印。図で見せているなら、比べる相手との違いの注意も数える
    pub(super) fn card_notes(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) -> bool {
        let Some(v) = self.shown_result(id, &cfg.cmd) else {
            return false;
        };
        let head = crate::figure_view::head(ui.ctx(), id, &cfg.cmd);
        let over = head.as_ref().filter(|_| cfg.view == View::Figure);
        let over = over.map_or(&[][..], |h| &h.notes);
        let doc = off_cards(&self.d.sys.notices.list);
        let notes = result_notes(v, &doc);
        let afocal = self.offers_afocal(cfg, &notes);
        notes_mark(ui, &notes, over, afocal) && self.take_afocal(cfg)
    }

    /// カード id が見せている、解析 cmd の結果（計算できなかったカードは誤りだけなので None）
    fn shown_result(&self, id: u64, cmd: &str) -> Option<&Value> {
        let r = self.d.results.get(&id)?;
        (r.cmd == cmd && r.error.is_none())
            .then_some(r.value.as_ref())
            .flatten()
    }

    /// パネル id の図に付く注意の全文（今の言語。図の画像と印刷に書く）
    pub(super) fn figure_notes(&self, ctx: &egui::Context, id: u64) -> Vec<String> {
        let (v, over) = if let Some(r) = self.d.results.get(&id) {
            let head = crate::figure_view::head(ctx, id, &r.cmd);
            let over = head.map(|h| h.notes.clone());
            (r.value.as_ref(), over.unwrap_or_default())
        } else {
            let run = self.fig_runs.get(&id).and_then(|no| self.d.p.runs.get(*no));
            let v = match run.and_then(|r| r.result.result.as_ref()) {
                Some(RunResult::Analysis(v)) => Some(&**v),
                _ => None,
            };
            (v, Vec::new())
        };
        let own = v.map_or_else(Vec::new, |v| result_notes(v, &[]));
        own.into_iter().map(tr_core).chain(over).collect()
    }

    /// 今の場のカードの注意（番号・解析・注意の文。番号の順）
    pub(super) fn all_card_notes(&self) -> Vec<(u64, &str, Vec<&str>)> {
        let mut v: Vec<_> = (self.d.results.iter())
            .filter(|(_, r)| !r.parked && r.error.is_none())
            .filter_map(|(id, r)| {
                let n = result_notes(r.value.as_ref()?, &self.d.sys.notices.list);
                Some((*id, r.cmd.as_str(), n))
            })
            .collect();
        v.sort_unstable_by_key(|c| c.0);
        v
    }

    /// 今の場のカードの図に付く注意（比べる相手との違いなど。題の行の印にも数えるもの）
    pub(super) fn all_figure_notes(&self, ctx: &egui::Context) -> Vec<(u64, &str, Vec<String>)> {
        let mut v: Vec<_> = (self.d.results.iter())
            .filter(|(_, r)| !r.parked && r.error.is_none())
            .filter_map(|(id, r)| {
                let h = crate::figure_view::head(ctx, *id, &r.cmd)?;
                (!h.notes.is_empty()).then(|| (*id, r.cmd.as_str(), h.notes.clone()))
            })
            .collect();
        v.sort_unstable_by_key(|c| c.0);
        v
    }
}

/// 題の行の印。notes は結果の注意（英語の文）、more は訳した文。無ければ出さない。
/// afocal なら「アフォーカルで評価」のボタンも出し、押したら true
pub(super) fn notes_mark(ui: &mut Ui, notes: &[&str], more: &[String], afocal: bool) -> bool {
    let n = notes.len() + more.len();
    if n == 0 {
        return false;
    }
    // 訳すのは見せるときだけ
    let all = || -> Vec<String> {
        let own = notes.iter().map(|t| tr_core(t));
        own.chain(more.iter().cloned()).collect()
    };
    let t = RichText::new(format!("⚠ {n}")).color(theme::warn(ui.visuals()));
    let b = ui
        .button(t)
        .accessible_name(trf("Notices of the result ({})", &[&n]));
    let mut take = false;
    egui::Popup::menu(&b)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(WIDTH.min(ui.ctx().content_rect().width() - 32.0));
            let all = all();
            lensbench_gui_kit::widgets::menu::dropdown(ui, |ui| {
                for (k, t) in all.iter().enumerate() {
                    if k > 0 {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(t).wrap().selectable(true));
                }
                ui.add_space(4.0);
                if afocal && ui.small_button(tr("Evaluate as afocal")).clicked() {
                    take = true;
                    ui.close();
                }
                let copy = ui
                    .small_button(tr("Copy"))
                    .accessible_name(tr("Copy the notices"));
                if copy.clicked() {
                    ui.ctx().copy_text(all.join("\n"));
                }
            });
        });
    if !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&b)) {
        b.on_hover_ui(|ui| {
            ui.set_max_width(WIDTH);
            // 短い手がかりなので、初めの 1 件を 2 行まで
            if let Some(t) = all().first() {
                let mut job = egui::text::LayoutJob::simple(
                    t.clone(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    ui.visuals().text_color(),
                    WIDTH,
                );
                job.wrap.max_rows = 2;
                ui.label(job);
            }
            ui.weak(tr("Click to read all of it"));
        });
    }
    take
}
