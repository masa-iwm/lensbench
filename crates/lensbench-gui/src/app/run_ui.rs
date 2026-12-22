//! 「実行」のパネル: 最適化・差し替え探索・ズーム軌跡・公差・熱の構成・非順次の追跡・迷光の PST・ゴーストを同じ 5 段（設定・実行・進み・結果・文書に
//! 反映か戻す。熱の構成は書き出し、解析はボードに足す）で出す。どの種類を出すかはパネルが持ち（[`Kind::Run`]）、上の札で切り替える。履歴は文書ごとに 1 つで、種類によらず
//! 並べ、選ぶとその種類に替わる

use super::*;
use crate::run_data::{Run, RunResult, Runs};
use crate::{
    optim_panel as op, swap_panel as sp, thermal_panel as hp, tol_panel as tp, zoom_panel as zp,
};
use lensbench_docedit::runs::{compare, metric_label, plan_text, Pair, Progress, RunState};

/// 履歴を横に並べる幅（これより狭いパネルでは上にたたんで出す）
const WIDE: f32 = 620.0;

/// 進みの割合の文字（残りの見込みつき）。secs は始めてからの時間
fn progress_text(k: RunKind, p: &Progress, params: &Value, secs: f64) -> String {
    let t = p.text(k, params);
    match p.fraction() {
        // 始めのうちは見込みが大きく外れるので出さない
        Some(f) if f > 0.02 && f < 1.0 && secs > 2.0 => {
            let left = secs * (1.0 - f) / f;
            format!("{t} {}", trf("({} s left)", &[&format!("{left:.0}")]))
        }
        _ => t,
    }
}

/// パネルの上の段: 種類の札、回す・止める、設定の保存と読み込み。ready は今の設定で回せるか（回せなければ理由）
pub(crate) fn head(
    ui: &mut Ui,
    k: &mut RunKind,
    ready: Result<(), &str>,
    running: bool,
) -> Vec<RunAct> {
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for x in RunKind::ALL {
            ui.selectable_value(k, x, tr(x.label()));
        }
    });
    let k = *k;
    ui.horizontal_wrapped(|ui| {
        if running {
            if k.stoppable() && ui.button(tr("■ Stop (F9)")).clicked() {
                acts.push(RunAct::Stop(k));
            }
            ui.spinner();
        } else {
            let run = RichText::new(tr("▶ Run (F9)")).strong();
            if ui
                .add_enabled(ready.is_ok(), egui::Button::new(run))
                .on_disabled_hover_text(ready.err().unwrap_or_default())
                .clicked()
            {
                acts.push(RunAct::Start(k));
            }
            if k == RunKind::Swap
                && ui
                    .add_enabled(ready.is_ok(), egui::Button::new(tr("Count sets")))
                    .clicked()
            {
                acts.push(RunAct::Count);
            }
        }
        ui.add_enabled_ui(!running, |ui| {
            if ui.button(tr("Save settings…")).clicked() {
                acts.push(RunAct::Save(k));
            }
            if ui.button(tr("Load settings…")).clicked() {
                acts.push(RunAct::Load(k));
            }
        });
    });
    // 押せない理由を下にも出す
    if let Err(e) = ready {
        if !running {
            ui.label(
                RichText::new(format!("⚠ {e}"))
                    .small()
                    .color(theme::warn(ui.visuals())),
            );
        }
    }
    acts
}

fn secs_text(s: f64) -> String {
    trf("{} s", &[&format!("{s:.1}")])
}

/// 表の数（6 桁）か文字
fn cell_text(v: &Option<Value>) -> String {
    match v {
        None => "—".into(),
        Some(Value::Number(n)) => n
            .as_f64()
            .map_or_else(|| n.to_string(), |x| lensbench_core::text::fmt_sig(x, 6)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "—".into(),
        Some(v) => v.to_string(),
    }
}

/// 履歴の一覧（新しい順）。shown は見ている実行
fn history(ui: &mut Ui, runs: &Runs, shown: Option<u64>, versus: Option<u64>) -> Vec<RunAct> {
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    for r in runs.list().iter().rev() {
        ui.push_id(r.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                let me = shown == Some(r.id);
                let name = format!("#{} {}", r.id, tr(r.kind.label()));
                if ui.selectable_label(me, name).clicked() {
                    acts.push(RunAct::Show(r.id));
                }
                if r.running() {
                    ui.spinner();
                    return;
                }
                if !me && !r.check {
                    let on = versus == Some(r.id);
                    if ui
                        .add(egui::Button::selectable(on, tr("Compare")).small())
                        .on_hover_text(tr("Compare this run with the shown one"))
                        .clicked()
                    {
                        acts.push(RunAct::Compare((!on).then_some(r.id)));
                    }
                }
                if ui
                    .small_button("✖")
                    .on_hover_text(tr("Remove from the history"))
                    .clicked()
                {
                    acts.push(RunAct::Remove(r.id));
                }
            });
            ui.horizontal_wrapped(|ui| run_mark(ui, r, weak));
        });
    }
    if runs.list().iter().any(|r| !r.running())
        && ui
            .button(tr("Clear the history"))
            .on_hover_text(tr(
                "Removes the finished runs (applied runs stay so that they can be reverted)",
            ))
            .clicked()
    {
        acts.push(RunAct::Clear);
    }
    acts
}

/// 履歴の行の、状態と一番大事な数
fn run_mark(ui: &mut Ui, r: &Run, weak: Color32) {
    let mut t: Vec<String> = Vec::new();
    match &r.state {
        RunState::Running => return,
        RunState::Failed(e) => {
            ui.label(
                RichText::new(tr("Error"))
                    .small()
                    .color(theme::error(ui.visuals())),
            )
            .on_hover_text(lensbench_core::i18n::tr(e));
        }
        RunState::Stopped => t.push(tr("Stopped").into()),
        RunState::Done => {}
    }
    if let Some((n, x, u)) = r.summary.metrics.first() {
        let v = lensbench_core::text::fmt_sig(*x, 4);
        t.push(format!("{} {v} {u}", metric_label(n)).trim_end().into());
    }
    if let Some(s) = r.secs {
        t.push(secs_text(s));
    }
    ui.label(RichText::new(t.join(" · ")).small().color(weak));
    if r.applied.is_some() {
        ui.label(
            RichText::new(tr("Applied"))
                .small()
                .color(theme::ok(ui.visuals())),
        );
    }
}

/// 比べる表: 要の数・求めた値・違う設定
fn versus_ui(ui: &mut Ui, a: &Run, b: &Run) {
    let c = compare(a, b);
    let weak = theme::weak_text(ui.visuals());
    let head = |r: &Run| format!("#{} {}", r.id, tr(r.kind.label()));
    egui::ScrollArea::horizontal()
        .id_salt("run_versus_h")
        .show(ui, |ui| {
            egui::Grid::new("run_versus").striped(true).show(ui, |ui| {
                for h in ["".to_string(), head(a), head(b), tr("Difference").into()] {
                    ui.label(RichText::new(h).small().color(weak));
                }
                ui.end_row();
                let parts: [(&str, &[Pair]); 3] = [
                    (tr("Result"), &c.metrics),
                    (tr("Solved values"), &c.values),
                    (tr("Settings that differ"), &c.settings),
                ];
                for (title, rows) in parts {
                    if rows.is_empty() {
                        continue;
                    }
                    ui.strong(title);
                    ui.end_row();
                    for (n, x, y) in rows {
                        ui.label(n);
                        ui.monospace(cell_text(x));
                        ui.monospace(cell_text(y));
                        let num = |v: &Option<Value>| v.as_ref().and_then(Value::as_f64);
                        let d = match (num(x), num(y)) {
                            (Some(x), Some(y)) => lensbench_core::text::fmt_sig(y - x, 4),
                            _ => String::new(),
                        };
                        ui.monospace(d);
                        ui.end_row();
                    }
                }
            });
        });
}

/// 見ている実行 r の反映・戻す・設定
fn apply_ui(ui: &mut Ui, runs: &Runs, r: &Run) -> Vec<RunAct> {
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        let done = r.result.result.is_some();
        if r.kind == RunKind::Optimize
            && ui
                .add_enabled(done, egui::Button::new(tr("Apply to system")))
                .on_hover_text(tr(
                    "Apply the optimized values to the open system (combination)",
                ))
                .clicked()
        {
            acts.push(RunAct::Apply(r.id, None));
        }
        if r.kind == RunKind::Thermal
            && ui
                .add_enabled(done, egui::Button::new(tr("Export to .zmx…")))
                .on_hover_text(tr(
                    "Writes these configurations as a .zmx. The opened system is not changed",
                ))
                .clicked()
        {
            acts.push(RunAct::Export(r.id));
        }
        if r.kind.is_analysis()
            && ui
                .button(tr("Add to the board"))
                .on_hover_text(tr(
                    "Adds a card of this analysis with the settings of this run. The card follows the current system",
                ))
                .clicked()
        {
            acts.push(RunAct::Board(r.id));
        }
        if r.kind.applicable()
            && ui
                .add_enabled(
                    r.applied.is_some() && runs.last_applied(r.id),
                    egui::Button::new(tr("Undo apply")),
                )
                .on_hover_text(tr(
                    "Take the applied result back out of the system. Changes made after it stay",
                ))
                .clicked()
        {
            acts.push(RunAct::Revert(r.id));
        }
        if ui
            .button(tr("Use its settings"))
            .on_hover_text(tr(
                "Puts the settings of this run back into the fields below",
            ))
            .clicked()
        {
            acts.push(RunAct::UseSettings(r.id));
        }
        if r.applied.is_some() {
            ui.label(RichText::new(tr("Applied")).color(theme::ok(ui.visuals())));
        }
    });
    if let Some(n) = &r.note {
        ui.colored_label(theme::warn(ui.visuals()), n);
    }
    acts
}

impl Core {
    /// 「実行」のパネル。k は出している種類
    pub(super) fn run_ui(&mut self, ui: &mut Ui, id: u64, kind: &mut RunKind) {
        if self.d.sys.summary.is_none() {
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from a combination to run a calculation.",
            ));
            return;
        }
        let was = *kind;
        let ready = self.run_ready(was);
        let running = self.d.p.runs.running(was).is_some();
        if running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        let mut acts = head(
            ui,
            kind,
            ready.as_ref().map(|_| ()).map_err(String::as_str),
            running,
        );
        let k = *kind;
        if k != was {
            // 札で替えた: 上の段はもう前の種類で描いたので、次のフレームから
            ui.ctx().request_repaint();
            return;
        }
        if let (Ok(p), false) = (&ready, running) {
            self.plan_line(ui, k, p);
        }
        let shown = self.d.p.runs.shown(k).map(|r| r.id);
        let versus = self.d.p.runs.versus(k).map(|r| r.id);
        if !self.d.p.runs.is_empty() {
            let runs = &self.d.p.runs;
            if ui.available_width() >= WIDE {
                egui::Panel::left(("run_hist", id))
                    .resizable(true)
                    .default_size(230.0)
                    .show(ui, |ui| {
                        ui.strong(tr("Runs"));
                        egui::ScrollArea::vertical()
                            .id_salt("run_hist_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| acts.extend(history(ui, runs, shown, versus)));
                    });
            } else {
                egui::CollapsingHeader::new(trf("Runs ({})", &[&runs.list().len()]))
                    .id_salt(("run_hist", id))
                    .show(ui, |ui| acts.extend(history(ui, runs, shown, versus)));
            }
        }
        egui::ScrollArea::vertical()
            .id_salt(("run_scroll", id, k))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.run_result(ui, id, k, &mut acts);
                ui.separator();
                ui.add_enabled_ui(!running, |ui| {
                    if self.run_settings_ui(ui, k) {
                        acts.push(RunAct::Evaluate);
                    }
                });
            });
        if k == RunKind::Optimize {
            self.sync_var_names();
        }
        // 別の種類の実行を選んだら、その種類を出す
        for a in &acts {
            if let RunAct::Show(id) = a {
                if let Some(x) = self.d.p.runs.get(*id).map(|r| r.kind) {
                    *kind = x;
                }
            }
        }
        self.msgs.extend(acts.into_iter().map(Msg::Run));
    }

    /// 計算の量の見込みと、前に回したときの時間
    fn plan_line(&self, ui: &mut Ui, k: RunKind, params: &Value) {
        let last = (self.d.p.runs.list().iter().rev())
            .filter(|r| r.kind == k && !r.check && r.state == RunState::Done)
            .find_map(|r| r.secs);
        let mut t = plan_text(k, params);
        if let Some(s) = last {
            let last = trf("last run {}", &[&secs_text(s)]);
            t = if t.is_empty() {
                last
            } else {
                format!("{t} · {last}")
            };
        }
        let weak = theme::weak_text(ui.visuals());
        ui.label(RichText::new(t).small().color(weak));
    }

    /// 見ている実行の進み・誤り・結果と、比べる表
    fn run_result(&mut self, ui: &mut Ui, id: u64, k: RunKind, acts: &mut Vec<RunAct>) {
        let progress = self.run_progress(k);
        let p = &mut self.d.p;
        let Some(r) = p.runs.shown(k) else {
            return;
        };
        if r.running() {
            let secs = r.result.started.elapsed().as_secs_f64();
            match progress {
                Some(g) => {
                    let t = progress_text(k, &g, &r.params, secs);
                    if let Some(f) = g.fraction() {
                        ui.add(egui::ProgressBar::new(f as f32).text(t));
                    } else {
                        ui.label(t);
                    }
                    if g.history.len() > 1 {
                        op::history_plot(ui, &g.history);
                    }
                }
                None => {
                    ui.label(trf("Computing… {}", &[&secs_text(secs)]));
                }
            }
            return;
        }
        if let Some(e) = r.error() {
            ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e));
        }
        // 反映と比べる表は結果の表の上に（表は長く、低いパネルでは下が隠れる）
        if !r.check {
            acts.extend(apply_ui(ui, &p.runs, r));
        }
        if let Some(b) = p.runs.versus(k) {
            egui::CollapsingHeader::new(RichText::new(tr("Comparison")).strong())
                .id_salt("run_versus")
                .default_open(true)
                .show(ui, |ui| versus_ui(ui, r, b));
        }
        if let Some(t) = run_ana::no_result(r) {
            ui.label(t);
        }
        let title = format!("{} #{}", tr("Result"), r.id);
        if k.is_analysis() {
            if r.result.result.is_some() {
                let run = r.id;
                egui::CollapsingHeader::new(RichText::new(title).strong())
                    .id_salt("run_result")
                    .default_open(true)
                    .show(ui, |ui| self.run_ana_result(ui, id, run));
            }
            return;
        }
        if let Some(res) = &r.result.result {
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .id_salt("run_result")
                .default_open(true)
                .show(ui, |ui| match res {
                    RunResult::Optimize(x) => {
                        op::result_ui(ui, &mut p.opt, x, &r.params, r.result.unit)
                    }
                    RunResult::Swap(x) => {
                        let used = r.applied.as_ref().and_then(|a| a.row);
                        if let Some(i) = sp::result_ui(ui, x, &r.params, used) {
                            acts.push(RunAct::Apply(r.id, Some(i)));
                        }
                    }
                    RunResult::Zoom(x) => zp::result_ui(ui, x),
                    RunResult::Thermal(x) => hp::result_ui(ui, &mut p.thermal, x),
                    // 上で描いた
                    RunResult::Analysis(_) => {}
                    RunResult::Tolerance(x) => match tp::result(ui, &mut p.tol, x) {
                        Some(tp::Export::Json) => acts.push(RunAct::SaveResult(r.id)),
                        Some(tp::Export::Csv) => acts.push(RunAct::SaveCsv(r.id)),
                        None => {}
                    },
                });
        }
    }

    /// 種類 k の設定の欄。「評価」を押したら true
    fn run_settings_ui(&mut self, ui: &mut Ui, k: RunKind) -> bool {
        let sys = self.param_sys();
        let units = self.d.sys.ld_units.iter().map(|u| u.name.clone()).collect();
        let cands = op::Cands {
            units,
            // 補償子は系の中で動かすだけ（組合せに当てない）ので、公差では面の値の種類を絞らない
            combo: k == RunKind::Optimize,
            sys: sys.clone(),
            rows: &self.d.sys.ld_rows,
        };
        match k {
            RunKind::Optimize => {
                let p = &mut self.d.p;
                let run = p.runs.shown(k).and_then(|r| match &r.result.result {
                    Some(RunResult::Optimize(x)) => Some((&**x, &r.params)),
                    _ => None,
                });
                return op::settings(ui, &mut p.opt, &cands, run);
            }
            RunKind::Swap => {
                let mut c = sp::doc_project(self.d.doc.truth_ref()).1;
                c.sys = sys;
                sp::settings(ui, &mut self.d.p.swap, &c);
            }
            RunKind::Zoom => {
                let c = self.zoom_cands();
                zp::settings(ui, &mut self.d.p.zoom, &c, &sys);
            }
            RunKind::Tolerance => tp::settings(ui, &mut self.d.p.tol, &cands),
            RunKind::Thermal => hp::settings(ui, &mut self.d.p.thermal),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => self.run_ana_settings(ui, k),
        }
        false
    }

    /// 下の行に出す、回っている実行の進みと止めるボタン。置いた幅の分だけ左の文が縮む
    pub(super) fn run_status(&mut self, ui: &mut Ui) {
        for k in RunKind::ALL {
            let Some(r) = self.d.p.runs.running(k) else {
                continue;
            };
            let secs = r.result.started.elapsed().as_secs_f64();
            let t = match self.run_progress(k) {
                Some(g) => progress_text(k, &g, &r.params, secs),
                None => secs_text(secs),
            };
            let t = format!("{}: {t}", tr(k.label()));
            if ui
                .add(egui::Label::new(t).sense(egui::Sense::click()))
                .on_hover_text(tr("Click to show the Run panel"))
                .clicked()
            {
                self.msgs.push(Msg::FocusKind(Kind::Run(k)));
            }
            if k.stoppable()
                && ui
                    .small_button(tr("Stop"))
                    .on_hover_text(trf("Stop: {}", &[&tr(k.label())]))
                    .clicked()
            {
                self.msgs.push(Msg::Run(RunAct::Stop(k)));
            }
        }
    }
}
