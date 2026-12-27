//! wasm のメモリを大きめに広げる割り当て。
//!
//! Rust の wasm の割り当て（dlmalloc）は、足りなくなるたびに要る分だけ（多くは 64 KiB の 1 ページずつ）メモリを
//! 広げる。ブラウザによっては 1 回広げる手間が今のメモリの大きさに比例し（Windows の Chrome で 800 MB のとき
//! 1 回 約 8 ms）、数万品のカタログの一覧のように細かい割り当てを数百 MB 重ねると、広げる回数 × 大きさで
//! 数十秒かかる。ここでは割り当ての中でメモリが広がったら、続けて今の大きさの半分（16〜256 MiB）を 1 度に
//! 割り当てて返し、空きとして持たせる（1 回で足す分以上に広がったときは足さない）。広げる回数は大きさの対数ほどになる（wasm のメモリは縮まないので、
//! 返した分はそのまま次の割り当てに使われる。dlmalloc は大きな塊も上の端を延ばして割り当て、返すと上の端の
//! 空きに戻す）。スレッドありの版（共有メモリ）では、ほかのスレッドが広げた分も「広がった」に入るが、先に広げる
//! のは 1 度に 1 つのスレッドだけ（[`BUSY`]）で、多めに確保するだけになる。`#[global_allocator]` に置くのは
//! lensbench-web なので、外で組む Web の入口はアロケータを置かない（docs/rust.md）

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, Ordering};

/// 入口の `#[global_allocator]` に置く割り当て
pub struct Grow;

/// 先に広げている最中（その中の割り当てでは広げない）
static BUSY: AtomicBool = AtomicBool::new(false);

const PAGE: usize = 65536;
const MIN: usize = 16 << 20;
const MAX: usize = 256 << 20;
/// 上限の近くで、これより小さい塊は先に取らない
const LEAST: usize = 1 << 20;

fn pages() -> usize {
    core::arch::wasm32::memory_size::<0>()
}

/// 割り当て f の中でメモリが広がったら、空きを先に持たせる
unsafe fn grown<T>(f: impl FnOnce() -> T) -> T {
    let before = pages();
    let r = f();
    let now = pages();
    // 先に割る: 4 GiB まで広がっていると、掛けた値が usize に収まらない
    let size = (now / 2 * PAGE).clamp(MIN, MAX);
    // 1 回の大きな割り当て（配列など）で、足す分以上に広がったときは、続けて足さない
    let grew = (now - before.min(now)) * PAGE;
    if grew > 0 && grew < size && !BUSY.swap(true, Ordering::Acquire) {
        // 上限（4 GiB）の近くで取れなければ、取れる大きさまで半分にする
        let sizes = std::iter::successors(Some(size), |s| Some(s / 2));
        for size in sizes.take_while(|s| *s >= LEAST) {
            let Ok(l) = Layout::from_size_align(size, 16) else {
                break;
            };
            // SAFETY: 割り当てた塊をそのまま返すだけ（中身に触れない）
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {
                unsafe { System.dealloc(p, l) };
                break;
            }
        }
        BUSY.store(false, Ordering::Release);
    }
    r
}

// SAFETY: 割り当てと解放はそのまま System（dlmalloc）に渡す。足すのは、広がったときに大きな塊を割り当てて
// すぐ返すことだけ
unsafe impl GlobalAlloc for Grow {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { grown(|| System.alloc(l)) }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        unsafe { grown(|| System.alloc_zeroed(l)) }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        unsafe { grown(|| System.realloc(p, l, n)) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
