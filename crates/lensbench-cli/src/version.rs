//! `lensbench version`: 版とビルドの身元

use serde_json::{json, Value};

/// 拡張を足した exe か（[`crate::main_with`]。非公開版の CLI など）。`lensbench version` の `extended`
pub(crate) static EXTENDED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// ビルドの身元（`lensbench version`）: 版・コミット・未コミットの変更・プロファイル・対象・rustc と、拡張を足した exe か。
/// build.rs が ../build_info.rs で作る
pub(crate) fn build_info() -> Value {
    let mut v: Value =
        serde_json::from_str(env!("LENSBENCH_BUILD_INFO")).unwrap_or_else(|_| json!({}));
    v["version"] = json!(lensbench_core::VERSION);
    v["extended"] = json!(EXTENDED.load(std::sync::atomic::Ordering::Relaxed));
    v
}

/// `--json` だけを取るコマンドの引数（version・plugins・devices）
#[derive(clap::Args)]
pub(crate) struct JsonFlag {
    /// Print JSON
    #[arg(long)]
    pub json: bool,
}
