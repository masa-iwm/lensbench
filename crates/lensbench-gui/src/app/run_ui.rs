//! 実行のカード（結果のボード）: 見ている実行の進み・誤り・結果、別の実行との比べ（適用・書き出しなどの道具は題の行、
//! [`super::run_head`]）。種類ごとに
//! 1 枚で、どの種類も同じ形。履歴の一覧（上の帯の引き出し、[`super::run_set`]）と下の行の進みもここ

use super::*;
use crate::run_data::{
    heads, incomplete, no_result, unapplied, unapplied_text, Run, RunResult, Runs,
};
use crate::{optim_panel as op, run_out_ui, thermal_panel as hp, tol_panel as tp};
use lensbench_docedit::runs::RunState;
use lensbench_gui_model::run_out::{self, mark_text, progress_text, secs_text, versus};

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
            ui.horizontal_wrapped(|ui| run_mark(ui, runs, r, weak));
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
fn run_mark(ui: &mut Ui, runs: &Runs, r: &Run, weak: Color32) {
    if r.running() {
        return;
    }
    if let RunState::Failed(e) = &r.state {
        ui.label(
            RichText::new(tr("Error"))
                .small()
                .color(theme::error(ui.visuals())),
        )
        .on_hover_text(lensbench_core::i18n::tr(e));
    }
    ui.label(RichText::new(mark_text(r)).small().color(weak));
    if let Some(t) = incomplete(r) {
        ui.label(RichText::new(t).small().color(theme::warn(ui.visuals())));
    }
    applied_mark(ui, runs, r.id);
}

/// 「適用済み」の印（後の反映が置き換えたものは、置き換えた実行の番号）
pub(super) fn applied_mark(ui: &mut Ui, runs: &Runs, id: u64) {
    if let Some((t, on)) = runs.applied_text(id) {
        let ink = match on {
            true => theme::ok(ui.visuals()),
            false => theme::weak_text(ui.visuals()),
        };
        ui.label(RichText::new(t).small().color(ink));
    }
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
        let changed = k == RunKind::Swap && self.swap_changed(ui);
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
        for t in heads(r) {
            ui.colored_label(theme::warn(ui.visuals()), t);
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
                        run_out_ui::show(ui, &[run_out::opt::history(&g.history, (1.0, ""))]);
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
        if let Some(n) = &r.note {
            ui.colored_label(theme::warn(ui.visuals()), n);
        }
        if let Some(o) = r.outdated.filter(|_| r.result.result.is_some()) {
            ui.colored_label(theme::warn(ui.visuals()), o.text());
        }
        if unapplied(r) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::warn(ui.visuals()), unapplied_text());
                let put = ui.button(tr("Apply"));
                if put.accessible_name(tr("Apply this result")).clicked() {
                    acts.push(RunAct::Apply(r.id, None));
                }
            });
        }
        // 比べる表は結果の表の上に（表は長く、低いパネルでは下が隠れる）
        if let Some(b) = p.runs.versus(k) {
            egui::CollapsingHeader::new(RichText::new(tr("Comparison")).strong())
                .id_salt("run_versus")
                .default_open(true)
                .show(ui, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("run_versus_h")
                        .show(ui, |ui| run_out_ui::show(ui, &versus(r, b)));
                });
        }
        if let Some(t) = no_result(r) {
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
                let parts = run_out::swap::parts(x, &r.params, used, changed);
                if let Some(i) = run_out_ui::show(ui, &parts) {
                    acts.push(RunAct::Apply(r.id, Some(i)));
                }
            }
            Some(RunResult::Zoom(x)) => {
                run_out_ui::show(ui, &run_out::zoom::parts(x));
            }
            Some(RunResult::FocusCurve(x)) => {
                run_out_ui::show(ui, &run_out::focus::parts(x, r.result.unit));
            }
            Some(RunResult::Thermal(x)) => hp::result_ui(ui, &mut p.run_sheets.thermal, x),
            Some(RunResult::Tolerance(x)) => tp::result(ui, &mut p.tol_view, x),
            // 解析とスクリプトは上で描いた
            Some(RunResult::Analysis(_)) | None => {}
            #[cfg(not(target_arch = "wasm32"))]
            Some(RunResult::Script(_)) => {}
        }
    }

    /// 見ている差し替え探索を始めてから系が変わっていて、組を入れられないか（文書か履歴が変わったときだけ比べ直す）
    fn swap_changed(&self, ui: &Ui) -> bool {
        use std::hash::{Hash, Hasher};
        let (runs, doc) = (&self.d.p.runs, &self.d.doc);
        let Some(id) = runs.shown(RunKind::Swap).map(|r| r.id) else {
            return false;
        };
        let now = doc.truth_ref();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (id, std::ptr::from_ref(now), doc.rev, runs.rev()).hash(&mut h);
        *crate::figures::memo(
            ui,
            super::run_ana::RUN_ID + RunKind::Swap as u64,
            "swap_changed",
            h.finish(),
            || lensbench_gui_model::run_apply::swap::changed(runs, id, now),
        )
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
                let r = lensbench_gui_model::script::lock(live);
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
            if ui
                .small_button(tr("Stop"))
                .on_hover_text(trf("Stop: {}", &[&tr(k.label())]))
                .clicked()
            {
                self.msgs.push(Msg::Run(RunAct::Stop(k)));
            }
        }
    }
}
