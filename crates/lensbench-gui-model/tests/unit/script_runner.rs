//! スクリプトの設定と引数の記述・子のプロセスの出力の読み方

use lensbench_docedit::runs::RunState;
use lensbench_gui_model::script::runner::{parse_progress, said, End, Runner};
use lensbench_gui_model::script_set::*;

#[test]
fn args_split_on_spaces_outside_quotes() {
    assert_eq!(
        split_args(r#"--n 3  "a b" "" x"#),
        vec!["--n", "3", "a b", "", "x"]
    );
    assert!(split_args("   ").is_empty());
}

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

/// 実行に残した設定を戻すと、同じ設定になる（引数の欄の値も）。フォルダー・スクリプトを選んでいなければ理由
#[test]
fn settings_go_back_from_a_run() {
    let dir = std::env::temp_dir().join(format!("lb-script-set-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.py"), "# lensbench-arg: --n 3  how many\n").unwrap();
    let mut set = ScriptSet::default();
    let mut r = Runner::default();
    assert!(r.params_of(&set).is_err());
    set.folder = format!("\"{}\"", dir.display());
    assert!(r.params_of(&set).is_err());
    set.script = "a.py".into();
    set.args = "x y".into();
    r.form(&set.path().unwrap())[0].1 = "7".into();
    let v = r.params_of(&set).unwrap();
    let (mut back, mut other) = (ScriptSet::default(), Runner::default());
    other.put_params(&mut back, &v);
    assert_eq!(other.params_of(&back).unwrap(), v);
    assert_eq!(other.form_args(), ["--n", "7"]);
    // Python を探していなければ流さない
    assert!(r
        .start(&set, Default::default(), || unreachable!())
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 終わり方の知らせ: 0 でない終了コードは誤り
#[test]
fn how_a_run_ended() {
    let end = |e: End| said("a.py", &e.state(), 1.0);
    assert!(end(End::Exit(Some(0))).is_ok());
    assert!(end(End::Stopped).is_ok());
    assert!(end(End::Exit(Some(3))).unwrap_err().contains('3'));
    assert!(end(End::Exit(None)).is_err());
    assert_eq!(
        End::Failed("x".into()).state(),
        RunState::Failed("x".into())
    );
}
