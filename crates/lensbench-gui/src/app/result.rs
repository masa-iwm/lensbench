//! 解析パネルの結果（図・表・JSON。見せ方の選び・書き出しは題の行: [`super::card_head`]）。計算中は図を薄くしてスピナーを重ねる

use super::*;
use lensbench_analysis::defs::SpotOut;
use lensbench_docedit::board::Compare;

/// 頼んでからこれだけたっても返らなければ「計算中」を重ねる（速い解析でちらつかせない）
const BUSY_AFTER: f64 = 0.25;

/// 解析パネルの結果
#[derive(Default)]
pub(super) struct AnaRes {
    pub(super) cmd: String,
    /// 最後に頼んだ解析（誤りのときは cmd が前の結果のもの）
    pub(super) asked: String,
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
    /// ほかのワークスペースにしまってあるカードの結果（注意の一覧に誤りを出さない）
    pub(super) parked: bool,
    pub(super) since: Option<web_time::Instant>,
    /// 比べる相手の文書の同じ解析の結果（[`super::compare`]）
    pub(super) cmp: Option<super::compare::CmpRes>,
    /// 頼んだときより前の系の変更の時刻（結果が来たら [`AnaRes::latency`] に）と、変更から結果までの時間 [ms]
    pub(super) edit: Option<web_time::Instant>,
    pub(super) latency: Option<f64>,
    /// 最後に結果が来た時刻
    pub(super) done_at: Option<web_time::Instant>,
    /// 最後に結果か粗い格子の下書きが来た時刻
    pub(super) came: Option<web_time::Instant>,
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

    /// 閉じたカード id の結果を忘れる。下の行がその解析の誤りなら、それも消す
    pub(super) fn forget_card(&mut self, id: u64) {
        let Some(e) = self.d.results.remove(&id).and_then(|r| r.error) else {
            return;
        };
        let other = (self.d.results.values()).any(|r| r.error.as_ref() == Some(&e));
        let st = &self.d.status;
        if st.error && !other && st.text.ends_with(&super::status::plain(&e)) {
            self.d.status = Said::default();
        }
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
        if self.opening_ui(ui) {
            return;
        }
        if self.d.sys.summary.is_none() {
            ui.weak(tr("Open a system to analyze it."));
            return;
        }
        self.result_ui(ui, id, cfg);
    }

    /// 解析の結果。前の結果を見せている間に計算し直しているなら、薄くしてスピナーを重ねる
    pub(super) fn result_ui(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        let busy = (self.d.results.get(&id))
            .is_some_and(|r| r.value.is_some() && r.cmd == cfg.cmd && r.computing())
            // スライダーを動かしている間は計算し続けるので、前の位置のままのカードを薄くするだけ（[`Core::awaits`]）
            && !self.sliding();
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
        let owner = lensbench_gui_kit::widgets::fig_nav::set_owner;
        owner(ui.ctx(), Some(id));
        self.result_body(ui, id, cfg);
        owner(ui.ctx(), None);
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
            if let Some(t) = progress_text(&self.d.lanes.main, id) {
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

    /// 解析の結果（図・表・JSON）
    fn result_body(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        let weak = theme::weak_text(ui.visuals());
        let Some(r) = self.d.results.get(&id) else {
            if !self.busy_short() {
                self.run(id, cfg);
            }
            waiting::show(ui, tr("Computing…"));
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
        // 今の文書を組めない間は、カードの結果は最後に組めたシステムの物（計算の誤りなら上で断り済み）
        if r.error.is_none() && r.value.is_some() && r.cmd == cfg.cmd && self.d.behind() {
            ui.label(
                RichText::new(tr(
                    "Result before the last change (the system can't be built now)",
                ))
                .small()
                .color(ui.visuals().warn_fg_color),
            );
            ui.set_opacity(0.45);
        }
        if r.error.is_none() && !self.d.behind() && self.outdated(id, cfg) {
            // 「更新」は、カードの「自動」が入の解析だけを計算し直す
            let t = match cfg.live {
                true => tr(
                    "Result before the last change (press Compute or Update to compute it again)",
                ),
                false => tr("Result before the last change (press Compute to compute it again)"),
            };
            ui.label(RichText::new(t).small().color(ui.visuals().warn_fg_color));
            ui.set_opacity(0.45);
        }
        if r.error.is_none() && !self.d.behind() && self.awaits(id, cfg) {
            ui.set_opacity(0.45);
        }
        // 別の解析に切り替えた直後は、前の解析の結果を出さずに計算中だけ（種類の違う表・図は紛れる）
        let Some(v) = r.value.as_ref().filter(|_| r.cmd == cfg.cmd) else {
            // 切り替えた解析が失敗して何も待っていなければ、誤り（上）だけ
            if r.error.is_some() && r.inflight == 0 {
                return;
            }
            // 解析の知らせる進み具合（視野 × 波長と残りの見込み）
            let t = progress_text(&self.d.lanes.main, id);
            waiting::show(ui, t.as_deref().unwrap_or(tr("Computing…")));
            return;
        };
        // 比べる相手（ほかの文書か控えの結果があるときだけ）。表・JSON・保存とコピーは相手の値と差を並べた JSON
        // （[`lensbench_analysis::compare::merge`]）
        let (vs, cname) = self.compare_name();
        let cres = vs.and_then(|o| r.cmp.as_ref().filter(|c| c.doc == o));
        let cgen = cres.map_or(0, |c| c.gen);
        let strip = strips_points(cfg);
        let bare = strip.then(|| figures::memo(ui, ("spot-bare", id), r.gen, || without_points(v)));
        let mine: &Value = bare.as_deref().unwrap_or(v);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (r.gen, cgen, &cname, strip).hash(&mut h);
            h.finish()
        };
        let merged = cres.and_then(|c| {
            let cv = c.value.as_ref()?;
            Some(figures::memo(ui, ("cmp-json", id), key, || {
                merge(cfg, mine, cv, &cname)
            }))
        });
        let shown: &Value = merged.as_deref().unwrap_or(mine);
        // 図の矩形（画像にするときに切り出す）
        let seen = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        self.fig_rects.insert(id, seen);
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
        // 比較の基準が変更前なら、前の結果を図に重ねる
        let prev = r
            .prev
            .as_ref()
            .filter(|_| self.d.p.board.compare == Compare::Before)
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
        let plot = fig && (r.cmd != "spot" || cmp.is_some());
        if plot && crate::figure_view::has_figure(&r.cmd) {
            if self.print_shot.as_ref().is_some_and(|s| s.id == id) {
                crate::figure_view::ask_page(ui.ctx(), id);
            }
        } else {
            ana_menu::print_look(&mut self.print_shot, ui, id);
        }
        if plot {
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
                self.print_page(ui.ctx(), id);
                return;
            }
            // 描けない結果は、下の表を写す
            ana_menu::print_look(&mut self.print_shot, ui, id);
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
                        out.get::<SpotOut>(ui, ("spot", id, "now"), r.gen)
                            .as_deref(),
                        prev.and_then(|p| p.get::<SpotOut>(ui, ("spot", id, "prev"), r.gen))
                            .as_deref(),
                        &sys,
                        &mut cfg.fig,
                    );
                } else if cfg.view == View::Json {
                    // 文字列は結果が変わったときだけ作る。大きい結果は頭だけ見せる（全文はコピー・保存で）
                    let at_id = egui::Id::unique(("res-json", id));
                    let at = (self.d.rev, cgen);
                    let t = match ui
                        .data(|d| d.get_temp::<((u64, u64), std::sync::Arc<String>)>(at_id))
                    {
                        Some((r, t)) if r == at => t,
                        _ => {
                            let s = lensbench_gui_model::results::sheet::json_text(shown);
                            let t = std::sync::Arc::new(s);
                            ui.data_mut(|d| d.insert_temp(at_id, (at, t.clone())));
                            t
                        }
                    };
                    ui.add(
                        egui::TextEdit::multiline(&mut t.as_str())
                            .code_editor()
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    json_view::show(ui, (id, key), &r.cmd, shown);
                }
            });
    }
}

/// 図のために足したスポットの点は、写し・保存・表に入れない（設定で点を頼んだときは入れる）
fn strips_points(cfg: &AnaCfg) -> bool {
    let asked = |p: &String| p == "true" || p == "1";
    cfg.cmd == "spot" && cfg.view != View::Json && !cfg.args.get("points").is_some_and(asked)
}

/// 自分の結果 mine に、比べる相手（名前 name）の結果の値と差を並べた JSON
fn merge(cfg: &AnaCfg, mine: &Value, theirs: &Value, name: &str) -> Value {
    let axes = lensbench_engine::analyses()
        .get(&cfg.cmd)
        .map_or(&[][..], |d| d.axes());
    let bare = strips_points(cfg).then(|| without_points(theirs));
    lensbench_analysis::compare::merge(mine, bare.as_ref().unwrap_or(theirs), name, axes)
}

impl Core {
    /// 比べる相手の文書と名前（いなければ無しと空）
    fn compare_name(&self) -> (Option<u64>, String) {
        let vs = self.compare_doc();
        let name = vs.and_then(|o| self.compared_label(o));
        (vs, name.unwrap_or_default())
    }

    /// 写す・保存する結果（画面の表・JSON と同じ中身）。無ければ Null
    pub(super) fn export_value(&self, id: u64, cfg: &AnaCfg) -> Value {
        let r = self.d.results.get(&id).filter(|r| r.cmd == cfg.cmd);
        let Some((r, v)) = r.and_then(|r| Some((r, r.value.as_ref()?))) else {
            return Value::Null;
        };
        let mine = if strips_points(cfg) {
            without_points(v)
        } else {
            v.clone()
        };
        let (vs, name) = self.compare_name();
        let theirs = vs
            .and_then(|o| r.cmp.as_ref().filter(|c| c.doc == o))
            .and_then(|c| c.value.as_ref());
        match theirs {
            Some(t) => merge(cfg, &mine, t, &name),
            None => mine,
        }
    }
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

/// パネル id の解析の進み具合の文（Web 版はパネルが分からないので、文書 w で回している解析のもの）
fn progress_text(w: &crate::worker::Worker, id: u64) -> Option<String> {
    crate::worker::progress::analysis(w)
        .into_iter()
        .rfind(|p| p.id.is_none_or(|i| i == id))
        .map(|p| p.text())
}
