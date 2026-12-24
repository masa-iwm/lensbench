//! スクリプトの実行（アプリ版だけ）: 利用者が選んだフォルダーの Python スクリプトを PC の Python で流す。右の設定の欄と、流す・
//! 終わりを履歴に入れる・束を開く操作。スクリプトは `lensbench_client.Client.from_env()` で窓の系につなぐ（裏は
//! [`crate::scripts`]、結果のカードは [`super::script_results_ui`]）

use super::*;
use crate::run_data::{finished, trim, RunResult};
use crate::scripts::{lock, End, Live};
use lensbench_docedit::runs::RunState;
use std::sync::Arc;

/// 右の設定の欄の幅（区画の幅まで）
const FIELD_W: f32 = 260.0;

impl Core {
    /// 右の設定の、スクリプトの欄
    pub(super) fn script_settings(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        let warn = theme::warn(ui.visuals());
        let ctx = ui.ctx().clone();
        let r = &mut self.p.scripts;
        let set = &mut self.s.scripts;
        let field = |ui: &mut Ui, v: &mut String, hint: &str, name: &str| {
            let w = (ui.available_width() - 88.0).clamp(80.0, FIELD_W);
            let resp = ui.add(
                egui::TextEdit::singleline(v)
                    .hint_text(hint)
                    .desired_width(w),
            );
            lensbench_gui_kit::widgets::name_field(&resp, name, v);
        };

        ui.horizontal(|ui| {
            ui.strong(tr("Python"));
            lensbench_gui_kit::widgets::help::mark(ui, tr("About scripts"), tr(
                "In the script, lensbench_client.Client.from_env() connects to this window (the first tab is the default document); lensbench_client.show(system, name) shows a system in a tab and lensbench_client.progress(fraction, text) the progress on the card",
            ));
        });
        ui.horizontal(|ui| {
            let hint = if cfg!(windows) {
                "py -3 / python"
            } else {
                "python3 / python"
            };
            field(ui, &mut set.python, hint, tr("Python command"));
            if ui
                .button("⟳")
                .on_hover_text(tr("Look for Python again"))
                .clicked()
            {
                r.reprobe();
            }
        });
        match r.python(&set.python, &ctx) {
            None => {
                ui.label(RichText::new(tr("Looking for Python…")).color(weak));
            }
            Some(Ok((cmd, v))) => {
                ui.label(RichText::new(format!("{v} ({})", cmd.join(" "))).color(weak));
            }
            Some(Err(_)) => {
                ui.label(
                    RichText::new(tr(
                        "Install Python or enter its command above (e.g. the path of python.exe). Everything else works without it",
                    ))
                    .small()
                    .color(weak),
                );
            }
        }

        ui.strong(tr("Folder"));
        let mut browse = false;
        ui.horizontal(|ui| {
            field(
                ui,
                &mut set.folder,
                tr("Folder of the scripts"),
                tr("Script folder"),
            );
            browse = ui
                .button("…")
                .on_hover_text(tr("Browse…"))
                .accessible_name(tr("Choose the script folder"))
                .clicked();
            if ui
                .button("⟳")
                .on_hover_text(tr("Read the folder again"))
                .clicked()
            {
                r.rescan();
            }
        });
        if let Some(p) =
            crate::files::open_folder("scripts-folder", browse, crate::files::FileDialog::new)
        {
            set.folder = p.display().to_string();
        }
        let folder = set.folder().to_string();
        if !folder.is_empty() {
            match r.scripts(&folder) {
                Err(e) => {
                    ui.colored_label(warn, e.clone());
                }
                Ok(list) if list.is_empty() => {
                    ui.label(RichText::new(tr("No .py files in this folder")).color(weak));
                }
                Ok(list) => {
                    egui::ScrollArea::vertical()
                        .id_salt("scripts_list")
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for n in list {
                                if ui.selectable_label(set.script == *n, n).clicked() {
                                    set.script = n.clone();
                                }
                            }
                        });
                }
            }
        }

        ui.strong(tr("Arguments"));
        // スクリプトの頭の引数の記述（# lensbench-arg: --name 既定値  説明）の欄
        if let Some(path) = set.path() {
            let form = r.form(&path);
            if !form.is_empty() {
                egui::Grid::new("scripts_form")
                    .num_columns(2)
                    .spacing([8.0, 2.0])
                    .show(ui, |ui| {
                        for (spec, val) in form.iter_mut() {
                            let l = if spec.env {
                                ui.label(format!("${}", spec.flag))
                            } else {
                                ui.label(&spec.flag)
                            };
                            if !spec.help.is_empty() {
                                l.on_hover_text(&spec.help);
                            }
                            field(ui, val, &spec.default, &spec.flag);
                            ui.end_row();
                        }
                    });
            }
        }
        field(
            ui,
            &mut set.args,
            tr("passed to the script"),
            tr("Script arguments"),
        );
        ui.separator();
        let open = ui
            .button(tr("Open run…"))
            .on_hover_text(tr(
                "Opens a saved run (also one written by lensbench_client.record outside the window)",
            ))
            .clicked();
        if let Some(p) =
            crate::files::open_folder("scripts-open-run", open, crate::files::FileDialog::new)
        {
            self.msgs.push(Msg::Run(RunAct::OpenBundle(p)));
        }
    }

    /// 流せる Python（探している間・見つからないときは理由）
    pub(super) fn script_python(&self) -> Result<Vec<String>, String> {
        match self.p.scripts.python_found(&self.s.scripts.python) {
            None => Err(tr("Looking for Python…").into()),
            Some(Ok((py, _))) => Ok(py),
            Some(Err(tried)) => Err(format!("{} ({tried})", tr("Python was not found"))),
        }
    }

    /// 今の設定（フォルダー・スクリプト・引数と、引数の欄の値）
    pub(super) fn script_params(&self) -> Result<Value, String> {
        let set = &self.s.scripts;
        if set.folder().is_empty() {
            return Err(
                tr("Choose the folder of your scripts. Only the .py files in it are run").into(),
            );
        }
        let Some(path) = set.path() else {
            return Err(tr("Choose a script").into());
        };
        let form: Map<String, Value> = (self.p.scripts.form.iter())
            .filter(|(p, _)| *p == path)
            .flat_map(|(_, v)| v)
            .map(|(s, val)| (s.flag.clone(), json!(val)))
            .collect();
        Ok(json!({
            "folder": set.folder(),
            "script": set.script,
            "args": set.args,
            "form": form,
        }))
    }

    /// 設定 v（[`Core::script_params`] の形）を欄に戻す
    pub(super) fn set_script_params(&mut self, v: &Value) {
        let set = &mut self.s.scripts;
        let of = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        set.folder = of("folder");
        set.script = of("script");
        set.args = of("args");
        if let Some(path) = set.path() {
            for (s, val) in self.p.scripts.form(&path) {
                if let Some(x) = v["form"][&s.flag].as_str() {
                    *val = x.to_string();
                }
            }
        }
    }

    /// 今の設定でスクリプトを流し、今の文書の履歴に入れる
    pub(super) fn start_script(&mut self) {
        // 欄を描く前でも、頭の記述の既定値を渡す
        if let Some(path) = self.s.scripts.path() {
            self.p.scripts.form(&path);
        }
        let (py, params) = match (self.script_python(), self.script_params()) {
            (Ok(py), Ok(p)) => (py, p),
            (Err(e), _) | (_, Err(e)) => return self.fail(e),
        };
        let set = self.s.scripts.clone();
        let r = &mut self.p.scripts;
        // スクリプトが開く文書のフォルダーは窓と同じ
        r.folders = json!({
            "glass_dirs": self.s.glass_dirs,
            "lens_catalogs": self.s.lens_catalogs(),
        });
        r.params = params.clone();
        let Some(live) = r.run(&py, set.folder(), &set.script, &set.args) else {
            return;
        };
        self.add_script_run(params, live);
    }

    /// 中身 live の実行を今の文書の履歴に足し、カードを出す
    fn add_script_run(&mut self, params: Value, live: Live) -> u64 {
        let runs = &mut self.d.p.runs;
        let id = runs.begin(RunKind::Script, params.clone(), false, None);
        if let Some(r) = runs.get_mut(id) {
            r.result.settings = params;
            r.result.result = Some(RunResult::Script(live));
        }
        self.run_card(RunKind::Script);
        id
    }

    /// 流しているスクリプトの実行（始めた文書の番号と、履歴の番号）
    pub(super) fn script_run(&self) -> Option<(u64, u64)> {
        let live = self.p.scripts.live()?;
        std::iter::once(&self.d).chain(&self.others).find_map(|d| {
            let r = (d.p.runs.list().iter()).find(
                |r| matches!(&r.result.result, Some(RunResult::Script(l)) if Arc::ptr_eq(l, live)),
            )?;
            Some((d.id, r.id))
        })
    }

    /// 流しているスクリプトが終わったかを見て、終わっていれば始めた文書の履歴に入れる（毎フレーム）
    pub(super) fn poll_script(&mut self, ctx: &egui::Context) {
        let Some((live, secs, end)) = self.p.scripts.poll() else {
            if self.p.scripts.running() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            return;
        };
        let (doc, id) = match self.script_run() {
            Some(x) => x,
            // 始めた文書を閉じた: 今の文書の履歴に入れる
            None => {
                let params = self.p.scripts.params.clone();
                (self.d.id, self.add_script_run(params, live.clone()))
            }
        };
        let name = lock(&live).script.clone();
        let state = match end {
            End::Exit(Some(0)) => RunState::Done,
            End::Stopped => RunState::Stopped,
            End::Exit(c) => RunState::Failed(match c {
                Some(c) => trf("The script ended with exit code {} (see the log)", &[&c]),
                None => tr("The script was killed").into(),
            }),
            End::Failed(e) => RunState::Failed(e),
        };
        match &state {
            RunState::Failed(e) => self.fail(format!("{name}: {e}")),
            RunState::Stopped => self.info(trf("{}: stopped", &[&name])),
            _ => self.info(trf(
                "{}: finished ({})",
                &[&name, &lensbench_gui_model::run_out::secs_text(secs)],
            )),
        }
        let i = self.other_index(doc);
        let p = match i {
            Some(i) => &mut self.others[i].p,
            None => &mut self.d.p,
        };
        finish_script(p, id, live, state, Some(secs));
    }

    /// フォルダ dir の束（書き出した実行）を開いて、今の文書の履歴に足す
    pub(super) fn open_script_run(&mut self, dir: &std::path::Path) {
        let run = match lensbench_gui_model::script::open_run(dir) {
            Ok(r) => r,
            Err(e) => return self.fail(e),
        };
        let params = json!({
            "script": run.script,
            "args": run.args.join(" "),
            "opened": dir.display().to_string(),
        });
        let live = Arc::new(std::sync::Mutex::new(run));
        let id = self.add_script_run(params, live.clone());
        finish_script(&mut self.d.p, id, live, RunState::Done, None);
        self.info(format!("{}: {}", tr("Opened the run"), dir.display()));
    }
}

/// 履歴の実行 id を、中身 live・終わり方 state で終わらせる
fn finish_script(p: &mut DocPanels, id: u64, live: Live, state: RunState, secs: Option<f64>) {
    if let Some(r) = p.runs.get_mut(id) {
        let (data, summary, _) = finished(r, RunResult::Script(live));
        r.result = data;
        r.summary = summary;
        r.state = state;
        r.secs = secs;
    }
    trim(&mut p.runs);
}
