//! スクリプトを流す所（アプリ版だけ）: 利用者が選んだフォルダーの Python スクリプトを、PC に入っている Python で別の
//! プロセスに流し、標準出力・標準エラーを実行の中身（[`Run`]）に集める。
//!
//! 流す間、画面は自分のプロセスでパイプの serve を待ち受け（始めるのは呼ぶ側の [`Pipe`] の口）、子のプロセスに環境変数で
//! パイプを渡す。スクリプトは `lensbench_client.Client.from_env()` で画面の系につなぐ。画面と同じ版の `lensbench_client.py` を
//! 一時フォルダーに置いて PYTHONPATH の先頭に足すので、wheel を入れていない Python でもつなげる。Python が無くても、ほかの
//! 機能は今までどおり

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use lensbench_docedit::runs::RunState;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{json, Map, Value};

use super::{
    keep_system, lock, parse_result, put_job, put_result, Item, Line, Live, Progress, Run,
    JOB_MARK, RESULT_MARK,
};
use crate::script_set::{arg_specs, python_candidates, split_args, ArgSpec, ScriptSet};

/// 画面を描き直す口（子の出力を読むスレッドから呼ぶ）
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// 画面の待ち受け: スクリプトがパイプを読む環境変数の名前と、パイプ
pub type Pipe = (&'static str, String);

/// 進み具合の行の頭（`lensbench_client.progress` が書く。ログに出さない）
const PROGRESS_MARK: &str = "\u{1e}lensbench-progress ";

/// 子が終わった後、出力を読み終えるのを待つ上限 [s]
const READ_REST: f64 = 2.0;

/// ログに残す行の上限（古い行から捨てる）
const LOG_MAX: usize = 5000;

/// 窓と同じ版のクライアント（スクリプトの PYTHONPATH の先頭に置く）
const CLIENT_PY: &str = include_str!("../../../lensbench-py/lensbench_client.py");

/// 探した Python（起こし方と `--version` の答え）か、見つからない理由
pub type Found = Result<(Vec<String>, String), String>;

/// 今の時刻（UTC、ISO 8601 の秒まで。例 2026-12-08T01:02:03Z）
fn utc_now() -> String {
    let t = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (days, sec) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // 日数から年月日（Howard Hinnant の civil_from_days）
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        sec / 3600,
        sec / 60 % 60,
        sec % 60
    )
}

/// 実行の終わり方
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// 終わった（終了コード。None はシグナルなどで止まった）
    Exit(Option<i32>),
    Stopped,
    /// 始められなかった
    Failed(String),
}

impl End {
    /// 履歴の実行の終わり方
    pub fn state(self) -> RunState {
        match self {
            End::Exit(Some(0)) => RunState::Done,
            End::Stopped => RunState::Stopped,
            End::Exit(c) => RunState::Failed(match c {
                Some(c) => trf("The script ended with exit code {} (see the log)", &[&c]),
                None => tr("The script was killed").into(),
            }),
            End::Failed(e) => RunState::Failed(e),
        }
    }
}

/// スクリプト `name` が `state` で終わったことの知らせ（`secs` はかかった秒）。誤りなら Err
pub fn said(name: &str, state: &RunState, secs: f64) -> Result<String, String> {
    match state {
        RunState::Failed(e) => Err(format!("{name}: {e}")),
        RunState::Stopped => Ok(trf("{}: stopped", &[&name])),
        _ => Ok(trf(
            "{}: finished ({})",
            &[&name, &crate::run_out::secs_text(secs)],
        )),
    }
}

/// 開いた束 `dir` の実行に残す設定
pub fn opened_params(run: &Run, dir: &Path) -> Value {
    json!({
        "script": run.script,
        "args": run.args.join(" "),
        "opened": dir.display().to_string(),
    })
}

/// スクリプトを流す所（窓で 1 つ。同時に流すのは 1 本）
#[derive(Default)]
pub struct Runner {
    child: Option<Child>,
    /// 流している（か最後の）実行と、始めた時刻
    live: Option<(Live, web_time::Instant)>,
    /// 終わったが、まだ履歴に入れていない終わり方（[`Runner::poll`] が 1 度だけ返す）
    end: Option<End>,
    /// 子の出力を読むスレッド（読み終えてから終わりを知らせる）と、子が終わった時刻
    pumps: Vec<std::thread::JoinHandle<()>>,
    ended: Option<web_time::Instant>,
    /// 流した設定（[`Runner::params_of`]。始めた文書が閉じられたとき、今の文書の履歴に入れる）
    pub params: serde_json::Value,
    /// 画面を描き直す口（Python を探すときに覚える）
    wake: Option<Wake>,
    /// 探した Python（設定の文字列ごと。探している間は答えが None）
    found: Option<(String, Arc<Mutex<Option<Found>>>)>,
    /// フォルダーの .py の一覧（読んだフォルダー）。毎フレーム読まない
    list: Option<(String, Result<Vec<String>, String>)>,
    /// 選んだスクリプトの引数の記述と、欄の値（スクリプトのパスごと。選びを変えたときに読む）
    pub form: Option<(PathBuf, Vec<(ArgSpec, String)>)>,
    /// 窓が待ち受けを始めた（窓が serve の文書の表を追い始める。[`Runner::take_hosted`]）
    hosted: bool,
    /// 窓のガラスとレンズカタログのフォルダー（{glass_dirs, lens_catalogs}）。子に環境変数 `LENSBENCH_GUI_FOLDERS` で
    /// 渡し、スクリプトの `show`・`connect` が開く文書は、フォルダーを書かなければ窓と同じものを使う
    pub folders: serde_json::Value,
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
    pub fn python(&mut self, set: &str, wake: &Wake) -> Option<Found> {
        if self.found.as_ref().is_none_or(|(s, _)| s != set) {
            self.wake = Some(wake.clone());
            let slot = Arc::new(Mutex::new(None));
            let (out, cands, wake) = (slot.clone(), python_candidates(set), wake.clone());
            std::thread::spawn(move || {
                let r = probe(&cands);
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                wake();
            });
            self.found = Some((set.to_string(), slot));
        }
        self.python_found(set)
    }

    /// 設定の文字列 set で探した答え（まだ探していない・探している間は None）
    pub fn python_found(&self, set: &str) -> Option<Found> {
        let (_, slot) = self.found.as_ref().filter(|(s, _)| s == set)?;
        slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 探し直す（Python を入れた後など）
    pub fn reprobe(&mut self) {
        self.found = None;
    }

    /// フォルダーの .py の一覧（名前の順。読んだものを使い、フォルダーが変わったら読み直す）
    pub fn scripts(&mut self, folder: &str) -> &Result<Vec<String>, String> {
        if self.list.as_ref().is_none_or(|(f, _)| f != folder) {
            self.list = Some((folder.to_string(), list_py(Path::new(folder))));
        }
        &self.list.as_ref().expect("set above").1
    }

    /// スクリプト path の引数の欄（パスが変わったら頭を読み直す。値は既定値から）
    pub fn form(&mut self, path: &Path) -> &mut Vec<(ArgSpec, String)> {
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
    pub fn form_args(&self) -> Vec<String> {
        let Some((_, v)) = &self.form else {
            return Vec::new();
        };
        v.iter()
            .filter(|(s, val)| !s.env && !val.trim().is_empty())
            .flat_map(|(s, val)| [s.flag.clone(), val.clone()])
            .collect()
    }

    /// 環境変数の欄の値（空の欄は渡さない）
    pub fn form_envs(&self) -> Vec<(String, String)> {
        let Some((_, v)) = &self.form else {
            return Vec::new();
        };
        v.iter()
            .filter(|(s, val)| s.env && !val.trim().is_empty())
            .map(|(s, val)| (s.flag.clone(), val.clone()))
            .collect()
    }

    /// 一覧を読み直す（引数の記述も）
    pub fn rescan(&mut self) {
        self.list = None;
        self.form = None;
    }

    /// 流せる Python（探している間・見つからないときは理由）
    pub fn python_for(&self, set: &ScriptSet) -> Result<Vec<String>, String> {
        match self.python_found(&set.python) {
            None => Err(tr("Looking for Python…").into()),
            Some(Ok((py, _))) => Ok(py),
            Some(Err(tried)) => Err(format!("{} ({tried})", tr("Python was not found"))),
        }
    }

    /// 実行に残す設定（フォルダー・スクリプト・引数と、引数の欄の値）
    pub fn params_of(&self, set: &ScriptSet) -> Result<Value, String> {
        if set.folder().is_empty() {
            return Err(
                tr("Choose the folder of your scripts. Only the .py files in it are run").into(),
            );
        }
        let Some(path) = set.path() else {
            return Err(tr("Choose a script").into());
        };
        let form: Map<String, Value> = (self.form.iter())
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

    /// 設定 v（[`Runner::params_of`] の形）を `set` と引数の欄に戻す
    pub fn put_params(&mut self, set: &mut ScriptSet, v: &Value) {
        let of = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        set.folder = of("folder");
        set.script = of("script");
        set.args = of("args");
        if let Some(path) = set.path() {
            for (s, val) in self.form(&path) {
                if let Some(x) = v["form"][&s.flag].as_str() {
                    *val = x.to_string();
                }
            }
        }
    }

    /// 設定 `set` のスクリプトを流す。`folders` は画面のガラスとレンズカタログのフォルダー、`host` は待ち受けを始める口。
    /// 返すのは実行に残す設定と中身（流している間は None）
    pub fn start(
        &mut self,
        set: &ScriptSet,
        folders: Value,
        host: impl FnOnce() -> Result<Pipe, String>,
    ) -> Result<Option<(Value, Live)>, String> {
        // 欄を描く前でも、頭の記述の既定値を渡す
        if let Some(path) = set.path() {
            self.form(&path);
        }
        let py = self.python_for(set)?;
        let params = self.params_of(set)?;
        if self.running() {
            return Ok(None);
        }
        self.folders = folders;
        self.params = params.clone();
        let what = (set.folder(), set.script.as_str(), set.args.as_str());
        Ok(self.run(&py, what, host).map(|live| (params, live)))
    }

    pub fn running(&self) -> bool {
        self.child.is_some() || self.end.is_some()
    }

    /// 流している（か最後の）実行
    pub fn live(&self) -> Option<&Live> {
        self.live.as_ref().map(|x| &x.0)
    }

    /// 流している実行の、始めてからの秒数
    pub fn secs(&self) -> f64 {
        (self.live.as_ref()).map_or(0.0, |x| x.1.elapsed().as_secs_f64())
    }

    /// 窓が待ち受けを始めたら 1 度だけ true（窓が serve の文書の表を追い始める）
    pub fn take_hosted(&mut self) -> bool {
        std::mem::take(&mut self.hosted)
    }

    /// フォルダー folder のスクリプト script を、Python py で引数 args を付けて流す。返すのは実行の中身（始められなくても
    /// 理由をログに残して返し、終わり方は [`Runner::poll`] で）。流している間は None
    pub fn run(
        &mut self,
        py: &[String],
        (folder, script, args): (&str, &str, &str),
        host: impl FnOnce() -> Result<Pipe, String>,
    ) -> Option<Live> {
        if self.running() {
            return None;
        }
        let mut all = self.form_args();
        all.extend(split_args(args));
        let live: Live = Arc::new(Mutex::new(Run {
            script: script.to_string(),
            args: all,
            started: utc_now(),
            ..Default::default()
        }));
        self.live = Some((live.clone(), web_time::Instant::now()));
        self.end = None;
        match self.spawn(&live, py, (folder, script), host) {
            Ok(c) => self.child = Some(c),
            Err(e) => self.end = Some(End::Failed(e)),
        }
        Some(live)
    }

    fn spawn(
        &mut self,
        live: &Live,
        py: &[String],
        (folder, script): (&str, &str),
        host: impl FnOnce() -> Result<Pipe, String>,
    ) -> Result<Child, String> {
        let dir = Path::new(folder);
        let path = dir.join(script);
        if !path.is_file() {
            return Err(format!("{}: {}", tr("Script not found"), path.display()));
        }
        let (exe, pre) = py
            .split_first()
            .ok_or_else(|| tr("Python was not found").to_string())?;
        let (name, pipe) = host()?;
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
            .args(&lock(live).args)
            .envs(self.form_envs())
            .current_dir(dir)
            .env(name, &pipe)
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
        push_to(
            live,
            format!("> {} {}", py.join(" "), path.display()),
            false,
        );
        let mut c = cmd
            .spawn()
            .map_err(|e| format!("{} {exe}: {e}", tr("Can't start")))?;
        // show の系は実行ごとのフォルダに写して控える
        static NO: AtomicU64 = AtomicU64::new(1);
        let no = NO.fetch_add(1, Ordering::Relaxed);
        let keep = client.join("runs").join(no.to_string());
        self.pumps.clear();
        if let Some(o) = c.stdout.take() {
            let p = pump(live.clone(), o, false, keep.clone(), self.wake.clone());
            self.pumps.push(p);
        }
        if let Some(o) = c.stderr.take() {
            let p = pump(live.clone(), o, true, keep, self.wake.clone());
            self.pumps.push(p);
        }
        Ok(c)
    }

    /// 窓の側の誤りをログに出す（スクリプトの show で開いた系を窓が開けなかったときなど）
    pub fn note_error(&self, text: String) {
        if let Some(r) = self.live() {
            push_to(r, text, true);
        }
    }

    /// 止める（子のプロセスを終わらせる）
    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            kill_tree(&mut c);
            let _ = c.wait();
            self.note_error(tr("(stopped)").into());
            self.end = Some(End::Stopped);
        }
    }

    /// 子が終わったかを見る（毎フレーム。待たない）。終わっていれば 1 度だけ、中身・かかった秒・終わり方
    pub fn poll(&mut self) -> Option<(Live, f64, End)> {
        if let Some(c) = self.child.as_mut() {
            self.end = match c.try_wait() {
                Ok(None) => return None,
                Ok(Some(st)) => Some(End::Exit(st.code())),
                Err(e) => Some(End::Failed(e.to_string())),
            };
            self.child = None;
            self.ended = Some(web_time::Instant::now());
        }
        // 終わりの出力を読み終えるまで待つ（出力を離さない孫が残っていれば、待つのは少しだけ）
        let waited = self
            .ended
            .is_none_or(|t| t.elapsed().as_secs_f64() > READ_REST);
        if self.end.is_some() && !waited && self.pumps.iter().any(|p| !p.is_finished()) {
            return None;
        }
        let end = self.end.take()?;
        self.ended = None;
        Some((self.live()?.clone(), self.secs(), end))
    }
}

/// 子の出力を行ごとに実行の中身へ
fn pump(
    live: Live,
    r: impl Read + Send + 'static,
    err: bool,
    keep: PathBuf,
    wake: Option<Wake>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut buf = Vec::new();
        while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&buf)
                .trim_end_matches(['\r', '\n'])
                .to_string();
            buf.clear();
            let mark = |m: &str| text.strip_prefix(m).filter(|_| !err);
            if let Some(p) = mark(PROGRESS_MARK) {
                lock(&live).progress = Some(parse_progress(p));
            } else if let Some(j) = mark(JOB_MARK) {
                let r = put_job(&mut lock(&live).jobs, j);
                if let Err(e) = r {
                    push_to(
                        &live,
                        format!("{}: {e}", tr("Can't read the job line")),
                        true,
                    );
                }
            } else if let Some(j) = mark(RESULT_MARK) {
                // 大きい結果はファイルから読むので、握る前に読む
                match parse_result(j) {
                    Ok(Item::Result(x)) => put_result(&mut lock(&live).results, x),
                    Ok(Item::System(x)) => {
                        let x = keep_system(&keep, x);
                        let v = &mut lock(&live).systems;
                        v.retain(|y| y.name != x.name);
                        v.push(x);
                    }
                    Err(e) => {
                        push_to(&live, format!("{}: {e}", tr("Can't read the result")), true);
                    }
                }
            } else {
                push_to(&live, text, err);
            }
            if let Some(wake) = &wake {
                wake();
            }
        }
    })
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

fn push_to(live: &Mutex<Run>, text: String, err: bool) {
    let v = &mut lock(live).log;
    v.push(Line { text, err });
    if v.len() > LOG_MAX {
        let n = v.len() - LOG_MAX;
        v.drain(..n);
    }
}

/// 進み具合の行の残り（「割合 文」。割合が `-` か読めなければ割合なし）
pub fn parse_progress(s: &str) -> Progress {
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

/// クライアントを置いた一時フォルダー（最初に流すときに作る）
static CLIENT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// 窓と同じ版のクライアントを置いた一時フォルダー（プロセスで 1 つ。窓を閉じるときに [`cleanup`] が消す）。中の .py を
/// 流すので、ほかの利用者が先に作れない所に置く
fn client_dir() -> std::io::Result<PathBuf> {
    let mut at = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    // 一時フォルダーの掃除で消えていれば作り直す
    if let Some(d) = at.as_ref().filter(|d| d.is_dir()) {
        return Ok(d.clone());
    }
    let pid = std::process::id();
    let d = lensbench_core::vfs::new_private_dir(&format!("lensbench-gui-py-{pid}"))?;
    std::fs::write(d.join("lensbench_client.py"), CLIENT_PY)?;
    Ok(at.insert(d).clone())
}

/// 画面を閉じるときの片付け: クライアントの一時フォルダーを消す
pub fn cleanup() {
    let d = CLIENT.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(d) = d {
        let _ = std::fs::remove_dir_all(d);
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
