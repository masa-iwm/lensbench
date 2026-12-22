//! 実行のパネルの計算の順番待ち。長い計算は 1 つのスレッド（Web 版は計算の Web Worker）で順に回るので、種類の違う実行は
//! 前の計算の後ろで待つ。「停止」が押した種類の実行だけに効くように、待っている実行と回している実行を種類で覚える

use lensbench_core::par::CancelToken;
use lensbench_core::LockExt;
use lensbench_docedit::runs::RunKind;
use std::sync::{Arc, Mutex};

/// 止める頼みの結果
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stop {
    /// まだ始めていなかったので、回さない（結果は来ない）
    Withdrawn,
    /// 回しているので、途中でやめるよう頼む（返事が来る）
    Asked,
    /// 待っても回ってもいない（終わったところ）
    Idle,
}

#[derive(Default)]
struct State {
    /// 待っている実行（種類と番号）
    waiting: Vec<(RunKind, u64)>,
    /// 回している実行と、その中断の印（印を見る解析だけ）
    running: Option<(RunKind, Option<CancelToken>)>,
    last: u64,
}

/// 文書の実行の順番待ち（画面と計算のスレッドで分け合う）
#[derive(Clone, Default)]
pub(crate) struct RunQueue(Arc<Mutex<State>>);

impl RunQueue {
    /// 実行 k を列に入れる（返す番号で [`RunQueue::begin`] する）
    pub(super) fn push(&self, k: RunKind) -> u64 {
        let mut s = self.0.lock_ok();
        s.last += 1;
        let n = s.last;
        s.waiting.push((k, n));
        n
    }

    /// 番号 n の実行を始める。待っている間に取り下げられていれば false（回さない）
    pub(super) fn begin(&self, n: u64, token: Option<CancelToken>) -> bool {
        let mut s = self.0.lock_ok();
        let Some(i) = s.waiting.iter().position(|x| x.1 == n) else {
            return false;
        };
        let (k, _) = s.waiting.remove(i);
        s.running = Some((k, token));
        true
    }

    /// 回していた実行が終わった
    pub(super) fn end(&self) {
        self.0.lock_ok().running = None;
    }

    /// 実行 k を止める。待っていれば取り下げ、回していれば印を立てる（ほかの種類の実行には触らない）
    pub(super) fn stop(&self, k: RunKind) -> Stop {
        let mut s = self.0.lock_ok();
        if let Some(i) = s.waiting.iter().position(|x| x.0 == k) {
            s.waiting.remove(i);
            return Stop::Withdrawn;
        }
        match &s.running {
            Some((x, t)) if *x == k => {
                if let Some(t) = t {
                    t.cancel();
                }
                Stop::Asked
            }
            _ => Stop::Idle,
        }
    }
}
