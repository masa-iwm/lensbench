//! スクリプトのパネルの裏（アプリ版だけ）: 利用者が選んだフォルダーの Python スクリプトを、PC に入っている Python で
//! 別のプロセスに流し、標準出力・標準エラーをログに集める。
//!
//! 流す間、窓は自分のプロセスでパイプの serve を待ち受け（[`lensbench_engine::serve::gui::host_scripts`]。
//! serve --gui と同じ場で親子が逆）、子のプロセスに環境変数 `LENSBENCH_GUI` でパイプを渡す。スクリプトは
//! `lensbench_client.Client.from_env()` で窓の系につなぐ。窓と同じ版の `lensbench_client.py` を一時フォルダーに置いて
//! PYTHONPATH の先頭に足すので、wheel を入れていない Python でもつなげる。Python が無くても、ほかの機能は今までどおり

use serde::{Deserialize, Serialize};

/// スクリプトのパネルの好み（[`crate::app::Settings`] に持つ）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ScriptSet {
    /// Python の起こし方（例 `py -3`、`C:\Python312\python.exe`）。空なら Windows は `py -3`・`python`、ほかは
    /// `python3`・`python` の順に探す
    pub python: String,
    /// スクリプトのフォルダー（流すのはここの .py だけ）
    pub folder: String,
    /// 選んでいるスクリプト（フォルダーの中の名前）
    pub script: String,
    /// スクリプトに渡す引数（空白で区切る。空白を含む引数は "…" で囲む）
    pub args: String,
}

/// 引数の文字列を空白で区切る（"…" の中の空白は区切らない）
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for ch in s.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// スクリプトの頭の引数の記述 1 つ（`# lensbench-arg: --name 既定値  説明`）か、環境変数の記述
/// （`# lensbench-env: NAME 既定値  説明`）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ArgSpec {
    /// 引数の名前か環境変数の名前
    pub flag: String,
    /// 環境変数（false は引数）
    pub env: bool,
    pub default: String,
    pub help: String,
}

/// スクリプトの頭（最初の 60 行）から引数の記述を読む。既定値は `"…"` で囲めば空白を含められ、説明は 2 つ以上の空白の後
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn arg_specs(text: &str) -> Vec<ArgSpec> {
    text.lines()
        .take(60)
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix('#')?.trim_start();
            let (env, rest) = match rest.strip_prefix("lensbench-arg:") {
                Some(r) => (false, r),
                None => (true, rest.strip_prefix("lensbench-env:")?),
            };
            let rest = rest.trim();
            let (spec, help) = match rest.find("  ") {
                Some(i) => (&rest[..i], rest[i..].trim()),
                None => (rest, ""),
            };
            let mut parts = split_args(spec).into_iter();
            let flag = parts.next()?;
            Some(ArgSpec {
                flag,
                env,
                default: parts.collect::<Vec<_>>().join(" "),
                help: help.to_string(),
            })
        })
        .collect()
}

/// Python の起こし方の候補（設定の文字列、空なら OS ごとの既定の並び）。ファイルとしてあれば空白を含んでもそのまま
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn python_candidates(set: &str) -> Vec<Vec<String>> {
    let set = set.trim();
    if set.is_empty() {
        return if cfg!(windows) {
            vec![vec!["py".into(), "-3".into()], vec!["python".into()]]
        } else {
            vec![vec!["python3".into()], vec!["python".into()]]
        };
    }
    let unq = set.trim_matches('"');
    if std::path::Path::new(unq).is_file() {
        return vec![vec![unq.to_string()]];
    }
    vec![split_args(set)]
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    pub(crate) use crate::script_results::{
        parse_result, put_job, put_result, Item, Job, JobState, Result1, Run, Shown, JOB_MARK,
        RESULT_MARK,
    };
    use lensbench_gui_base::i18n::tr;
    use std::io::{BufRead, BufReader, Read};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};

    /// 進み具合の行の頭（`lensbench_client.progress` が書く。ログに出さない）
    const PROGRESS_MARK: &str = "\u{1e}lensbench-progress ";

    /// スクリプトの進み具合（割合。None は割合なし）と文
    pub(crate) type Progress = (Option<f32>, String);

    /// ログに残す行の上限（古い行から捨てる）
    const LOG_MAX: usize = 5000;

    /// 窓と同じ版のクライアント（スクリプトの PYTHONPATH の先頭に置く）
    const CLIENT_PY: &str = include_str!("../../lensbench-py/lensbench_client.py");

    /// 探した Python（起こし方と `--version` の答え）か、見つからない理由
    pub(crate) type Found = Result<(Vec<String>, String), String>;

    /// 流したスクリプトの様子
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) enum State {
        Idle,
        Running {
            script: String,
            since: web_time::Instant,
        },
        /// 終わった（終了コード。None はシグナルなどで止まった）
        Done {
            script: String,
            code: Option<i32>,
        },
        Stopped {
            script: String,
        },
        Failed(String),
    }

    /// ログの 1 行（標準エラーか）
    #[derive(Debug, Clone)]
    pub(crate) struct Line {
        pub text: String,
        pub err: bool,
    }

    /// スクリプトのパネルの裏（窓で 1 つ）
    pub(crate) struct Runner {
        child: Option<Child>,
        pub state: State,
        log: Arc<Mutex<Vec<Line>>>,
        /// 流しているスクリプトが最後に知らせた進み具合
        progress: Arc<Mutex<Option<Progress>>>,
        /// スクリプトが出した表・図（出た順、同じ名前は置き換え）
        pub(crate) results: Arc<Mutex<Vec<Result1>>>,
        /// 今の実行が `show` で出した系（名前と系のファイル）
        pub(crate) systems: Arc<Mutex<Vec<crate::script_results::SysShown>>>,
        /// 今の実行のジョブ（`lensbench_client.jobs` の子）
        pub(crate) jobs: Arc<Mutex<Vec<Job>>>,
        /// ジョブの表で選んだジョブ（結果とログをそのジョブだけに）
        pub(crate) job_pick: Option<String>,
        /// 前の実行の結果（新しい順）と、今の実行の番号・スクリプト
        pub(crate) runs: Vec<Run>,
        pub(crate) run_no: u64,
        pub(crate) run_script: String,
        /// 今の実行の引数と始めた時刻（束に残す）
        run_args: Vec<String>,
        run_started: String,
        /// 見ている実行（None は今の実行）
        pub(crate) view_run: Option<u64>,
        /// 開いた束の数（開いた束の番号）
        opened_no: u64,
        /// 結果の図を描いた矩形（図を画像にするとき切り出す）
        pub(crate) fig_rect: Option<egui::Rect>,
        /// 結果のパネルで選んでいる名前と、図ごとの見せ方
        pub(crate) pick: String,
        pub(crate) figs: std::collections::HashMap<String, crate::figures::FigState>,
        /// 探した Python（設定の文字列ごと。探している間は答えが None）
        found: Option<(String, Arc<Mutex<Option<Found>>>)>,
        /// フォルダーの .py の一覧（読んだフォルダー）。毎フレーム読まない
        list: Option<(String, Result<Vec<String>, String>)>,
        /// 選んだスクリプトの引数の記述と、欄の値（スクリプトのパスごと。選びを変えたときに読む）
        pub(crate) form: Option<(PathBuf, Vec<(ArgSpec, String)>)>,
        /// 窓が待ち受けを始めた（窓が serve の文書の表を追い始める。[`Runner::take_hosted`]）
        hosted: bool,
        repaint: Option<egui::Context>,
        /// 窓のガラスとレンズカタログのフォルダー（{glass_dirs, lens_catalogs}）。子に環境変数 `LENSBENCH_GUI_FOLDERS` で
        /// 渡し、スクリプトの `show`・`connect` が開く文書は、フォルダーを書かなければ窓と同じものを使う
        pub(crate) folders: serde_json::Value,
    }

    impl Default for Runner {
        fn default() -> Self {
            Runner {
                child: None,
                state: State::Idle,
                log: Arc::new(Mutex::new(Vec::new())),
                progress: Arc::new(Mutex::new(None)),
                results: Arc::new(Mutex::new(Vec::new())),
                systems: Arc::new(Mutex::new(Vec::new())),
                jobs: Arc::new(Mutex::new(Vec::new())),
                job_pick: None,
                runs: Vec::new(),
                run_no: 0,
                run_script: String::new(),
                run_args: Vec::new(),
                run_started: String::new(),
                view_run: None,
                opened_no: 0,
                fig_rect: None,
                pick: String::new(),
                figs: Default::default(),
                form: None,
                found: None,
                list: None,
                hosted: false,
                repaint: None,
                folders: serde_json::Value::Null,
            }
        }
    }

    impl Drop for Runner {
        fn drop(&mut self) {
            if let Some(c) = self.child.as_mut() {
                kill_tree(c);
            }
        }
    }

    impl Runner {
        /// 設定の文字列 set の Python を探す（裏で `--version` を流す。同じ文字列は 1 度だけ）。探している間は None
        pub(crate) fn python(&mut self, set: &str, ctx: &egui::Context) -> Option<Found> {
            if self.found.as_ref().is_none_or(|(s, _)| s != set) {
                let slot = Arc::new(Mutex::new(None));
                let (out, cands, ctx) = (slot.clone(), python_candidates(set), ctx.clone());
                std::thread::spawn(move || {
                    let r = probe(&cands);
                    *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                    ctx.request_repaint();
                });
                self.found = Some((set.to_string(), slot));
            }
            let (_, slot) = self.found.as_ref()?;
            slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
        }

        /// 探し直す（Python を入れた後など）
        pub(crate) fn reprobe(&mut self) {
            self.found = None;
        }

        /// フォルダーの .py の一覧（名前の順。読んだものを使い、フォルダーが変わったら読み直す）
        pub(crate) fn scripts(&mut self, folder: &str) -> &Result<Vec<String>, String> {
            if self.list.as_ref().is_none_or(|(f, _)| f != folder) {
                self.list = Some((folder.to_string(), list_py(Path::new(folder))));
            }
            &self.list.as_ref().expect("set above").1
        }

        /// スクリプト path の引数の欄（パスが変わったら頭を読み直す。値は既定値から）
        pub(crate) fn form(&mut self, path: &Path) -> &mut Vec<(ArgSpec, String)> {
            if self.form.as_ref().is_none_or(|(p, _)| p != path) {
                let specs = std::fs::read_to_string(path)
                    .map(|t| arg_specs(&t))
                    .unwrap_or_default();
                let v = specs
                    .into_iter()
                    .map(|s| {
                        let d = s.default.clone();
                        (s, d)
                    })
                    .collect();
                self.form = Some((path.to_path_buf(), v));
            }
            &mut self.form.as_mut().expect("set above").1
        }

        /// 引数の欄の値をスクリプトの引数に（空の欄は渡さない）
        pub(crate) fn form_args(&self) -> Vec<String> {
            let Some((_, v)) = &self.form else {
                return Vec::new();
            };
            v.iter()
                .filter(|(s, val)| !s.env && !val.trim().is_empty())
                .flat_map(|(s, val)| [s.flag.clone(), val.clone()])
                .collect()
        }

        /// 環境変数の欄の値（空の欄は渡さない）
        pub(crate) fn form_envs(&self) -> Vec<(String, String)> {
            let Some((_, v)) = &self.form else {
                return Vec::new();
            };
            v.iter()
                .filter(|(s, val)| s.env && !val.trim().is_empty())
                .map(|(s, val)| (s.flag.clone(), val.clone()))
                .collect()
        }

        /// 一覧を読み直す（引数の記述も）
        pub(crate) fn rescan(&mut self) {
            self.list = None;
            self.form = None;
        }

        pub(crate) fn running(&self) -> bool {
            self.child.is_some()
        }

        /// ログ（f に渡す間だけ握る）
        pub(crate) fn with_log<R>(&self, f: impl FnOnce(&[Line]) -> R) -> R {
            f(&self.log.lock().unwrap_or_else(|e| e.into_inner()))
        }

        /// 今の（か最後の）実行の結果・系・ログの写し（束に保存するとき・控えに回すとき）
        pub(crate) fn current_run(&self) -> Run {
            Run {
                n: self.run_no,
                script: self.run_script.clone(),
                args: self.run_args.clone(),
                started: self.run_started.clone(),
                results: self
                    .results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
                systems: self
                    .systems
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
                log: self.with_log(|l| l.iter().map(|x| x.text.clone()).collect()),
                jobs: self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                opened: None,
            }
        }

        fn clear_current(&mut self) {
            self.results
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            self.systems
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clear();
            self.job_pick = None;
            self.clear_log();
        }

        /// 束のフォルダを開いて控えの先頭に足し、それを見る
        pub(crate) fn open_run(&mut self, dir: &Path) -> Result<(), String> {
            self.opened_no += 1;
            // 開いた束の番号は実行の番号と重ならないように大きい側から
            let n = u64::MAX / 2 + self.opened_no;
            let run = crate::script_results::open_run(dir, n)?;
            crate::script_results::keep_run(&mut self.runs, run);
            self.view_run = Some(n);
            Ok(())
        }

        /// 最後に知らせた進み具合（流している間だけ）
        pub(crate) fn progress(&self) -> Option<Progress> {
            if !self.running() {
                return None;
            }
            self.progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        }

        pub(crate) fn clear_log(&mut self) {
            self.log.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }

        /// 窓が待ち受けを始めたら 1 度だけ true（窓が serve の文書の表を追い始める）
        pub(crate) fn take_hosted(&mut self) -> bool {
            std::mem::take(&mut self.hosted)
        }

        /// フォルダー folder のスクリプト script を、Python py で引数 args を付けて流す
        pub(crate) fn run(
            &mut self,
            py: &[String],
            folder: &str,
            script: &str,
            args: &str,
            ctx: &egui::Context,
        ) {
            if self.running() {
                return;
            }
            self.repaint = Some(ctx.clone());
            *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = None;
            // 今の実行（結果・系・ログ）は前の実行の控えに回す（札で見られる）。ログは実行ごと
            let done = self.current_run();
            self.clear_current();
            crate::script_results::keep_run(&mut self.runs, done);
            self.run_no += 1;
            self.run_script = script.to_string();
            self.run_args = self.form_args();
            self.run_args.extend(split_args(args));
            self.run_started = crate::script_results::utc_now();
            self.view_run = None;
            match self.spawn(py, folder, script, args, ctx) {
                Ok(c) => {
                    self.child = Some(c);
                    self.state = State::Running {
                        script: script.to_string(),
                        since: web_time::Instant::now(),
                    };
                }
                Err(e) => {
                    self.push(e.clone(), true);
                    self.state = State::Failed(e);
                }
            }
        }

        fn spawn(
            &mut self,
            py: &[String],
            folder: &str,
            script: &str,
            args: &str,
            ctx: &egui::Context,
        ) -> Result<Child, String> {
            let dir = Path::new(folder);
            let path = dir.join(script);
            if !path.is_file() {
                return Err(format!("{}: {}", tr("Script not found"), path.display()));
            }
            let (exe, pre) = py
                .split_first()
                .ok_or_else(|| tr("Python was not found").to_string())?;
            let pipe = lensbench_engine::serve::gui::host_scripts(
                lensbench_engine::global().clone(),
                None,
            )
            .map_err(|e| lensbench_core::i18n::translate(&e.to_string()))?;
            // 窓が serve の文書の表を追い始める（2 度目からは窓の側で何もしない）
            self.hosted = true;
            let client = client_dir()
                .map_err(|e| format!("{}: {e}", tr("Can't write the client for the script")))?;
            let mut pp = std::ffi::OsString::from(client.as_os_str());
            if let Some(old) = std::env::var_os("PYTHONPATH").filter(|o| !o.is_empty()) {
                pp.push(if cfg!(windows) { ";" } else { ":" });
                pp.push(old);
            }
            let mut cmd = Command::new(exe);
            cmd.args(pre)
                .arg("-u")
                .arg(&path)
                .args(self.form_args())
                .envs(self.form_envs())
                .args(split_args(args))
                .current_dir(dir)
                .env(lensbench_engine::serve::gui::SCRIPT_PIPE, &pipe)
                .env("LENSBENCH_GUI_TMP", client.join("show"))
                .env("LENSBENCH_GUI_FOLDERS", self.folders.to_string())
                .env("PYTHONPATH", pp)
                .env("PYTHONUNBUFFERED", "1")
                .env("PYTHONIOENCODING", "utf-8")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            no_console(&mut cmd);
            // 子が jobs で流す孫も停止で止められるように、Unix では子を自分のプロセスグループの頭にする
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
            self.push(format!("> {} {}", py.join(" "), path.display()), false);
            let mut c = cmd
                .spawn()
                .map_err(|e| format!("{} {exe}: {e}", tr("Can't start")))?;
            // show の系は実行ごとのフォルダに写して控える
            let keep = client.join("runs").join(self.run_no.to_string());
            if let Some(o) = c.stdout.take() {
                self.pump(o, false, keep.clone(), ctx);
            }
            if let Some(o) = c.stderr.take() {
                self.pump(o, true, keep, ctx);
            }
            Ok(c)
        }

        /// 子の出力を行ごとにログへ
        fn pump(
            &self,
            r: impl Read + Send + 'static,
            err: bool,
            keep: PathBuf,
            ctx: &egui::Context,
        ) {
            let (log, prog, ctx) = (self.log.clone(), self.progress.clone(), ctx.clone());
            let res = self.results.clone();
            let sys = self.systems.clone();
            let jobs = self.jobs.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(r);
                let mut buf = Vec::new();
                while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                    let text = String::from_utf8_lossy(&buf)
                        .trim_end_matches(['\r', '\n'])
                        .to_string();
                    buf.clear();
                    if let Some(p) = text.strip_prefix(PROGRESS_MARK).filter(|_| !err) {
                        *prog.lock().unwrap_or_else(|e| e.into_inner()) = Some(parse_progress(p));
                        ctx.request_repaint();
                        continue;
                    }
                    if let Some(j) = text.strip_prefix(JOB_MARK).filter(|_| !err) {
                        if let Err(e) = put_job(&jobs, j) {
                            push_to(
                                &log,
                                Line {
                                    text: format!("{}: {e}", tr("Can't read the job line")),
                                    err: true,
                                },
                            );
                        }
                        ctx.request_repaint();
                        continue;
                    }
                    if let Some(j) = text.strip_prefix(RESULT_MARK).filter(|_| !err) {
                        match parse_result(j) {
                            Ok(Item::Result(x)) => put_result(&res, x),
                            Ok(Item::System(x)) => {
                                let x = crate::script_results::keep_system(&keep, x);
                                let mut v = sys.lock().unwrap_or_else(|e| e.into_inner());
                                v.retain(|y| y.name != x.name);
                                v.push(x);
                            }
                            Err(e) => push_to(
                                &log,
                                Line {
                                    text: format!("{}: {e}", tr("Can't read the result")),
                                    err: true,
                                },
                            ),
                        }
                        ctx.request_repaint();
                        continue;
                    }
                    push_to(&log, Line { text, err });
                    ctx.request_repaint();
                }
            });
        }

        fn push(&self, text: String, err: bool) {
            push_to(&self.log, Line { text, err });
        }

        /// 窓の側の誤りをログに出す（スクリプトの show で開いた系を窓が開けなかったときなど）
        pub(crate) fn note_error(&self, text: String) {
            self.push(text, true);
        }

        /// 止める（子のプロセスを終わらせる）
        pub(crate) fn stop(&mut self) {
            if let Some(mut c) = self.child.take() {
                kill_tree(&mut c);
                let _ = c.wait();
                let script = match &self.state {
                    State::Running { script, .. } => script.clone(),
                    _ => String::new(),
                };
                self.push(tr("(stopped)").into(), true);
                self.state = State::Stopped { script };
            }
        }

        /// 子が終わったかを見る（毎フレーム。待たない）
        pub(crate) fn poll(&mut self) {
            let Some(c) = self.child.as_mut() else { return };
            match c.try_wait() {
                Ok(None) => {}
                Ok(Some(st)) => {
                    self.child = None;
                    let script = match &self.state {
                        State::Running { script, .. } => script.clone(),
                        _ => String::new(),
                    };
                    self.state = State::Done {
                        script,
                        code: st.code(),
                    };
                }
                Err(e) => {
                    self.child = None;
                    self.state = State::Failed(e.to_string());
                }
            }
        }
    }

    /// 子と、子が流した孫（`lensbench_client.jobs` のジョブ）を止める。Unix は子のプロセスグループごと、Windows は
    /// taskkill /T で木ごと。止められなければ子だけ
    fn kill_tree(c: &mut Child) {
        let id = c.id().to_string();
        #[cfg(unix)]
        let mut cmd = {
            let mut k = Command::new("kill");
            k.args(["-KILL", "--", &format!("-{id}")]);
            k
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut k = Command::new("taskkill");
            k.args(["/T", "/F", "/PID", &id]);
            k
        };
        #[cfg(any(unix, windows))]
        {
            no_console(&mut cmd);
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = c.kill();
    }

    fn push_to(log: &Mutex<Vec<Line>>, l: Line) {
        let mut v = log.lock().unwrap_or_else(|e| e.into_inner());
        v.push(l);
        if v.len() > LOG_MAX {
            let n = v.len() - LOG_MAX;
            v.drain(..n);
        }
    }

    /// 進み具合の行の残り（「割合 文」。割合が `-` か読めなければ割合なし）
    pub(crate) fn parse_progress(s: &str) -> Progress {
        let (f, t) = s.split_once(' ').unwrap_or((s, ""));
        let f = f
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
            .map(|x| x.clamp(0.0, 1.0));
        (f, t.trim().to_string())
    }

    /// 候補を順に `--version` で試し、最初に答えたもの
    fn probe(cands: &[Vec<String>]) -> Found {
        let mut tried = Vec::new();
        for c in cands {
            let Some((exe, pre)) = c.split_first() else {
                continue;
            };
            tried.push(c.join(" "));
            let mut cmd = Command::new(exe);
            cmd.args(pre)
                .arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            no_console(&mut cmd);
            let Ok(o) = cmd.output() else { continue };
            if !o.status.success() {
                continue;
            }
            let v = String::from_utf8_lossy(if o.stdout.is_empty() {
                &o.stderr
            } else {
                &o.stdout
            })
            .trim()
            .to_string();
            return Ok((c.clone(), v));
        }
        Err(tried.join(", "))
    }

    /// フォルダーの .py（名前の順）
    fn list_py(dir: &Path) -> Result<Vec<String>, String> {
        let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
        let mut v: Vec<String> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.to_ascii_lowercase().ends_with(".py"))
            .collect();
        v.sort_by_key(|n| n.to_lowercase());
        Ok(v)
    }

    /// 窓と同じ版のクライアントを置いた一時フォルダー（プロセスごと。窓を閉じるときに [`cleanup`] が消す）
    fn client_dir() -> std::io::Result<PathBuf> {
        let d = std::env::temp_dir().join(format!("lensbench-gui-py-{}", std::process::id()));
        std::fs::create_dir_all(&d)?;
        std::fs::write(d.join("lensbench_client.py"), CLIENT_PY)?;
        Ok(d)
    }

    /// 窓を閉じるときの片付け: クライアントの一時フォルダーと、Unix のソケットのファイルを消す
    pub(crate) fn cleanup() {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("lensbench-gui-py-{}", std::process::id())),
        );
        #[cfg(unix)]
        if let Some(p) = lensbench_engine::serve::gui::script_pipe() {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Windows: 子のプロセスに黒い窓を出さない
    fn no_console(cmd: &mut Command) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(not(windows))]
        let _ = cmd;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_on_spaces_outside_quotes() {
        assert_eq!(
            split_args(r#"--n 3  "a b" "" x"#),
            vec!["--n", "3", "a b", "", "x"]
        );
        assert!(split_args("   ").is_empty());
    }

    /// PC の Python があれば: パネルの裏で流したスクリプトが Client.from_env() で窓の待ち受けにつながり、
    /// shutdown は断られる（窓は残る）
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn script_connects_to_the_window() {
        // 窓の文書の表（プロセスで 1 つ）に文書を開くので、App の試験と重ねない
        let _g = crate::serve_lock();
        let ctx = egui::Context::default();
        let mut r = Runner::default();
        let found = loop {
            if let Some(f) = r.python("", &ctx) {
                break f;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let Ok((py, _)) = found else {
            eprintln!("no Python; skipped");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lb-scripts-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("hello.py"),
            "# lensbench-arg: --n 3  how many\n# lensbench-env: LB_TEST_ENV yes\nimport sys, os\nfrom lensbench_client import Client, RpcError\nc = Client.from_env()\n\
             print('ping', c.ping() is not None, os.environ.get('LB_TEST_ENV'), sys.argv[1:])\n\
             import lensbench_client\nlensbench_client.progress(0.5, 'half way')\n\
             lensbench_client.table([{'t': 1.0, 'rms': 0.123456789}], 'tab')\n\
             lensbench_client.table([[i, i * 0.5] for i in range(60000)], 'big', ['i', 'h'])\n\
             lensbench_client.figure({'title': 'Merit', 'views': [{'panels': [{'series': \
             [{'name': 'rms', 'points': [[0, 1], [1, float('nan')]]}]}]}]}, 'fig')\n\
             z = sys.argv[-1]\nc.load(z, glass_dirs=[sys.argv[-1] + '/../../../glass'])\n\
             lensbench_client.figure(c.analyze('mtf', figure=True)['figure'], 'mtf')\nlensbench_client.show(z, 'a0')\nd = lensbench_client.show(z, 'a0')\n\
             print('shown', [x['doc'] for x in c.doc_list() if not x.get('default')] == [d])\n\
             print('folders', lensbench_client._gui_folders({}) == {'glass_dirs': ['/g'], 'lens_catalogs': ['/l']}, \
             lensbench_client._gui_folders({'glass_dirs': ['/x']})['glass_dirs'])\n\
             c.close_doc(d)\n\
             try:\n    c.shutdown()\nexcept RpcError as e:\n    print('refused', 'shutdown' in str(e))\n",
        )
        .unwrap();
        assert_eq!(
            r.scripts(dir.to_str().unwrap()).as_ref().unwrap(),
            &["hello.py"]
        );
        assert_eq!(r.form(&dir.join("hello.py")).len(), 2);
        let zmx =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/refs/A0/system.zmx");
        let args = format!(r#"a "b c" "{}""#, zmx.display());
        // 窓のフォルダー（show・connect が開く文書の既定）
        r.folders = serde_json::json!({"glass_dirs": ["/g"], "lens_catalogs": ["/l"]});
        r.run(&py, dir.to_str().unwrap(), "hello.py", &args, &ctx);
        let t0 = std::time::Instant::now();
        while r.running() && t0.elapsed().as_secs() < 60 {
            r.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // 出力を読み終えるまで少し待つ
        std::thread::sleep(std::time::Duration::from_millis(200));
        let log = r.with_log(|l| {
            l.iter()
                .map(|x| x.text.clone())
                .collect::<Vec<_>>()
                .join("\n")
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            matches!(r.state, State::Done { code: Some(0), .. }),
            "{:?}\n{log}",
            r.state
        );
        assert!(
            log.contains("ping True yes ['--n', '3', 'a', 'b c'"),
            "{log}"
        );
        let res = r.results.lock().unwrap().clone();
        assert_eq!(res.len(), 4, "{log}");
        assert!(
            matches!(&res[1].shown, Shown::Table { rows, .. } if rows.len() == 60000),
            "{}",
            res[1].name
        );
        assert!(
            matches!(&res[3].shown, Shown::Figure(f) if f.has_content()),
            "{:?}",
            res[3].name
        );
        assert!(
            matches!(&res[0].shown, Shown::Table { columns, rows } if columns == &["t", "rms"] && rows[0] == ["1", "0.123457"]),
            "{:?}",
            res[0]
        );
        assert!(
            matches!(&res[2].shown, Shown::Figure(f) if f.views[0].panels[0].series[0].points[1][1].is_nan()),
            "{:?}",
            res[2]
        );
        assert!(log.contains("shown True"), "{log}");
        assert!(log.contains("folders True ['/x']"), "{log}");
        assert!(log.contains("refused True"), "{log}");
        assert!(
            !log.contains("half way"),
            "the progress line is not logged: {log}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn progress_lines() {
        assert_eq!(
            parse_progress("0.25 step 3 of 12"),
            (Some(0.25), "step 3 of 12".into())
        );
        assert_eq!(parse_progress("- loading"), (None, "loading".into()));
        assert_eq!(parse_progress("2"), (Some(1.0), String::new()));
    }

    #[test]
    fn arg_specs_from_the_head() {
        let s = arg_specs(
            "#!/usr/bin/env python3\n# lensbench-arg: --trials 100  Number of trials\n\
             # lensbench-env: LB_MODE fast  Mode\n\
             #lensbench-arg: --name \"a b\"\n# lensbench-arg: --flag\nimport sys\n",
        );
        assert_eq!(s.len(), 4);
        assert_eq!(
            (s[1].flag.as_str(), s[1].env, s[1].default.as_str()),
            ("LB_MODE", true, "fast")
        );
        let s: Vec<_> = s.into_iter().filter(|x| !x.env).collect();
        assert_eq!(
            s[0],
            ArgSpec {
                flag: "--trials".into(),
                env: false,
                default: "100".into(),
                help: "Number of trials".into()
            }
        );
        assert_eq!(s[1].default, "a b");
        assert_eq!((s[2].flag.as_str(), s[2].default.as_str()), ("--flag", ""));
    }

    #[test]
    fn python_default_and_set() {
        assert_eq!(python_candidates("").len(), 2);
        assert_eq!(python_candidates("py -3"), vec![vec!["py", "-3"]]);
    }
}
