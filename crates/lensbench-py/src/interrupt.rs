//! 長い計算の途中の Ctrl-C（シグナル）

use crate::errors::runtime_err;
use pyo3::prelude::*;

/// Run a long calculation in another thread and watch for Ctrl-C (signals) in the calling thread (Python's main thread).
/// When a signal comes, set stop, wait for the calculation to end and return an exception such as KeyboardInterrupt.
/// The calculation runs under a cancel token (lensbench_core::par::with_cancel) and stops at the next check (each iteration or trial).
/// On other threads Python never raises a signal, so the calculation runs in place (a call inside a run_batch function keeps the
/// threads of the batch and stops with it)
pub fn interruptible<R: Send>(py: Python<'_>, f: impl FnOnce() -> R + Send) -> PyResult<R> {
    interruptible_with(py, &cancel_token(), f)
}

/// A new cancel token for a calculation. Inside another calculation it is a child of that one's token, so it stops with it
pub fn cancel_token() -> lensbench_core::par::CancelToken {
    match lensbench_core::par::current_cancel() {
        Some(t) => t.child(),
        None => lensbench_core::par::CancelToken::new(),
    }
}

/// [`interruptible`] with the caller's cancel token (when the calculation also stops itself)
pub fn interruptible_with<R: Send>(
    py: Python<'_>,
    stop: &lensbench_core::par::CancelToken,
    f: impl FnOnce() -> R + Send,
) -> PyResult<R> {
    if !on_main_thread(py)? {
        return Ok(py.detach(|| lensbench_core::par::with_cancel(Some(stop), f)));
    }
    let ctx = lensbench_core::par::current();
    std::thread::scope(|sc| {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = stop.clone();
        sc.spawn(move || {
            // 受け手が先に去っていても（例外で返った後）送りの失敗は気にしない
            let _ = tx.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || {
                    lensbench_core::par::with_ctx(&ctx, || {
                        lensbench_core::par::with_cancel(Some(&t), f)
                    })
                },
            )));
        });
        let tick = std::time::Duration::from_millis(100);
        // Receiver は Sync でないので、GIL を外す間は持ち出して返してもらう
        let mut rx = Some(rx);
        loop {
            let (got, r) = py.detach(|| {
                let r = rx.take().unwrap();
                (r.recv_timeout(tick), r)
            });
            rx = Some(r);
            match got {
                Ok(r) => return r.map_err(|_| runtime_err("the computing thread panicked")),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(runtime_err("the computing thread ended"))
                }
            }
            if let Err(e) = py.check_signals() {
                stop.cancel();
                // 計算が stop を見て止まるのを待つ（scope の終わりで join する）
                let r = rx.take().unwrap();
                let _ = py.detach(move || r.recv());
                return Err(e);
            }
        }
    })
}

/// Whether this is Python's main thread (the only one where Python handles signals)
fn on_main_thread(py: Python<'_>) -> PyResult<bool> {
    let m = py.import("threading")?;
    Ok(m.call_method0("current_thread")?
        .is(&m.call_method0("main_thread")?))
}
