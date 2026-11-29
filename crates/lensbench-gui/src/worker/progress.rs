//! 最適化・公差・差し替え探索・解析の進み具合と停止。ネイティブは同じプロセスの serve
//! （[`lensbench_engine::optimize_progress`] など）、Web 版は計算の Web Worker の見張りのスレッドに訊く
//! （スレッドありの版だけ。1 スレッドの版では進み具合は出ず、止められない）

/// 最適化の反復ごとの評価関数の値（走っていなければ None）
pub(crate) fn optimize() -> Option<Vec<f64>> {
    #[cfg(not(target_arch = "wasm32"))]
    return lensbench_engine::optimize_progress();
    #[cfg(target_arch = "wasm32")]
    super::remote::PROGRESS.with(|p| serde_json::from_value(p.borrow()["optimize"].clone()).ok())
}

/// 公差の（終えた数、全体の数）
pub(crate) fn tolerance() -> Option<(usize, usize)> {
    #[cfg(not(target_arch = "wasm32"))]
    return lensbench_engine::tolerance_progress();
    #[cfg(target_arch = "wasm32")]
    super::remote::PROGRESS.with(|p| serde_json::from_value(p.borrow()["tolerance"].clone()).ok())
}

/// 差し替え探索の（終えた数、全体の数）
pub(crate) fn swap() -> Option<(usize, usize)> {
    #[cfg(not(target_arch = "wasm32"))]
    return lensbench_engine::swap_progress();
    #[cfg(target_arch = "wasm32")]
    super::remote::PROGRESS.with(|p| serde_json::from_value(p.borrow()["swap"].clone()).ok())
}

/// 回している解析の進み具合（解析が知らせる段: 視野 × 波長など。[`lensbench_core::par::with_steps`]）
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Analysis {
    /// 解析のパネルの番号（Web 版では分からないので None）
    pub id: Option<u64>,
    pub stage: String,
    pub done: usize,
    pub total: usize,
    /// 残りの見込み [s]
    pub eta: Option<f64>,
}

impl Analysis {
    /// 「psf 5/12（残り 3 秒）」（CLI の進み具合の行と同じ文）
    pub(crate) fn text(&self) -> String {
        let what = &self.stage;
        let eta = self.eta.map_or("?".into(), |e| format!("{e:.0}"));
        lensbench_core::i18n::tr(&format!(
            "{what} {}/{} ({} s left)",
            self.done, self.total, eta
        ))
        .to_string()
    }
}

/// 計算の側で回している解析の進み具合（[`watch`] が書く）
static ANALYSIS: std::sync::Mutex<Option<Analysis>> = std::sync::Mutex::new(None);

/// 計算の側: f（解析の要求）を回す間、解析の知らせる進み具合を [`analysis`] で読めるようにする
pub(crate) fn watch<R>(id: Option<u64>, f: impl FnOnce() -> R) -> R {
    use lensbench_core::par::{self, Event};
    use lensbench_core::LockExt;
    *ANALYSIS.lock_ok() = None;
    let p: par::ProgressFn = std::sync::Arc::new(move |e: &Event| {
        if let Event::Count(c) = e {
            if !c.stage.is_empty() {
                *ANALYSIS.lock_ok() = Some(Analysis {
                    id,
                    stage: c.stage.to_string(),
                    done: c.done,
                    total: c.total,
                    eta: c.eta,
                });
            }
        }
    });
    let r = par::with_progress(Some(p), f);
    *ANALYSIS.lock_ok() = None;
    r
}

/// 計算の側の、回している解析の進み具合（Web 版の見張りが画面へ送る）
pub(crate) fn analysis_here() -> Option<Analysis> {
    use lensbench_core::LockExt;
    ANALYSIS.lock_ok().clone()
}

/// 回している解析の進み具合（走っていない・まだ知らせが無ければ None）
pub(crate) fn analysis() -> Option<Analysis> {
    #[cfg(not(target_arch = "wasm32"))]
    return analysis_here();
    #[cfg(target_arch = "wasm32")]
    super::remote::PROGRESS.with(|p| serde_json::from_value(p.borrow()["analysis"].clone()).ok())
}

/// 最適化（"optimize"）・公差（"tolerance"）・差し替え探索（"swap"）を止める（そこまでの結果を返す）
pub(crate) fn stop(what: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    match what {
        "optimize" => lensbench_engine::optimize_cancel(),
        "tolerance" => lensbench_engine::tolerance_cancel(),
        "swap" => lensbench_engine::swap_cancel(),
        _ => {}
    }
    #[cfg(target_arch = "wasm32")]
    super::remote::stop(what);
}
