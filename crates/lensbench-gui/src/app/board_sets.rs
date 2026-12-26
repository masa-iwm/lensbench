//! 結果のボードのカードの組（名前を付けて保存・呼び出し）、文書の控えを残す・消す操作、レポートの並びとの行き来。
//! 組と控えの形は egui に依らない [`lensbench_docedit::board`]

use super::*;
use lensbench_docedit::board::{
    builtin_names, builtin_sets, fitting_set, Board, BoardSet, Card, Compare,
};

/// ボードの組・控え・レポートの操作（区画を描いた後に当てる。描く間はカードの並びが取り出されている）
#[derive(Debug, Clone)]
pub(super) enum BoardCmd {
    /// 組のカードに置き換える（add なら今のカードの後ろに足す）
    Apply {
        set: BoardSet,
        add: bool,
    },
    /// 今のカードを組にする名前を聞く
    AskSet,
    /// 今の文書を控えに残す名前を聞く
    AskKeep,
    /// 今の文書をこの名前の控えに残し、比べる相手にする
    Keep(String),
    DropKeep(String),
    /// 今の文書を、この名前の控えのシステムに戻す
    RestoreKeep(String),
    /// レポートの並びの解析を、今のカードにする
    ToReport,
    /// カードを、レポートの並びの解析にする
    FromReport,
}

/// 名前を付けて残す物
enum What {
    /// カードの組（好みに残し、どの文書でも使う）
    Set(Vec<Card>),
    /// 今の文書の控え
    Keep,
}

/// 名前を聞く窓
pub(super) struct NameDlg {
    what: What,
    /// 聞いた文書（別の文書に替えたら閉じる）
    doc: u64,
    name: String,
}

/// 好みの組を読む（この版で読めない組だけを落とし、ほかの好みは残す）
pub(super) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<BoardSet>, D::Error> {
    let v = Vec::<Value>::deserialize(d)?;
    Ok(v.iter()
        .filter_map(|x| BoardSet::from_value(x).ok())
        .collect())
}

/// カードの解析の名前を並べた字
fn card_names(cards: &[Card]) -> String {
    let names: Vec<String> = cards
        .iter()
        .map(|c| layout::analysis_label(&c.analysis.name))
        .collect();
    names.join(" · ")
}

impl App {
    pub(super) fn board_cmd(&mut self, b: BoardCmd) {
        match b {
            BoardCmd::Apply { set, add } => self.c.apply_set(&set, add),
            BoardCmd::AskSet => {
                let (b, errs) = self.c.board_now();
                for e in errs {
                    self.c.fail(e);
                }
                self.c.ask_set_name(b.cards);
            }
            BoardCmd::AskKeep => {
                // 残っている控えと重ならない最初の番号（消した後に、Enter で別の控えを上書きしない）
                let keeps = &self.c.d.p.board.keeps;
                let name = (1..)
                    .map(|n| trf("Kept {}", &[&n]))
                    .find(|n| keeps.iter().all(|k| k.name != *n));
                self.c.ask_name(What::Keep, name.unwrap_or_default());
            }
            BoardCmd::Keep(name) => {
                let project = self.c.d.doc.project_file();
                if let Err(e) = self.c.d.p.board.keep(&name, project) {
                    return self.c.fail(e);
                }
                self.c.drop_kept(self.c.d.id);
                self.c.d.p.keeps_unsaved = true;
                self.set_compare(Compare::Keep(name));
            }
            BoardCmd::DropKeep(name) => {
                if self.c.d.p.board.compare == Compare::Keep(name.clone()) {
                    self.set_compare(Compare::Before);
                }
                self.c.d.p.board.drop_keep(&name);
                self.c.d.p.keeps_unsaved = true;
            }
            BoardCmd::RestoreKeep(name) => {
                if let Err(e) = self.c.restore_keep(&name) {
                    self.c.fail(e);
                }
            }
            BoardCmd::ToReport => self.c.cards_to_report(),
            BoardCmd::FromReport => self.c.report_to_cards(),
        }
    }
}

impl Core {
    fn ask_name(&mut self, what: What, name: String) {
        self.name_dlg = Some(NameDlg {
            what,
            doc: self.d.id,
            name,
        });
    }

    /// カード cards を組にする名前を聞く
    pub(super) fn ask_set_name(&mut self, cards: Vec<Card>) {
        self.ask_name(What::Set(cards), String::new());
    }

    /// 組・控えの名前を聞く窓（すべてのパネルを描いた後に出す）
    pub(super) fn name_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.name_dlg.take().filter(|d| d.doc == self.d.id) else {
            return;
        };
        let (title, label) = match &dlg.what {
            What::Set(_) => (
                tr("Save as a card set"),
                tr("Name (a set of the same name is overwritten)"),
            ),
            What::Keep => (
                tr("Keep the current system"),
                tr("Name (a kept system of the same name is overwritten)"),
            ),
        };
        let mut open = true;
        let mut ok = false;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                if let What::Set(cards) = &dlg.what {
                    ui.weak(card_names(cards));
                }
                let lbl = ui.label(label);
                let r = ui
                    .add(egui::TextEdit::singleline(&mut dlg.name).desired_width(240.0))
                    .labelled_by(lbl.id)
                    .accessible_name(tr("Name to save"));
                r.request_focus();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let named = !dlg.name.trim().is_empty();
                ok = (ui
                    .add_enabled(named, egui::Button::new(tr("Save")))
                    .clicked()
                    || enter)
                    && named;
            });
        if ok {
            let name = dlg.name.trim().to_string();
            match dlg.what {
                What::Keep => self.msgs.push(Msg::Board(BoardCmd::Keep(name))),
                What::Set(cards) => {
                    let set = Board {
                        cards,
                        ..Default::default()
                    }
                    .to_set(&name);
                    match set.save_in(&mut self.s.board_sets) {
                        Ok(()) => self.info(trf("Saved the card set {}", &[&name])),
                        Err(e) => self.fail(e),
                    }
                }
            }
        } else if open && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.name_dlg = Some(dlg);
        }
    }

    /// 組のメニュー（ボードの頭の行）: 最初から持つ組・保存した組の呼び出し、今のカードを組に、レポートの並びとの行き来
    pub(super) fn sets_ui(&mut self, ui: &mut Ui) {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Card sets"), |ui| {
            ui.set_min_width(200.0);
            let fit = fitting_set(self.d.doc.truth_ref());
            let has_doc = !self.d.doc.view().is_empty();
            for (en, s) in builtin_names().into_iter().zip(builtin_sets()) {
                let name = tr(en);
                // 合う組は光束の名前も入ったもの
                if has_doc && en == fit.name {
                    self.set_row(ui, name, fit.clone(), true, None);
                } else {
                    self.set_row(ui, name, s, false, None);
                }
            }
            let sets = self.s.board_sets.clone();
            if !sets.is_empty() {
                ui.separator();
            }
            for (i, s) in sets.into_iter().enumerate() {
                self.set_row(ui, &s.name.clone(), s, false, Some(i));
            }
            ui.separator();
            let mut item = |ui: &mut Ui, label: &str, tip: &str, cmd: BoardCmd| {
                if ui.button(label).on_hover_text(tip).clicked() {
                    self.msgs.push(Msg::Board(cmd));
                    ui.close();
                }
            };
            item(
                ui,
                tr("Save these cards as a set…"),
                tr("Keep the cards with their settings, sizes and order under a name to use them in any document"),
                BoardCmd::AskSet,
            );
            ui.separator();
            item(
                ui,
                tr("Use the cards in the system report"),
                tr("Replace the analyses in the report order of this document by the cards (the other sections stay)"),
                BoardCmd::ToReport,
            );
            item(
                ui,
                tr("Show the report analyses as cards"),
                tr("Replace the cards by the analyses in the report order of this document"),
                BoardCmd::FromReport,
            );
        })
        .response
        .on_hover_text(tr("Replace the cards by a set, save the cards as a set, exchange them with the report order"));
    }

    /// 組 1 つの行: 名前（押すと置き換える。系の種類に合う組 fits には印）・＋（後ろに足す）・✖（保存した組 mine だけ）
    fn set_row(&mut self, ui: &mut Ui, name: &str, set: BoardSet, fits: bool, mine: Option<usize>) {
        let mut tip = card_names(&set.cards);
        let mut label = name.to_string();
        if fits {
            tip = format!("{}: {tip}", tr("Fits the kind of this system"));
            label.push_str(" ●");
        }
        ui.horizontal(|ui| {
            let on = ui.button(label).on_hover_text(tip).clicked();
            let add = ui
                .small_button("＋")
                .on_hover_text(tr("Add these cards after the cards on the board"))
                .accessible_name(trf("Add the cards of {}", &[&name]))
                .clicked();
            if on || add {
                self.msgs.push(Msg::Board(BoardCmd::Apply { set, add }));
                ui.close();
            }
            if let Some(i) = mine {
                if ui
                    .small_button("✖")
                    .on_hover_text(tr("Delete"))
                    .accessible_name(trf("Delete {}", &[&name]))
                    .clicked()
                {
                    self.s.board_sets.remove(i);
                }
            }
        });
    }

    /// 文書のレポートの並びの解析を、今のカードに替える（要約・面の表などの節はそのまま）。図の無い解析は載らない
    fn cards_to_report(&mut self) {
        let (mut b, errs) = self.board_now();
        let ok = |c: &Card| lensbench_engine::report::check_analysis(&c.analysis.name).is_ok();
        let left: Vec<String> = (b.cards.iter().filter(|c| !ok(c)))
            .map(|c| layout::analysis_label(&c.analysis.name))
            .collect();
        b.cards.retain(ok);
        let base = self.report_layout().unwrap_or_else(report_ui::builtin);
        let band = self.fit(self.d.ses.conds);
        self.d.p.report = Some(b.report_layout(&base, band, layout::takes_sel));
        self.info(trf(
            "The report order of this document now has the {} cards of the board",
            &[&b.cards.len()],
        ));
        for e in errs {
            self.fail(e);
        }
        if !left.is_empty() {
            self.fail(trf(
                "These cards can't go in the system report: {}",
                &[&left.join(", ")],
            ));
        }
    }

    /// カードを、文書のレポートの並び（無ければアプリの既定・同梱の並び）の解析に替える
    fn report_to_cards(&mut self) {
        let l = self.report_layout().unwrap_or_else(report_ui::builtin);
        let cards = Board::cards_of_report(&l, layout::takes_sel);
        if cards.is_empty() {
            return self.fail(tr("The report order has no analyses"));
        }
        let set = BoardSet {
            name: String::new(),
            cards,
        };
        self.apply_set(&set, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// この版で読めない組だけを落とし、ほかの組と好みは残す
    #[test]
    fn an_unreadable_set_does_not_lose_the_settings() {
        let v = json!({
            "recent": ["a.zmx"],
            "board_sets": [{"name": "old", "cards": [{"kind": 1}]}, {"name": "x", "cards": []}],
        });
        let s: Settings = serde_json::from_value(v).unwrap();
        assert_eq!(s.recent, ["a.zmx"]);
        let names: Vec<&str> = s.board_sets.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["x"]);
    }
}
