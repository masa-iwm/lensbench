//! 実行のカード（結果のボード）: 見ている実行の進み・誤り・結果、文書への適用と取り消し、別の実行との比べ。種類ごとに
//! 1 枚で、どの種類も同じ形。履歴の一覧（上の帯の引き出し、[`super::run_set`]）と下の行の進みもここ

use super::*;
use crate::run_data::{Run, RunResult, Runs};
use crate::{
    optim_panel as op, swap_panel as sp, thermal_panel as hp, tol_panel as tp, zoom_panel as zp,
};
use lensbench_docedit::runs::{compare, metric_label, Pair, Progress, RunState};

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

/// 秒の文字
pub(super) fn secs_text(s: f64) -> String {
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

/// 履歴の一覧（新しい順）。行を押すとその種類のカードに出し、「比べる」は同じ種類の見ている実行と比べる
pub(super) fn history(ui: &mut Ui, runs: &Runs, f: impl Fn(RunKind) -> bool) -> Vec<RunAct> {
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    for r in runs.list().iter().rev().filter(|r| f(r.kind)) {
        ui.push_id(r.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                let me = runs.shown(r.kind).is_some_and(|s| s.id == r.id);
                let name = r.title();
                if ui.selectable_label(me, name).clicked() {
                    acts.push(RunAct::Show(r.id));
                }
                if r.running() {
                    ui.spinner();
                    return;
                }
                if !me && !r.check {
                    let on = runs.versus(r.kind).is_some_and(|v| v.id == r.id);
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
    if runs.list().iter().any(|r| f(r.kind) && !r.running())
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
    egui::ScrollArea::horizontal()
        .id_salt("run_versus_h")
        .show(ui, |ui| {
            egui::Grid::new("run_versus").striped(true).show(ui, |ui| {
                for h in [
                    "".to_string(),
                    a.title(),
                    b.title(),
                    tr("Difference").into(),
                ] {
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
        // 差し替えは結果の行の「入れる」で
        let tip = match r.kind {
            RunKind::Optimize => Some(tr("Put the optimized values into the system")),
            RunKind::Zoom => Some(tr("Put the solved values into the states of the system")),
            _ => None,
        };
        if tip.is_some_and(|tip| {
            ui.add_enabled(done, egui::Button::new(tr("Apply")))
                .on_hover_text(tip)
                .clicked()
        }) {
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
        // 開いた束の設定（フォルダー）は分からない
        let known = r.params["opened"].is_null();
        if known && ui
            .button(tr("Use its settings"))
            .on_hover_text(tr(
                "Puts the settings of this run back into the settings and tables",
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
    /// 種類 k の実行のカードの中身
    pub(super) fn run_card_ui(&mut self, ui: &mut Ui, id: u64, k: RunKind) {
        if self.d.p.runs.running(k).is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        }
        let mut acts = Vec::new();
        self.run_result(ui, id, k, &mut acts);
        self.msgs.extend(acts.into_iter().map(Msg::Run));
    }

    /// 見ている実行の進み・誤り・結果と、比べる表
    fn run_result(&mut self, ui: &mut Ui, id: u64, k: RunKind, acts: &mut Vec<RunAct>) {
        let progress = self.run_progress(k);
        let p = &mut self.d.p;
        let Some(r) = p.runs.shown(k) else {
            // 別の窓に出したまま履歴を消した
            ui.weak(tr("No runs yet"));
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if r.running() && k == RunKind::Script {
            let run = r.id;
            return self.script_card(ui, id, run);
        }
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
        if k.is_analysis() {
            if r.result.result.is_some() {
                let run = r.id;
                self.run_ana_result(ui, id, run);
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if k == RunKind::Script {
            let run = r.id;
            return self.script_card(ui, id, run);
        }
        match &r.result.result {
            Some(RunResult::Optimize(x)) => {
                op::result_ui(ui, &mut p.opt, x, &r.params, r.result.unit);
            }
            Some(RunResult::Swap(x)) => {
                let used = r.applied.as_ref().and_then(|a| a.row);
                if let Some(i) = sp::result_ui(ui, x, &r.params, used) {
                    acts.push(RunAct::Apply(r.id, Some(i)));
                }
            }
            Some(RunResult::Zoom(x)) => zp::result_ui(ui, x),
            Some(RunResult::Thermal(x)) => hp::result_ui(ui, &mut p.thermal, x),
            Some(RunResult::Tolerance(x)) => match tp::result(ui, &mut p.tol, x) {
                Some(tp::Export::Json) => acts.push(RunAct::SaveResult(r.id)),
                Some(tp::Export::Csv) => acts.push(RunAct::SaveCsv(r.id)),
                None => {}
            },
            // 解析とスクリプトは上で描いた
            Some(RunResult::Analysis(_)) | None => {}
            #[cfg(not(target_arch = "wasm32"))]
            Some(RunResult::Script(_)) => {}
        }
    }

    /// 実行のカードの題（見ている実行の番号つき）
    pub(super) fn run_title(&self, k: RunKind) -> String {
        match self.d.p.runs.shown(k) {
            Some(r) if k == RunKind::Script => r.title(),
            Some(r) => format!("{} #{}", tr(k.label()), r.id),
            None => tr(k.label()).to_string(),
        }
    }

    /// 下の行に出す、回っている実行の進みと止めるボタン。置いた幅の分だけ左の文が縮む
    pub(super) fn run_status(&mut self, ui: &mut Ui) {
        // スクリプトは窓で 1 本なので、どのタブでも出す
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(live) = self.p.scripts.live().filter(|_| self.p.scripts.running()) {
            let (name, p) = {
                let r = crate::scripts::lock(live);
                (r.script.clone(), r.progress.clone().unwrap_or_default())
            };
            let part =
                p.0.map(|f| format!(" {:.0} %", f * 100.0))
                    .unwrap_or_default();
            let t = format!("{name}:{part} {} {}", p.1, secs_text(self.p.scripts.secs()));
            if ui
                .add(egui::Label::new(t).sense(egui::Sense::click()))
                .on_hover_text(tr("Click to show the card of this run"))
                .clicked()
            {
                self.msgs.push(Msg::Run(RunAct::ShowScript));
            }
            if ui
                .small_button(tr("Stop"))
                .on_hover_text(trf("Stop: {}", &[&name]))
                .clicked()
            {
                self.msgs.push(Msg::Run(RunAct::Stop(RunKind::Script)));
            }
        }
        for k in RunKind::ALL {
            let Some(r) = self.d.p.runs.running(k).filter(|_| k != RunKind::Script) else {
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
                .on_hover_text(tr("Click to show the run settings"))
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
