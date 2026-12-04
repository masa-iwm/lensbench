//! 設定の「解析のメモリ」（解析が使ってよいメモリの上限、[`lensbench_core::mem`]）

use lensbench_core::mem;

/// 起動時の上限（環境変数 LENSBENCH_MAX_MEMORY。無ければ None で実メモリから）
fn start() -> Option<u64> {
    static START: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *START.get_or_init(|| {
        std::env::var("LENSBENCH_MAX_MEMORY")
            .ok()
            .and_then(|e| mem::parse(&e).ok().flatten())
    })
}

/// 欄が空のときの上限（欄のヒントに出す）
pub(crate) fn empty_value() -> u64 {
    start().unwrap_or_else(mem::auto_budget)
}

/// 設定のメモリの上限（`Settings::max_memory`）を解析の既定の予算にする。空なら起動時の値（環境変数
/// LENSBENCH_MAX_MEMORY か、実メモリから）に戻し、読めない値は変えない。読めたら true
pub(crate) fn apply(v: &str) -> bool {
    match mem::parse(v) {
        Ok(b) => {
            mem::set_default_budget(b.or(start()));
            true
        }
        Err(_) => false,
    }
}
