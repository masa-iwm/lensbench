//! スクリプトの実行のカードの中身（アプリ版だけ）: 進み・ジョブの表・`show` の系・表と図（名前で選び、写す・保存する）・ログ。流して
//! いる間も終わった後も同じ形で、中身は履歴の実行が持つ（[`Run`]）

use super::*;
use crate::run_data::RunResult;
use lensbench_gui_model::script::{jobs_text, lock, Job, JobState, Live, Result1, Run, Shown};

/// カードの見方（どの実行のカードにも共通）
#[derive(Default)]
pub(super) struct View {
    /// ジョブの表で選んだジョブ（結果とログをそのジョブだけに）
    pub(super) job_pick: Option<String>,
    /// 結果の図を描いた矩形（図を画像にするとき切り出す）
    pub(super) fig_rect: Option<egui::Rect>,
    /// 選んでいる結果の名前と、図ごとの見せ方
    pub(super) pick: String,
    pub(super) figs: std::collections::HashMap<String, crate::figures::FigState>,
    /// 「実行を保存…」を押した（次の画面でフォルダの窓を出す）
    ask_save: bool,
}

/// カードで頼まれたこと（描いた後に Core が当てる）
enum ResultAct {
    /// 文字を写す
    Copy(String),
    /// 文字をファイルに保存する（フィルタの名前・拡張子・既定の名前・中身）
    Save(&'static str, &'static str, String, String),
    /// 図を画像にする（true は写す、false は PNG で保存）と、その名前
    Shot(bool, String),
    /// 系を開く（新しいタブに。一緒に出した解析のパネルも、その設定で）
    OpenSystem(lensbench_gui_model::script::SysShown),
}

/// 見ている結果（選んだ名前。無ければ最後のもの）
fn picked<'a>(r: &View, run: &'a Run) -> Option<&'a Result1> {
    run.picked(r.job_pick.as_deref(), &r.pick)
}

/// 実行 no の中身を描く
fn run_ui(ui: &mut Ui, r: &mut View, no: (u64, u64), run: &Run) -> Option<ResultAct> {
    let mut act = None;
    let weak = theme::weak_text(ui.visuals());
    if !run.args.is_empty() {
        ui.label(RichText::new(run.args.join(" ")).small().color(weak));
    }
    jobs_ui(ui, r, &run.jobs, weak);
    // ジョブの表で選んだジョブの結果・系・ログだけ
    let job = r.job_pick.clone();
    let job = job.as_deref();
    // その実行が show で出した系（押すと新しいタブに開く）
    if run.systems_of(job).next().is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Systems")).color(weak));
            for x in run.systems_of(job) {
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
    let list: Vec<&Result1> = run.results_of(job).collect();
    let tall = ui.available_height();
    if let Some(last) = list.last() {
        if !list.iter().any(|x| x.name == r.pick) {
            r.pick = last.name.clone();
        }
        ui.horizontal_wrapped(|ui| {
            for x in &list {
                if ui.selectable_label(r.pick == x.name, &x.name).clicked() {
                    r.pick = x.name.clone();
                }
            }
            if let Some(x) = list.iter().find(|x| x.name == r.pick) {
                // 図の対数・干渉縞
                if matches!(x.shown, Shown::Figure(_)) {
                    let (id, st) = (fig_id(no), r.figs.entry(x.name.clone()).or_default());
                    if let Some(h) = crate::figure_view::head(ui.ctx(), id, &x.name) {
                        crate::figure_view::fields(ui, &h, st);
                    }
                }
            }
        });
        if let Some(x) = list.iter().find(|x| x.name == r.pick) {
            let h = (tall * 0.6).max(RESULT_H);
            // 図の矩形は Core が画像にするときに切り出す
            let resp = ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                ui.set_min_height(h);
                match &x.shown {
                    Shown::Table { columns, rows } => result_table(ui, &x.name, columns, rows),
                    Shown::Figure(f) => {
                        // 図の見せ方は実行をまたいで名前ごとに 1 つ（前の実行の同じ図も同じ見方で比べる）
                        let st = r.figs.entry(x.name.clone()).or_default();
                        if !crate::figure_view::show_given(ui, (fig_id(no), &x.name), x.gen, f, st)
                        {
                            ui.label(RichText::new(tr("The figure is empty")).color(weak));
                        }
                    }
                }
            });
            r.fig_rect = Some(resp.response.rect);
        }
    }
    log_ui(ui, no, run, job, weak);
    act
}

/// 表・図とログの、低いカードでの高さ（あふれた分はカードの中で送る）
const RESULT_H: f32 = 180.0;
const LOG_H: f32 = 90.0;

/// 実行 no（文書と履歴の番号）の図の番号（解析のパネル・実行のパネルの番号と重ならない）
fn fig_id(no: (u64, u64)) -> u64 {
    SCRIPT_ID + (no.0 << 32) + no.1
}

/// 図の番号 id がスクリプトの実行の図なら、その実行（[`fig_id`] の逆）
pub(super) fn run_of(id: u64) -> Option<(u64, u64)> {
    (SCRIPT_ID..super::run_ana::RUN_ID)
        .contains(&id)
        .then(|| ((id - SCRIPT_ID) >> 32, id & u64::from(u32::MAX)))
}

const SCRIPT_ID: u64 = 1 << 61;

/// ログ（見える行だけ描く）。ジョブを選んでいるときは、そのジョブの行（jobs が「[名前] 」を付けた行）だけ
fn log_ui(ui: &mut Ui, no: (u64, u64), run: &Run, job: Option<&str>, weak: Color32) {
    let lines = run.log_of(job);
    if lines.is_empty() {
        return;
    }
    ui.label(RichText::new(tr("Log")).small().color(weak));
    let err = theme::error(ui.visuals());
    let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
    egui::ScrollArea::both()
        .id_salt(("scripts_log", no))
        .auto_shrink([false, true])
        .max_height(ui.available_height().max(LOG_H))
        .stick_to_bottom(true)
        .show_rows(ui, row_h, lines.len(), |ui, range| {
            for l in &lines[range] {
                let t = RichText::new(&l.text).monospace();
                ui.label(if l.err { t.color(err) } else { t });
            }
        });
}

/// ジョブの表（`lensbench_client.jobs` で流した子）: 名前・進み具合・様子。名前を押すと結果とログをそのジョブだけにする
fn jobs_ui(ui: &mut Ui, r: &mut View, jobs: &[Job], weak: Color32) {
    if r.job_pick
        .as_ref()
        .is_some_and(|p| !jobs.iter().any(|j| &j.name == p))
    {
        r.job_pick = None;
    }
    if jobs.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.strong(tr("Jobs"));
        ui.label(RichText::new(jobs_text(jobs)).color(weak));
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
                    let st = RichText::new(j.state_text());
                    let st = match j.state {
                        JobState::Waiting | JobState::Done => st.color(weak),
                        JobState::Running => st,
                        JobState::Failed(_) => st.color(err),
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

/// 一覧の項目: 名前と、押したときに作るもの
type Items<'a> = Vec<(&'static str, Box<dyn Fn() -> ResultAct + 'a>)>;

/// 選んだ結果を写す項目（表はタブ区切りか CSV、図は画像か図の記述の JSON）
fn copy_items(ui: &mut Ui, x: &Result1) -> Option<ResultAct> {
    use lensbench_gui_model::script::table_text;
    let items: Items<'_> = match &x.shown {
        Shown::Table { columns, rows } => vec![
            (
                tr("Text (tab-separated)"),
                Box::new(|| ResultAct::Copy(table_text(columns, rows, '\t'))),
            ),
            (
                tr("CSV"),
                Box::new(|| ResultAct::Copy(table_text(columns, rows, ','))),
            ),
        ],
        Shown::Figure(f) => vec![
            (
                tr("Figure as image"),
                Box::new(|| ResultAct::Shot(true, x.name.clone())),
            ),
            (
                tr("JSON"),
                Box::new(|| ResultAct::Copy(serde_json::to_string_pretty(f).unwrap_or_default())),
            ),
        ],
    };
    press_one(ui, items)
}

/// 選んだ結果を保存する項目（表は CSV、図は PNG か図の記述の JSON）
fn save_items(ui: &mut Ui, x: &Result1) -> Option<ResultAct> {
    use lensbench_gui_model::script::table_text;
    let name = &x.name;
    let items: Items<'_> = match &x.shown {
        Shown::Table { columns, rows } => vec![(
            tr("CSV…"),
            Box::new(move || {
                let t = table_text(columns, rows, ',');
                ResultAct::Save("CSV", "csv", format!("{name}.csv"), t)
            }),
        )],
        Shown::Figure(f) => vec![
            (
                tr("Figure as image (PNG)…"),
                Box::new(move || ResultAct::Shot(false, name.clone())),
            ),
            (
                tr("JSON…"),
                Box::new(move || {
                    let t = serde_json::to_string_pretty(f).unwrap_or_default();
                    ResultAct::Save("JSON", "json", format!("{name}.json"), t)
                }),
            ),
        ],
    };
    press_one(ui, items)
}

/// 名前のボタンを並べ、押したものを作って一覧を閉じる
fn press_one(ui: &mut Ui, items: Items<'_>) -> Option<ResultAct> {
    let mut out = None;
    for (name, make) in items {
        if ui.button(name).clicked() {
            out = Some(make());
            ui.close();
        }
    }
    out
}

impl Core {
    /// スクリプトの実行 no の「…」の項目: 見ている結果・実行の束の保存とログの写し
    pub(super) fn script_items(&mut self, ui: &mut Ui, id: u64, no: u64) {
        let Some(live) = self.live_of(no) else {
            return;
        };
        let act = {
            let run = lock(&live);
            let mut act = None;
            if let Some(x) = picked(&self.p.script_view, &run) {
                act = lensbench_gui_kit::widgets::menu::menu_button(
                    ui,
                    tr("Save the result"),
                    |ui| save_items(ui, x),
                )
                .inner
                .flatten();
            }
            if ui
                .button(tr("Save run…"))
                .on_hover_text(tr(
                    "Saves the results, the systems shown and the log of this run to a folder",
                ))
                .clicked()
            {
                self.p.script_view.ask_save = true;
                ui.close();
            }
            if ui.button(tr("Copy the log")).clicked() {
                act = Some(ResultAct::Copy(run.log_text()));
                ui.close();
            }
            act
        };
        if let Some(a) = act {
            self.script_result_act(ui, id, a);
        }
    }

    /// スクリプトの実行 no の題の行: 見ている結果のコピーと図の見方。フォルダの窓の答えもここで受ける
    pub(super) fn script_head(&mut self, ui: &mut Ui, id: u64, no: u64) {
        let Some(live) = self.live_of(no) else {
            return;
        };
        // フォルダの窓の答えは、一覧を閉じた後のフレームで来る
        let ask = std::mem::take(&mut self.p.script_view.ask_save);
        let new = crate::files::FileDialog::new;
        if let Some(base) = crate::files::open_folder("scripts-save-run", ask, new) {
            let run = lock(&live).clone();
            self.save_script_run(&run, no, &base);
        }
        let mut act = None;
        {
            let run = lock(&live);
            let Some(x) = picked(&self.p.script_view, &run) else {
                return;
            };
            super::card_head::copy_button(ui, Ok(()), |ui| {
                act = copy_items(ui, x);
                false
            });
            if matches!(x.shown, Shown::Figure(_)) {
                let fig = fig_id((self.d.id, no));
                let st = self.p.script_view.figs.entry(x.name.clone()).or_default();
                super::card_head::view_choice(ui, fig, &x.name, &mut st.view);
            }
        }
        if let Some(a) = act {
            self.script_result_act(ui, id, a);
        }
    }

    /// 履歴のスクリプトの実行 no の中身
    fn live_of(&self, no: u64) -> Option<Live> {
        match &self.d.p.runs.get(no)?.result.result {
            Some(RunResult::Script(live)) => Some(live.clone()),
            _ => None,
        }
    }

    /// 実行 no のカードの中身。流している間は進みも
    pub(super) fn script_card(&mut self, ui: &mut Ui, id: u64, no: u64) {
        let Some(live) = self.live_of(no) else {
            return;
        };
        let running = self
            .d
            .p
            .runs
            .get(no)
            .is_some_and(crate::run_data::Run::running);
        let act = {
            let g = lock(&live);
            if running {
                self.script_progress(ui, &g);
            }
            run_ui(ui, &mut self.p.script_view, (self.d.id, no), &g)
        };
        if let Some(a) = act {
            self.script_result_act(ui, id, a);
        }
    }

    /// 流しているスクリプトの進み（割合と文。知らせていなければ秒数）
    fn script_progress(&self, ui: &mut Ui, run: &Run) {
        let secs = lensbench_gui_model::run_out::secs_text(self.p.scripts.secs());
        let (f, text) = run.progress.clone().unwrap_or_default();
        let text = format!("{text} · {secs}");
        let bar = match f {
            Some(f) => egui::ProgressBar::new(f),
            None => egui::ProgressBar::new(0.0).animate(true),
        };
        ui.add(bar.text(text.trim_start_matches(" · ")));
    }

    /// 実行 run（番号 no）をフォルダ base の中に束として書く
    pub(super) fn save_script_run(&mut self, run: &Run, no: u64, base: &std::path::Path) {
        let stem = std::path::Path::new(&run.script).file_stem();
        let stem = stem.map_or_else(|| "run".into(), |s| s.to_string_lossy());
        let dir = base.join(format!("{stem}-{no}"));
        match lensbench_gui_model::script::save_run(&dir, run) {
            Ok(()) => self.info(format!("{}: {}", tr("Saved the run"), dir.display())),
            Err(e) => self.fail(format!("{}: {e}", dir.display())),
        }
    }

    /// カードで頼まれたことを当てる（図の画像はパネル id の矩形を画面の写しから切り出す）
    fn script_result_act(&mut self, ui: &Ui, id: u64, act: ResultAct) {
        match act {
            ResultAct::Copy(t) => ui.ctx().copy_text(t),
            ResultAct::Save(filter, ext, name, text) => self.save_text(filter, ext, &name, text),
            ResultAct::Shot(copy, name) => {
                if let Some(r) = self.p.script_view.fig_rect {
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
        }
    }
}

/// スクリプトが出した表（見出しの行と文字の行。行が多くても見える行だけ描く）
fn result_table(ui: &mut Ui, name: &str, columns: &[String], rows: &[Vec<String>]) {
    let n = columns
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::ScrollArea::both()
        .id_salt(("scripts_table", name))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            lensbench_gui_kit::widgets::table(ui)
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
