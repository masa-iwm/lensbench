//! スクリプトの実行 1 回の中身（`lensbench_client.table`・`figure` の表・図、`show` の系、ジョブ、ログ）: 読み方と、
//! フォルダの束への書き出し（アプリ版だけ）

use std::path::{Path, PathBuf};

/// 結果の行の頭（`lensbench_client.table`・`figure` が書く。ログに出さず、実行のカードに出す）
pub(crate) const RESULT_MARK: &str = "\u{1e}lensbench-result ";

/// スクリプトが出した結果の中身
#[derive(Debug, Clone)]
pub(crate) enum Shown {
    /// 表（列の名前と、文字の行）
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// 図の記述（serve の `figure` と同じ形）
    Figure(Box<lensbench_analysis::figure::Figure>),
}

/// スクリプトが出した結果 1 つ（同じ名前は置き換える）
#[derive(Debug, Clone)]
pub(crate) struct Result1 {
    pub name: String,
    /// 出したジョブ（`lensbench_client.jobs` の子。名前は「ジョブ/名前」）
    pub job: Option<String>,
    /// 置き換えるたびに増える（図の訳し直し）
    pub gen: u64,
    pub shown: Shown,
}

/// ログの 1 行（標準エラーか）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub text: String,
    pub err: bool,
}

/// スクリプトの進み具合（割合。None は割合なし）と文
pub(crate) type Progress = (Option<f32>, String);

/// 1 回の実行の中身。流している間は子の出力を読むスレッドが足していく。開いた束も同じ形
#[derive(Debug, Clone, Default)]
pub(crate) struct Run {
    pub script: String,
    /// スクリプトに渡した引数（欄の値と引数の欄）
    pub args: Vec<String>,
    /// 始めた時刻（ISO 8601。窓からの実行は UTC）
    pub started: String,
    /// 表・図（出た順、同じ名前は置き換え）
    pub results: Vec<Result1>,
    /// `show` で出した系
    pub systems: Vec<SysShown>,
    /// ログの行
    pub log: Vec<Line>,
    /// ジョブ（`lensbench_client.jobs` で流した子。出た順）
    pub jobs: Vec<Job>,
    /// 最後に知らせた進み具合
    pub progress: Option<Progress>,
}

impl Run {
    /// 履歴の要点に使う数（[`lensbench_docedit::runs::Summary::of`] が読む）
    pub(crate) fn counts(&self) -> serde_json::Value {
        let failed = |j: &&Job| matches!(j.state, JobState::Failed(_));
        serde_json::json!({
            "results": self.results.len(),
            "systems": self.systems.len(),
            "jobs": self.jobs.len(),
            "jobs_failed": self.jobs.iter().filter(failed).count(),
        })
    }

    /// 持っている値のおよその数（履歴の結果を捨てる目安）
    pub(crate) fn size(&self) -> usize {
        let of = |r: &Result1| match &r.shown {
            Shown::Table { rows, .. } => rows.iter().map(Vec::len).sum(),
            Shown::Figure(f) => serde_json::to_value(f)
                .map(|v| crate::run_data::leaves(&v))
                .unwrap_or(0),
        };
        self.log.len() + self.results.iter().map(of).sum::<usize>()
    }
}

/// `show` で出した系: 名前・系のファイルと、一緒に出した解析のパネル（`panel`）とその設定（`params`）
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SysShown {
    pub name: String,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Map<String, serde_json::Value>>,
}

/// 結果の行の中身: 表・図か、`show` で出した系
pub(crate) enum Item {
    Result(Result1),
    System(SysShown),
}

/// ジョブの行の頭（`lensbench_client.jobs` が書く子の状態と、子の `progress`。ログに出さずジョブの表に出す）
pub(crate) const JOB_MARK: &str = "\u{1e}lensbench-job ";

/// ジョブの様子
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobState {
    Waiting,
    Running,
    Done,
    /// 終了コード（0 以外）
    Failed(Option<i32>),
}

/// `lensbench_client.jobs` で流した子 1 つ（名前・様子・最後に知らせた進み具合と文）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Job {
    pub name: String,
    pub state: JobState,
    pub fraction: Option<f32>,
    pub text: String,
}

/// ジョブの行を読んで表に当てる（状態か進み具合。知らない名前は足す）
pub(crate) fn put_job(v: &mut Vec<Job>, s: &str) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct Wire {
        job: String,
        #[serde(default)]
        state: Option<String>,
        #[serde(default)]
        code: Option<i32>,
        #[serde(default)]
        fraction: Option<f32>,
        #[serde(default)]
        text: Option<String>,
    }
    let w: Wire = serde_json::from_str(s).map_err(|e| e.to_string())?;
    let i = match v.iter().position(|j| j.name == w.job) {
        Some(i) => i,
        None => {
            v.push(Job {
                name: w.job.clone(),
                state: JobState::Running,
                fraction: None,
                text: String::new(),
            });
            v.len() - 1
        }
    };
    let j = &mut v[i];
    match w.state.as_deref() {
        Some("waiting") => j.state = JobState::Waiting,
        Some("running") => j.state = JobState::Running,
        Some("done") => {
            j.state = JobState::Done;
            j.fraction = Some(1.0);
        }
        Some("failed") => j.state = JobState::Failed(w.code),
        Some(x) => return Err(format!("unknown job state: {x}")),
        None => {
            j.fraction = w
                .fraction
                .filter(|x| x.is_finite())
                .map(|x| x.clamp(0.0, 1.0));
            j.text = w.text.unwrap_or_default();
        }
    }
    Ok(())
}

/// 結果の行の JSON を読む。大きい結果はスクリプトがファイルに書き、行はそのパスだけ（`{"kind": "file", "path"}`。
/// 読んだら消す）
pub(crate) fn parse_result(s: &str) -> Result<Item, String> {
    #[derive(serde::Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Wire {
        Table {
            name: String,
            #[serde(default)]
            job: Option<String>,
            #[serde(default)]
            columns: Vec<String>,
            rows: Vec<Vec<String>>,
        },
        Figure {
            name: String,
            #[serde(default)]
            job: Option<String>,
            figure: Box<lensbench_analysis::figure::Figure>,
        },
        File {
            path: String,
        },
        System(SysShown),
    }
    match serde_json::from_str::<Wire>(s).map_err(|e| e.to_string())? {
        Wire::Table {
            name,
            job,
            columns,
            rows,
        } => Ok(Item::Result(Result1 {
            name,
            job,
            gen: 0,
            shown: Shown::Table { columns, rows },
        })),
        Wire::Figure { name, job, figure } => Ok(Item::Result(Result1 {
            name,
            job,
            gen: 0,
            shown: Shown::Figure(figure),
        })),
        Wire::System(x) => Ok(Item::System(x)),
        Wire::File { path } => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            let _ = std::fs::remove_file(&path);
            if text.trim_start().contains("\"kind\":\"file\"") {
                return Err("a result file points to another file".into());
            }
            parse_result(&text)
        }
    }
}

/// 結果を足す（同じ名前は置き換え、版を進める）
pub(crate) fn put_result(v: &mut Vec<Result1>, mut x: Result1) {
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    x.gen = GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match v.iter_mut().find(|r| r.name == x.name) {
        Some(r) => *r = x,
        None => v.push(x),
    }
}

/// 表を区切りの文字 sep の文字に（見出しの行と行。区切りか引用符・改行を含む欄は "…" で囲む）
pub(crate) fn table_text(columns: &[String], rows: &[Vec<String>], sep: char) -> String {
    let cell = |c: &str| {
        if c.contains(sep) || c.contains('"') || c.contains('\n') {
            format!("\"{}\"", c.replace('"', "\"\""))
        } else {
            c.to_string()
        }
    };
    let line = |r: &[String]| {
        r.iter()
            .map(|c| cell(c))
            .collect::<Vec<_>>()
            .join(&sep.to_string())
    };
    let mut out = Vec::with_capacity(rows.len() + 1);
    if !columns.is_empty() {
        out.push(line(columns));
    }
    out.extend(rows.iter().map(|r| line(r)));
    out.join("\n") + "\n"
}

/// 今の時刻（UTC、ISO 8601 の秒まで。例 2026-12-08T01:02:03Z）
pub(crate) fn utc_now() -> String {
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

/// 束の目録（run.json。`lensbench_client.record` が書く形と同じ）
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Manifest {
    lensbench_run: u32,
    script: String,
    args: Vec<String>,
    started: String,
    results: Vec<Entry>,
    systems: Vec<Entry>,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Entry {
    name: String,
    file: String,
    /// 出したジョブ（`lensbench_client.jobs` の子）
    #[serde(skip_serializing_if = "Option::is_none")]
    job: Option<String>,
    /// 系と一緒に出した解析のパネルとその設定（系だけ）
    #[serde(skip_serializing_if = "Option::is_none")]
    panel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<serde_json::Map<String, serde_json::Value>>,
}

/// 窓の中の show が書いた系のファイルを、その実行のフォルダに写す（窓の一時フォルダの系は同じ名前の次の show で
/// 上書きされるので、前の実行の札・束はこの写しを指す）。写せないときは元のパスのまま
pub(crate) fn keep_system(dir: &Path, mut x: SysShown) -> SysShown {
    let dst = dir.join(format!("{}.json", safe(&x.name)));
    if std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::copy(&x.path, &dst))
        .is_ok()
    {
        x.path = dst;
    }
    x
}

/// 名前をファイル名に使える形に（`lensbench_client._safe` と同じ）
pub(crate) fn safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_ .".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim();
    let s = if s.is_empty() { "script" } else { s };
    if s == name {
        return s.to_string();
    }
    // 字を置き換えたときは元の名前の FNV-1a（32 ビット）を足す（"t/1" と "t_1" が同じファイルを指さないように）
    let h = name.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    format!("{s}~{h:08x}")
}

/// 結果を束のファイルの形（結果の行と同じ JSON）に
fn result_json(r: &Result1) -> serde_json::Value {
    let mut v = match &r.shown {
        Shown::Table { columns, rows } => {
            serde_json::json!({ "kind": "table", "name": r.name, "columns": columns, "rows": rows })
        }
        Shown::Figure(f) => serde_json::json!({ "kind": "figure", "name": r.name, "figure": f }),
    };
    if let (Some(j), Some(m)) = (&r.job, v.as_object_mut()) {
        m.insert("job".into(), j.clone().into());
    }
    v
}

/// 実行を束としてフォルダ dir に書く（run.json・results/・systems/・log.txt）
pub(crate) fn save_run(dir: &std::path::Path, run: &Run) -> std::io::Result<()> {
    std::fs::create_dir_all(dir.join("results"))?;
    let mut m = Manifest {
        lensbench_run: 1,
        script: run.script.clone(),
        args: run.args.clone(),
        started: run.started.clone(),
        ..Default::default()
    };
    for r in &run.results {
        let rel = format!("results/{}.json", safe(&r.name));
        std::fs::write(dir.join(&rel), result_json(r).to_string())?;
        m.results.push(Entry {
            name: r.name.clone(),
            file: rel,
            job: r.job.clone(),
            ..Default::default()
        });
    }
    if !run.systems.is_empty() {
        std::fs::create_dir_all(dir.join("systems"))?;
    }
    for x in &run.systems {
        let rel = format!("systems/{}.json", safe(&x.name));
        std::fs::copy(&x.path, dir.join(&rel))?;
        m.systems.push(Entry {
            name: x.name.clone(),
            file: rel,
            job: x.job.clone(),
            panel: x.panel.clone(),
            params: x.params.clone(),
        });
    }
    let log: Vec<&str> = run.log.iter().map(|l| l.text.as_str()).collect();
    std::fs::write(dir.join("log.txt"), log.join("\n"))?;
    let text = serde_json::to_string_pretty(&m).map_err(std::io::Error::other)?;
    std::fs::write(dir.join("run.json"), text)
}

/// 束のフォルダ dir を読む。読めない結果はログに理由を残して飛ばす
pub(crate) fn open_run(dir: &std::path::Path) -> Result<Run, String> {
    let text = std::fs::read_to_string(dir.join("run.json"))
        .map_err(|e| format!("{}: {e}", dir.join("run.json").display()))?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut run = Run {
        script: m.script,
        args: m.args,
        started: m.started,
        ..Default::default()
    };
    let log = std::fs::read_to_string(dir.join("log.txt")).unwrap_or_default();
    let line = |text: String, err: bool| Line { text, err };
    run.log = log.lines().map(|l| line(l.into(), false)).collect();
    for e in m.results {
        let item = std::fs::read_to_string(dir.join(&e.file))
            .map_err(|x| x.to_string())
            .and_then(|t| parse_result(&t));
        match item {
            Ok(Item::Result(r)) => put_result(&mut run.results, r),
            Ok(Item::System(..)) => {}
            Err(x) => run.log.push(line(format!("{}: {x}", e.file), true)),
        }
    }
    for e in m.systems {
        run.systems.push(SysShown {
            path: dir.join(&e.file),
            name: e.name,
            job: e.job,
            panel: e.panel,
            params: e.params,
        });
    }
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字を置き換えた名前は元の名前の印を足すので、"t/1" と "t_1" が別のファイルになる（値は lensbench_client._safe と同じ）
    #[test]
    fn safe_names_do_not_collide() {
        assert_eq!(safe("t_1"), "t_1");
        assert_eq!(safe("t/1"), "t_1~e771decf");
        assert_eq!(safe("日本/x"), "日本_x~2d9b8586");
        assert_eq!(safe(""), "script~811c9dc5");
    }

    #[test]
    fn csv_quotes_only_when_needed() {
        let t = table_text(
            &["a".into(), "b".into()],
            &[
                vec!["1".into(), "x,y".into()],
                vec!["q\"".into(), "2".into()],
            ],
            ',',
        );
        assert_eq!(t, "a,b\n1,\"x,y\"\n\"q\"\"\",2\n");
    }

    fn table(n: &str) -> Result1 {
        Result1 {
            name: n.into(),
            job: None,
            gen: 0,
            shown: Shown::Table {
                columns: vec!["a".into()],
                rows: vec![vec!["1".into()]],
            },
        }
    }

    #[test]
    fn big_results_come_through_a_file() {
        let p = std::env::temp_dir().join(format!("lb-result-{}.json", std::process::id()));
        std::fs::write(
            &p,
            r#"{"kind":"table","name":"t","columns":["a"],"rows":[["1"]]}"#,
        )
        .unwrap();
        let line = serde_json::json!({ "kind": "file", "path": p }).to_string();
        let Ok(Item::Result(Result1 { name, shown, .. })) = parse_result(&line) else {
            panic!("not a result")
        };
        assert_eq!(name, "t");
        assert!(matches!(shown, Shown::Table { rows, .. } if rows == vec![vec!["1".to_string()]]));
        assert!(!p.exists());
    }

    /// show の系の写しは、元のファイルが次の実行で書き換わっても前の系のまま
    #[test]
    fn kept_system_survives_the_next_show() {
        let dir = std::env::temp_dir().join(format!("lb-keep-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shown = dir.join("trial.json");
        std::fs::write(&shown, "first").unwrap();
        let sh = |p: &Path| SysShown {
            name: "trial".into(),
            path: p.to_path_buf(),
            ..Default::default()
        };
        let a = keep_system(&dir.join("runs/1"), sh(&shown)).path;
        std::fs::write(&shown, "second").unwrap();
        let b = keep_system(&dir.join("runs/2"), sh(&shown)).path;
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "first");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "second");
        // 写せないとき（元が無い）は元のパスのまま
        let gone = dir.join("gone.json");
        assert_eq!(keep_system(&dir.join("runs/3"), sh(&gone)).path, gone);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 束に書いた実行は読み戻せる（結果・系・ログ）
    #[test]
    fn saved_run_opens_again() {
        let base = std::env::temp_dir().join(format!("lb-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let sys = base.join("a.json");
        std::fs::write(&sys, "{}").unwrap();
        let run = Run {
            script: "s.py".into(),
            args: vec!["--n".into(), "3".into()],
            started: utc_now(),
            results: vec![table("t/1")],
            systems: vec![SysShown {
                name: "true".into(),
                path: sys,
                job: Some("s1".into()),
                panel: Some("spot".into()),
                params: serde_json::json!({ "rays": 5 }).as_object().cloned(),
            }],
            log: vec![Line {
                text: "hello".into(),
                err: false,
            }],
            ..Default::default()
        };
        let dir = base.join("run");
        save_run(&dir, &run).unwrap();
        let back = open_run(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(back.script, "s.py");
        // 引数と始めた時刻も束に残る（パネルで保存した束も record の束と同じ形）
        assert_eq!((&back.args, &back.started), (&run.args, &run.started));
        assert!(
            run.started.len() == 20 && run.started.ends_with('Z'),
            "{}",
            run.started
        );
        assert_eq!(back.results[0].name, "t/1");
        assert_eq!(back.systems[0].name, "true");
        assert!(back.systems[0].path.ends_with("systems/true.json"));
        // 系と一緒に出したパネルと設定も戻る
        assert_eq!(back.systems[0].panel.as_deref(), Some("spot"));
        assert_eq!(back.systems[0].job.as_deref(), Some("s1"));
        assert_eq!(back.systems[0].params, run.systems[0].params);
        assert_eq!(back.log, run.log);
    }

    /// ジョブの行: 待ち・実行中・進み具合・終わり・失敗を表に当てる
    #[test]
    fn job_lines_update_the_table() {
        let mut v = Vec::new();
        put_job(&mut v, r#"{"job":"s1","state":"waiting"}"#).unwrap();
        put_job(&mut v, r#"{"job":"s2","state":"waiting"}"#).unwrap();
        put_job(&mut v, r#"{"job":"s1","state":"running"}"#).unwrap();
        put_job(&mut v, r#"{"job":"s1","fraction":0.5,"text":"half"}"#).unwrap();
        {
            assert_eq!(v.len(), 2);
            assert_eq!(
                (v[0].state, v[0].fraction, v[0].text.as_str()),
                (JobState::Running, Some(0.5), "half")
            );
            assert_eq!(v[1].state, JobState::Waiting);
        }
        put_job(&mut v, r#"{"job":"s1","state":"done","code":0}"#).unwrap();
        put_job(&mut v, r#"{"job":"s2","state":"failed","code":3}"#).unwrap();
        // 進み具合の割合なし（null）と、知らないジョブは足す
        put_job(&mut v, r#"{"job":"s3","fraction":null,"text":"x"}"#).unwrap();
        assert!(put_job(&mut v, r#"{"job":"s1","state":"odd"}"#).is_err());
        assert_eq!(v[0].state, JobState::Done);
        assert_eq!(v[1].state, JobState::Failed(Some(3)));
        assert_eq!((v[2].state, v[2].fraction), (JobState::Running, None));
    }
}
