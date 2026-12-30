//! 実行の設定: 右の設定の欄（種類・回せない理由・設定）、表の区画の表（変数・メリット関数・公差）、上の帯の実行のボタンと
//! 履歴の引き出し。種類は文書に 1 つ（[`DocPanels::run_kind`]）で、どこで替えても同じ種類になる

use super::*;
use crate::{
    focus_panel as fp,
    run_data::{auto_apply_label, RunResult},
    zoom_panel as zp,
};
use crate::{optim_panel as op, swap_panel as sp, thermal_panel as hp, tol_panel as tp};
use lensbench_docedit::runs::RunTable;
use lensbench_gui_kit::widgets::menu;
use lensbench_gui_model::run_out::{opt::term_vals, plan_line};
use lensbench_gui_model::run_set::{
    opt::sheets::{Cands, StateList},
    swap::doc::doc_project,
};

/// 種類を選ぶ欄。替えたら新しい種類
fn kind_combo(
    ui: &mut Ui,
    id: &str,
    now: RunKind,
    kinds: impl Iterator<Item = RunKind>,
) -> Option<RunKind> {
    let mut k = now;
    egui::ComboBox::from_id_salt(id)
        .selected_text(tr(now.label()))
        .show_ui(ui, |ui| {
            for x in kinds {
                ui.selectable_value(&mut k, x, tr(x.label()));
            }
        })
        .response
        .accessible_name(tr("Run type"));
    (k != now).then_some(k)
}

impl Core {
    /// 右の設定の、今の種類の実行の欄
    pub(super) fn run_set_ui(&mut self, ui: &mut Ui) {
        let k = self.d.p.run_kind;
        // スクリプトは系を開いていなくても流せる
        let need = k != RunKind::Script && self.d.sys.summary.is_none();
        let ready = self.run_ready(k);
        let running = self.run_busy(k);
        ui.horizontal_wrapped(|ui| {
            if let Some(k) = kind_combo(ui, "run_kind", k, lensbench_gui_model::menu::run_kinds()) {
                self.msgs.push(Msg::FocusKind(Kind::Run(k)));
            }
            if k == RunKind::Swap
                && ui
                    .add_enabled(
                        ready.is_ok() && !running,
                        egui::Button::new(tr("Count sets")),
                    )
                    .clicked()
            {
                self.msgs.push(Msg::Run(RunAct::Count));
            }
            let more = menu::menu_button(ui, "…", |ui| {
                let mut item = |ui: &mut Ui, on: bool, name: &str, a: RunAct| {
                    if ui.add_enabled(on, egui::Button::new(name)).clicked() {
                        self.msgs.push(Msg::Run(a));
                        ui.close();
                    }
                };
                item(ui, true, tr("Save settings…"), RunAct::Save(k));
                item(ui, !running, tr("Load settings…"), RunAct::Load(k));
            });
            more.response.accessible_name(tr("More run commands"));
        });
        if need {
            self.no_system_note(ui);
            return;
        }
        match &ready {
            Ok(p) => self.plan_line(ui, k, p),
            Err(e) => {
                let t = RichText::new(format!("⚠ {e}")).small();
                ui.label(t.color(theme::warn(ui.visuals())));
            }
        }
        if !k.tables().is_empty() {
            ui.horizontal_wrapped(|ui| {
                for t in k.tables() {
                    if ui
                        .button(trf("Table: {}", &[&tr(t.label())]))
                        .on_hover_text(tr("Show this table in the table area"))
                        .clicked()
                    {
                        self.msgs.push(Msg::FocusKind(Kind::RunTable(*t)));
                    }
                }
            });
        }
        ui.separator();
        let states = [&self.d.p.opt, &self.d.p.tol.opt].map(|o| o.states().to_string());
        ui.add_enabled_ui(!running, |ui| match k {
            RunKind::Optimize => {
                op::settings(ui, &mut self.d.p.opt);
                let (name, tip) = auto_apply_label();
                ui.checkbox(&mut self.s.auto_apply, name).on_hover_text(tip);
            }
            RunKind::Swap => sp::settings(ui, &mut self.d.p.swap),
            RunKind::Zoom => zp::settings(ui, &mut self.d.p.zoom),
            RunKind::FocusCurve => {
                let truth = self.d.core.doc.truth_ref();
                fp::settings(ui, &mut self.d.p.focus, truth);
            }
            RunKind::Tolerance => tp::settings(ui, &mut self.d.p.tol),
            RunKind::Thermal => hp::settings(ui, &mut self.d.p.thermal),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => self.run_ana_settings(ui, k),
            #[cfg(not(target_arch = "wasm32"))]
            RunKind::Script => self.script_settings(ui),
            #[cfg(target_arch = "wasm32")]
            RunKind::Script => {
                ui.label(tr("Scripts run only in the desktop app"));
            }
        });
        // 並べる状態を書き換えたら、変数・項の状態の番号を付いて行かせる
        let truth = self.d.core.doc.truth_ref();
        let all = || -> Vec<String> { truth.states.iter().map(|s| s.name.clone()).collect() };
        for (o, was) in [&mut self.d.p.opt, &mut self.d.p.tol.opt]
            .into_iter()
            .zip(&states)
        {
            if o.states() != was {
                o.follow_states(was, &all());
            }
        }
    }

    /// 系を開いていなければその旨を出して true
    fn no_system_note(&self, ui: &mut Ui) -> bool {
        let none = self.d.sys.summary.is_none();
        if none && !self.opening_ui(ui) {
            ui.add_space(8.0);
            ui.label(tr("Open or build a system to run a calculation."));
        }
        none
    }

    /// 計算の量の見込みと、前に回したときの時間
    fn plan_line(&self, ui: &mut Ui, k: RunKind, params: &Value) {
        // 出す物が無くても 1 行を取る（欄を決めた値で行が増えると、押したボタンが動いて外れる）
        let t = plan_line(&self.d.p.runs, k, params);
        ui.label(
            RichText::new(if t.is_empty() { " " } else { &t })
                .small()
                .weak(),
        );
    }

    /// 表の区画の、実行の設定の表 t
    pub(super) fn run_table_ui(&mut self, ui: &mut Ui, t: RunTable) {
        if self.no_system_note(ui) {
            return;
        }
        let k = t.kind_for(self.d.p.run_kind);
        let mut pick = None;
        // 表の頭: どの実行の表か（ほかの種類も持つ表なら選べる）
        let mut head = |ui: &mut Ui| {
            if t.kinds().count() > 1 {
                pick = kind_combo(ui, "run_table_kind", k, t.kinds());
            }
        };
        let running = self.d.p.runs.running(k).is_some();
        let sys = self.param_sys();
        let cands = Cands {
            // 補償子は系の中で動かすだけ（文書に当てない）ので、公差では面の値の種類を絞らない
            combo: k == RunKind::Optimize,
            sys: sys.clone(),
            rows: &self.d.core.sys.ld_rows,
            ld_units: &self.d.core.sys.ld_units,
        };
        let swap_cands = (k == RunKind::Swap && t == RunTable::Variables).then(|| {
            let mut c = doc_project(self.d.doc.truth_ref()).1;
            c.sys = sys.clone();
            c
        });
        let zoom_cands = self.zoom_cands();
        let truth = self.d.core.doc.truth_ref();
        let p = &mut self.d.p;
        let mut eval = false;
        let mut fill = false;
        let area = egui::ScrollArea::vertical()
            .id_salt(("run_table", t, k))
            .auto_shrink([false, false]);
        let margin = super::frame_ui::PANE_MARGIN.rightf();
        lensbench_gui_kit::widgets::scroll_beside(ui, margin, area, |ui| {
            ui.add_enabled_ui(!running, |ui| match (t, k) {
                    (RunTable::Tolerances, _) => tp::tables(ui, &mut p.tol, &mut p.run_sheets.tol, &cands),
                    (RunTable::Variables, RunKind::Swap) => {
                        ui.horizontal(&mut head);
                        if let Some(c) = &swap_cands {
                            sp::tables(ui, &mut p.swap, &mut p.run_sheets.swap, c);
                        }
                    }
                    (RunTable::Variables, RunKind::Zoom) => {
                        ui.horizontal(&mut head);
                        fill = zp::tables(ui, &mut p.zoom, &mut p.run_sheets.zoom, &zoom_cands, &sys, truth);
                    }
                    (RunTable::Variables, RunKind::FocusCurve) => {
                        ui.horizontal(&mut head);
                        fp::table(ui, &mut p.focus, &mut p.run_sheets.focus, &sys, truth);
                    }
                    (RunTable::Variables, RunKind::Tolerance) => {
                        let note = tr("For each trial, compensators are re-fitted on the merit function (focus gap, group shift, etc.).");
                        op::vars_ui(ui, &mut p.tol.opt, &mut p.run_sheets.tol.opt.vars, &cands, Some(note), &mut head);
                    }
                    (RunTable::Variables, _) => {
                        op::vars_ui(ui, &mut p.opt, &mut p.run_sheets.opt.vars, &cands, None, &mut head);
                    }
                    (RunTable::Merit, RunKind::Swap) => {
                        sp::terms_table(ui, &mut p.swap, &sys, &mut p.run_sheets.swap, &mut head);
                    }
                    (RunTable::Merit, RunKind::Tolerance) => {
                        let o = &mut p.tol.opt;
                        let states = StateList::Field(&mut o.set);
                        let st = &mut p.run_sheets.tol.opt.terms;
                        op::terms_ui(ui, "tol", (&mut o.terms, &sys, states), &mut o.new_term, st, None, &mut head);
                    }
                    (RunTable::Merit, _) => {
                        // 見ている実行の結果の値と寄与を列に出す
                        let run = p.runs.shown(k).and_then(|r| match &r.result.result {
                            Some(RunResult::Optimize(x)) => Some((&**x, &r.params)),
                            _ => None,
                        });
                        let vals = term_vals(&p.opt, run);
                        let o = &mut p.opt;
                        let states = StateList::Field(&mut o.set);
                        let st = &mut p.run_sheets.opt.terms;
                        let head = |ui: &mut Ui| {
                            head(ui);
                            eval = ui
                                .button(tr("Evaluate"))
                                .on_hover_text(tr(
                                    "Compute the merit function and the value of each term for the current system without changing it",
                                ))
                                .clicked();
                        };
                        op::terms_ui(ui, "opt", (&mut o.terms, &sys, states), &mut o.new_term, st, Some(&vals), head);
                    }
                });
        });
        self.sync_var_names(k, false);
        if fill {
            self.ask_zoom_fill();
        }
        if eval {
            self.msgs.push(Msg::Run(RunAct::Evaluate));
        }
        if let Some(k) = pick {
            self.msgs.push(Msg::FocusKind(Kind::Run(k)));
            // 見ていた表のままにする
            self.msgs.push(Msg::FocusKind(Kind::RunTable(t)));
        }
    }

    /// 上の帯の実行のボタン（回っていれば止める）と、種類・履歴の引き出し。keep はこの後に置く物の幅で、名前を
    /// 書くとそれが残らないときは印とキーだけにする
    pub(super) fn run_button(&mut self, ui: &mut Ui, h: f32, keep: Option<f32>) {
        let k = self.d.p.run_kind;
        let running = self.run_busy(k);
        let on = k == RunKind::Script || self.d.sys.summary.is_some();
        let name = tr(k.label());
        let (text, on) = if running {
            (trf("■ Stop {} (F9)", &[&name]), true)
        } else {
            (trf("▶ {} (F9)", &[&name]), on)
        };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let w = ui
            .painter()
            .layout_no_wrap(text.clone(), font, Color32::WHITE)
            .size()
            .x;
        // 引き出しのボタンと、ボタンの余白・間
        let w = w + 60.0;
        let short = keep.is_some_and(|k| ui.available_width() - w < k);
        let shown = match (short, running) {
            (true, true) => "■ F9".to_string(),
            (true, false) => "▶ F9".to_string(),
            _ => text.clone(),
        };
        let size = egui::vec2(0.0, h);
        // 右から並べる帯でも、ボタン・引き出しの順に見えるように 1 組で置く
        let drawer = |c: &mut Core, ui: &mut Ui| {
            let b = ui
                .add(egui::Button::new("▼").min_size(size))
                .on_hover_text(tr("Choose what to run and see the earlier runs"))
                .accessible_name(tr("Runs"));
            egui::Popup::menu(&b)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(260.0);
                    ui.set_max_width(420.0);
                    menu::scroll(ui, |ui| c.runs_drawer(ui));
                });
        };
        let button = |c: &mut Core, ui: &mut Ui| {
            let b = ui
                .add_enabled(on, egui::Button::new(shown).min_size(size))
                .on_hover_text(format!("{text}\n{}", tr(
                    "Runs with the settings in the right area. If something is missing, shows the settings",
                )))
                .accessible_name(&text);
            if b.clicked() {
                c.msgs.push(Msg::Run(RunAct::Toggle));
            }
        };
        if ui.layout().prefer_right_to_left() {
            drawer(self, ui);
            button(self, ui);
        } else {
            button(self, ui);
            drawer(self, ui);
        }
    }

    /// 引き出しの中: 種類と、履歴
    fn runs_drawer(&mut self, ui: &mut Ui) {
        let now = self.d.p.run_kind;
        ui.label(RichText::new(tr("Run type")).small().weak());
        for k in lensbench_gui_model::menu::run_kinds() {
            if ui.selectable_label(k == now, tr(k.label())).clicked() {
                self.msgs.push(Msg::FocusKind(Kind::Run(k)));
                ui.close();
            }
        }
        ui.separator();
        self.runs_list(ui, |_| true);
    }

    /// 実行の履歴のうち、f の種類の分
    pub(super) fn runs_list(&mut self, ui: &mut Ui, f: impl Fn(RunKind) -> bool) {
        let runs = &self.d.p.runs;
        let n = runs.list().iter().filter(|r| f(r.kind)).count();
        if n == 0 {
            ui.weak(tr("No runs yet"));
            return;
        }
        ui.label(RichText::new(trf("Runs ({})", &[&n])).small().weak());
        let acts = run_ui::history(ui, runs, f);
        self.msgs.extend(acts.into_iter().map(Msg::Run));
    }
}
