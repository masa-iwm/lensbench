//! 解析パネルの結果（見せ方の選択・時間・書き出しと、図・表・JSON）。計算中は図を薄くしてスピナーを重ねる

use super::*;
use lensbench_analysis::defs::SpotOut;

/// 頼んでからこれだけたっても返らなければ「計算中」を重ねる（速い解析でちらつかせない）
const BUSY_AFTER: f64 = 0.25;

/// 解析パネルの結果
#[derive(Default)]
pub(super) struct AnaRes {
    pub(super) cmd: String,
    /// 結果を出したときの引数（設定を変えただけなら前の結果は出さない）
    pub(super) params: Value,
    pub(super) value: Option<Value>,
    /// 値を変える前の結果（同じ解析のとき）
    pub(super) prev: Option<Value>,
    /// 組み込みの解析の結果の型（同じプロセスの計算から。Web 版と拡張は無く、図は JSON から読む）
    pub(super) typed: Option<lensbench_analysis::Typed>,
    /// 値を変える前の結果の型
    pub(super) prev_typed: Option<lensbench_analysis::Typed>,
    /// 値を変える前の結果の世代
    pub(super) prev_gen: u64,
    /// 計算の時間 [ms]（Web 版は Web Worker に渡してから届くまで）
    pub(super) ms: f64,
    pub(super) error: Option<String>,
    /// 結果の世代（届くたびに変わる。図の格子を作り直す目安）
    pub(super) gen: u64,
    /// 結果が届いたときの系の世代（[`Core::sys_gen`]。レイアウト図に重ねる枝は今の系の結果だけ）
    pub(super) sys_gen: u64,
    /// 返事を待っている要求の数と、待ち始めた時刻
    pub(super) inflight: u32,
    pub(super) since: Option<web_time::Instant>,
    /// 比べる相手の文書の同じ解析の結果（[`super::compare`]）
    pub(super) cmp: Option<super::compare::CmpRes>,
    /// 頼んだときより前の系の変更の時刻（結果が来たら [`AnaRes::latency`] に）と、変更から結果までの時間 [ms]
    pub(super) edit: Option<web_time::Instant>,
    pub(super) latency: Option<f64>,
    /// 最後に結果が来た時刻
    pub(super) done_at: Option<web_time::Instant>,
    /// 操作中の粗い格子の下書き（[`super::timing::Coarse`]）
    pub(super) coarse: super::timing::Coarse,
}

impl AnaRes {
    /// 計算中と見せるほど返事を待っているか
    pub(super) fn computing(&self) -> bool {
        self.since
            .is_some_and(|t| t.elapsed().as_secs_f64() > BUSY_AFTER)
    }
}

impl Core {
    /// 解析を頼んだ（返事が来るまで「計算中」）
    pub(super) fn ana_sent(&mut self, id: u64, coarse: bool) {
        let edited = self.d.tm.edited_at;
        let r = self.d.results.entry(id).or_default();
        r.coarse.sent(coarse);
        if r.inflight == 0 {
            r.since = Some(web_time::Instant::now());
        }
        // 前の結果の後に系を変えていれば、その変更から測る
        if r.edit.is_none() {
            r.edit = edited.filter(|t| r.done_at.is_none_or(|d| *t > d));
        }
        r.inflight += 1;
    }

    /// 解析の返事が来た（捨てられた分も）
    pub(super) fn ana_back(&mut self, id: u64) {
        if let Some(r) = self.d.results.get_mut(&id) {
            r.coarse.back();
            r.inflight = r.inflight.saturating_sub(1);
            if r.inflight == 0 {
                r.since = None;
            }
        }
    }

    /// カードの中身: 系を開いていれば解析の結果
    pub(super) fn analysis_body(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        if self.d.sys.summary.is_none() {
            ui.weak(tr("Open a system to analyze it."));
            return;
        }
        self.result_ui(ui, id, cfg);
    }

    /// 解析の結果。前の結果を見せている間に計算し直しているなら、薄くしてスピナーを重ねる
    pub(super) fn result_ui(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        let busy = (self.d.results.get(&id))
            .is_some_and(|r| r.value.is_some() && r.cmd == cfg.cmd && r.computing());
        // 部品表は、表の上に利用者の欄（価格・メモ）を入れる所
        if cfg.cmd == "bom" && self.compare_doc().is_none() {
            self.bom_edit_ui(ui, id);
        }
        // 光量の通し計算は、表の上に光源を選ぶ・足す所（欄は右の設定。光源が無くて結果が誤りでも出す）
        if cfg.cmd == "power-budget" && self.compare_doc().is_none() {
            self.light_chips(ui, id);
            ui.separator();
        }
        let top = ui.cursor().min;
        self.result_body(ui, id, cfg);
        if self.d.results.get(&id).is_some_and(|r| r.inflight > 0) {
            // 時間がたったら重ねるので、返事を待つ間も描き直す
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if busy {
            let rect = egui::Rect::from_min_max(top, ui.max_rect().max).intersect(ui.clip_rect());
            ui.painter()
                .rect_filled(rect, 0.0, ui.visuals().panel_fill.gamma_multiply(0.6));
            let c = rect.center();
            ui.put(
                egui::Rect::from_center_size(c, egui::vec2(28.0, 28.0)),
                egui::Spinner::new().size(28.0),
            )
            .on_hover_text(tr("Computing…"));
            // 解析の知らせる進み具合（視野 × 波長と残りの見込み）
            if let Some(t) = progress_text(&self.d.worker, id) {
                ui.put(
                    egui::Rect::from_center_size(
                        c + egui::vec2(0.0, 30.0),
                        egui::vec2(rect.width(), 20.0),
                    ),
                    egui::Label::new(RichText::new(t).small()),
                );
            }
        }
    }

    /// 解析の結果（見せ方の選択・時間・書き出しと、図・表・JSON）
    fn result_body(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        let weak = theme::weak_text(ui.visuals());
        let view_row = |ui: &mut Ui, cfg: &mut AnaCfg| {
            ui.selectable_value(&mut cfg.view, View::Figure, tr("Figure"))
                .on_hover_text(tr(
                    "Show the result as a figure (a table if there is no figure)",
                ));
            ui.selectable_value(&mut cfg.view, View::Table, tr("Table"))
                .on_hover_text(tr("Show the result as tables and a tree"));
            ui.selectable_value(&mut cfg.view, View::Json, "JSON")
                .on_hover_text(tr("Show the raw result JSON (same as the CLI --json)"));
        };
        let Some(r) = self.d.results.get(&id) else {
            ui.horizontal(|ui| view_row(ui, cfg));
            if !self.busy_short() {
                self.run(id, cfg);
            }
            return;
        };
        if let Some(e) = &r.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
            // 前の結果は薄く出し、古いと分かるように（表の値を今の結果と取り違えない）
            // 別の解析の値は下で出さないので、同じ解析の前の結果があるときだけ
            if r.value.is_some() && r.cmd == cfg.cmd {
                ui.label(
                    RichText::new(tr("Previous result (this run failed)"))
                        .small()
                        .color(weak),
                );
                ui.set_opacity(0.45);
            }
        }
        if r.value.is_some() && r.cmd == cfg.cmd {
            if r.coarse.shown.is_some() {
                let t = tr("Coarse grid while editing (the full result follows)");
                ui.label(RichText::new(t).small().color(weak));
            }
            if self.s.show_timing {
                let t = super::timing::result_line(r);
                ui.label(RichText::new(t).small().color(weak));
            }
        }
        // 別の解析に切り替えた直後は、前の解析の結果を出さずに計算中だけ（種類の違う表・図は紛れる）
        let Some(v) = r.value.as_ref().filter(|_| r.cmd == cfg.cmd) else {
            ui.horizontal(|ui| view_row(ui, cfg));
            // 切り替えた解析が失敗して何も待っていなければ、誤り（上）だけ
            if r.error.is_some() && r.inflight == 0 {
                return;
            }
            ui.horizontal(|ui| {
                ui.spinner();
                // 解析の知らせる進み具合（視野 × 波長と残りの見込み）
                if let Some(t) = progress_text(&self.d.worker, id) {
                    ui.label(RichText::new(t).small().color(weak));
                }
            });
            return;
        };
        // 比べる相手（開いている文書の結果があるときだけ）。表・JSON・保存とコピーは相手の値と差を並べた JSON
        // （[`lensbench_analysis::compare::merge`]）
        let vs = self.compare_doc();
        let cname = vs
            .and_then(|o| self.doc_label(o))
            .map(|l| l.0)
            .unwrap_or_default();
        let cres = vs.and_then(|o| r.cmp.as_ref().filter(|c| c.doc == o));
        let cgen = cres.map_or(0, |c| c.gen);
        // 図のために足したスポットの点は、写し・保存に入れない（設定で点を頼んだときは入れる）
        let asked = cfg
            .args
            .get("points")
            .is_some_and(|p| p == "true" || p == "1");
        let strip = r.cmd == "spot" && cfg.view == View::Figure && !asked;
        let bare = strip.then(|| figures::memo(ui, ("spot-bare", id), r.gen, || without_points(v)));
        let mine: &Value = bare.as_deref().unwrap_or(v);
        let merged = cres.and_then(|c| {
            let cv = c.value.as_ref()?;
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (r.gen, c.gen, &cname, strip).hash(&mut h);
                h.finish()
            };
            Some(figures::memo(ui, ("cmp-json", id), key, || {
                let axes = lensbench_engine::analyses()
                    .get(&cfg.cmd)
                    .map_or(&[][..], |d| d.axes());
                let theirs = strip.then(|| without_points(cv));
                lensbench_analysis::compare::merge(
                    mine,
                    theirs.as_ref().unwrap_or(cv),
                    &cname,
                    axes,
                )
            }))
        });
        let shown: &Value = merged.as_deref().unwrap_or(mine);
        // 狭いパネルでは折り返す
        let mut busy = false;
        ui.horizontal_wrapped(|ui| {
            view_row(ui, cfg);
            ui.separator();
            ui.label(
                RichText::new(format!("{} ms", fmt_num((r.ms * 10.0).round() / 10.0)))
                    .small()
                    .color(weak),
            );
            // Huygens の和を計算した装置（cpu か gpu: アダプタの名前）
            if let Some(d) = v["device"].as_str() {
                ui.label(RichText::new(d).small().color(weak))
                    .on_hover_text(tr("Where the Huygens sum was computed (CPU or GPU)"));
            }
            let fig_now = cfg.view == View::Figure && figures::has_figure(&r.cmd);
            // 粗い格子の下書きの間は写さない・保存しない（止まると本来の結果になる）
            let out = ui.add_enabled_ui(r.coarse.shown.is_none(), |ui| {
                result_export_menu(ui, &r.cmd, shown, fig_now)
            });
            out.response.on_disabled_hover_text(tr(
                "Coarse grid while editing: copy, save and print wait for the full result",
            ));
            match out.inner {
                Some(ResOut::Shot(copy)) => {
                    self.shot = Some((id, copy, r.cmd.clone()));
                    lensbench_gui_kit::image_util::request_screenshot(ui.ctx());
                }
                Some(ResOut::Save(d, text)) => {
                    match self.saves.push(
                        self.d.id,
                        d.or_directory(self.d.loc.dir()),
                        move |c, p| c.write_reported(&p, text),
                    ) {
                        Some(e) => self.fx.push(e),
                        None => busy = true,
                    }
                }
                None => {}
            }
        });
        if busy {
            self.d.status = save_as::busy_status();
        }
        // 系の膜の注意（同じ名前の膜のどれを使ったかなど。偏光・ゴーストなど膜を使う解析の warnings のうち膜のもの。
        // ほかの注意は図・表がそれぞれ出す）
        let coat = coat_notes(v);
        if !coat.is_empty() {
            ui.label(RichText::new(coat.join("\n")).small().color(weak));
        }
        // 図の矩形（画像にするときに切り出す）
        self.fig_rects.insert(id, ui.available_rect_before_wrap());
        let fig = cfg.view == View::Figure && figures::has_figure(&r.cmd);
        // MTF の凡例に出す視野の座標
        let coords: Vec<String> = self
            .d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["fields"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|f| {
                format!(
                    "({}, {})",
                    fmt_num(f[0].as_f64().unwrap_or(0.0)),
                    fmt_num(f[1].as_f64().unwrap_or(0.0))
                )
            })
            .collect();
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(plots::FIELD_LABELS), coords));
        // 図の記述の波長・視野の名前
        let fx = super::compare::figure_cx(&self.d);
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(crate::figure_view::FIGURE_CX), fx));
        // 図はパネルの残りに合わせるが最低の高さがあるので、パネルが低いときは縦にスクロールして見る
        let out = figures::Out::new(v, r.typed.as_ref());
        let prev = r
            .prev
            .as_ref()
            .map(|p| figures::Out::new(p, r.prev_typed.as_ref()));
        if let Some(e) = cres.and_then(|c| c.error.as_ref()) {
            ui.label(
                RichText::new(format!("{cname}: {e}"))
                    .small()
                    .color(ui.visuals().error_fg_color),
            );
        }
        if let Some(n) = cres.and_then(|_| self.kept_note()) {
            ui.label(RichText::new(n).small().color(ui.visuals().warn_fg_color));
        }
        let cmp = cres.and_then(|c| {
            Some(figures::Cmp {
                out: figures::Out::new(c.value.as_ref()?, c.typed.as_ref()),
                name: &cname,
                gen: c.gen,
                fx: &c.fx,
            })
        });
        // スポット以外の図（描けない結果なら表）。スポットも比べる相手があれば図の記述で重ねる
        if fig && (r.cmd != "spot" || cmp.is_some()) {
            // 粗い格子の下書きの間は図の右クリックの画像・データの写しも止める
            lensbench_gui_kit::widgets::fig_nav::set_exports(ui.ctx(), r.coarse.shown.is_none());
            let drawn = egui::ScrollArea::vertical()
                .id_salt(("fig", id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let prev = prev.map(|p| (p, r.prev_gen));
                    figures::show(ui, id, r.gen, &r.cmd, out, prev, cmp, &mut cfg.fig)
                })
                .inner;
            lensbench_gui_kit::widgets::fig_nav::set_exports(ui.ctx(), true);
            if drawn {
                return;
            }
        }
        egui::ScrollArea::both()
            .id_salt(("res", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if fig && r.cmd == "spot" {
                    let waves = self.waves_um();
                    let sys = SysInfo {
                        waves_um: &waves,
                        primary: self.primary(),
                        wfno: self.info_num("wfno"),
                    };
                    plots::spot(
                        ui,
                        (id, r.gen),
                        out.get::<SpotOut>(ui, ("spot", id, "now"), r.gen).as_deref(),
                        prev.and_then(|p| p.get::<SpotOut>(ui, ("spot", id, "prev"), r.gen))
                            .as_deref(),
                        &sys,
                        &mut cfg.fig,
                    );
                    ui.separator();
                    // 下の表は値だけ
                    let key = ("spot-rows", id, cgen);
                    let rows = figures::memo(ui, key, r.gen, || spot_values(shown));
                    json_view::show(ui, &rows);
                } else if cfg.view == View::Json {
                    // 文字列は結果が変わったときだけ作る。大きい結果は頭だけ見せる（全文はコピー・保存で）
                    let key = egui::Id::unique(("res-json", id));
                    let at = (self.d.rev, cgen);
                    let t = match ui
                        .data(|d| d.get_temp::<((u64, u64), std::sync::Arc<String>)>(key))
                    {
                        Some((r, t)) if r == at => t,
                        _ => {
                            let mut s = serde_json::to_string_pretty(shown).unwrap_or_default();
                            if s.len() > JSON_VIEW_MAX {
                                let mut cut = JSON_VIEW_MAX;
                                while !s.is_char_boundary(cut) {
                                    cut -= 1;
                                }
                                s.truncate(cut);
                                s.push('\n');
                                s.push_str(&trf(
                                    "… (truncated at {} characters; use Copy or Save for the full text)",
                                    &[&JSON_VIEW_MAX],
                                ));
                            }
                            let t = std::sync::Arc::new(s);
                            ui.data_mut(|d| d.insert_temp(key, (at, t.clone())));
                            t
                        }
                    };
                    ui.add(
                        egui::TextEdit::multiline(&mut t.as_str())
                            .code_editor()
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    json_view::show(ui, shown);
                }
            });
    }
}

/// スポットの結果の値だけ（図が出す点と注意を除く）
fn spot_values(v: &Value) -> Value {
    let mut v = without_points(v);
    if let Some(o) = v.as_object_mut() {
        o.remove("warnings");
    }
    v
}

/// スポットの結果から点を除いたもの
fn without_points(v: &Value) -> Value {
    let mut v = v.clone();
    for r in v["spot"].as_array_mut().into_iter().flatten() {
        if let Some(o) = r.as_object_mut() {
            o.remove("points");
        }
    }
    v
}

/// 解析の結果の warnings のうち、系の膜の注意（[`lensbench_core::coating::Coatings::notes`]、`coating <名前>: …`）を訳したもの
pub(super) fn coat_notes(v: &serde_json::Value) -> Vec<String> {
    v["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str())
        .filter(|w| w.starts_with("coating "))
        .map(lensbench_core::i18n::warning)
        .collect()
}

/// パネル id の解析の進み具合の文（Web 版はパネルが分からないので、文書 w で回している解析のもの）
fn progress_text(w: &crate::worker::Worker, id: u64) -> Option<String> {
    crate::worker::progress::analysis(w)
        .into_iter()
        .rfind(|p| p.id.is_none_or(|i| i == id))
        .map(|p| p.text())
}

#[cfg(test)]
mod tests {
    /// 結果の注意のうち膜のものだけを出す（ほかの注意は図・表が出す）
    #[test]
    fn coat_notes_pick_coating_warnings() {
        let _g = crate::serve_lock();
        crate::i18n::set(lensbench_gui_base::i18n::Lang::En);
        let v = serde_json::json!({"warnings": [
            "field 1: undersampled",
            "coating AR: the registered coating catalog X is used; AR in the coating file is not used",
        ]});
        let n = super::coat_notes(&v);
        assert_eq!(n.len(), 1, "{n:?}");
        assert!(n[0].contains("AR"));
        assert!(super::coat_notes(&serde_json::json!({})).is_empty());
    }
}
