//! 拡張の解析を CLI から使う: 足した解析（[`lensbench_engine::register`]）は同梱のものと同じく CLI のサブコマンドになる。
//! [`run_cli`] はサブコマンドを 1 つ実行して結果の JSON を返す（試験・組み込み用）。

use serde_json::Value;

/// コマンドラインの引数（先頭は exe の名前）でサブコマンドを 1 つ実行し、結果の JSON を返す（試験・組み込み用。
/// 標準出力には出さない。--save は書く）
pub fn run_cli<I, T>(argv: I) -> lensbench_core::Result<Value>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = crate::parse_cli(argv).map_err(|e| {
        lensbench_core::Error::Invalid(e.render().to_string())
            .with_code(lensbench_core::error::code::BAD_ARGUMENT)
    })?;
    Ok(crate::execute(cli.cmd)?.1)
}
