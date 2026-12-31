//! 下の行（状態・系の数値）と状態の履歴（app.rs から分けた）

use super::*;
use lensbench_docedit::sys_parts::SysParts;
use lensbench_gui_model::status;

/// 「自動で更新」を字で出す行の幅
const NAMED_TOGGLE: f32 = 1100.0;
/// 右の数値を選ぶとき、状態の文に残す幅
const TEXT_W: f32 = 160.0;

impl App {
    /// 下の状態の行: 状態、面・視野・波長の数、焦点距離・F 値・NA・全長・像高、版
    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        ui.horizontal(|ui| {
            // 行の全体の幅（右の数値の置き方を前のフレームの左の幅に頼らずに決める）
            let (row_w, x0) = (ui.available_width(), ui.cursor().left());
            let pending = self.c.pending_results();
            let opening = self.c.d.reading.is_some() || self.c.opening().is_some();
            let busy = pending > 0 || opening;
            self.c.auto_update_toggle(ui);
            let (dot, col) = if busy {
                ("●", theme::warn(ui.visuals()))
            } else if self.c.d.status.error {
                ("●", theme::error(ui.visuals()))
            } else {
                ("●", theme::ok(ui.visuals()))
            };
            ui.label(RichText::new(dot).color(col));
            if busy {
                ui.spinner();
            }
            // 開いている間は、読んでいるファイルの文が横に出る
            if pending > 0 && !opening {
                ui.label(RichText::new(trf("Computing ({})", &[&pending])).color(weak));
            }
            self.c.run_status(ui);
            self.c.notices_mark(ui);
            // 回っている実行の文と「止める」が長いと、左が広くなる（右の数値はその分だけ減らす）
            let left_w = ui.cursor().left() - x0;
            let text = if self.c.d.status.text.is_empty() {
                tr("Ready").to_string()
            } else {
                self.c.d.status.text.clone()
            };
            // 文が変わっていれば履歴に足す
            status::keep(&mut self.c.status_log, &self.c.d.status);
            // 左の文は右の数値に重ねない: 前のフレームの右の幅を引いた所で切る
            let right_w: f32 = ui
                .data(|d| d.get_temp(egui::Id::unique("status-right-w")))
                .unwrap_or(320.0);
            // 右の数値との間は 16 px 空ける（前は 180 px 引いていて、右に空きがあっても短く切れた）
            let room = (ui.available_width() - right_w - 16.0).max(TEXT_W / 2.0);
            // 何行もの文は 1 行につなぐ（1 行目で切ると、貼れない値の理由が見えない）
            let line = text.replace('\n', " ");
            let rich = if self.c.d.status.error {
                RichText::new(line).color(theme::error(ui.visuals()))
            } else {
                RichText::new(line).color(weak)
            };
            let r = ui
                .scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(
                        egui::Label::new(rich)
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                })
                .inner;
            let r = r.on_hover_text(self.c.d.status.tip());
            if r.clicked() {
                self.c.status_log_open = !self.c.status_log_open;
            }
            let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.status_numbers(ui, row_w - left_w, weak)
            });
            let w = right.inner;
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("status-right-w"), w));
        });
        if self.c.status_log_open {
            self.status_log_window(ui.ctx());
        }
    }

    /// 右の数値（系の数値と面・視野・波長の数、版）。row_w は行の幅から左の印と実行の進みを除いた幅。置いた幅を返す（次のフレームの左の文の幅に使う）
    fn status_numbers(&self, ui: &mut Ui, row_w: f32, weak: Color32) -> f32 {
        if ui
            .add(
                egui::Label::new(RichText::new(version()).small().color(weak))
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(tr(status::VERSION_TIP))
            .clicked()
        {
            ui.ctx().copy_text(version());
        }
        // 計測の表示: 1 フレームの時間（画面を組む時間。描画は含まない）
        if self.c.s.show_timing {
            if let Some(ms) = super::timing::frame_ms(ui.ctx()) {
                let t = trf("{} ms/frame", &[&format!("{ms:.1}")]);
                ui.label(RichText::new(t).small().color(weak));
            }
        }
        if self.c.font.is_none() && lensbench_gui_base::i18n::is_ja() {
            ui.label(
                RichText::new(tr("No Japanese font found"))
                    .small()
                    .color(weak),
            );
        }
        // 系の数値と面・視野・波長の数。左の状態の文に [`TEXT_W`] を残し、入らない分は大事でない方から出さない
        // （系のパネルと同じ名前にして長くなったので、狭い窓で重ならないように）
        let mut parts: Vec<(String, String, &str)> = Vec::new();
        if let Some(i) = &self.c.d.sys.info {
            let v = lensbench_gui_model::key_numbers::status(i);
            parts.extend(v.into_iter().map(|(k, v, hint)| (k.to_string(), v, hint)));
        }
        if let Some(s) = &self.c.d.sys.summary {
            parts.push((
                lensbench_gui_model::key_numbers::counts(
                    s["surfaces"].as_u64().unwrap_or(0) as usize,
                    self.c.n_fields(),
                    self.c.waves_um().len(),
                ),
                String::new(),
                "",
            ));
        }
        let width = |ui: &Ui, t: &str, mono: bool| {
            let font = if mono {
                egui::TextStyle::Monospace.resolve(ui.style())
            } else {
                egui::TextStyle::Body.resolve(ui.style())
            };
            ui.fonts_mut(|f| f.layout_no_wrap(t.to_string(), font, weak).size().x)
        };
        // 行の幅から、右に置いた版の欄（min_rect）と左の状態の文に残す分を引く
        let mut budget = row_w - ui.min_rect().width() - TEXT_W;
        let mut shown = 0;
        for (k, v, _) in &parts {
            budget -=
                width(ui, k, false) + width(ui, v, true) + 3.0 * ui.spacing().item_spacing.x + 6.0;
            if budget < 0.0 {
                break;
            }
            shown += 1;
        }
        // 右から左へ置くので、出すものを逆の順に（左から 焦点距離 … 面・視野・波長 の数）
        for (k, v, hint) in parts[..shown].iter().rev() {
            if v.is_empty() {
                ui.label(RichText::new(k).color(weak));
                ui.separator();
                continue;
            }
            for t in [RichText::new(v).monospace(), RichText::new(k).color(weak)] {
                let r = ui.label(t);
                if !hint.is_empty() {
                    r.on_hover_text(*hint);
                }
            }
            ui.add_space(6.0);
        }
        ui.min_rect().width()
    }

    /// 状態の履歴の窓
    fn status_log_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new(tr("Status history"))
            .open(&mut open)
            .default_width(560.0)
            .max_height(ctx.content_rect().height() * 0.6)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for said in self.c.status_log.iter().rev() {
                        let rt = RichText::new(&said.text);
                        let rt = if said.error {
                            rt.color(theme::error(ui.visuals()))
                        } else {
                            rt
                        };
                        ui.add(egui::Label::new(rt).wrap());
                        if let Some(h) = &said.hint {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(h)
                                        .small()
                                        .color(theme::weak_text(ui.visuals())),
                                )
                                .wrap(),
                            );
                        }
                        ui.separator();
                    }
                });
                if ui.button(tr("Copy full text")).clicked() {
                    ui.ctx().copy_text(self.c.d.status.text.clone());
                }
            });
        self.c.status_log_open = open;
    }
}

/// 計算の側の誤りの文を画面の言葉に（[`status::plain`]。組合せを組むときに書く作業のファイルの場所も外す）
pub(super) fn plain(e: &str) -> String {
    status::plain(e, Some(&super::doc_loc::work_dir()))
}

impl Core {
    /// 「自動で更新」を on にする。入れたら、古い結果も計算し直す
    pub(super) fn set_auto_update(&mut self, on: bool) {
        if on && !self.s.auto_update {
            self.d.ask_rerun(Rerun::Update);
        }
        self.s.auto_update = on;
    }

    /// 結果のカードを変えたらすぐ計算し直すかの切り替えと、切のときの「更新」
    fn auto_update_toggle(&mut self, ui: &mut Ui) {
        if self.d.doc.view().is_empty() {
            return;
        }
        let auto = self.s.auto_update;
        // 字の無い印だけでは切り替えと分からない（狭い画面では印だけ）
        let face = if ui.available_width() > NAMED_TOGGLE {
            format!("⟳ {}", tr("Auto update"))
        } else {
            "⟳".into()
        };
        if ui
            .selectable_label(auto, face)
            .accessible_name(tr("Auto update"))
            .on_hover_text(tr(status::AUTO_TIP))
            .clicked()
        {
            self.set_auto_update(!auto);
        }
        if !auto {
            // 「更新」で計算し直す古い結果があれば、色を変えて知らせる
            let old = |p: &Pane| match &p.kind {
                Kind::Analysis(a) => a.live && self.outdated(p.id, a),
                _ => false,
            };
            let waiting = (self.d.lay.areas.tabs().chain(self.d.lay.away())).any(old);
            let r = if waiting {
                let text = RichText::new(format!("● {}", tr("Update")));
                ui.button(text.color(theme::warn(ui.visuals())))
                    .accessible_name(tr("Update"))
                    .on_hover_text(tr(
                        "Some result cards still show the system before the last change",
                    ))
            } else {
                ui.button(tr("Update"))
            };
            if r.clicked() {
                self.msgs.push(Msg::Combo(combo::Act::Build));
            }
        }
    }

    /// 今の文書を組めない設定の問題（絞りが無いなど）
    fn settings_problem_now(&mut self) -> Option<String> {
        let problems = self.d.doc.mc_doc().sys().settings_problems();
        problems.into_iter().next()
    }

    /// 組んだ文書から変わっていて、設定の問題で組めない理由（変わっていなければ調べない）
    pub(super) fn settings_problem(&mut self) -> Option<String> {
        if self.d.is_built() {
            return None;
        }
        self.settings_problem_now()
    }

    /// 組合せを組み直さない（[`Core::auto_build`]）: 組んだ組合せのままか、系の設定の問題で組めない。組めないときは
    /// 前の系のままなことを下の行に出し（毎フレーム呼ぶので誤りの数は数えない）、組めるようになったら消す
    pub(super) fn build_blocked(&mut self) -> bool {
        let head = trf("The system is not rebuilt: {}", &[&""]);
        let shown = self.d.status.error && self.d.status.text.starts_with(&head);
        let same = self.d.is_built();
        // 問題を出していないときは、組んだままの組合せの問題を毎フレーム調べない
        if same && !shown {
            return true;
        }
        let Some(why) = self.settings_problem_now() else {
            if shown {
                self.d.status = Said::default();
            }
            return same;
        };
        let text = trf("The system is not rebuilt: {}", &[&why]);
        if self.d.status.text != text {
            self.d.status = Said::error(text);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ガラスが無い誤りは、組むときの一時ファイルの場所と CLI・Python 向けの案内を出さず、画面でカタログを足す所を言う
    #[test]
    fn missing_glass_is_told_in_the_words_of_the_screen() {
        let _g = crate::english();
        let f = super::super::doc_loc::work_dir().join("combo-1.json");
        let hint = lensbench_core::glass::DIRS_HINT;
        let e = format!(
            "{}: surface 2: glass abc is not in the catalogs{hint}",
            f.display()
        );
        assert_eq!(
            plain(&e),
            "surface 2: glass abc is not in the catalogs (add glass catalogs in File > Catalog folders…)"
        );
        // カタログの品も同じ（訳しても）
        let e = plain(&format!(
            "import LB X-1: no such item in the catalogs{}",
            lensbench_core::catalog::DIRS_HINT
        ));
        assert_eq!(
            e,
            "import LB X-1: no such item in the catalogs (add lens catalogs in File > Catalog folders…)"
        );
        i18n::set(i18n::Lang::Ja);
        let ja = plain(&format!(
            "import LB X-1: no such item in the catalogs{}",
            lensbench_core::catalog::DIRS_HINT
        ));
        i18n::set(i18n::Lang::En);
        assert_eq!(
            ja,
            "インポート LB X-1: カタログにその品がありません（ファイル > カタログのフォルダ… でレンズカタログを追加）"
        );
        // 誤りの種類の前置きが付いていても同じ
        assert_eq!(
            plain(&format!("invalid: {}: no state 1 (a, b)", f.display())),
            "no state 1 (a, b)"
        );
        // 利用者のファイルの場所は残す
        assert_eq!(plain("/data/a.json: surface 2"), "/data/a.json: surface 2");
    }
}
