//! スクリプトのパネル: 利用者が選んだフォルダーの Python スクリプトを PC の Python で流し、止め、出力を見る。
//! スクリプトは `lensbench_client.Client.from_env()` で窓の系につなぐ（裏は [`crate::scripts`]）。アプリ版だけ

use super::*;

impl Core {
    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn scripts_ui(&mut self, ui: &mut Ui, _id: u64) {
        ui.label(tr("Scripts run only in the desktop app"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn scripts_ui(&mut self, ui: &mut Ui, id: u64) {
        use crate::scripts::State;
        let weak = lensbench_gui_kit::theme::weak_text(ui.visuals());
        let ctx = ui.ctx().clone();
        // スクリプトが開く文書のフォルダーは窓と同じ（[`crate::scripts::Runner::folders`]）
        let folders = serde_json::json!({
            "glass_dirs": self.s.glass_dirs,
            "lens_catalogs": self.s.lens_catalogs(),
        });
        let r = &mut self.p.scripts;
        r.poll();
        let set = &mut self.s.scripts;

        // Python
        let found = r.python(&set.python, &ctx);
        ui.horizontal(|ui| {
            ui.label(tr("Python"));
            let hint = if cfg!(windows) {
                "py -3 / python"
            } else {
                "python3 / python"
            };
            let resp = ui.add(
                egui::TextEdit::singleline(&mut set.python)
                    .hint_text(hint)
                    .desired_width(220.0),
            );
            lensbench_gui_kit::widgets::name_field(&resp, tr("Python command"), &set.python);
            if ui
                .button("⟳")
                .on_hover_text(tr("Look for Python again"))
                .clicked()
            {
                r.reprobe();
            }
        });
        let py = match &found {
            None => {
                ui.label(RichText::new(tr("Looking for Python…")).color(weak));
                None
            }
            Some(Ok((cmd, v))) => {
                ui.label(RichText::new(format!("{v} ({})", cmd.join(" "))).color(weak));
                Some(cmd.clone())
            }
            Some(Err(tried)) => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{} ({tried})", tr("Python was not found")),
                );
                ui.label(
                    RichText::new(tr(
                        "Install Python or enter its command above (e.g. the path of python.exe). Everything else works without it",
                    ))
                    .small()
                    .color(weak),
                );
                None
            }
        };
        ui.separator();

        // フォルダーとスクリプト
        let mut browse = false;
        ui.horizontal(|ui| {
            ui.label(tr("Folder"));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut set.folder)
                    .hint_text(tr("Folder of the scripts"))
                    .desired_width(260.0),
            );
            lensbench_gui_kit::widgets::name_field(&resp, tr("Script folder"), &set.folder);
            browse = ui.button(tr("Browse…")).clicked();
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
        let folder = set.folder.trim().trim_matches('"').to_string();
        if folder.is_empty() {
            ui.label(
                RichText::new(tr(
                    "Choose the folder of your scripts. Only the .py files in it are run",
                ))
                .color(weak),
            );
        } else {
            match r.scripts(&folder) {
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e.clone());
                }
                Ok(list) if list.is_empty() => {
                    ui.label(RichText::new(tr("No .py files in this folder")).color(weak));
                }
                Ok(list) => {
                    let list = list.clone();
                    egui::ScrollArea::vertical()
                        .id_salt("scripts_list")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for n in &list {
                                if ui.selectable_label(set.script == *n, n).clicked() {
                                    set.script = n.clone();
                                }
                            }
                        });
                }
            }
        }
        // スクリプトの頭の引数の記述（# lensbench-arg: --name 既定値  説明）の欄
        if !folder.is_empty() && !set.script.is_empty() {
            let path = std::path::Path::new(&folder).join(&set.script);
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
                            let resp = ui.add(
                                egui::TextEdit::singleline(val)
                                    .hint_text(&spec.default)
                                    .desired_width(200.0),
                            );
                            lensbench_gui_kit::widgets::name_field(&resp, &spec.flag, val);
                            ui.end_row();
                        }
                    });
            }
        }
        ui.horizontal(|ui| {
            ui.label(tr("Arguments"));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut set.args)
                    .hint_text(tr("passed to the script"))
                    .desired_width(260.0),
            );
            lensbench_gui_kit::widgets::name_field(&resp, tr("Script arguments"), &set.args);
        });

        // 実行・停止
        let running = r.running();
        let can_run = !running && py.is_some() && !folder.is_empty() && !set.script.is_empty();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_run, egui::Button::new(tr("▶ Run")))
                .clicked()
            {
                if let Some(py) = &py {
                    r.folders = folders.clone();
                    r.run(py, &folder, &set.script, &set.args, &ctx);
                }
            }
            if ui
                .add_enabled(running, egui::Button::new(tr("■ Stop")))
                .clicked()
            {
                r.stop();
            }
            if ui.button(tr("Clear")).clicked() {
                r.clear_log();
            }
            if ui.button(tr("Copy")).clicked() {
                let text = r.with_log(|l| {
                    l.iter()
                        .map(|x| x.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                ui.ctx().copy_text(text);
            }
            let st = match &r.state {
                State::Idle => String::new(),
                State::Running { script, since } => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    format!(
                        "{script}: {} {:.0} s",
                        tr("running"),
                        since.elapsed().as_secs_f64()
                    )
                }
                State::Done {
                    script,
                    code: Some(0),
                } => format!("{script}: {}", tr("finished")),
                State::Done { script, code } => format!(
                    "{script}: {} ({})",
                    tr("failed"),
                    code.map(|c| c.to_string()).unwrap_or_else(|| "-".into())
                ),
                State::Stopped { script } => format!("{script}: {}", tr("stopped")),
                State::Failed(e) => e.clone(),
            };
            ui.label(RichText::new(st).color(weak));
        });
        if let Some((f, text)) = r.progress() {
            let bar = match f {
                Some(f) => egui::ProgressBar::new(f).show_percentage(),
                None => egui::ProgressBar::new(0.0).animate(true),
            };
            ui.add(if text.is_empty() { bar } else { bar.text(text) });
        }
        // lensbench_client.jobs で流した子（見ている実行の）
        super::script_results_ui::jobs_ui(ui, r, weak);
        ui.label(
            RichText::new(tr(
                "In the script, lensbench_client.Client.from_env() connects to this window (the first tab is the default document); lensbench_client.show(system, name) shows a system in a tab and lensbench_client.progress(fraction, text) the progress here",
            ))
            .small()
            .color(weak),
        );
        ui.separator();

        // スクリプトが出した表・図と前の実行の控え（あれば残りの高さの 6 割）
        if let Some(act) = super::script_results_ui::results_ui(ui, r, weak) {
            self.script_result_act(ui, id, act);
        }
        let r = &mut self.p.scripts;

        // ログ（見える行だけ描く）。前の実行を見ているときはその実行のログ
        let err_col = ui.visuals().error_fg_color;
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
        // ジョブを選んでいるときは、そのジョブの行（jobs が「[名前] 」を付けた行）だけ
        let pick = r
            .job_pick
            .as_deref()
            .map(|j| (format!("[{j}] "), format!("[{j}/")));
        let keep = |t: &str| {
            pick.as_ref()
                .is_none_or(|(a, b)| t.starts_with(a.as_str()) || t.starts_with(b.as_str()))
        };
        if let Some(run) = r.view_run.and_then(|n| r.runs.iter().find(|x| x.n == n)) {
            let lines: Vec<&String> = run.log.iter().filter(|l| keep(l)).collect();
            egui::ScrollArea::both()
                .id_salt(("scripts_log_run", run.n))
                .auto_shrink([false, false])
                .show_rows(ui, row_h, lines.len(), |ui, range| {
                    for l in &lines[range] {
                        ui.label(RichText::new(l.as_str()).monospace());
                    }
                });
            return;
        }
        r.with_log(|lines| {
            let lines: Vec<_> = lines.iter().filter(|l| keep(&l.text)).collect();
            egui::ScrollArea::both()
                .id_salt("scripts_log")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show_rows(ui, row_h, lines.len(), |ui, range| {
                    for l in &lines[range] {
                        let t = RichText::new(&l.text).monospace();
                        ui.label(if l.err { t.color(err_col) } else { t });
                    }
                });
        });
    }
}
