//! 実行のカードの題の行の道具（ボードのカードと、別の窓に 1 枚で出す実行で同じ）: 適用か取り消し・図の見方・図と表・
//! コピー・注意の印。ほかの操作（設定を戻す・書き出し・保存・ボードに足す）は「…」に

use super::*;
use crate::run_data::{Run, RunResult};
use lensbench_gui_kit::widgets::menu::menu_button;
use lensbench_gui_model::notices::result_notes;

/// 解析の実行の結果のうち、写す・保存する中身（レイアウト図のために足した枝は除く。設定で頼んだときは残す）
fn ana_value(r: &Run) -> Option<impl Fn() -> Value> {
    let Some(RunResult::Analysis(v)) = &r.result.result else {
        return None;
    };
    let v = v.clone();
    let bare = r.kind == RunKind::Nsc && r.result.settings["args"].get("layout_rays").is_none();
    Some(move || {
        if bare {
            run_ana::without_rays(&v)
        } else {
            (*v).clone()
        }
    })
}

/// 適用のボタンの説明（文書に当てない種類・結果の行から入れる差し替えは None）
fn apply_tip(k: RunKind) -> Option<&'static str> {
    match k {
        RunKind::Optimize => Some(tr("Put the optimized values into the system")),
        RunKind::Zoom => Some(tr("Put the solved values into the states of the system")),
        RunKind::FocusCurve => Some(tr(
            "Put the curve into the document as its focus motion (replaces the one it has)",
        )),
        _ => None,
    }
}

/// 適用と適用を取り消すが入れ替わってから、押しても効かない時間 [s]。同じ場所に出るので、ダブルクリックの 2 回目が
/// 入れ替わった後のボタンを押して、適用を取り消してしまう
const SWAP_GUARD: f64 = 0.6;

/// 実行 no のボタンが、いま（[`SWAP_GUARD`] の間に）適用（undo が false）か適用を取り消す（true）に入れ替わったか
fn just_swapped(ui: &Ui, no: u64, undo: bool) -> bool {
    let id = egui::Id::unique("lensbench-run-apply-swap").with(no);
    let now = ui.input(|i| i.time);
    let old: Option<(bool, f64)> = ui.data(|d| d.get_temp(id));
    let at = match old {
        Some((was, at)) if was == undo => at,
        Some(_) => now,
        None => f64::NEG_INFINITY,
    };
    ui.data_mut(|d| d.insert_temp(id, (undo, at)));
    now - at < SWAP_GUARD
}

impl Core {
    /// 別の窓に 1 枚で出した実行: 題と道具の行、中身
    pub(super) fn run_pane_ui(&mut self, ui: &mut Ui, id: u64, k: RunKind) {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.run_tools(ui, id, k, None);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(self.run_title(k)).strong()).truncate());
                });
            });
        });
        self.run_card_ui(ui, id, k);
    }

    /// 題の行の右の道具（右から左へ並べる）: 「…」・コピー・図と表の切り替え・図の見方・適用か取り消し
    pub(super) fn run_tools(
        &mut self,
        ui: &mut Ui,
        id: u64,
        k: RunKind,
        card: Option<&mut board_ui::CardMenu>,
    ) {
        let no = self.d.p.runs.shown(k).map(|r| r.id);
        let items = no.filter(|&no| self.has_items(no));
        if items.is_some() || card.is_some() {
            let r = menu_button(ui, "…", |ui| {
                ui.set_min_width(220.0);
                if let Some(no) = items {
                    self.run_items(ui, id, no);
                }
                if let Some(card) = card {
                    let size = self.d.p.run_size.entry(k).or_default();
                    card.ui(ui, id, size);
                }
            });
            r.response
                .on_hover_text(tr("Settings of the run, save, card size and place"))
                .accessible_name(tr("More actions"));
        }
        let Some(no) = no else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if k == RunKind::Script {
            return self.script_head(ui, id, no);
        }
        self.ana_head(ui, id, no);
        self.apply_button(ui, no);
    }

    /// 解析の実行 no のコピー・図と表の切り替え・図の見方・注意の印
    fn ana_head(&mut self, ui: &mut Ui, id: u64, no: u64) {
        let p = &mut self.d.p;
        let Some((k, v)) = p.runs.get(no).and_then(|r| Some((r.kind, ana_value(r)?))) else {
            return;
        };
        let Some(cfg) = p.ana.cfg_mut(k) else {
            return;
        };
        let fig = figures::has_figure(&cfg.cmd);
        let on = fig && cfg.view == View::Figure;
        if card_head::copy_button(ui, Ok(()), |ui| {
            export_menu::copy_items(ui, || Box::new(v()), on)
        }) {
            self.shot = Some((id, true, k.name().into()));
            lensbench_gui_kit::image_util::request_screenshot(ui.ctx());
        }
        if fig {
            card_head::view_toggle(ui, &mut cfg.view);
        }
        if on {
            let uid = run_ana::RUN_ID + k as u64;
            card_head::view_choice(ui, uid, &cfg.cmd, &mut cfg.fig.view);
        }
        let all = &p.runs;
        if let Some(RunResult::Analysis(v)) = all.get(no).and_then(|r| r.result.result.as_ref()) {
            card_notes::notes_mark(ui, &result_notes(v, &[]), &[]);
        }
    }

    /// 実行 no の一番の操作: 適用（当てた後は取り消し）
    fn apply_button(&mut self, ui: &mut Ui, no: u64) {
        let runs = &self.d.p.runs;
        let Some(r) = runs.get(no).filter(|r| !r.running() && !r.check) else {
            return;
        };
        let undo = r.applied.is_some() && runs.last_applied(no);
        let fresh = just_swapped(ui, no, undo);
        let act = if undo {
            ui.button(tr("Undo apply"))
                .on_hover_text(tr(
                    "Take the applied result back out of the system. Changes made after it stay",
                ))
                .clicked()
                .then_some(RunAct::Revert(no))
        } else if let Some(tip) = apply_tip(r.kind) {
            ui.add_enabled(r.result.result.is_some(), egui::Button::new(tr("Apply")))
                .on_hover_text(tip)
                .clicked()
                .then_some(RunAct::Apply(no, None))
        } else {
            None
        };
        if r.applied.is_some() {
            let t = RichText::new(tr("Applied")).small();
            ui.label(t.color(theme::ok(ui.visuals())));
        }
        self.msgs.extend(act.filter(|_| !fresh).map(Msg::Run));
    }

    /// 実行 no の「…」に出すものがあるか（検査だけの実行と、回っている間は無い。スクリプトは回っている間もある）
    fn has_items(&self, no: u64) -> bool {
        let r = self.d.p.runs.get(no);
        r.is_some_and(|r| !r.check && (!r.running() || r.kind == RunKind::Script))
    }

    /// 実行 no の「…」の項目（[`Self::has_items`] のときだけ）
    fn run_items(&mut self, ui: &mut Ui, id: u64, no: u64) {
        let runs = &self.d.p.runs;
        let Some(r) = runs.get(no) else {
            return;
        };
        let (k, done, idle) = (r.kind, r.result.result.is_some(), !r.running());
        let mut acts = Vec::new();
        let mut item = |ui: &mut Ui, on: bool, name: &str, tip: &str, act: RunAct| {
            let b = ui.add_enabled(on, egui::Button::new(name));
            if b.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                acts.push(act);
                ui.close();
            }
        };
        // 開いた束の設定（フォルダー）は分からない
        if idle && r.params["opened"].is_null() {
            item(
                ui,
                true,
                tr("Use its settings"),
                tr("Puts the settings of this run back into the settings and tables"),
                RunAct::UseSettings(no),
            );
        }
        // 題の行が「適用を取り消す」になっている間も、もう一度当てられるように
        if let Some(tip) = apply_tip(k).filter(|_| r.applied.is_some() && runs.last_applied(no)) {
            item(ui, done, tr("Apply"), tip, RunAct::Apply(no, None));
        }
        if k.is_analysis() {
            item(
                ui,
                idle,
                tr("Add to the board"),
                tr("Adds a card of this analysis with the settings of this run. The card follows the current system"),
                RunAct::Board(no),
            );
        }
        if k == RunKind::Zoom {
            // 状態に入れた値から作る
            let on = r.applied.is_some() && runs.last_applied(no);
            let (name, tip) = lensbench_gui_model::run_apply::motion::zoom_label();
            item(ui, on, name, tip, RunAct::Motion(no));
        }
        if k == RunKind::Thermal {
            item(
                ui,
                done,
                tr("Export to .zmx…"),
                tr("Writes these states as a .zmx. The opened system is not changed"),
                RunAct::Export(no),
            );
        }
        if let Some(RunResult::Tolerance(t)) = &r.result.result {
            let tip = if t.samples.is_none() {
                tr("Turn on samples under Settings to include each trial's perturbations in the results")
            } else {
                ""
            };
            item(ui, true, tr("Save results…"), tip, RunAct::SaveResult(no));
            item(
                ui,
                !t.compensators.is_empty(),
                tr("Compensator CSV…"),
                tr("Merit, compensators and tilt magnitudes [arcmin] for each trial"),
                RunAct::SaveCsv(no),
            );
        }
        let save = ana_value(r);
        self.msgs.extend(acts.into_iter().map(Msg::Run));
        if let (Some(v), Some(cfg)) = (save, self.d.p.ana.cfg(k)) {
            let fig = figures::has_figure(&cfg.cmd) && cfg.view == View::Figure;
            let out = menu_button(ui, tr("Save the result"), |ui| {
                export_menu::save_items(ui, &cfg.cmd, v, fig)
            });
            if let Some(o) = out.inner.flatten() {
                self.save_result(ui.ctx(), id, k.name(), o);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if k == RunKind::Script {
            self.script_items(ui, id, no);
        }
        ui.separator();
    }
}
