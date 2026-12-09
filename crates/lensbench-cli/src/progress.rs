//! 長い計算（最適化・公差・差し替え探索・runs）の進み具合を標準エラーに出す受け手。
//! 計算は進み具合を文脈（[`lensbench_core::par::with_progress`]）へ知らせるだけで、出し方は呼んだ側が決める

use lensbench_core::par::{self, Event};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// 標準エラーへ出す受け手（json なら何も出さないので None）。
/// 反復は 1 回ごとに 1 行、段の無い数の作業は全体の 5% ごとに「k / n」の行、段のある作業は同じ行を書き換える
pub(crate) fn stderr(json: bool) -> Option<par::ProgressFn> {
    if json {
        return None;
    }
    let last = Arc::new(AtomicUsize::new(0));
    Some(Arc::new(move |e: &Event| match e {
        Event::Iter(i) => eprintln!(
            "{}",
            lensbench_core::i18n::tr(&format!("iteration {:>3}: merit {:.9e}", i.iter, i.merit))
        ),
        Event::Count(c) if c.stage.is_empty() => {
            let step = c.total.div_ceil(20).max(1);
            // 並列の作業は終わる順が前後するので、出した数より大きいときだけ
            if (c.done % step == 0 || c.done == c.total)
                && last.fetch_max(c.done, Ordering::Relaxed) < c.done
            {
                eprintln!("{} / {}", c.done, c.total);
            }
        }
        Event::Count(c) => {
            let what = match c.stage {
                "screen" => "screening",
                "main" => "combinations",
                s => s,
            };
            let eta = c.eta.map_or("?".into(), |e| format!("{e:.0}"));
            let m = format!("{what} {}/{} ({} s left)", c.done, c.total, eta);
            eprint!("\r{}  ", lensbench_core::i18n::tr(&m));
            let _ = std::io::stderr().flush();
        }
    }))
}

/// f を、標準エラーへ出す受け手（[`stderr`]）の下で回す
pub(crate) fn with<R>(json: bool, f: impl FnOnce() -> R) -> R {
    par::with_progress(stderr(json), f)
}

/// f（解析: psf・mtf・huygens-mtf などの視野 × 波長の段）を、進み具合を標準エラーの 1 行に書き換えて出す受け手の下で回す。
/// 標準エラーが端末のときだけ、1 秒を過ぎてから出し、終わったら行を消す（json・リダイレクトでは何も出さない）
pub(crate) fn with_analysis<R>(json: bool, f: impl FnOnce() -> R) -> R {
    use std::io::IsTerminal;
    if json || !std::io::stderr().is_terminal() {
        return f();
    }
    // 出した行の長さ（0 は出していない）
    let width = Arc::new(AtomicUsize::new(0));
    let w = width.clone();
    let p: par::ProgressFn = Arc::new(move |e: &Event| {
        let Event::Count(c) = e else {
            return;
        };
        if c.elapsed < 1.0 || c.stage.is_empty() {
            return;
        }
        let eta = c.eta.map_or("?".into(), |e| format!("{e:.0}"));
        let what = c.stage;
        let m =
            lensbench_core::i18n::tr(&format!("{what} {}/{} ({} s left)", c.done, c.total, eta));
        let n = m.chars().count();
        let pad = w.fetch_max(n, Ordering::Relaxed).saturating_sub(n);
        eprint!("\r{m}{:pad$}", "");
        let _ = std::io::stderr().flush();
    });
    let r = par::with_progress(Some(p), f);
    let n = width.load(Ordering::Relaxed);
    if n > 0 {
        eprint!("\r{:n$}\r", "");
        let _ = std::io::stderr().flush();
    }
    r
}
