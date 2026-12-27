//! 試験用の口: 結合試験（tests/api.rs）から中の関数を呼ぶ。利用者向けの API ではない

pub use crate::clap_ja::message as clap_message;
pub use crate::error::{is_closed_output, AppError, EXIT_CODES};
pub use crate::help_json::{help_json, wants as wants_help_json};
pub use crate::run::split_command;
pub use crate::text_out::fmt_f64;

/// 本体の `cli_command`（登録簿の解析も足した `lensbench` の定義）
pub fn cli_command() -> clap::Command {
    crate::cli_command()
}

/// 引数を解釈するだけ（実行しない）。先頭の exe の名前は付けて渡す
pub fn parse(args: &[&str]) -> Result<(), clap::Error> {
    crate::parse_cli(std::iter::once("lensbench").chain(args.iter().copied())).map(|_| ())
}

/// clap の定義に直接書いたサブコマンドの名前（登録簿の解析を足す前）
pub fn written_subcommands() -> Vec<String> {
    use clap::CommandFactory;
    crate::Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect()
}
