//! スクリプトの実行の中身

use std::path::Path;

use lensbench_gui_model::script::*;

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
        started: "2026-12-08T01:02:03Z".into(),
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

/// ジョブを選ぶと、そのジョブと子のジョブの結果・ログだけ。名前の結果が無ければ最後のもの
#[test]
fn a_job_narrows_the_results_and_the_log() {
    let of = |n: &str, j: &str| Result1 {
        job: Some(j.into()),
        ..table(n)
    };
    let line = |t: &str| Line {
        text: t.into(),
        err: false,
    };
    let run = Run {
        results: vec![of("a", "s1"), of("b", "s1/x"), of("c", "s10")],
        log: vec![line("[s1] one"), line("[s1/x] two"), line("[s10] three")],
        ..Default::default()
    };
    let names = |j| -> Vec<&str> { run.results_of(j).map(|x| x.name.as_str()).collect() };
    assert_eq!(names(Some("s1")), ["a", "b"]);
    assert_eq!(names(None), ["a", "b", "c"]);
    assert_eq!(run.log_of(Some("s1")).len(), 2);
    let pick = |j, n: &str| run.picked(j, n).map(|x| x.name.as_str());
    assert_eq!(pick(Some("s1"), "a"), Some("a"));
    assert_eq!(pick(Some("s1"), "c"), Some("b"));
    assert_eq!(pick(None, ""), Some("c"));
}

/// ジョブの表の頭の行と様子の文字
#[test]
fn jobs_are_counted() {
    let mut v = Vec::new();
    put_job(&mut v, r#"{"job":"s1","state":"done"}"#).unwrap();
    put_job(&mut v, r#"{"job":"s2","state":"failed","code":3}"#).unwrap();
    put_job(&mut v, r#"{"job":"s3","state":"waiting"}"#).unwrap();
    assert_eq!(jobs_text(&v), "1/3 finished · 0 running · 1 failed");
    let t: Vec<String> = v.iter().map(Job::state_text).collect();
    assert_eq!(t, ["finished", "failed (3)", "waiting"]);
}
