//! 表のエリアのタブ「注意」: 開いている文書の誤りと注意を 1 つの一覧に並べる。行を押すと、その行が指す物（要素・検出器・
//! 光源・光束・機構部品・カード）を選ぶ。
//!
//! 文書から分かる注意は serve の `notices`（[`lensbench_project::notices`]）が集める。ここでは、画面の側だけが
//! 知っているもの（最後の操作の誤り・計算できなかったカード・カードの結果の注意・同梱のカタログのガラス・計算した
//! ケラレ）を同じ形で足す。
//! `notices` は系が変わるたびに 1 回、ほかの計算が済んでから頼む

use super::*;
use lensbench_docedit::selection::Pick;
use lensbench_gui_model::notices::{
    clipping, copy_text, counts_text, head_text, new_macro_errors, At, Clip, Found, Row, NO_ITEM,
};
use lensbench_gui_model::status::tells;
use lensbench_project::notices::{Notice, NoticesView, Target};

/// `notices` の写し
#[derive(Default)]
pub(super) struct Notices {
    /// 頼んだときの文書の版と系の世代
    asked: Option<(u64, u64)>,
    /// 返事を待っている
    waiting: bool,
    pub(super) list: Vec<Notice>,
}

impl Notices {
    /// 系が変わって捨てた: 次の画面で頼み直す
    pub(super) fn skipped(&mut self) {
        self.asked = None;
        self.waiting = false;
    }

    /// 返事（誤りなら None。前の系の注意を残さない）。下の行にも出す新しい誤りを返す（[`new_macro_errors`]）
    pub(super) fn took(&mut self, v: Option<&Value>) -> Option<String> {
        self.waiting = false;
        let now = v
            .and_then(|v| NoticesView::deserialize(v).ok())
            .map(|v| v.notices)
            .unwrap_or_default();
        let before = std::mem::replace(&mut self.list, now);
        new_macro_errors(&before, &self.list)
    }
}

impl Core {
    /// 注意の集め直しのほかに待っている物の数（結果が出そろったか・下の行の「計算中」。集め直しは結果に関わらない）
    pub(super) fn pending_results(&self) -> usize {
        let own = usize::from(self.d.sys.notices.waiting);
        self.pending().saturating_sub(own)
    }

    /// 系が変わっていれば、注意を集め直すように頼む。ほかの計算を待たせないよう、手が空いてから
    pub(super) fn notices_tick(&mut self) {
        if self.d.sys.summary.is_none() {
            return;
        }
        let key = (self.d.doc.rev, self.d.sys_gen);
        // 場の系がまだ今の文書でない（組み直しを待つ・読み込み中）
        let behind = self.d.load_stale || !self.d.loc.built_combo.same(&self.d.doc);
        if self.d.sys.notices.asked == Some(key)
            || behind
            || self.d.rerun.is_some()
            || self.busy_short()
        {
            return;
        }
        self.d.sys.notices.asked = Some(key);
        self.d.sys.notices.waiting = true;
        self.calc(Tag::Notices, json!({}));
    }

    /// 今の文書の今の場の、計算できなかったカード（番号・解析・誤り。番号の順）。区画を描いている間はカードの並びが
    /// 文書に無いので、結果の側から
    fn failed_cards(&self) -> Vec<(u64, &str, &str)> {
        let mut v: Vec<_> = (self.d.results.iter())
            .filter(|(_, r)| !r.parked)
            .filter_map(|(id, r)| Some((*id, r.asked.as_str(), r.error.as_deref()?)))
            .collect();
        v.sort_unstable_by_key(|c| c.0);
        v
    }

    /// 最後の操作の誤り（カードの誤りと同じものは、しまったカードの分も除く）
    pub(super) fn last_error(&self) -> Option<&str> {
        let s = &self.d.status;
        let work = super::doc_loc::work_dir();
        let card = |e: &str| tells(&s.text, e, Some(&work));
        (s.error
            && !self
                .d
                .results
                .values()
                .filter_map(|r| r.error.as_deref())
                .any(card))
        .then_some(s.text.as_str())
    }

    /// 今の系で計算してあるケラレ（部品を選んだときの確かめか、機構のケラレのカード）
    fn known_clipping(&self) -> Option<Vec<Clip<'_>>> {
        let gen = self.d.sys_gen;
        let own = (self.d.sys.mech_check.as_ref())
            .filter(|c| c.0 == gen)
            .and_then(|c| c.1.as_deref());
        let card = || {
            let mut r = self.d.results.values();
            r.find(|r| r.cmd == "mech-check" && r.sys_gen == gen && r.error.is_none())
                .and_then(|r| r.value.as_ref())
        };
        own.or_else(card).map(clipping)
    }

    /// 一覧に並べる物（カードの結果の注意は一覧を描くときだけ足す。下の行の印は毎フレーム数えるだけ）
    fn found(&self) -> Found<'_> {
        Found {
            last_error: self.last_error(),
            cards: self.failed_cards(),
            card_notes: Vec::new(),
            figure_notes: Vec::new(),
            doc: &self.d.sys.notices.list,
            clipping: self.known_clipping().unwrap_or_default(),
            unread: &self.d.p.unread_texts,
            builtin: &self.d.sys.builtin_glass,
        }
    }

    /// 下の行の印: 誤りと注意の数。無ければ出さない。押すと一覧を出す
    pub(super) fn notices_mark(&mut self, ui: &mut Ui) {
        let (errors, notes) = self.found().counts();
        if errors + notes == 0 {
            return;
        }
        let vis = ui.visuals();
        let col = if errors > 0 {
            theme::error(vis)
        } else {
            theme::warn(vis)
        };
        let b = ui
            .button(RichText::new(format!("⚠ {}", errors + notes)).color(col))
            .on_hover_text(trf(
                "{} (click for the list)",
                &[&counts_text(errors, notes)],
            ))
            .accessible_name(tr("Show the notices"));
        if b.clicked() {
            self.msgs.push(Msg::FocusKind(Kind::Notices));
        }
    }

    /// タブの中身
    pub(super) fn notices_ui(&mut self, ui: &mut Ui) {
        // 別の窓だけの画面（Web 版）でも集める
        self.notices_tick();
        if self.opening_ui(ui) {
            return;
        }
        let found = Found {
            card_notes: self.all_card_notes(),
            figure_notes: self.all_figure_notes(ui.ctx()),
            ..self.found()
        };
        let rows = found.rows(&layout::analysis_label);
        let weak = theme::weak_text(ui.visuals());
        if rows.is_empty() {
            ui.label(RichText::new(tr("No errors or notices")).color(weak));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(head_text(&rows)).color(weak));
            let copy = ui
                .small_button(tr("Copy"))
                .on_hover_text(tr("Copy the list as a table (tab-separated)"))
                .accessible_name(tr("Copy the notices"));
            if copy.clicked() {
                ui.ctx().copy_text(copy_text(&rows));
            }
        });
        let mut go = None;
        egui::ScrollArea::vertical()
            .id_salt("notices")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (k, r) in rows.iter().enumerate() {
                    let on = r.at.as_ref().is_some_and(|a| self.notice_picked(a));
                    if ui.push_id(k, |ui| row_ui(ui, r, on)).inner {
                        go = r.at.clone();
                    }
                }
            });
        if let Some(at) = go {
            self.go_to_notice(at);
        }
    }

    /// 行の指す物を今選んでいるか
    fn notice_picked(&self, at: &At) -> bool {
        let s = &self.d.p.sel;
        match at {
            At::Card(id) => s.card() == Some(*id),
            At::Doc(Target::Block(id)) => s.elem() == Some(id),
            At::Doc(Target::Mech(n)) => s.shown_mech() == Some(n),
            At::Doc(Target::Source(n)) => *s.pick() == Pick::Source(n.clone()),
            At::Doc(Target::Beam(n)) => *s.pick() == Pick::Beam(n.clone()),
        }
    }

    /// 行の指す物を選んで、右の設定に出す
    fn go_to_notice(&mut self, at: At) {
        match at {
            At::Card(id) => self.msgs.push(Msg::Pick(Pick::Card(id))),
            At::Doc(Target::Source(n)) => self.msgs.push(Msg::Pick(Pick::Source(n))),
            At::Doc(Target::Beam(n)) => self.msgs.push(Msg::Pick(Pick::Beam(n))),
            At::Doc(Target::Mech(n)) => {
                self.choose_mech(&n);
                self.msgs.push(Msg::FocusKind(Kind::Settings));
            }
            At::Doc(Target::Block(id)) => self.show_block(&id),
        }
    }
}

/// 1 行（印・種類・文。長い文は折り返す）。押したら true
fn row_ui(ui: &mut Ui, r: &Row, on: bool) -> bool {
    let vis = ui.visuals();
    let (mark, weak) = (
        if r.error {
            theme::error(vis)
        } else {
            theme::warn(vis)
        },
        theme::weak_text(vis),
    );
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut t = egui::text::LayoutJob::default();
    let fmt = |c| egui::TextFormat::simple(font.clone(), c);
    t.append("●", 0.0, fmt(mark));
    t.append(tr(r.kind), 6.0, fmt(weak));
    t.append(&r.text, 8.0, fmt(egui::Color32::PLACEHOLDER));
    let name = format!("{}: {}: {}", r.level(), tr(r.kind), r.text);
    let w = ui.available_width();
    if r.at.is_none() {
        // 指す物の無い行は押せない（文字は選んで写せる）
        ui.add_sized(
            [w, 0.0],
            egui::Label::new(t).wrap().halign(egui::Align::Min),
        )
        .on_hover_text(tr(NO_ITEM));
        return false;
    }
    let left = egui::Layout::top_down_justified(egui::Align::Min);
    ui.with_layout(left, |ui| {
        ui.add(egui::Button::selectable(on, t).wrap())
            .on_hover_text(tr("Click to select it"))
            .accessible_name(name)
            .clicked()
    })
    .inner
}
