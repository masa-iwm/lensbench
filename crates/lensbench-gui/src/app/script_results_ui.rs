//! スクリプトのパネルの結果: 表・図を名前の札で選んで見せ、写す・保存する。前の実行の結果も札で残す（アプリ版だけ）

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::scripts::{Job, JobState, Result1, Runner, Shown};

/// 結果の欄で頼まれたこと（パネルを描いた後に Core が当てる）
#[cfg(not(target_arch = "wasm32"))]
pub(super) enum ResultAct {
    /// 文字を写す
    Copy(String),
    /// 文字をファイルに保存する（フィルタの名前・拡張子・既定の名前・中身）
    Save(&'static str, &'static str, String, String),
    /// 図を画像にする（true は写す、false は PNG で保存）と、その名前
    Shot(bool, String),
    /// 系を開く（新しいタブに。一緒に出した解析のパネルも、その設定で）
    OpenSystem(crate::script_results::SysShown),
    /// 状態の行に出す（束の保存・読み込みの結果）
    Status(String, bool),
}

/// 結果の欄を描く。前の実行の控えの札（今の実行と、新しい順に前の実行）、結果の名前の札、選んだ表・図と写す・保存のメニュー
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn results_ui(ui: &mut Ui, r: &mut Runner, weak: Color32) -> Option<ResultAct> {
    let mut act = None;
    // 実行を束に保存する・束を開く（保存するのは見ている実行）
    ui.horizontal(|ui| {
        let save = ui
            .button(tr("Save run…"))
            .on_hover_text(tr(
                "Saves the results, the systems shown and the log of the run you are looking at to a folder",
            ))
            .clicked();
        let open = ui
            .button(tr("Open run…"))
            .on_hover_text(tr(
                "Opens a saved run (also one written by lensbench_client.record outside the window)",
            ))
            .clicked();
        if let Some(p) = crate::files::open_folder("scripts-save-run", save, crate::files::FileDialog::new) {
            act = Some(save_run(r, &p));
        }
        if let Some(p) = crate::files::open_folder("scripts-open-run", open, crate::files::FileDialog::new) {
            act = Some(match r.open_run(&p) {
                Ok(()) => ResultAct::Status(format!("{}: {}", tr("Opened the run"), p.display()), false),
                Err(e) => ResultAct::Status(e, true),
            });
        }
    });
    let cur = r.results.clone();
    let cur = cur.lock().unwrap_or_else(|e| e.into_inner());
    let cur_sys = r.systems.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if cur.is_empty() && cur_sys.is_empty() && r.runs.is_empty() {
        return act;
    }
    // 見ている実行（控えに無くなったら今の実行へ）
    if r.view_run.is_some_and(|n| !r.runs.iter().any(|x| x.n == n)) {
        r.view_run = None;
    }
    if !r.runs.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Run")).color(weak));
            let now = format!("#{} {}", r.run_no, r.run_script);
            if ui
                .selectable_label(r.view_run.is_none(), now)
                .on_hover_text(tr("The results of the current (or last) run"))
                .clicked()
            {
                r.view_run = None;
            }
            for x in &r.runs {
                let t = match &x.opened {
                    Some(d) => format!(
                        "📂 {}",
                        d.file_name()
                            .map(|f| f.to_string_lossy())
                            .unwrap_or_default()
                    ),
                    None => format!("#{} {}", x.n, x.script),
                };
                if ui.selectable_label(r.view_run == Some(x.n), t).clicked() {
                    r.view_run = Some(x.n);
                }
            }
        });
    }
    let runs = std::mem::take(&mut r.runs);
    let (list, systems): (&[Result1], &[crate::script_results::SysShown]) = match r.view_run {
        None => (&cur, &cur_sys),
        Some(n) => runs
            .iter()
            .find(|x| x.n == n)
            .map(|x| (x.results.as_slice(), x.systems.as_slice()))
            .unwrap_or((&[], &[])),
    };
    // ジョブの表で選んだジョブの結果・系だけ
    let pick = r.job_pick.clone();
    let mine = |j: &Option<String>| {
        pick.as_deref().is_none_or(|p| {
            j.as_deref()
                .is_some_and(|j| j == p || j.starts_with(&format!("{p}/")))
        })
    };
    let list: Vec<Result1> = list.iter().filter(|x| mine(&x.job)).cloned().collect();
    let systems: Vec<_> = systems.iter().filter(|x| mine(&x.job)).cloned().collect();
    let (list, systems) = (list.as_slice(), systems.as_slice());
    // その実行が show で出した系（押すと新しいタブに開く）
    if !systems.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Systems")).color(weak));
            for x in systems {
                let tip = match &x.panel {
                    Some(k) => format!("{}\n{}: {}", x.path.display(), tr("Panel"), k),
                    None => x.path.display().to_string(),
                };
                if ui
                    .button(format!("🗗 {}", x.name))
                    .on_hover_text(tip)
                    .clicked()
                {
                    act = Some(ResultAct::OpenSystem(x.clone()));
                }
            }
        });
    }
    if list.is_empty() {
        ui.label(RichText::new(tr("No results yet")).color(weak));
    } else {
        if !list.iter().any(|x| x.name == r.pick) {
            r.pick = list[list.len() - 1].name.clone();
        }
        ui.horizontal_wrapped(|ui| {
            for x in list {
                if ui.selectable_label(r.pick == x.name, &x.name).clicked() {
                    r.pick = x.name.clone();
                }
            }
            if let Some(x) = list.iter().find(|x| x.name == r.pick) {
                ui.separator();
                if let Some(a) = export_menu(ui, x) {
                    act = Some(a);
                }
                // 図の見方と、対数・干渉縞
                if matches!(x.shown, Shown::Figure(_)) {
                    let (id, st) = (
                        fig_id(r.view_run),
                        r.figs.entry(x.name.clone()).or_default(),
                    );
                    super::card_head::view_choice(ui, id, &x.name, &mut st.view);
                    if let Some(h) = crate::figure_view::head(ui, id, &x.name) {
                        crate::figure_view::fields(ui, &h, st);
                    }
                }
            }
        });
        let h = (ui.available_height() * 0.6).max(120.0);
        if let Some(x) = list.iter().find(|x| x.name == r.pick) {
            // 図の矩形は Core が画像にするときに切り出す（パネルの id で控える）
            let resp = ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                ui.set_min_height(h);
                match &x.shown {
                    Shown::Table { columns, rows } => result_table(ui, &x.name, columns, rows),
                    Shown::Figure(f) => {
                        // 図の見せ方は実行をまたいで名前ごとに 1 つ（前の実行の同じ図も同じ見方で比べる）
                        let st = r.figs.entry(x.name.clone()).or_default();
                        let salt = (fig_id(r.view_run), x.name.as_str());
                        if !crate::figure_view::show_given(ui, (salt.0, salt.1), x.gen, f, st) {
                            ui.label(RichText::new(tr("The figure is empty")).color(weak));
                        }
                    }
                }
            });
            r.fig_rect = Some(resp.response.rect);
        }
    }
    r.runs = runs;
    ui.separator();
    act
}

/// 実行 run（None は今の実行）の図の番号（解析のパネル・実行のパネルの番号と重ならない）
#[cfg(not(target_arch = "wasm32"))]
fn fig_id(run: Option<u64>) -> u64 {
    (1 << 61) + run.map_or(0, |n| n + 1)
}

/// ジョブの表（`lensbench_client.jobs` で流した子）: 名前・進み具合・様子。名前を押すと結果とログをそのジョブだけにする
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn jobs_ui(ui: &mut Ui, r: &mut Runner, weak: Color32) {
    let jobs: Vec<Job> = match r.view_run {
        None => r.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        Some(n) => r
            .runs
            .iter()
            .find(|x| x.n == n)
            .map(|x| x.jobs.clone())
            .unwrap_or_default(),
    };
    if r.job_pick
        .as_ref()
        .is_some_and(|p| !jobs.iter().any(|j| &j.name == p))
    {
        r.job_pick = None;
    }
    if jobs.is_empty() {
        return;
    }
    let count = |f: fn(&JobState) -> bool| jobs.iter().filter(|j| f(&j.state)).count();
    let (done, failed, running) = (
        count(|s| *s == JobState::Done),
        count(|s| matches!(s, JobState::Failed(_))),
        count(|s| *s == JobState::Running),
    );
    ui.horizontal(|ui| {
        ui.strong(tr("Jobs"));
        ui.label(
            RichText::new(format!(
                "{done}/{} {} · {running} {} · {failed} {}",
                jobs.len(),
                tr("finished"),
                tr("running"),
                tr("failed")
            ))
            .color(weak),
        );
        if ui
            .selectable_label(r.job_pick.is_none(), tr("All"))
            .on_hover_text(tr("Show the results and the log of all jobs"))
            .clicked()
        {
            r.job_pick = None;
        }
    });
    let err = ui.visuals().error_fg_color;
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    egui::ScrollArea::vertical()
        .id_salt("scripts_jobs")
        .max_height(row_h * 6.0)
        .auto_shrink([false, true])
        .show_rows(ui, row_h, jobs.len(), |ui, range| {
            for j in &jobs[range] {
                ui.horizontal(|ui| {
                    let on = r.job_pick.as_deref() == Some(j.name.as_str());
                    let resp = ui
                        .add_sized(
                            [140.0, row_h - 4.0],
                            egui::Button::selectable(on, &j.name).truncate(),
                        )
                        .on_hover_text(tr("Show only this job's results and log"));
                    if resp.clicked() {
                        r.job_pick = if on { None } else { Some(j.name.clone()) };
                    }
                    let st = match j.state {
                        JobState::Waiting => RichText::new(tr("waiting")).color(weak),
                        JobState::Running => RichText::new(tr("running")),
                        JobState::Done => RichText::new(tr("finished")).color(weak),
                        JobState::Failed(c) => RichText::new(format!(
                            "{} ({})",
                            tr("failed"),
                            c.map(|c| c.to_string()).unwrap_or_else(|| "-".into())
                        ))
                        .color(err),
                    };
                    let bar = match (j.state, j.fraction) {
                        (JobState::Running, None) => egui::ProgressBar::new(0.0).animate(true),
                        (_, f) => egui::ProgressBar::new(f.unwrap_or(0.0)),
                    }
                    .desired_width(180.0)
                    .desired_height(row_h - 8.0);
                    ui.add(if j.text.is_empty() {
                        bar
                    } else {
                        bar.text(j.text.as_str())
                    });
                    ui.label(st);
                });
            }
        });
}

/// 見ている実行を、選んだフォルダの下の「スクリプトの名前-番号」のフォルダに束として保存する
#[cfg(not(target_arch = "wasm32"))]
fn save_run(r: &Runner, base: &std::path::Path) -> ResultAct {
    let run = match r.view_run {
        None => r.current_run(),
        Some(n) => match r.runs.iter().find(|x| x.n == n) {
            Some(x) => x.clone(),
            None => return ResultAct::Status(tr("No run to save").into(), true),
        },
    };
    let stem = std::path::Path::new(&run.script)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "run".into());
    let dir = match &run.opened {
        Some(d) => base.join(d.file_name().unwrap_or_default()),
        None => base.join(format!("{stem}-{}", run.n)),
    };
    match crate::script_results::save_run(&dir, &run) {
        Ok(()) => ResultAct::Status(format!("{}: {}", tr("Saved the run"), dir.display()), false),
        Err(e) => ResultAct::Status(format!("{}: {e}", dir.display()), true),
    }
}

/// 選んだ結果を写す・保存するメニュー（表はタブ区切りで写す・CSV で保存、図は画像・PNG・図の記述の JSON）
#[cfg(not(target_arch = "wasm32"))]
fn export_menu(ui: &mut Ui, x: &Result1) -> Option<ResultAct> {
    use crate::script_results::table_text;
    let mut act = None;
    let name = x.name.clone();
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Copy ▼"), |ui| match &x.shown {
        Shown::Table { columns, rows } => {
            if ui.button(tr("Text (tab-separated)")).clicked() {
                act = Some(ResultAct::Copy(table_text(columns, rows, '\t')));
                ui.close();
            }
            if ui.button(tr("CSV")).clicked() {
                act = Some(ResultAct::Copy(table_text(columns, rows, ',')));
                ui.close();
            }
        }
        Shown::Figure(f) => {
            if ui.button(tr("Figure as image")).clicked() {
                act = Some(ResultAct::Shot(true, name.clone()));
                ui.close();
            }
            if ui.button(tr("JSON")).clicked() {
                act = Some(ResultAct::Copy(
                    serde_json::to_string_pretty(f).unwrap_or_default(),
                ));
                ui.close();
            }
        }
    });
    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Save ▼"), |ui| match &x.shown {
        Shown::Table { columns, rows } => {
            if ui.button(tr("CSV…")).clicked() {
                act = Some(ResultAct::Save(
                    "CSV",
                    "csv",
                    format!("{name}.csv"),
                    table_text(columns, rows, ','),
                ));
                ui.close();
            }
        }
        Shown::Figure(f) => {
            if ui.button(tr("Figure as image (PNG)…")).clicked() {
                act = Some(ResultAct::Shot(false, name.clone()));
                ui.close();
            }
            if ui.button(tr("JSON…")).clicked() {
                act = Some(ResultAct::Save(
                    "JSON",
                    "json",
                    format!("{name}.json"),
                    serde_json::to_string_pretty(f).unwrap_or_default(),
                ));
                ui.close();
            }
        }
    });
    act
}

impl Core {
    /// 結果の欄で頼まれたことを当てる（図の画像はパネル id の矩形を画面の写しから切り出す）
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn script_result_act(&mut self, ui: &Ui, id: u64, act: ResultAct) {
        match act {
            ResultAct::Copy(t) => ui.ctx().copy_text(t),
            ResultAct::Save(filter, ext, name, text) => self.save_text(filter, ext, &name, text),
            ResultAct::Shot(copy, name) => {
                if let Some(r) = self.p.scripts.fig_rect {
                    self.fig_rects.insert(id, r);
                }
                self.shot = Some((id, copy, name));
                lensbench_gui_kit::image_util::request_screenshot(ui.ctx());
            }
            ResultAct::OpenSystem(x) => {
                self.msgs.push(Msg::OpenFile(x.path));
                // 一緒に出した解析のパネルは、系を開いたタブに（gui_open と同じ頼みで、次の画面で出す）
                if let Some(Kind::Analysis(mut cfg)) =
                    x.panel.as_deref().and_then(crate::layout::panel_kind)
                {
                    let set = x.params.is_some();
                    if let Some(m) = &x.params {
                        crate::layout::set_params(&mut cfg, m);
                    }
                    super::serve_gui::ask_panel(Kind::Analysis(cfg), set);
                }
            }
            ResultAct::Status(t, true) => self.fail(t),
            ResultAct::Status(t, false) => self.info(t),
        }
    }
}

/// スクリプトが出した表（見出しの行と文字の行。行が多くても見える行だけ描く）
#[cfg(not(target_arch = "wasm32"))]
fn result_table(ui: &mut Ui, name: &str, columns: &[String], rows: &[Vec<String>]) {
    let n = columns
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::ScrollArea::both()
        .id_salt(("scripts_table", name))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui_extras::TableBuilder::new(ui)
                .edge_margin(false)
                .id_salt(("scripts_table_rows", name))
                .striped(true)
                .columns(
                    egui_extras::Column::auto().at_least(60.0).resizable(true),
                    n,
                )
                .header(row_h, |mut h| {
                    for i in 0..n {
                        h.col(|ui| {
                            ui.strong(columns.get(i).map(String::as_str).unwrap_or(""));
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, rows.len(), |mut row| {
                        let r = &rows[row.index()];
                        for i in 0..n {
                            row.col(|ui| {
                                ui.label(r.get(i).map(String::as_str).unwrap_or(""));
                            });
                        }
                    });
                });
        });
}
