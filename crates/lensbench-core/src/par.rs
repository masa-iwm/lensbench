//! 並列の制御: 呼び出しごとのスレッド数と、計算の文脈（[`Ctx`]: 中断の印 [`CancelToken`]・まとめ追跡の切り替え・
//! 拡張の表・ファイルの口・メモリの予算）。
//!
//! 文脈は呼び出したスレッドに置き（[`with_cancel`]・[`with_batch`]）、このモジュールの並列は作業のスレッドへ引き継ぐ。
//! プロセスの大域には置かないので、同じプロセスで同時に回る別の計算（GUI の下書き・serve の別の接続）に響かない。
//!
//! 追跡は光線ごとに独立に計算し、結果は入力の順に並べる。総和・統計は並列にせず決まった順で足すので、
//! スレッド数によらず結果は同じビットになる（tests/determinism.rs）。
//!
//! 外側でプロセス並列にするときは `with_threads(Some(1), ..)` で中を逐次にする（スレッドを作らない）。

use crate::LockExt;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

thread_local! {
    static SEQUENTIAL: Cell<bool> = const { Cell::new(false) };
}

/// スレッドを作れない（スレッドなしの wasm）。rayon に触らず常に逐次にする
const NO_THREADS: bool = cfg!(all(target_arch = "wasm32", not(target_feature = "atomics")));

/// スレッドありの wasm: rayon の大域プールを Web Worker で作り終えたか（[`set_pool_ready`]）。
/// 作る前（画面のスレッド・下書きの Worker など）は逐次にする（std のスレッドは作れない）
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
static POOL_READY: AtomicBool = AtomicBool::new(false);

/// スレッドありの wasm: rayon の大域プールを作り終えた（wasm-bindgen-rayon の initThreadPool の後に呼ぶ）
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub fn set_pool_ready() {
    POOL_READY.store(true, Ordering::Relaxed);
}

fn no_threads() -> bool {
    #[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
    if !POOL_READY.load(Ordering::Relaxed) {
        return true;
    }
    NO_THREADS
}

/// 呼び出し中のスレッドで逐次に計算するか（`with_threads(Some(1), ..)` の中、またはスレッドなしの wasm）
pub fn sequential() -> bool {
    no_threads() || SEQUENTIAL.with(|c| c.get())
}

/// スレッド数ごとのプール（作るのが重いので使い回す。系の状態は持たない）。
/// 一度作ったプールとそのスレッドはプロセスの終わりまで解放しない（使うスレッド数の種類だけ残る）
/// apart は [`with_threads_apart`] の別のプール
fn pool(n: usize, apart: bool) -> Result<Arc<rayon::ThreadPool>, rayon::ThreadPoolBuildError> {
    type Pools = HashMap<(usize, bool), Arc<rayon::ThreadPool>>;
    static POOLS: OnceLock<Mutex<Pools>> = OnceLock::new();
    let mut m = POOLS.get_or_init(Default::default).lock_ok();
    if let Some(p) = m.get(&(n, apart)) {
        return Ok(p.clone());
    }
    let p = Arc::new(rayon::ThreadPoolBuilder::new().num_threads(n).build()?);
    m.insert((n, apart), p.clone());
    Ok(p)
}

/// f を threads 本のスレッドで実行する。None は既定（外の指定を引き継ぐ: `with_threads(Some(1), ..)` の中なら逐次、
/// 別の with_threads のプールの中ならそのプール。どちらでもなければ [`set_default_threads`] の数があればその数、
/// なければ rayon の大域プールで RAYON_NUM_THREADS が効く）、
/// Some(1) は呼び出したスレッドで逐次、Some(0) は外の逐次の指定を外して既定に戻す。
/// Some(n)（n ≥ 2）のプールは n ごとに作って使い回し、解放しない。
pub fn with_threads<R: Send>(threads: Option<usize>, f: impl FnOnce() -> R + Send) -> R {
    threads_in(threads, false, f)
}

/// [`with_threads`] で、n ≥ 2 のときは同じ数でも別のプールで回す（長い計算を、同時に回る短い計算のプールの
/// 盗みに載せない。載ると短い計算が長い計算の終わりまで返らない）
pub fn with_threads_apart<R: Send>(threads: Option<usize>, f: impl FnOnce() -> R + Send) -> R {
    threads_in(threads, true, f)
}

fn threads_in<R: Send>(threads: Option<usize>, apart: bool, f: impl FnOnce() -> R + Send) -> R {
    match threads {
        // 既定は外の逐次の指定を打ち消さない（以前は with_threads_or_outer と分かれていた）
        None if sequential() => f(),
        // 既定の数（CLI・Python が起動時に決める）。別のプールの中ならそのプール
        None if rayon::current_thread_index().is_none() && default_threads().is_some() => {
            threads_in(default_threads(), apart, f)
        }
        None | Some(0) => with_flag(false, f),
        Some(1) => with_flag(true, f),
        // wasm はスレッドを足せない（使えるのは Web Worker で作った大域プールだけ）
        Some(_) if cfg!(target_arch = "wasm32") => with_flag(false, f),
        Some(n) => match pool(n, apart) {
            Ok(p) => {
                // プールのスレッドで回すので、中断の印を引き継ぐ
                let c = current();
                p.install(move || with_ctx(&c, f))
            }
            // スレッドを作れないときは逐次にする（結果は同じ）
            Err(_) => with_flag(true, f),
        },
    }
}

/// 既定のスレッド数（0 は無し: rayon の大域プール）
static DEFAULT_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// `with_threads(None, ..)` の既定のスレッド数を決める（None・0 で rayon の大域プール）。フロントエンド
/// （CLI の `--threads`・Python の読込）が起動時に呼ぶ。core は環境変数を読まない
pub(crate) fn set_default_threads(n: Option<usize>) {
    DEFAULT_THREADS.store(n.unwrap_or(0), Ordering::Relaxed);
}

/// 既定のスレッド数（[`set_default_threads`]）
pub fn default_threads() -> Option<usize> {
    Some(DEFAULT_THREADS.load(Ordering::Relaxed)).filter(|&n| n > 0)
}

/// 既定のスレッド数を環境変数 LENSBENCH_THREADS（1 以上の整数。`lensbench run --threads` がスクリプトに渡す）
/// から決める。CLI の起動・Python の import で呼ぶ（`--threads`・`threads=` を省いたときの数）
pub(crate) fn default_threads_from_env() {
    let n = std::env::var("LENSBENCH_THREADS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok());
    set_default_threads(n);
}

/// 呼び出したスレッドの逐次の指定を f の間だけ変える（panic でも戻す）
fn with_flag<R>(seq: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SEQUENTIAL.with(|c| c.set(self.0));
        }
    }
    let _g = Restore(SEQUENTIAL.with(|c| c.replace(seq)));
    f()
}

/// いま f が動くプールのスレッド数（逐次の指定の中では 1）
pub fn current_threads() -> usize {
    if sequential() {
        1
    } else {
        rayon::current_num_threads()
    }
}

/// a を n 個ずつに分けた塊のそれぞれに f(番号, 塊) をかける（逐次の指定の中では逐次）。
/// 塊ごとに独立に計算するので、スレッド数によらず結果は同じ
#[doc(hidden)]
pub fn for_each_chunk_mut<T: Send>(
    a: &mut [T],
    n: usize,
    f: impl Fn(usize, &mut [T]) + Sync + Send,
) {
    use rayon::prelude::*;
    if sequential() {
        a.chunks_mut(n).enumerate().for_each(|(i, c)| f(i, c));
    } else {
        let cx = current();
        a.par_chunks_mut(n)
            .enumerate()
            .for_each(|(i, c)| with_ctx(&cx, || f(i, c)));
    }
}

/// [`for_each_chunk_mut`] で、中断を頼まれたら残りの塊を始めずに誤りにする（塊の計算の途中では見ない）
#[doc(hidden)]
pub fn for_each_chunk_or_cancel<T: Send>(
    a: &mut [T],
    n: usize,
    f: impl Fn(usize, &mut [T]) + Sync + Send,
) -> crate::Result<()> {
    for_each_chunk_mut(a, n, |i, c| {
        if !cancelled() {
            f(i, c);
        }
    });
    check_cancel()
}

/// 0..n を chunk 個ずつに区切った区間ごとの和 f(区間) を、区間の順に足す。区切り方は n と chunk だけで決まるので、
/// 区間を並列に求めても結果はスレッド数によらず同じビット（逐次の指定の中では逐次）
pub fn sum_chunks(
    n: usize,
    chunk: usize,
    f: impl Fn(std::ops::Range<usize>) -> f64 + Sync + Send,
) -> f64 {
    use rayon::prelude::*;
    let chunk = chunk.max(1);
    let k = n.div_ceil(chunk);
    let part = |c: usize| f(c * chunk..((c + 1) * chunk).min(n));
    let parts: Vec<f64> = if sequential() || k < 2 {
        (0..k).map(part).collect()
    } else {
        (0..k).into_par_iter().map(scoped(part)).collect()
    };
    parts.into_iter().sum()
}

/// cell の値。まだ無ければ make で作って入れる。`OnceLock::get_or_init` と違い、作る間は cell を押さえない: make の中の
/// 並列の終わりを待つスレッドは別の仕事を拾うので、それが同じ cell を要ると、自分が作り終えるのを自分で待って止まる。
/// 同時に要れば 2 度作ることがあり、先に入った方を使うので、make は何度作っても同じ値になるものに限る
pub fn get_or_make<T>(cell: &OnceLock<T>, make: impl FnOnce() -> T) -> &T {
    if let Some(v) = cell.get() {
        return v;
    }
    let v = make();
    cell.get_or_init(|| v)
}

/// items のそれぞれに f をかけ、結果を入力の順に返す（逐次の指定の中では逐次）。
/// 要素ごとに独立に計算するので、スレッド数によらず結果は同じ
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    use rayon::prelude::*;
    if sequential() || items.len() < 2 {
        items.iter().map(f).collect()
    } else {
        items.par_iter().with_max_len(1).map(scoped(f)).collect()
    }
}

/// [`map`] で、中断を頼まれたら（[`check_cancel`]）残りの要素を始めずに誤りにする。要素の計算の途中では見ないので、
/// 1 つに時間がかかる f は中でも見る（足りない値を返してよい。最後に見て誤りにする）
pub fn map_or_cancel<T: Sync, R: Send>(
    items: &[T],
    f: impl Fn(&T) -> R + Sync + Send,
) -> crate::Result<Vec<R>> {
    let v = map(items, |x| (!cancelled()).then(|| f(x)));
    check_cancel()?;
    v.into_iter()
        .map(|r| r.ok_or(crate::error::Error::Cancelled))
        .collect()
}

/// [`map`] で、同時に回す要素の数をメモリの予算（[`crate::mem::parallel`]）で抑える。per は要素 1 つが（中の並列も
/// 含めて）使うバイト数の見積もりの最大。予算に全部収まれば [`map`]、1 つずつしか収まらなければ逐次、その間は
/// 収まる数ずつ並列に回す（結果は入力の順で、[`map`] と同じ値）。掃引（像面・視野の点ごとの解析）に使う
pub fn map_within<T: Sync, R: Send>(
    items: &[T],
    per: u64,
    f: impl Fn(&T) -> R + Sync + Send,
) -> Vec<R> {
    let k = crate::mem::parallel(per);
    if k >= items.len() {
        return map(items, f);
    }
    if k <= 1 {
        return items.iter().map(f).collect();
    }
    let mut out = Vec::with_capacity(items.len());
    for c in items.chunks(k) {
        out.extend(map(c, &f));
    }
    out
}

/// [`map_within`] の誤りを返す形（[`try_map`] と同じく、誤りが出たらそれより後の要素を始めず、回っている後の要素も
/// やめさせて入力の順で最初の誤りを返す）
pub fn try_map_within<T: Sync, R: Send, E: Send>(
    items: &[T],
    per: u64,
    f: impl Fn(&T) -> Result<R, E> + Sync + Send,
) -> Result<Vec<R>, E> {
    fail_fast(
        items.len(),
        |idx, g| map_within(idx, per, |&i| g(i)),
        |i| f(&items[i]),
    )
}

/// [`map`] の誤りを返す形: 誤りが出たら、それより後の新しい要素を始めず、回っている後の要素にも中断を頼み
/// （[`check_cancel`] が `Error::Cancelled` を返す。要素ごとの子の印なので、前の要素や外の計算は止めない）、
/// スレッド数や終わる順によらず入力の順で最初の誤りを返す
pub fn try_map<T: Sync, R: Send, E: Send>(
    items: &[T],
    f: impl Fn(&T) -> Result<R, E> + Sync + Send,
) -> Result<Vec<R>, E> {
    fail_fast(items.len(), |idx, g| map(idx, |&i| g(i)), |i| f(&items[i]))
}

/// [`try_map`]・[`try_map_within`] の本体。run は番号の列と 1 つ分の関数で全部を回す map
fn fail_fast<R: Send, E: Send>(
    n: usize,
    run: impl FnOnce(
        &[usize],
        &(dyn Fn(usize) -> Option<Result<R, E>> + Sync),
    ) -> Vec<Option<Result<R, E>>>,
    f: impl Fn(usize) -> Result<R, E> + Sync + Send,
) -> Result<Vec<R>, E> {
    let min_err = AtomicUsize::new(usize::MAX);
    let parent = current_cancel();
    let tokens: Vec<OnceLock<CancelToken>> = (0..n).map(|_| OnceLock::new()).collect();
    let idx: Vec<usize> = (0..n).collect();
    let g = |i: usize| -> Option<Result<R, E>> {
        if i > min_err.load(Ordering::SeqCst) {
            return None;
        }
        let tok = tokens[i].get_or_init(|| {
            parent
                .as_ref()
                .map_or_else(CancelToken::new, CancelToken::child)
        });
        std::sync::atomic::fence(Ordering::SeqCst);
        if i > min_err.load(Ordering::SeqCst) {
            return None;
        }
        let r = with_cancel(Some(tok), || f(i));
        if r.is_err() {
            let prev = min_err.fetch_min(i, Ordering::SeqCst);
            std::sync::atomic::fence(Ordering::SeqCst);
            if i < prev {
                for slot in &tokens[(i + 1)..prev.min(n)] {
                    if let Some(t) = slot.get() {
                        t.cancel();
                    }
                }
            }
        }
        Some(r)
    };
    let mut out = run(&idx, &g);
    let k = min_err.load(Ordering::SeqCst);
    if k != usize::MAX {
        match out.swap_remove(k) {
            Some(Err(e)) => return Err(e),
            _ => unreachable!("the lowest-index error is kept"),
        }
    }
    Ok(out
        .into_iter()
        .map(|r| match r {
            Some(Ok(x)) => x,
            _ => unreachable!("every item ran without an error"),
        })
        .collect())
}

/// 計算の中断の印。計算（要求）ごとに作って [`with_cancel`] で渡し、別のスレッドから [`CancelToken::cancel`] で倒す。
/// 印は計算ごとなので、同じプロセスで同時に回っている別の計算は止めない。
/// [`CancelToken::child`] で作った子の印は、親が倒れても倒れたとみなす（serve の要求の中で回す最適化など）
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
    parent: Option<Arc<CancelToken>>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// 子の印: 自分を倒しても親は倒れないが、親が倒れれば子も倒れたとみなす
    pub fn child(&self) -> Self {
        Self {
            flag: Arc::default(),
            parent: Some(Arc::new(self.clone())),
        }
    }

    /// この印で回っている計算に、区切りのよい所でやめるよう頼む（[`check_cancel`] が `Error::Cancelled` を返す）
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    /// 中断を頼まれたか（親の印も見る）
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed) || self.parent.as_ref().is_some_and(|p| p.is_cancelled())
    }

    /// 同じ印か（写しも同じ印）
    pub fn same(&self, o: &CancelToken) -> bool {
        Arc::ptr_eq(&self.flag, &o.flag)
    }
}

/// 長い計算の進み具合の知らせ（[`report`]）。受け手は [`with_progress`] で文脈に渡す
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// 反復の計算（最適化）の 1 回が終わった
    Iter(Iter),
    /// 数で数えられる作業（公差の試行・runs のタスク・差し替え探索の組）が 1 つ終わった
    Count(Count),
}

/// 反復の計算の進み具合（[`Event::Iter`]）
#[derive(Clone, Debug, PartialEq)]
pub struct Iter {
    /// 終わった反復の番号（1 始まり）
    pub iter: usize,
    /// 評価関数の値
    pub merit: f64,
    /// 変数の値
    pub x: Vec<f64>,
    /// 減衰の係数
    pub damping: f64,
    /// 残差を評価した回数（ヤコビアンの分を除く）
    pub evals: usize,
}

/// 数で数えられる作業の進み具合（[`Event::Count`]）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Count {
    /// 段の名前（`""` は段の無い作業。差し替え探索は `"screen"`・`"main"`）
    pub stage: &'static str,
    /// 終わった数（再開で飛ばした分を含む）
    pub done: usize,
    pub total: usize,
    /// この実行で終えた数
    pub ran: usize,
    /// この実行の経過（秒）
    pub elapsed: f64,
    /// 残りの見込み（秒。この実行の速さから。まだ分からなければ None）
    pub eta: Option<f64>,
}

/// 進み具合の受け手（別のスレッドから呼ばれる）
pub type ProgressFn = Arc<dyn Fn(&Event) + Send + Sync>;

/// 計算の文脈（呼び出したスレッドに置き、このモジュールの並列が作業のスレッドへ引き継ぐ）
#[derive(Clone, Default)]
pub struct Ctx {
    /// 中断の印（[`with_cancel`]）。None は中断できない
    pub cancel: Option<CancelToken>,
    /// まとめ追跡（`batch`）を使わない（[`with_batch`]。結果は同じビットなので切り分け・比較のためだけ）
    pub no_batch: bool,
    /// 積和を融合しない（[`with_fma`]。FMA のない CPU・Web 版と同じ計算で比べるためだけ）
    pub no_fma: bool,
    /// FFT の PSF 系の瞳の OPD を補間せず、標本ごとに全部追う（[`with_exact_pupil`]。照合・比較のため）
    pub exact_pupil: bool,
    /// 拡張の表（[`crate::ext::with`]）。None はプロセスの既定
    pub ext: Option<Arc<crate::ext::Ext>>,
    /// ファイルの口（[`crate::vfs::with`]）。None はプロセスの既定
    pub fs: Option<Arc<dyn crate::vfs::Fs>>,
    /// 進み具合の受け手（[`with_progress`]）。None は知らせない
    pub progress: Option<ProgressFn>,
    /// 段のある数の作業の数え手（[`with_steps`]）。None は数えない
    pub steps: Option<Arc<Steps>>,
    /// 引数の後に探すガラスのフォルダ（[`crate::glass::with_default_dirs`]）。None はプロセスの既定
    pub glass_dirs: Option<Arc<[std::path::PathBuf]>>,
    /// 最後に探すマクロのフォルダ（[`crate::zpl_solve::with_default_dirs`]）。None はプロセスの既定
    pub macro_dirs: Option<Arc<[std::path::PathBuf]>>,
    /// メモリの予算 [バイト]（[`crate::mem::with_budget`]）。None はプロセスの既定（[`crate::mem::default_budget`]）
    pub mem: Option<u64>,
    /// 同時に回る長い計算の 1 つ（[`crate::mem::shared`]。予算は回っている数で割る）
    pub mem_shared: bool,
    /// 読んだファイル・フォルダの更新状態の記録（[`crate::vfs::recording`]）
    #[doc(hidden)]
    pub fs_record: Option<Arc<crate::vfs::Recorder>>,
    /// 引いたガラスカタログの名前の記録（[`crate::glass::recording_names`]）
    #[doc(hidden)]
    pub glass_names: Option<Arc<crate::glass::NameRecorder>>,
}

impl std::fmt::Debug for Ctx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ctx")
            .field("cancel", &self.cancel)
            .field("no_batch", &self.no_batch)
            .field("no_fma", &self.no_fma)
            .field("exact_pupil", &self.exact_pupil)
            .field("ext", &self.ext)
            .field("fs", &self.fs.as_ref().map(|_| "..."))
            .field("progress", &self.progress.as_ref().map(|_| "..."))
            .field("steps", &self.steps.as_ref().map(|s| s.stage))
            .field("glass_dirs", &self.glass_dirs)
            .field("macro_dirs", &self.macro_dirs)
            .field("mem", &self.mem)
            .field("mem_shared", &self.mem_shared)
            .field("fs_record", &self.fs_record.as_ref().map(|_| "..."))
            .field("glass_names", &self.glass_names.as_ref().map(|_| "..."))
            .finish()
    }
}

thread_local! {
    /// 呼び出し中のスレッドの計算の文脈
    static CTX: std::cell::RefCell<Ctx> = std::cell::RefCell::new(Ctx::default());
}

/// f を文脈 c の下で回す（panic でも戻す）
pub fn with_ctx<R>(c: &Ctx, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Ctx>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(c) = self.0.take() {
                CTX.with(|x| *x.borrow_mut() = c);
            }
        }
    }
    let _g = Restore(Some(CTX.with(|x| x.replace(c.clone()))));
    f()
}

/// 呼び出し中のスレッドの文脈（rayon を直に使う所で、作業のスレッドへ [`with_ctx`] で引き継ぐ）
pub fn current() -> Ctx {
    CTX.with(|x| x.borrow().clone())
}

/// f を中断の印 t の下で回す（文脈のほかの項目は引き継ぐ）。この中の [`check_cancel`]・[`cancelled`] は t を見る
pub fn with_cancel<R>(t: Option<&CancelToken>, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        cancel: t.cloned(),
        ..current()
    };
    with_ctx(&c, f)
}

/// f を進み具合の受け手 p の下で回す（文脈のほかの項目は引き継ぐ）。この中の [`report`] は p を呼ぶ。
/// 最適化（[`Event::Iter`]）・公差・runs・差し替え探索（[`Event::Count`]）が知らせる。中断は [`with_cancel`] の印で頼む
pub fn with_progress<R>(p: Option<ProgressFn>, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        progress: p,
        ..current()
    };
    with_ctx(&c, f)
}

/// 進み具合を文脈の受け手（[`with_progress`]）に知らせる（受け手が無ければ何もしない）
pub fn report(e: &Event) {
    let p = CTX.with(|x| x.borrow().progress.clone());
    if let Some(p) = p {
        p(e);
    }
}

/// 文脈に進み具合の受け手があるか（知らせを作るのが重いとき、無ければ作らない）
pub fn reporting() -> bool {
    CTX.with(|x| x.borrow().progress.is_some())
}

/// 段のある数の作業（解析の視野×波長など）の数え手（[`with_steps`]）
#[derive(Debug)]
pub struct Steps {
    stage: &'static str,
    total: AtomicUsize,
    done: AtomicUsize,
    t0: web_time::Instant,
}

/// f の中の計算が [`step`] で 1 つずつ終えたことを、段 stage・全体 total の [`Event::Count`] として文脈の受け手
/// （[`with_progress`]）へ知らせる（残りの見込みはこの実行の速さから）。受け手が無ければ数えない。
/// 中で全体の数が増えたら（自動の格子での求め直しなど）[`grow_steps`] で足す。入れ子にすると内側の数え手が使われる
pub fn with_steps<R>(stage: &'static str, total: usize, f: impl FnOnce() -> R) -> R {
    if !reporting() {
        return f();
    }
    let c = Ctx {
        steps: Some(Arc::new(Steps {
            stage,
            total: AtomicUsize::new(total),
            done: AtomicUsize::new(0),
            t0: web_time::Instant::now(),
        })),
        ..current()
    };
    with_ctx(&c, f)
}

/// 文脈の数え手（[`with_steps`]）に、作業が 1 つ終わったことを知らせる（数え手が無ければ何もしない）
pub fn step() {
    let Some(s) = CTX.with(|x| x.borrow().steps.clone()) else {
        return;
    };
    let done = s.done.fetch_add(1, Ordering::Relaxed) + 1;
    let total = s.total.load(Ordering::Relaxed).max(done);
    let elapsed = s.t0.elapsed().as_secs_f64();
    report(&Event::Count(Count {
        stage: s.stage,
        done,
        total,
        ran: done,
        elapsed,
        eta: Some(elapsed / done as f64 * (total - done) as f64),
    }));
}

/// 文脈の数え手（[`with_steps`]）の全体の数に n を足す（数え手が無ければ何もしない）
pub fn grow_steps(n: usize) {
    if let Some(s) = CTX.with(|x| x.borrow().steps.clone()) {
        s.total.fetch_add(n, Ordering::Relaxed);
    }
}

/// f をまとめ追跡あり（on）・なしで回す（文脈のほかの項目は引き継ぐ）
pub fn with_batch<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        no_batch: !on,
        ..current()
    };
    with_ctx(&c, f)
}

/// f を積和の融合あり（on、CPU が FMA を持てば使う。既定）・なし（FMA のない CPU・Web 版と同じ計算）で回す
/// （文脈のほかの項目は引き継ぐ）。差は相対 1e-12 程度で、比較・試験のためだけ（[`crate::fma`]）
pub fn with_fma<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        no_fma: !on,
        ..current()
    };
    with_ctx(&c, f)
}

/// 積和を融合してよいか（[`with_fma`]。CPU が持つかは [`crate::fma::enabled`]）
#[doc(hidden)]
pub fn fma_allowed() -> bool {
    CTX.with(|x| !x.borrow().no_fma)
}

/// f を、FFT の PSF 系の瞳の OPD を全部追う（on）・粗い格子の補間を使ってよい（off、既定）で回す（文脈のほかの項目は
/// 引き継ぐ）。補間との差は区間の中点で 1e-6 波以下なので、照合・比較のためだけ
pub fn with_exact_pupil<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        exact_pupil: on,
        ..current()
    };
    with_ctx(&c, f)
}

/// FFT の PSF 系の瞳の OPD を全部追うか（[`with_exact_pupil`]）
pub fn exact_pupil() -> bool {
    CTX.with(|x| x.borrow().exact_pupil)
}

/// f を拡張の表 e の下で回す（[`crate::ext::with`]）
pub(crate) fn with_ext<R>(e: Arc<crate::ext::Ext>, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        ext: Some(e),
        ..current()
    };
    with_ctx(&c, f)
}

/// 文脈で渡した拡張の表
pub(crate) fn current_ext() -> Option<Arc<crate::ext::Ext>> {
    CTX.with(|x| x.borrow().ext.clone())
}

/// f をメモリの予算 bytes の下で回す（[`crate::mem::with_budget`]）
pub(crate) fn with_mem<R>(bytes: u64, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        mem: Some(bytes),
        ..current()
    };
    with_ctx(&c, f)
}

/// 文脈で渡したメモリの予算
pub(crate) fn current_mem() -> Option<u64> {
    CTX.with(|x| x.borrow().mem)
}

/// f を、予算を分け合う長い計算として回す（[`crate::mem::shared`]）
pub(crate) fn with_mem_shared<R>(f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        mem_shared: true,
        ..current()
    };
    with_ctx(&c, f)
}

/// 予算を分け合う長い計算の中か
pub(crate) fn current_mem_shared() -> bool {
    CTX.with(|x| x.borrow().mem_shared)
}

/// f をファイルの口 fs の下で回す（[`crate::vfs::with`]）
pub(crate) fn with_fs<R>(fs: Arc<dyn crate::vfs::Fs>, f: impl FnOnce() -> R) -> R {
    let c = Ctx {
        fs: Some(fs),
        ..current()
    };
    with_ctx(&c, f)
}

/// 文脈で渡したファイルの口
pub(crate) fn current_fs() -> Option<Arc<dyn crate::vfs::Fs>> {
    CTX.with(|x| x.borrow().fs.clone())
}

/// f を読込記録 recorder の下で回す（[`crate::vfs::recording`]）
pub(crate) fn with_record<R>(
    recorder: Option<Arc<crate::vfs::Recorder>>,
    f: impl FnOnce() -> R,
) -> R {
    let c = Ctx {
        fs_record: recorder,
        ..current()
    };
    with_ctx(&c, f)
}

/// 文脈で渡した読込記録
pub(crate) fn current_record() -> Option<Arc<crate::vfs::Recorder>> {
    CTX.with(|x| x.borrow().fs_record.clone())
}

/// まとめ追跡を使ってよいか（[`with_batch`]）
#[doc(hidden)]
pub fn batch_enabled() -> bool {
    CTX.with(|x| !x.borrow().no_batch)
}

/// f を、今の文脈を引き継ぐ関数にする（`par_iter().map(scoped(f))` のように rayon に渡す）
pub fn scoped<A, R>(f: impl Fn(A) -> R + Sync + Send) -> impl Fn(A) -> R + Sync + Send {
    let c = current();
    move |a| with_ctx(&c, || f(a))
}

/// 文脈の中断の印（[`with_cancel`]。無ければ None）。長い計算の中で自分だけ止められる子の印を作るとき（[`CancelToken::child`]）
pub fn current_cancel() -> Option<CancelToken> {
    CTX.with(|x| x.borrow().cancel.clone())
}

/// 中断を頼まれているか（印の無い計算は頼まれない）
pub fn cancelled() -> bool {
    CTX.with(|x| {
        x.borrow()
            .cancel
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
    })
}

/// 中断を頼まれていれば `Error::Cancelled`。重い解析のループ（MTF の周波数・Huygens の像の点など）で呼ぶ
pub fn check_cancel() -> crate::Result<()> {
    if cancelled() {
        Err(crate::error::Error::Cancelled)
    } else {
        Ok(())
    }
}
