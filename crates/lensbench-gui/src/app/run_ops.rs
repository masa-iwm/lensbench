//! 実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成・解析）の操作を当てる: 回す・止める・結果を受ける・文書に反映する・戻す・
//! 履歴。状態と履歴の持ち方は画面に依らない [`lensbench_docedit::runs`]、描くのは [`super::run_ui`]

use super::*;
use crate::run_data::{applies_itself, finished, trim, RunAct, RunResult};
use lensbench_docedit::runs::{Base, Progress, RunKind};
use lensbench_docedit::selection::Pick;
use lensbench_gui_model::run_apply::opt::{problem_states, result_glass_configs};
use lensbench_gui_model::run_apply::opt_states::{self, state_values, StateValues};
use lensbench_gui_model::run_set::sets::settings_label;

/// 設定のファイルを選ぶ窓の名前
fn load_id(k: RunKind) -> String {
    format!("run-load-{}", k.name())
}

/// 反映の結果
pub(super) enum Put {
    /// 当てられなかった（理由は下の行に出した）
    Failed,
    /// 当てた
    Done,
    /// serve に頼んだ（返事で当たる）
    Asked,
}

impl App {
    /// 実行の操作（パネルを出す分はここで、ほかは [`Core::on_run`]）
    pub(super) fn on_run(&mut self, a: RunAct) {
        let shown = |app: &App| {
            let k = app.c.d.p.run_kind;
            app.c.d.p.runs.shown(k).map(|r| (k, r.id))
        };
        let before = shown(self);
        self.run_act(a);
        // 始めた・選んだ実行の結果の区画が隠れていれば、帯に印（1 区画ずつの段では結果に替える）
        let now = shown(self);
        if now.is_some() && now != before {
            self.mark_if_folded(layout::Area::Results);
        }
    }

    fn run_act(&mut self, a: RunAct) {
        match a {
            RunAct::Open(k) => {
                self.open_run(k);
                self.c.on_run(RunAct::Start(k));
            }
            RunAct::Toggle => {
                let k = self.c.d.p.run_kind;
                // 回せない設定なら、設定を出して理由を見せる（設定が出ていても押したことが分かるよう、下の行にも出す）
                if !self.c.run_busy(k) && self.c.run_ready(k).is_err() {
                    self.open_run(k);
                }
                self.c.toggle_run(k);
            }
            RunAct::Show(id) => {
                self.c.on_run(RunAct::Show(id));
                if let Some(k) = self.c.d.p.runs.get(id).map(|r| r.kind) {
                    self.c.set_space(Space::of_run(k));
                    self.c.d.p.run_kind = k;
                    self.c.run_card(k);
                    self.raise_single(&Kind::Run(k));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            RunAct::ShowScript => {
                if let Some((doc, id)) = self.c.script_run() {
                    self.c.switch_doc(doc);
                    self.run_act(RunAct::Show(id));
                }
            }
            a => self.c.on_run(a),
        }
    }

    /// 種類 k を今の実行の種類にし、右の設定に設定を、表の区画に表を出す。結果のカードがあれば見える所へ送る
    pub(super) fn open_run(&mut self, k: RunKind) {
        self.c.set_space(Space::of_run(k));
        self.c.d.p.run_kind = k;
        for t in k.tables().iter().rev() {
            self.update_state(Msg::FocusKind(Kind::RunTable(*t)));
        }
        if let Some(id) = self.pane_of(|x| Kind::Run(k).same(x)) {
            self.c.d.p.board_ui.show(id);
        }
        self.update_state(Msg::Pick(Pick::Run));
        // 表を出したので、1 区画ずつの段では設定に戻す（設定と、回せない理由を見せる）
        self.mark_if_folded(layout::Area::Settings);
    }
}

impl Core {
    /// 種類 k の実行のカードをボードに出す（無ければ足す。別の窓に出していればそのまま）
    pub(super) fn run_card(&mut self, k: RunKind) {
        let card = Kind::Run(k);
        if self.d.lay.away().any(|p| card.same(&p.kind)) {
            return;
        }
        // ほかの場に出ていれば今の場へ持ってくる
        self.pull_run_cards(|x| x == k);
        let id = match self.d.lay.areas.single_of(&card) {
            Some(id) => id,
            None => self.push_pane(card),
        };
        self.d.p.board_ui.show(id);
    }

    /// 履歴に 1 つも無い種類のカードをボードから外す（履歴を消した・文書を替えた・前の作業の並びを戻した）。別の窓は開いた
    /// まま、次の実行を待つ
    fn drop_empty_run_cards(&mut self) {
        let runs = &self.d.p.runs;
        let keep = |p: &Pane| match p.kind {
            Kind::Run(k) => runs.shown(k).is_some(),
            _ => true,
        };
        self.d.lay.areas.cards.retain(keep);
        for v in self.d.lay.areas.parked.values_mut() {
            v.retain(keep);
        }
    }

    /// 種類 k が回っているか（スクリプトは窓で 1 本なので、ほかの文書のタブで始めた分も）
    pub(super) fn run_busy(&self, k: RunKind) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if k == RunKind::Script {
            return self.p.scripts.running();
        }
        self.d.p.runs.running(k).is_some()
    }

    /// 種類 k を回す。回っていれば止める
    pub(super) fn toggle_run(&mut self, k: RunKind) {
        let running = self.run_busy(k);
        self.on_run(if running {
            RunAct::Stop(k)
        } else {
            RunAct::Start(k)
        });
    }

    /// 種類 k の今の設定（serve の params。保存するファイルと同じ形）
    pub(super) fn run_settings(&self, k: RunKind) -> Result<Value, String> {
        match k {
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => self.run_ana_params(k),
            #[cfg(not(target_arch = "wasm32"))]
            RunKind::Script => self.p.scripts.params_of(&self.s.scripts),
            #[cfg(target_arch = "wasm32")]
            RunKind::Script => Err(tr("Scripts run only in the desktop app").into()),
            k => self.d.p.sets().params(k, &self.zoom_cands()),
        }
    }

    /// 種類 k を回せる設定（足りない・読めないものがあれば理由）
    pub(super) fn run_ready(&self, k: RunKind) -> Result<Value, String> {
        if let Some(why) = self.d.p.sets().lacks(k, &self.param_sys()) {
            return Err(why);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if k == RunKind::Script {
            self.p.scripts.python_for(&self.s.scripts)?;
        }
        let p = self.run_settings(k)?;
        let why = (k == RunKind::Optimize)
            .then(|| opt_states::refusal(self.d.doc.truth_ref(), &p))
            .flatten();
        why.map_or(Ok(p), Err)
    }

    /// 実行の操作
    pub(super) fn on_run(&mut self, a: RunAct) {
        match a {
            // App の側で開く・切り替える分の残り
            RunAct::Open(k) | RunAct::Start(k) => {
                if !self.run_busy(k) {
                    self.sync_var_names(k, true);
                }
                let p = self.run_ready(k);
                self.start_run(k, p, false);
            }
            RunAct::Toggle => {}
            RunAct::Evaluate => {
                let p = self.run_settings(RunKind::Optimize).map(|mut v| {
                    v["vars"] = json!([]);
                    v
                });
                self.start_run(RunKind::Optimize, p, true);
            }
            RunAct::Count => {
                let p = self.run_ready(RunKind::Swap).map(|mut v| {
                    v["count_only"] = json!(true);
                    v
                });
                self.start_run(RunKind::Swap, p, true);
            }
            #[cfg(not(target_arch = "wasm32"))]
            RunAct::Stop(RunKind::Script) => self.p.scripts.stop(),
            RunAct::Stop(k) => {
                // まだ始まっていない実行は、回さずに終わらせる（結果は来ない）
                if self.d.worker.stop_run(k) == crate::worker::run_queue::Stop::Withdrawn {
                    self.run_stopped(k, 0.0);
                    self.info(trf("{}: stopped", &[&tr(k.label())]));
                }
            }
            RunAct::Show(id) => self.d.p.runs.show(id),
            RunAct::Compare(id) => self.d.p.runs.compare_with(id),
            RunAct::Remove(id) => self.d.p.runs.remove(id),
            RunAct::Clear => self.d.p.runs.clear(),
            RunAct::Apply(id, row) => self.apply_run(id, row),
            RunAct::Revert(id) => self.revert_run(id),
            RunAct::UseSettings(id) => {
                let Some((k, v)) =
                    (self.d.p.runs.get(id)).map(|r| (r.kind, r.result.settings.clone()))
                else {
                    return;
                };
                #[cfg(not(target_arch = "wasm32"))]
                if k == RunKind::Script {
                    return self.p.scripts.put_params(&mut self.s.scripts, &v);
                }
                self.d.p.set_tool_set(k, &v);
            }
            RunAct::Save(k) => self.save_run_settings(k),
            RunAct::Load(k) => {
                let d = crate::files::FileDialog::new().add_filter(settings_label(k), &["json"]);
                self.dialog(&load_id(k), d);
            }
            RunAct::SaveResult(id) => {
                let r = self.d.p.runs.get(id).and_then(|r| r.result.result.as_ref());
                if let Some(v) = r.map(RunResult::json) {
                    let txt = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
                    self.save_text(
                        tr("Tolerance results"),
                        "json",
                        "tolerance_result.json",
                        txt,
                    );
                }
            }
            RunAct::SaveCsv(id) => {
                let r = self.d.p.runs.get(id).and_then(|r| r.result.result.as_ref());
                match r.and_then(RunResult::compensators_csv) {
                    Some(Ok(t)) => self.save_text("CSV", "csv", "tolerance_compensators.csv", t),
                    Some(Err(e)) => self.fail(e),
                    None => {}
                }
            }
            RunAct::Export(id) => self.export_run(id),
            RunAct::Motion(id) => {
                if let Some(r) = self.d.p.runs.get(id) {
                    let t = self.d.doc.truth_ref();
                    let ask = lensbench_gui_model::run_apply::motion::from_zoom(t, &r.params);
                    self.ask_motion(ask);
                }
            }
            RunAct::Board(id) => self.run_to_board(id),
            #[cfg(not(target_arch = "wasm32"))]
            RunAct::OpenBundle(dir) => self.open_script_run(&dir),
            // 別の文書のタブへ移るので App の側で（スクリプトの無い版では出ない）
            RunAct::ShowScript => {}
            #[cfg(target_arch = "wasm32")]
            RunAct::OpenBundle(_) => {}
        }
    }

    /// 種類 k を設定 p で回す（同じ種類が回っていれば何もしない）
    pub(super) fn start_run(&mut self, k: RunKind, p: Result<Value, String>, check: bool) {
        if self.run_busy(k) {
            return;
        }
        let mut p = match p {
            Ok(p) => p,
            Err(e) => {
                self.fail(format!("{}: {e}", tr(k.label())));
                return;
            }
        };
        let Some(tag) = Tag::of_run(k) else {
            #[cfg(not(target_arch = "wasm32"))]
            self.start_script();
            return;
        };
        if k == RunKind::Swap {
            p["top"] = json!(self.d.p.swap.top);
        }
        // 差し替え探索は今の文書を送る
        let base = if k == RunKind::Swap {
            Base::of(self.d.doc.truth_ref(), self.d.doc.gui_view())
        } else {
            self.serve_base()
        };
        let settings = self.d.p.tool_set(k).unwrap_or_default();
        let left_out = (self.d.pos.at).left_out(self.d.doc.truth_ref(), k, &p, base.state());
        let id = self.d.p.runs.begin(k, p.clone(), check, Some(base));
        self.run_card(k);
        if let Some(r) = self.d.p.runs.get_mut(id) {
            r.result.settings = settings;
            r.left_out = left_out;
        }
        // 差し替え探索は送ったプロジェクトから組を作る（履歴の設定には入れない）
        if k == RunKind::Swap {
            p["project"] =
                lensbench_gui_model::run_set::swap::doc::doc_project(self.d.doc.truth_ref()).0;
        }
        self.calc(tag, p);
    }

    /// 計算の側の場の系: 最後に組んだ系（自動で組み直さない設定では今の文書より古いことがある）
    pub(super) fn serve_base(&self) -> Base {
        match self.d.loc.built_combo.get() {
            Some(m) => Base::of(&m.project, &m.view),
            None => Base::of(self.d.doc.truth_ref(), self.d.doc.gui_view()),
        }
    }

    /// 熱の構成の実行 id を、回したときの設定で .zmx に書き出せるか。計算の側は今の場の系から作り直して書くので、
    /// 回したときと同じ系のときだけ（違えば理由を実行に出して None）
    fn export_spec(&mut self, id: u64) -> Option<lensbench_core::thermal::ThermalSpec> {
        let run = self.d.p.runs.get(id)?;
        if !matches!(run.result.result, Some(RunResult::Thermal(_))) {
            return None;
        }
        let spec = serde_json::from_value(run.params.clone()).ok()?;
        let now = self.serve_base();
        let same = (run.base.as_ref()).is_some_and(|b| now.is_of(b));
        if !same || self.busy_core() {
            self.refuse_run(id, tr("The system changed after the states were made, so they were not exported (run again)"));
            return None;
        }
        if let Some(r) = self.d.p.runs.get_mut(id) {
            r.note = None;
        }
        Some(spec)
    }

    /// 熱の構成の実行 id を .zmx に書き出す（保存先を選ぶ）
    fn export_run(&mut self, id: u64) {
        if self.export_spec(id).is_none() {
            return;
        }
        let d = crate::files::FileDialog::new().add_filter("Zemax", &["zmx"]);
        self.save_as(d, move |c, path| {
            // 保存先を選んでいる間に系が変わっていれば書かない
            let Some(thermal) = c.export_spec(id) else {
                return;
            };
            c.call(
                Tag::Write,
                Call::Write {
                    path,
                    thermal: Some(thermal),
                    current_state: false,
                },
            )
        });
    }

    /// 種類 k の実行が終わった: 結果か誤りを履歴に入れる
    pub(super) fn run_done(&mut self, k: RunKind, secs: f64, r: Result<RunResult, String>) {
        let r = r.and_then(|r| {
            let run = self.d.p.runs.running(k).ok_or_else(String::new)?;
            Ok(finished(run, r))
        });
        let id = self.d.p.runs.running(k).map(|r| r.id);
        self.d.p.runs.finish(k, secs, r);
        let done = id.and_then(|id| self.d.p.runs.get(id));
        if self.s.auto_apply && done.is_some_and(applies_itself) {
            self.d.p.apply_next = id;
        }
        trim(&mut self.d.p.runs);
    }

    /// 終わった最適化を、頼んであれば文書に入れる（ほかの操作の計算が済んでから。後ろの文書は、前に出したとき）
    pub(super) fn auto_apply(&mut self) {
        if self.d.p.apply_next.is_none() || self.busy_core() || self.setting() {
            return;
        }
        if let Some(id) = self.d.p.apply_next.take() {
            self.apply_run(id, None);
        }
    }

    /// 種類 k の実行を途中でやめて、結果が無い（[`RunKind::keeps_partial`] でない種類）
    pub(super) fn run_stopped(&mut self, k: RunKind, secs: f64) {
        let r = (self.d.p.runs.running(k)).map(|r| (r.result.clone(), Default::default(), true));
        self.d.p.runs.finish(k, secs, r.ok_or_else(String::new));
    }

    /// 種類 k の回っている実行の進み具合（まだ知らせが無ければ None）
    pub(super) fn run_progress(&self, k: RunKind) -> Option<Progress> {
        let run = self.d.p.runs.running(k)?;
        Progress::read(k, &self.tool_progress(k), &run.params)
    }

    /// 実行 id の結果を文書に反映する。当てられなければ文書は変えない
    fn apply_run(&mut self, id: u64, row: Option<usize>) {
        let Some(run) = self.d.p.runs.get(id) else {
            return;
        };
        let Some(res) = run.result.result.clone() else {
            return;
        };
        let (base, params) = (run.base.clone(), run.params.clone());
        // 前に断った理由は、もう今の事情でない
        self.d.p.runs.clear_note(id);
        let before = self.d.doc.mark();
        let put = match res {
            RunResult::Optimize(r) => {
                // 最適化の間・後に系が変わっていれば、古い系の値なので当てない（反映を戻した後なら当てられる）
                let same = base
                    .as_ref()
                    .is_some_and(|b| b.is(self.d.doc.truth_ref(), self.d.doc.gui_view()));
                if !same || self.busy_core() {
                    return self.refuse_run(id, tr("The system changed after the optimization started, so the result was not applied (optimize again)"));
                }
                if let Err(e) = self.rows_ready() {
                    return self.refuse_rows(e);
                }
                // 構成の並び（問題の構成 i の状態。置き換えた材料を状態に当てる）
                let cfgs = problem_states(&params);
                let shown = self.d.doc.gui_view().state.clone();
                let truth = self.d.doc.truth_ref();
                let vals = match state_values(truth, &r, &cfgs, shown.as_deref()) {
                    Ok(v) => v,
                    // 入れられない理由は実行に出す（文書は変えていない）
                    Err(e) => return self.refuse_run(id, &e),
                };
                if vals.is_empty() && result_glass_configs(&r, cfgs.len()).is_empty() {
                    return self.refuse_run(id, tr("Does not apply to the open system's state"));
                }
                self.apply_optimized(&r, &cfgs, &vals)
            }
            RunResult::Swap(r) => {
                let row = row.and_then(|i| r.results.as_ref()?.get(i));
                let Some(row) = row else {
                    return;
                };
                let ops = lensbench_gui_model::run_apply::swap::apply_ops(
                    &self.d.p.runs,
                    id,
                    row,
                    self.d.doc.truth_ref(),
                );
                let r = match ops {
                    Ok(ops) => self.apply_doc_ops(&ops),
                    // 入れられない理由は実行に出す（文書は変えていない）
                    Err(e) => return self.refuse_run(id, &e),
                };
                match r {
                    Ok(()) => Put::Done,
                    Err(e) => {
                        self.fail(e);
                        Put::Failed
                    }
                }
            }
            RunResult::Zoom(r) => {
                let now = self.d.doc.truth_ref();
                let same = base.as_ref().is_some_and(|b| b.same_system(now));
                if !same || self.busy_core() {
                    return self.refuse_run(id, tr("The system changed after the zoom curves were solved, so the values were not applied (solve again)"));
                }
                if let Err(e) = self.rows_ready() {
                    return self.refuse_rows(e);
                }
                let sys = self.param_sys();
                let put = lensbench_gui_model::run_apply::zoom::apply_ops(
                    self.d.doc.truth_ref(),
                    &sys,
                    &r,
                )
                .and_then(|ops| self.apply_doc_ops(&ops));
                match put {
                    Ok(()) => Put::Done,
                    // 書けない理由は実行に出す（文書は変えていない）
                    Err(e) => return self.refuse_run(id, &e),
                }
            }
            RunResult::FocusCurve(r) => {
                let now = self.d.doc.truth_ref();
                let same = (base.as_ref()).is_some_and(|b| b.same_for(RunKind::FocusCurve, now));
                if !same || self.busy_core() {
                    return self.refuse_run(id, tr("The system changed after the focus curve was solved, so it was not applied (solve again)"));
                }
                let ops = lensbench_gui_model::run_apply::focus::apply_ops(now, &r);
                match self.apply_doc_ops(&ops) {
                    Ok(()) => Put::Done,
                    Err(e) => return self.refuse_run(id, &e),
                }
            }
            RunResult::Tolerance(_) | RunResult::Thermal(_) | RunResult::Analysis(_) => return,
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(_) => return,
        };
        let truth = (*before.project).clone();
        if matches!(put, Put::Failed) {
            // 途中まで当てた分を残さない
            if let Err(e) = self.back_to_doc(before) {
                self.fail(e);
            }
            return;
        }
        self.d.p.runs.applied(id, truth, row);
        match put {
            Put::Asked => self.d.p.runs.half_applied(self.d.doc.truth_ref()),
            _ => self.settle_run(),
        }
    }

    /// 実行 id の結果を反映しない理由を、その実行と下の行に出す（カードは画面の外にあることがある）
    fn refuse_run(&mut self, id: u64, why: &str) {
        self.fail(why.to_string());
        if let Some(r) = self.d.p.runs.get_mut(id) {
            r.note = Some(why.to_string());
        }
    }

    /// 反映した値が文書に入り終わった
    pub(super) fn settle_run(&mut self) {
        self.d.p.runs.settle(self.d.doc.truth_ref());
    }

    /// 反映した値の残りを文書に入れられなかった: 入っていた一部も戻して、実行に理由を出す
    pub(super) fn give_up_run(&mut self, why: &str) {
        let ops = self.d.p.runs.give_up(self.d.doc.truth_ref(), why);
        if ops.is_empty() {
            return;
        }
        match self.apply_doc_ops(&ops) {
            Ok(()) => {}
            Err(e) => self.fail(e),
        }
    }

    /// 最適化の結果 r を当てる。cfgs は構成の並び（状態の名前）、vals は変数の値を書く所
    fn apply_optimized(
        &mut self,
        r: &lensbench_design::views::OptimizeView,
        cfgs: &[String],
        vals: &StateValues,
    ) -> Put {
        // 置き換えたガラスを先に（値の変更が面の並びを作り直す前に）
        let glasses = result_glass_configs(r, cfgs.len());
        // 材料を当てられなければ値も当てない（ガラスを替えずに、替えた前提の値だけ入るのを防ぐ）
        if !glasses.is_empty()
            && self
                .apply_glass(&glasses, cfgs, self.d.p.opt.glass_states_only)
                .is_none()
        {
            return Put::Failed;
        }
        if let Err(e) = self.apply_doc_ops(&vals.ops) {
            self.fail(e);
            return Put::Failed;
        }
        if vals.rest.is_empty() {
            return Put::Done;
        }
        self.apply_values(&vals.rest)
    }

    /// 実行 id の反映を戻す（反映の後に変えた所は残す）
    fn revert_run(&mut self, id: u64) {
        let was = self.d.doc.truth_ref().clone();
        let r = self
            .d
            .p
            .runs
            .revert_ops(id, self.d.doc.truth_ref())
            .and_then(|ops| self.apply_doc_ops(&ops));
        match r {
            Ok(()) => {
                self.d.p.runs.reverted(id, &was, self.d.doc.truth_ref());
            }
            Err(e) => {
                if let Some(r) = self.d.p.runs.get_mut(id) {
                    r.note = Some(e);
                }
            }
        }
    }

    /// 文書が元に戻す・やり直すなどで反映の前に戻っていれば、反映の印を外す（毎フレーム、版が進んだときだけ見る）
    pub(super) fn follow_runs(&mut self) {
        if !self.d.popup_doc.copies.follower {
            self.drop_empty_run_cards();
        }
        let rev = self.d.doc.rev;
        if self.d.p.runs_rev != rev && !self.d.popup_doc.copies.follower {
            self.d.p.runs_rev = rev;
            self.d.p.runs.follow(self.d.doc.truth_ref());
        }
    }

    /// 今の系で回したものでない結果に印を付ける。比べるのは面の多い系で重いので、系が組み直されたか履歴が変わったときだけ。
    /// 組み直しを待つ間は前のまま（ほかのカードの結果も前の系）
    pub(super) fn mark_outdated_runs(&mut self) {
        let (runs, copy) = (&self.d.p.runs, self.d.popup_doc.copies.follower);
        let key = (self.d.sys_gen, runs.rev());
        if runs.is_empty() || copy || self.d.p.runs_marked == key || self.busy_core() {
            return;
        }
        match self.d.loc.built_combo.get() {
            Some(m) => self.d.p.runs.mark_outdated(&m.project, &m.view),
            None => {
                let (doc, view) = (self.d.doc.truth_ref(), self.d.doc.gui_view());
                self.d.p.runs.mark_outdated(doc, view);
            }
        }
        self.d.p.runs_marked = (key.0, self.d.p.runs.rev());
    }

    /// 種類 k の今の設定をファイルに保存する
    fn save_run_settings(&mut self, k: RunKind) {
        use lensbench_project::schema::pretty_with_schema;
        let v = match k {
            RunKind::Zoom => serde_json::to_value(&self.d.p.zoom).map_err(|e| e.to_string()),
            RunKind::FocusCurve => serde_json::to_value(&self.d.p.focus).map_err(|e| e.to_string()),
            // 解析のパネルの設定のファイル（CLI の --params-file）と同じ形
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => {
                let cfg = self.d.p.ana.cfg(k).cloned().unwrap_or_default();
                super::ana_menu::settings_json(&cfg, self.cutoff())
                    .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
            }
            k => self.run_settings(k),
        };
        let v = match v {
            Ok(v) => v,
            Err(e) => return self.fail(e),
        };
        let txt = match k {
            RunKind::Swap | RunKind::Tolerance => pretty_with_schema(&v, k.name()),
            _ => serde_json::to_string_pretty(&v).unwrap_or_default(),
        };
        self.save_text(
            settings_label(k),
            "json",
            &format!("{}.json", k.name()),
            txt + "\n",
        );
    }

    /// 選んだ設定のファイルを読む（窓は操作が出す。選び終わった後のフレームで返るので毎フレーム見る）
    pub(super) fn take_run_settings(&mut self) {
        for k in RunKind::ALL {
            let Some(path) = crate::files::open(&load_id(k), false, crate::files::FileDialog::new)
            else {
                continue;
            };
            #[cfg(not(target_arch = "wasm32"))]
            if k == RunKind::Script {
                let r = std::fs::read_to_string(&path).map_err(|e| e.to_string());
                match r.and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
                    Ok(v) if v["script"].is_string() => {
                        self.p.scripts.put_params(&mut self.s.scripts, &v)
                    }
                    // ほかの種類の設定で今の欄を空にしない
                    Ok(_) => self.fail(trf("{}: not the settings of a script", &[&path.display()])),
                    Err(e) => self.fail(format!("{}: {e}", path.display())),
                }
                continue;
            }
            let p = &mut self.d.p;
            let r = lensbench_core::vfs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                .and_then(|v| p.load_set(k, &v));
            if let Err(e) = r {
                self.fail(format!("{}: {e}", path.display()));
            }
        }
    }
}
