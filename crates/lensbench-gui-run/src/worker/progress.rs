//! 最適化・公差・差し替え探索・解析の進み具合と停止。ネイティブは同じプロセスの serve
//! （Worker の場の [`lensbench_engine::Session::optimize_progress`] など）、Web 版は計算の Web Worker の見張りのスレッドに訊く
//! （スレッドありの版だけ。1 スレッドの版では進み具合は出ず、止められない）

use lensbench_docedit::runs::RunKind;
use serde_json::Value;

/// 実行 k の進み具合（[`lensbench_docedit::runs::Progress::read`] の形の JSON。走っていない・知らせが無ければ null）
pub fn run(w: &super::Worker, k: RunKind) -> Value {
    #[cfg(not(target_arch = "wasm32"))]
    let v = match k {
        RunKind::Optimize => serde_json::to_value(w.engine().optimize_progress()).ok(),
        RunKind::Tolerance => serde_json::to_value(w.engine().tolerance_progress()).ok(),
        RunKind::Swap => serde_json::to_value(w.engine().swap_progress()).ok(),
        RunKind::Zoom
        | RunKind::FocusCurve
        | RunKind::Thermal
        | RunKind::Ghost
        | RunKind::Script => None,
        RunKind::Nsc | RunKind::Pst => of_run(k, analysis_here(), Some(w.long_id())),
    };
    #[cfg(target_arch = "wasm32")]
    // カードの解析が先に回っている間は、その進みを実行のものと取り違えない
    let v = if !super::remote::running(w, k) {
        None
    } else if k.is_analysis() {
        of_run(k, analysis(w), None)
    } else {
        super::remote::progress(w, k.name())
    };
    v.unwrap_or_default()
}

/// 回している解析のうち、実行のパネルの解析 k の [終えた数, 全体の数]（段の名前は解析の名前）
fn of_run(k: RunKind, all: Vec<Analysis>, id: Option<u64>) -> Option<Value> {
    let a = all.iter().find(|a| a.id == id && a.stage == k.name())?;
    Some(serde_json::json!([a.done, a.total]))
}

/// 回している解析の進み具合（解析が知らせる段: 視野 × 波長など。[`lensbench_core::par::with_steps`]）
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Analysis {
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
    pub fn text(&self) -> String {
        let what = &self.stage;
        let eta = self.eta.map_or("?".into(), |e| format!("{e:.0}"));
        lensbench_core::i18n::tr(&format!(
            "{what} {}/{} ({} s left)",
            self.done, self.total, eta
        ))
        .to_string()
    }
}

/// 計算の側で回している解析の進み具合（[`watch`] の呼び出しごとの番号と、知らせ。まだ知らせが無ければ None）。
/// 重なって回る解析（下書きの Worker・長い計算の中など）がそれぞれ自分の行だけを書き換え・消す
static ANALYSIS: std::sync::Mutex<Vec<(u64, Option<Analysis>)>> = std::sync::Mutex::new(Vec::new());

/// 計算の側: f（解析の要求）を回す間、解析の知らせる進み具合を [`analysis`] で読めるようにする
pub fn watch<R>(id: Option<u64>, f: impl FnOnce() -> R) -> R {
    use lensbench_core::par::{self, Event};
    use lensbench_core::LockExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let me = NEXT.fetch_add(1, Ordering::Relaxed);
    ANALYSIS.lock_ok().push((me, None));
    let p: par::ProgressFn = std::sync::Arc::new(move |e: &Event| {
        if let Event::Count(c) = e {
            if !c.stage.is_empty() {
                if let Some(x) = ANALYSIS.lock_ok().iter_mut().find(|x| x.0 == me) {
                    x.1 = Some(Analysis {
                        id,
                        stage: c.stage.to_string(),
                        done: c.done,
                        total: c.total,
                        eta: c.eta,
                    });
                }
            }
        }
    });
    // panic でも自分の行を消す
    struct Done(u64);
    impl Drop for Done {
        fn drop(&mut self) {
            ANALYSIS.lock_ok().retain(|x| x.0 != self.0);
        }
    }
    let _d = Done(me);
    par::with_progress(Some(p), f)
}

/// 計算の側の、回している解析の進み具合（始めた順。Web 版の見張りが画面へ送る）
pub fn analysis_here() -> Vec<Analysis> {
    use lensbench_core::LockExt;
    ANALYSIS
        .lock_ok()
        .iter()
        .filter_map(|x| x.1.clone())
        .collect()
}

/// 回している解析の進み具合（走っていない・まだ知らせが無ければ空）。Web 版は w の文書で回しているものだけ
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
pub fn analysis(w: &super::Worker) -> Vec<Analysis> {
    #[cfg(not(target_arch = "wasm32"))]
    return analysis_here();
    #[cfg(target_arch = "wasm32")]
    super::remote::progress(w, "analysis")
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 回している実行 k に途中でやめるよう頼む（[`super::Worker::stop_run`] から）。最適化・公差・差し替え探索はそこまでの
/// 結果を返し、ほかの種類は中断の印（ネイティブは [`super::run_queue`] が立てる）で結果なしに終わる
pub(super) fn stop(w: &super::Worker, k: RunKind) {
    #[cfg(not(target_arch = "wasm32"))]
    match k {
        RunKind::Optimize => w.engine().optimize_cancel(),
        RunKind::Tolerance => w.engine().tolerance_cancel(),
        RunKind::Swap => w.engine().swap_cancel(),
        _ => {}
    }
    #[cfg(target_arch = "wasm32")]
    super::remote::stop(w, k);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_core::par::{report, Count, Event};

    fn tell(stage: &'static str, done: usize) {
        report(&Event::Count(Count {
            stage,
            done,
            total: 4,
            ran: done,
            elapsed: 0.0,
            eta: Some(1.0),
        }));
    }

    /// 重なって回る解析は自分の行だけを書き換え、終わったら自分の行だけを消す（同じプロセスで並行に走るほかの試験の
    /// 解析の行も入るので、この試験の番号の行だけを見る）
    #[test]
    fn overlapping_watches_keep_their_own_rows() {
        const A: u64 = u64::MAX - 1;
        const B: u64 = u64::MAX - 2;
        let mine = || -> Vec<Analysis> {
            analysis_here()
                .into_iter()
                .filter(|p| matches!(p.id, Some(A | B)))
                .collect()
        };
        watch(Some(A), || {
            tell("a", 1);
            watch(Some(B), || {
                tell("b", 2);
                let v = mine();
                assert_eq!(v.len(), 2);
                assert_eq!((v[0].id, v[0].done), (Some(A), 1));
                assert_eq!((v[1].id, v[1].stage.as_str()), (Some(B), "b"));
            });
            tell("a", 3);
            let v = mine();
            assert_eq!(v.len(), 1);
            assert_eq!((v[0].id, v[0].done), (Some(A), 3));
        });
        assert!(mine().is_empty());
    }
}
