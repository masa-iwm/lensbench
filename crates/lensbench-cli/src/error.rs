//! コマンドラインの誤り: 種類ごとに終了コードと次の手の案内を持つ。
//!
//! serve・Python は core の誤りの種類（[`lensbench_core::Error::kind`]）を `data.kind`・例外のクラスに写す。
//! コマンドラインはこの型で終了コードに写す（表は [`EXIT_CODES`]、`lensbench --help` の末尾と docs/cli.md にも同じ表）。

use lensbench_core::Error as CoreError;

/// 終了コードと意味（`lensbench --help`・`lensbench help --json`・docs に出す）
pub const EXIT_CODES: &[(u8, &str)] = &[
    (0, "Success"),
    (
        1,
        "Failure (invalid system or value, calculation failed, verification failed, or results written but partly failed)",
    ),
    (2, "Usage error (arguments or settings file; also run settings errors)"),
    (3, "File missing, unreadable or unwritable"),
    (4, "Unsupported feature (unsupported .zmx surfaces, items, etc.)"),
    (127, "run: Python not found"),
    (130, "Cancelled"),
];

/// コマンドラインの誤り
#[derive(Debug, Clone, PartialEq)]
pub enum AppError {
    /// 引数・設定の誤り（終了コード 2）
    Usage(String),
    /// ファイルの読み書き（終了コード 3）
    Io(String),
    /// 標準出力に書けない（終了コード 3）
    Output(String),
    /// core の誤り（種類で終了コードを決める）
    Core(CoreError),
    /// そのほかの失敗（終了コード 1）
    Failed(String),
}

impl AppError {
    /// 使い方の誤り
    pub fn usage(m: impl Into<String>) -> AppError {
        AppError::Usage(m.into())
    }

    /// 引数の読めない値（core の Invalid）は使い方の誤り、ほかはそのまま
    pub fn usage_of(x: lensbench_core::Error) -> AppError {
        match x {
            lensbench_core::Error::Invalid(m) => AppError::Usage(m),
            x => AppError::Core(x),
        }
    }

    /// ファイルの読み書きの誤り
    pub fn io(m: impl Into<String>) -> AppError {
        AppError::Io(m.into())
    }

    /// ファイル p の読み書きの誤りにする（`.map_err(AppError::io_at(p))`）
    pub fn io_at(p: &std::path::Path) -> impl Fn(std::io::Error) -> AppError + '_ {
        move |e| AppError::Io(format!("{}: {e}", p.display()))
    }

    /// 終了コード（[`EXIT_CODES`]）
    pub fn exit_code(&self) -> u8 {
        match self {
            AppError::Usage(_) => 2,
            AppError::Io(_) | AppError::Output(_) => 3,
            AppError::Failed(_) => 1,
            AppError::Core(e) => match e.base() {
                CoreError::Io(_) => 3,
                CoreError::NotImplemented(_) => 4,
                CoreError::Cancelled => 130,
                _ => 1,
            },
        }
    }

    /// 解析の配列がメモリの予算を超えた誤りか
    fn is_memory(&self) -> bool {
        matches!(self, AppError::Core(e) if e.code() == lensbench_core::error::code::MEMORY)
    }

    /// 次の手の案内（無ければ None）。ガラスが無いときの案内は core の文に入っている
    pub fn hint(&self) -> Option<String> {
        if self.is_memory() {
            return Some(lensbench_core::i18n::tr(
                "Raise the limit with --max-memory (such as --max-memory 8G)",
            ));
        }
        if let AppError::Core(e @ CoreError::Coded(..)) = self {
            return AppError::Core(e.base().clone()).hint();
        }
        let h = match self {
            AppError::Usage(_) => "See the arguments with lensbench <command> --help",
            AppError::Io(_) | AppError::Core(CoreError::Io(_)) => {
                "Check the file name and location (relative paths are from the current folder)"
            }
            AppError::Core(CoreError::NotImplemented(_)) => {
                "The supported surfaces and items are in the manual (Reading .zmx files, zmx.md)"
            }
            _ => return None,
        };
        Some(lensbench_core::i18n::tr(h))
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Usage(s) | AppError::Io(s) | AppError::Output(s) | AppError::Failed(s) => {
                f.write_str(&lensbench_core::i18n::tr(s))
            }
            AppError::Core(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<CoreError> for AppError {
    fn from(e: CoreError) -> Self {
        AppError::Core(e)
    }
}

/// 組み込み用（[`crate::ext::run_cli`]・watch）: 使い方の誤りは符号 argument.invalid の不正、ファイルは io
impl From<AppError> for CoreError {
    fn from(e: AppError) -> Self {
        match e {
            AppError::Usage(m) => {
                CoreError::Invalid(m).with_code(lensbench_core::error::code::BAD_ARGUMENT)
            }
            AppError::Io(m) | AppError::Output(m) => CoreError::Io(m),
            AppError::Core(e) => e,
            AppError::Failed(m) => CoreError::from(m),
        }
    }
}

impl From<String> for AppError {
    fn from(s: String) -> Self {
        AppError::Failed(s)
    }
}

impl From<&str> for AppError {
    fn from(s: &str) -> Self {
        AppError::Failed(s.to_string())
    }
}

/// 誤りを標準エラーに出す（`lensbench: <文>` と、案内があれば `  hint: <案内>`、日本語の表示は `  案内: `）
pub(crate) fn report(prefix: &str, e: &AppError) {
    eprintln!("{prefix}: {e}");
    if let Some(h) = e.hint() {
        let label = if lensbench_core::i18n::is_ja() {
            "案内"
        } else {
            "hint"
        };
        eprintln!("  {label}: {h}");
    }
}

/// `lensbench --help` の末尾に付ける終了コードの表
pub(crate) fn exit_code_help() -> String {
    let f = lensbench_core::i18n::tr_doc;
    let mut s = format!("{}\n", f("Exit codes:"));
    for (c, m) in EXIT_CODES {
        s.push_str(&format!("  {c:>3}  {}\n", f(m)));
    }
    s
}

/// panic の文 msg が、標準出力・標準エラーの読み手が先に閉じたときの println!・eprintln! のものか。閉じたパイプの番号は
/// Unix が 32（EPIPE）、Windows が 109（ERROR_BROKEN_PIPE）と 232（ERROR_NO_DATA）。Windows の 32 は別のプロセスが
/// ファイルを使用中という誤りなので、ほかの所の panic と番号だけでは見分けない
pub fn is_closed_output(msg: &str, windows: bool) -> bool {
    let codes: &[u32] = if windows { &[109, 232] } else { &[32] };
    msg.starts_with("failed printing to std")
        && codes
            .iter()
            .any(|c| msg.contains(&format!("(os error {c})")))
}

/// 標準出力の読み手が先に閉じた（`lensbench … | head`）ときの println! の panic は、backtrace を出さず黙って終える（終了コード 0）。ほかの理由で標準出力に書けないときは、その理由を出して終える（ほかの panic はいつもどおり）
pub(crate) fn quiet_broken_pipe() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("");
        if is_closed_output(msg, cfg!(windows)) {
            std::process::exit(0);
        }
        // 標準出力に書けない（空きが無いなど）: 切れた結果を成功と見せない
        if let Some(why) = msg.strip_prefix("failed printing to stdout: ") {
            let e = AppError::Output(format!("the output can't be written: {why}"));
            report("lensbench", &e);
            std::process::exit(e.exit_code().into());
        }
        prev(info);
    }));
}
