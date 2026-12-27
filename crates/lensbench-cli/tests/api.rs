//! ライブラリの中の関数の試験（clap の誤りの和訳・help --json・終了コード・数の表示・コマンドの分け方）と、拡張の解析を
//! CLI・serve・GUI の引数の欄から使う試験。中の関数は `lensbench_cli::testing` から呼ぶ。
//! このファイルは単独でも組める（ほかのモジュールを使わない）
#![allow(clippy::unwrap_used, clippy::panic)] // 試験・例・組み立ての補助は panic で知らせる

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{Arg, Command};
use lensbench_analysis::{Analysis, Cx, Meta};
use lensbench_cli::testing::{self, AppError, EXIT_CODES};
use lensbench_core::Error as CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 公開の木の根（tests/refs・tests/glass のある所）。このクレートの外のパッケージから組んだときは、その上の public/ も探す
fn root() -> PathBuf {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if r.join("tests/refs").is_dir() {
        r
    } else {
        r.join("public")
    }
}

fn cmd() -> Command {
    Command::new("t")
        .arg(
            Arg::new("rings")
                .long("rings")
                .value_parser(clap::value_parser!(usize)),
        )
        .arg(Arg::new("dir").long("dir").value_parser(["tan", "sag"]))
}

fn err(args: &[&str]) -> String {
    let e = cmd().try_get_matches_from(args).unwrap_err();
    testing::clap_message(&e).unwrap()
}

#[test]
fn japanese_messages() {
    assert_eq!(
        err(&["t", "--rings", "x"]),
        "--rings <rings> の値「x」が不正: 整数でない（または範囲の外）"
    );
    let m = err(&["t", "--dir", "both"]);
    assert!(
        m.starts_with("--dir <dir> に「both」は使えない（tan、sag のどれか）"),
        "{m}"
    );
    let m = err(&["t", "--ring", "3"]);
    assert!(m.starts_with("知らない引数 --ring"), "{m}");
    assert!(m.contains("--rings のこと？"), "{m}");
    let e = Command::new("t")
        .subcommand(Command::new("spot"))
        .try_get_matches_from(["t", "spto"])
        .unwrap_err();
    assert!(testing::clap_message(&e)
        .unwrap()
        .starts_with("知らないコマンド spto（spot のこと？）"));
    let e = cmd().try_get_matches_from(["t", "--help"]).unwrap_err();
    assert!(testing::clap_message(&e).is_none());
    let e = cmd().error(ErrorKind::ValueValidation, "設定 x は数に");
    assert_eq!(testing::clap_message(&e).unwrap(), "設定 x は数に");
}

#[test]
fn exponents_without_trailing_zeros() {
    assert_eq!(testing::fmt_f64(5.9952e-15), "5.9952e-15");
    assert_eq!(testing::fmt_f64(1e-9), "1e-9");
    assert_eq!(testing::fmt_f64(1.234567e7), "1.23457e7");
    assert_eq!(testing::fmt_f64(0.0012500), "0.00125");
}

#[test]
fn lists_every_visible_subcommand_with_args() {
    let v = testing::help_json(testing::cli_command());
    let subs = v["subcommands"].as_array().unwrap();
    let names: Vec<&str> = subs.iter().map(|s| s["name"].as_str().unwrap()).collect();
    // 手書きのサブコマンドと登録簿の解析の両方
    for n in ["convert", "optimize", "serve", "spot", "mtf"] {
        assert!(names.contains(&n), "{n} が無い: {names:?}");
    }
    assert!(!names.contains(&"help"));
    assert_eq!(
        subs.iter().find(|s| s["name"] == "spot").unwrap()["ext"],
        json!(false)
    );
    let spot = subs.iter().find(|s| s["name"] == "spot").unwrap();
    let glass = spot["args"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["long"] == "glass-dir")
        .unwrap();
    assert_eq!(glass["multiple"], json!(true));
    assert!(glass["help"]
        .as_str()
        .unwrap()
        .contains("LENSBENCH_GLASSCAT"));
    let file = spot["args"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "file")
        .unwrap();
    assert_eq!(file["positional"], json!(true));
    assert!(spot["usage"]
        .as_str()
        .unwrap()
        .starts_with("lensbench spot"));
    assert!(v["args"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["long"] == "threads" && a["global"] == json!(true)));
    assert_eq!(v["exit_codes"][0]["code"], json!(0));
    // 書き出し先の --out は手書きのサブコマンドも登録簿の解析も -o でも渡せる
    for s in subs {
        for a in s["args"].as_array().unwrap() {
            if a["long"] == "out" {
                assert_eq!(a["short"], json!("o"), "{}", s["name"]);
            }
        }
    }
}

#[test]
fn wants_only_help_json() {
    let a = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
    assert!(testing::wants_help_json(&a(&["help", "--json"])));
    assert!(!testing::wants_help_json(&a(&["help"])));
    assert!(!testing::wants_help_json(&a(&["spot", "--json"])));
}
#[test]
fn exit_codes_follow_the_kind() {
    assert_eq!(AppError::usage("x").exit_code(), 2);
    assert_eq!(AppError::io("x").exit_code(), 3);
    assert_eq!(AppError::from(CoreError::Io("x".into())).exit_code(), 3);
    assert_eq!(
        AppError::from(CoreError::NotImplemented("x".into())).exit_code(),
        4
    );
    assert_eq!(
        AppError::from(CoreError::Invalid("x".into())).exit_code(),
        1
    );
    assert_eq!(AppError::from(CoreError::Cancelled).exit_code(), 130);
    assert_eq!(AppError::from("x").exit_code(), 1);
    // 表にない終了コードを返さない
    for e in [
        AppError::usage("x"),
        AppError::io("x"),
        AppError::from("x"),
        AppError::from(CoreError::Invalid("x".into())),
        AppError::from(CoreError::NotImplemented("x".into())),
        AppError::from(CoreError::Cancelled),
    ] {
        assert!(EXIT_CODES.iter().any(|(c, _)| *c == e.exit_code()), "{e:?}");
    }
}

#[test]
fn core_message_and_code_are_kept() {
    let e = AppError::from(CoreError::Invalid("surface 3".into()));
    assert_eq!(e.to_string(), "invalid: surface 3");
    assert_eq!(e.exit_code(), 1);
    assert!(AppError::usage("x").hint().unwrap().contains("--help"));
}
#[test]
fn python_command_with_spaces() {
    assert_eq!(testing::split_command("py -3"), ["py", "-3"]);
    assert_eq!(
        testing::split_command(r#""C:\Program Files\Python312\python.exe" -X utf8"#),
        [r"C:\Program Files\Python312\python.exe", "-X", "utf8"]
    );
    assert_eq!(testing::split_command("  python3  "), ["python3"]);
    assert!(testing::split_command("  ").is_empty());
    // 全体が在るファイルなら空白を含んでも 1 つのパス
    let dir = std::env::temp_dir().join(format!("lb run {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("my python");
    std::fs::write(&exe, "").unwrap();
    let p = exe.display().to_string();
    assert_eq!(testing::split_command(&p), std::slice::from_ref(&p));
    std::fs::remove_dir_all(&dir).unwrap();
}
/// 試しの選択
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    A,
    B,
}

/// 試しの拡張の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct ToyParams {
    /// Field number (from 1; all fields if omitted)
    field: Option<usize>,
    /// 試しの選択
    mode: Mode,
    /// 設定のオブジェクト
    #[schemars(extend("x-kind" = "json"))]
    opt: Option<Value>,
}

/// 試しの拡張: 系を読み、視野の数と引数、別に読んだ系の面の数を返す
struct Toy;

impl Analysis for Toy {
    type Params = ToyParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "toy-ext",
            about: "試しの拡張",
            help: "",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &ToyParams) -> lensbench_core::Result<Value> {
        let f = lensbench_analysis::defs::fields(cx.system, p.field)?;
        let mut notes = Vec::new();
        let other = cx.source()?.variant("1", &mut notes)?;
        Ok(json!({
            "fields": f, "mode": p.mode, "other": other.surfaces.len(),
            "opt": p.opt, "notes": notes,
        }))
    }
}

#[test]
fn ext_analysis_runs_in_cli_serve_and_arg_spec() {
    lensbench_engine::register(Toy).unwrap();
    let root = root();
    let zmx = root.join("tests/refs/A0/system.zmx").display().to_string();
    let glass = root.join("tests/glass").display().to_string();
    // CLI
    let v = lensbench_cli::ext::run_cli([
        "lensbench",
        "toy-ext",
        &zmx,
        "--glass-dir",
        &glass,
        "--field",
        "2",
        "--mode",
        "b",
        "--opt",
        r#"{"x": 1}"#,
    ])
    .unwrap();
    assert_eq!(v["fields"], json!([1]));
    assert_eq!(v["mode"], "b");
    assert_eq!(v["opt"], json!({ "x": 1 }));
    assert!(v["other"].as_u64().unwrap() > 3);
    // 引数の誤りは clap の誤り
    assert!(lensbench_cli::ext::run_cli(["lensbench", "toy-ext", &zmx, "--nope"]).is_err());
    // help --json（マニュアルの CLI のページの元）では足した解析の印 ext が付く
    let h = testing::help_json(testing::cli_command());
    let sub = |n: &str| {
        h["subcommands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == n)
            .unwrap()
            .clone()
    };
    assert_eq!(sub("toy-ext")["ext"], json!(true));
    assert_eq!(sub("spot")["ext"], json!(false));
    // GUI の引数の欄: 選択は choice、オブジェクトは json、系の読み方の引数は出ない
    let a = lensbench_engine::params::analysis_args("toy-ext").unwrap();
    let m = a.iter().find(|x| x["name"] == "mode").unwrap();
    assert_eq!(m["type"], "choice");
    assert_eq!(m["choices"], json!(["a", "b"]));
    let o = a.iter().find(|x| x["name"] == "opt").unwrap();
    assert_eq!(o["type"], "json");
    assert!(a.iter().all(|x| x["name"] != "glass_dir"));
    // serve の analyze: 読み込んだ系と読み方
    let sv = lensbench_engine::Session::new();
    sv.call("load", &json!({ "file": zmx, "glass_dirs": [glass] }), None)
        .unwrap();
    let r = sv
        .call(
            "analyze",
            &json!({ "cmd": "toy-ext", "field": 1, "opt": { "x": [1, 2] } }),
            None,
        )
        .unwrap();
    assert_eq!(r["fields"], json!([0]));
    assert_eq!(r["opt"], json!({ "x": [1, 2] }));
    // 同梱の解析・CLI のサブコマンドの名前は足せない
    assert!(lensbench_engine::register(Named("spot")).is_err());
    assert!(lensbench_engine::register(Named("optimize")).is_err());
}

/// 拡張の解析が使えない名前の一覧（engine の RESERVED）は、登録簿の外の CLI のサブコマンドとちょうど同じ
#[test]
fn reserved_names_match_cli_subcommands() {
    let builtin = lensbench_engine::builtin_analyses();
    let mut cli: Vec<String> = testing::written_subcommands()
        .into_iter()
        .filter(|n| builtin.get(n).is_none())
        .collect();
    cli.sort();
    let mut r: Vec<String> = lensbench_engine::registry::RESERVED
        .iter()
        .map(|x| x.to_string())
        .collect();
    r.sort();
    assert_eq!(cli, r);
}

/// 名前だけ違う試しの拡張
struct Named(&'static str);

impl Analysis for Named {
    type Params = ToyParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: self.0,
            about: "",
            help: "",
        }
    }
    fn run(&self, _: &Cx<'_>, _: &ToyParams) -> lensbench_core::Result<Value> {
        Ok(Value::Null)
    }
}

#[test]
fn gui_is_only_for_local_unrestricted_serve() {
    assert!(testing::parse(&["serve", "--gui", "--port", "0"]).is_ok());
    assert!(testing::parse(&["serve", "--gui", "--allow-remote"]).is_err());
    assert!(testing::parse(&["serve", "--gui", "--root", "."]).is_err());
}

#[test]
fn only_a_closed_output_ends_quietly() {
    use testing::is_closed_output;
    let unix = "failed printing to stdout: Broken pipe (os error 32)";
    let win = "failed printing to stdout: The pipe is being closed. (os error 232)";
    assert!(is_closed_output(unix, false) && is_closed_output(win, true));
    // 使用中のファイルの誤り（Windows の 32）を含む panic は、成功として終えない
    let busy = "called `Result::unwrap()` on an `Err` value: The process cannot access the file (os error 32)";
    assert!(!is_closed_output(busy, true) && !is_closed_output(busy, false));
    assert!(!is_closed_output(
        "failed printing to stdout: x (os error 32)",
        true
    ));
}
