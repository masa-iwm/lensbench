//! 下の行（状態・系の数値）と状態の履歴（app.rs から分けた）

use super::*;
use lensbench_docedit::sys_parts::SysParts;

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
            // 今の誤りへの案内と符号（文が変わっていれば出さない）
            let hint = self
                .c
                .d
                .status_hint
                .as_ref()
                .filter(|(t, _)| self.c.d.status.error && t == &self.c.d.status.text)
                .map(|(_, h)| h.clone());
            self.c.log_status(hint.clone());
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
            // 誤りの全文と案内を浮かべる（下の行では切れるので）
            let r = if self.c.d.status.error {
                let mut t = text.clone();
                if let Some(h) = &hint {
                    t = format!("{t}\n\n{h}");
                }
                r.on_hover_text(format!(
                    "{t}\n\n{}",
                    tr("Click for the full text and history")
                ))
            } else {
                r.on_hover_text(tr("Click for the full text and history"))
            };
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
            .on_hover_text(tr("Click to copy the version"))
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
        let mut parts: Vec<(String, String)> = Vec::new();
        if let Some(i) = &self.c.d.sys.info {
            let v = lensbench_gui_model::key_numbers::status(i);
            parts.extend(v.into_iter().map(|(k, v)| (k.to_string(), v)));
        }
        if let Some(s) = &self.c.d.sys.summary {
            parts.push((
                trf(
                    "{} surfaces · {} fields · {} wavelengths",
                    &[&s["surfaces"], &self.c.n_fields(), &self.c.waves_um().len()],
                ),
                String::new(),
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
        for (k, v) in &parts {
            budget -=
                width(ui, k, false) + width(ui, v, true) + 3.0 * ui.spacing().item_spacing.x + 6.0;
            if budget < 0.0 {
                break;
            }
            shown += 1;
        }
        // 右から左へ置くので、出すものを逆の順に（左から 焦点距離 … 面・視野・波長 の数）
        for (k, v) in parts[..shown].iter().rev() {
            if v.is_empty() {
                ui.label(RichText::new(k).color(weak));
                ui.separator();
                continue;
            }
            ui.label(RichText::new(v).monospace());
            ui.label(RichText::new(k).color(weak));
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
                    for (t, err, hint) in self.c.status_log.iter().rev() {
                        let rt = RichText::new(t);
                        let rt = if *err {
                            rt.color(theme::error(ui.visuals()))
                        } else {
                            rt
                        };
                        ui.add(egui::Label::new(rt).wrap());
                        if let Some(h) = hint {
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

/// 計算の側の誤りの符号ごとの案内。符号の無い誤り・案内の要らない符号は None
pub(super) fn error_hint(e: &crate::worker::CallErr) -> Option<String> {
    use lensbench_core::error::code;
    let h = match e.code.as_deref()? {
        code::FILE_NOT_FOUND | code::IS_FOLDER | "io" => {
            "Check that the file exists and its name and folder are right"
        }
        // plain_error が文に足していれば出さない
        code::GLASS_NOT_FOUND => "(add glass catalogs in File > Catalog folders…)",
        code::LENS_NOT_FOUND if e.contains(lensbench_core::catalog::DIRS_HINT) => return None,
        code::LENS_NOT_FOUND => {
            "Check the catalog and part number (add lens catalogs in File > Catalog folders…)"
        }
        code::STATE_NOT_FOUND | code::BLOCK_NOT_FOUND => {
            "The project may have been changed elsewhere; reopen it"
        }
        code::PUPIL_VIGNETTED => {
            "Rays in the pupil don't reach the image: check the aperture, fields and surface semi-diameters"
        }
        code::CHIEF_RAY_MISSED => {
            "The chief ray doesn't reach the image: turn on ray aiming (system properties), or check the fields and the surface semi-diameters"
        }
        code::ALL_VIGNETTED => {
            "All rays of the field are vignetted: check the apertures, the mechanical parts (system properties) and the fields"
        }
        code::OPD_REFERENCE_MISSED => {
            "The image surface is far from the focus: move it to the focus, or turn on Afocal for the image space (system properties)"
        }
        "not_implemented" => {
            "Not supported yet: the manual lists the supported surfaces and items (Reading .zmx files)"
        }
        _ => return None,
    };
    Some(tr(h).to_string())
}

/// serve の誤りの文から、GUI の利用者に関係の無い内部の言葉を外す（「操作 1: 」、serve の操作名の案内）
pub(super) fn plain_error(e: &str) -> String {
    let mut t = e.to_string();
    // 編集の操作の番号（1 つだけ送ったときは要らない）
    for p in ["操作 1: ", "operation 1: "] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest.to_string();
        }
    }
    // 前置きを先に外す（一時ファイルの場所の前に付く）
    t = t.replace("不正: ", "").replace("invalid: ", "");
    // 組合せを組むときに書く一時ファイルの場所（利用者のファイルではない）
    if t.starts_with(&*super::doc_loc::work_dir().to_string_lossy()) {
        if let Some((_, rest)) = t.split_once(".json: ") {
            t = rest.to_string();
        }
    }
    let add = tr("(add glass catalogs in File > Catalog folders…)");
    lensbench_gui_model::missing_glass::screen_words(&t)
        .replace("（カタログを追加: add_glasses・add_glass_catalogs）", add)
        .replace(
            " (add catalogs: add_glasses, add_glass_catalogs)",
            &format!(" {add}"),
        )
}

impl Core {
    /// 状態の文が変わっていれば履歴に足す（直近 20 件。下の行のクリックで全文と履歴を開く）
    fn log_status(&mut self, hint: Option<String>) {
        if !self.d.status.text.is_empty()
            && self.status_log.last().map(|x| &x.0) != Some(&self.d.status.text)
        {
            self.status_log
                .push((self.d.status.text.clone(), self.d.status.error, hint));
            if self.status_log.len() > 20 {
                self.status_log.remove(0);
            }
        }
    }
}

impl Core {
    /// 「自動で更新」を on にする。入れたら、古い結果も計算し直す
    pub(super) fn set_auto_update(&mut self, on: bool) {
        if on && !self.s.auto_update {
            self.d.rerun = self.d.rerun.max(Some(super::timing::Rerun::Update));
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
            .on_hover_text(tr(
                "Auto update: recompute the result cards on every change",
            ))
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
        if self.d.loc.built_combo.same(&self.d.doc) {
            return None;
        }
        self.settings_problem_now()
    }

    /// 組合せを組み直さない（[`Core::auto_build`]）: 組んだ組合せのままか、系の設定の問題で組めない。組めないときは
    /// 前の系のままなことを下の行に出し（毎フレーム呼ぶので誤りの数は数えない）、組めるようになったら消す
    pub(super) fn build_blocked(&mut self) -> bool {
        let head = trf("The system is not rebuilt: {}", &[&""]);
        let shown = self.d.status.error && self.d.status.text.starts_with(&head);
        let same = self.d.loc.built_combo.same(&self.d.doc);
        // 問題を出していないときは、組んだままの組合せの問題を毎フレーム調べない
        if same && !shown {
            return true;
        }
        let Some(why) = self.settings_problem_now() else {
            if shown {
                self.d.status = Status::default();
            }
            return same;
        };
        let text = trf("The system is not rebuilt: {}", &[&why]);
        if self.d.status.text != text {
            self.d.status = Status { text, error: true };
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::CallErr;
    use lensbench_core::error::code;

    /// 瞳がけられて MTF を計算できない誤りの案内は「未対応」でなく開口・視野を確かめる案内
    #[test]
    fn gux33_pupil_vignetted_hint() {
        let h = error_hint(&CallErr::coded("MTF: …", code::PUPIL_VIGNETTED)).unwrap();
        assert!(h.contains(tr(
            "Rays in the pupil don't reach the image: check the aperture, fields and surface semi-diameters"
        )));
        assert_ne!(Some(h), error_hint(&CallErr::coded("x", "not_implemented")));
    }

    /// ガラスが無い誤りは、組むときの一時ファイルの場所と CLI・Python 向けの案内を出さず、画面でカタログを足す所を言う
    #[test]
    fn missing_glass_is_told_in_the_words_of_the_screen() {
        let f = super::super::doc_loc::work_dir().join("combo-1.json");
        let hint = lensbench_core::glass::DIRS_HINT;
        let e = format!(
            "{}: surface 2: glass abc is not in the catalogs{hint}",
            f.display()
        );
        assert_eq!(
            plain_error(&e),
            "surface 2: glass abc is not in the catalogs (add glass catalogs in File > Catalog folders…)"
        );
        // カタログの品も同じ（訳しても）
        let _g = crate::serve_lock();
        i18n::set(i18n::Lang::En);
        let e = plain_error(&format!(
            "import LB X-1: no such item in the catalogs{}",
            lensbench_core::catalog::DIRS_HINT
        ));
        assert_eq!(
            e,
            "import LB X-1: no such item in the catalogs (add lens catalogs in File > Catalog folders…)"
        );
        i18n::set(i18n::Lang::Ja);
        let ja = plain_error(&format!(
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
            plain_error(&format!("invalid: {}: no state 1 (a, b)", f.display())),
            "no state 1 (a, b)"
        );
        // 利用者のファイルの場所は残す
        assert_eq!(
            plain_error("/data/a.json: surface 2"),
            "/data/a.json: surface 2"
        );
    }
}
