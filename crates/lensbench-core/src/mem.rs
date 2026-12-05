//! メモリの予算: 解析が使ってよいメモリ [バイト] を 1 か所で決め、重い解析は配列を取る前に見積もって比べる。
//!
//! 予算は計算の文脈（[`crate::par::Ctx::mem`]、[`with_budget`]）に置き、無ければプロセスの既定（[`set_default_budget`]、
//! CLI の `--max-memory`・環境変数 LENSBENCH_MAX_MEMORY）、それも無ければ実メモリの [`AUTO_SHARE`]（Web 版は
//! [`WASM_BUDGET`]）。
//!
//! - 1 回の配列が予算を超えるなら [`need`] で誤り（符号 [`crate::error::code::MEMORY`]）にする。解析によっては
//!   標本を下げて注意にする（[`fits`]・[`largest`]）
//! - 掃引（像面・視野の点ごとの解析）は 1 点の見積もりから同時に回す点の数を決める（[`parallel`]・
//!   [`crate::par::map_within`]）
//! - 表にしまう物（瞳関数・追跡の表）は予算の [`CACHE_SHARE`] 分の 1 まで（[`cache_bytes`]）
//!
//! 見積もりは配列の大きさの和（[`size`] の定数 × 個数）で、確保の端数・作業の小さい配列は数えない。

use crate::par;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// 1 MiB
pub const MIB: u64 = 1 << 20;
/// 1 GiB
pub const GIB: u64 = 1 << 30;

/// 予算の既定: 実メモリのこの割合（ほかのアプリ・OS の分を残す）
pub const AUTO_SHARE: f64 = 0.5;
/// 実メモリが分からないときの予算
pub const FALLBACK_BUDGET: u64 = 4 * GIB;
/// Web 版（wasm32）の予算（線形メモリは 4 GiB まで、ブラウザはそれより狭いことが多い）
pub const WASM_BUDGET: u64 = GIB;
/// 予算の下限（これより小さい指定はこの値にする。小さすぎると例の系の既定の解析も通らない）
pub const MIN_BUDGET: u64 = 64 * MIB;
/// 表にしまう物の上限は予算のこの分の 1（[`cache_bytes`]）
pub const CACHE_SHARE: u64 = 64;
/// 表にしまう物の上限の下限
pub const CACHE_MIN: u64 = 32 * MIB;

/// 見積もりに使う 1 要素の大きさ [バイト]
pub mod size {
    /// f64
    pub const F64: u64 = 8;
    /// 複素数（f64 2 つ）
    pub const C64: u64 = 16;
    /// bool・u8
    pub const BYTE: u64 = 1;
    /// 瞳関数の 1 標本（座標・OPD・振幅・ベクトル場の一部。[`crate::pupil`] の表）
    pub const PUPIL_SAMPLE: u64 = 120;
    /// 追跡した光線 1 本（面ごとの交点を持たない、像面の値だけの [`crate::trace::Trace`] の 1 本）
    pub const RAY: u64 = 210;
}

/// プロセスの既定の予算（0 は無し: 実メモリから）
static DEFAULT: AtomicU64 = AtomicU64::new(0);

/// プロセスの既定の予算を決める（None は実メモリから）。フロントエンド（CLI の `--max-memory`・serve・GUI の設定・
/// Python の読込）が呼ぶ。計算ごとに変えるなら [`with_budget`]
pub fn set_default_budget(bytes: Option<u64>) {
    DEFAULT.store(bytes.map_or(0, |b| b.max(MIN_BUDGET)), Ordering::Relaxed);
}

/// プロセスの既定の予算（[`set_default_budget`]、無ければ [`auto_budget`]）
pub fn default_budget() -> u64 {
    match DEFAULT.load(Ordering::Relaxed) {
        0 => auto_budget(),
        b => b,
    }
}

/// 指定の無いときの予算: 実メモリの [`AUTO_SHARE`]（分からなければ [`FALLBACK_BUDGET`]、Web 版は [`WASM_BUDGET`]）
pub fn auto_budget() -> u64 {
    if cfg!(target_arch = "wasm32") {
        return WASM_BUDGET;
    }
    physical().map_or(FALLBACK_BUDGET, |p| {
        ((p as f64 * AUTO_SHARE) as u64).max(MIN_BUDGET)
    })
}

/// 呼び出し中の計算の予算 [バイト]（文脈の [`with_budget`]、無ければ [`default_budget`]）。[`shared`] の中では、
/// そのとき同時に回っている [`shared`] の計算の数で割る
pub fn budget() -> u64 {
    let b = par::current_mem().unwrap_or_else(default_budget);
    if par::current_mem_shared() {
        b / SHARED.load(Ordering::Acquire).max(1)
    } else {
        b
    }
}

/// 同時に回っている [`shared`] の計算の数
static SHARED: AtomicU64 = AtomicU64::new(0);

/// f を、プロセスで予算を分け合う長い計算として回す（serve の別々の文書の最適化・公差など）。f の中の [`budget`] は、
/// 見積もるたびにそのとき回っている数で割った値になる（先に始めた計算も、後の計算が始まった後の配列は割った予算で
/// 見積もる）。1 つだけなら予算は変わらない
pub fn shared<R>(f: impl FnOnce() -> R) -> R {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            SHARED.fetch_sub(1, Ordering::AcqRel);
        }
    }
    SHARED.fetch_add(1, Ordering::AcqRel);
    let _l = Leave;
    par::with_mem_shared(f)
}

/// f を予算 bytes の下で回す（None は外の予算を引き継ぐ。文脈のほかの項目は引き継ぐ）。serve の接続・GUI の
/// 解析の窓ごとに変えるとき
pub fn with_budget<R>(bytes: Option<u64>, f: impl FnOnce() -> R) -> R {
    match bytes {
        Some(b) => par::with_mem(b.max(MIN_BUDGET), f),
        None => f(),
    }
}

/// bytes が予算に収まるか
pub fn fits(bytes: u64) -> bool {
    bytes <= budget()
}

/// bytes が予算を超えるなら誤り（符号 [`crate::error::code::MEMORY`]、種類 invalid）。what は何の配列か（英語、
/// 例 `"PSF pupil grid 4096²"`）。配列を取る前に呼ぶ
pub fn need(bytes: u64, what: &str) -> crate::Result<()> {
    let b = budget();
    if bytes <= b {
        return Ok(());
    }
    let (need, limit) = (show(bytes), show(b));
    crate::invalid!(
        code = crate::error::code::MEMORY;
        "{what} needs about {need} of memory (limit {limit}); reduce the sampling, or raise the limit (--max-memory)"
    )
}

/// 1 つあたり per バイトの物を、予算の中で同時にいくつ持てるか（1 以上。per が 0 なら usize::MAX）
pub fn parallel(per: u64) -> usize {
    if per == 0 {
        return usize::MAX;
    }
    usize::try_from(budget() / per).unwrap_or(usize::MAX).max(1)
}

/// 大きさ n の関数 bytes(n) が予算に収まる n の最大（lo〜hi、単調に増える bytes のとき。lo でも収まらなければ None）。
/// 自動の格子を予算で抑えるとき
pub fn largest(lo: usize, hi: usize, bytes: impl Fn(usize) -> u64) -> Option<usize> {
    if !fits(bytes(lo)) {
        return None;
    }
    let (mut a, mut b) = (lo, hi.max(lo));
    if fits(bytes(b)) {
        return Some(b);
    }
    // bytes(a) は収まり、bytes(b) は収まらない
    while b - a > 1 {
        let m = a + (b - a) / 2;
        if fits(bytes(m)) {
            a = m;
        } else {
            b = m;
        }
    }
    Some(a)
}

/// 表にしまう物（瞳関数・追跡の表）の大きさの上限 [バイト]: 予算（[`budget`]）の 1/[`CACHE_SHARE`]（[`CACHE_MIN`] 以上）
pub fn cache_bytes() -> u64 {
    (budget() / CACHE_SHARE).max(CACHE_MIN)
}

/// 実メモリ [バイト]（分からなければ None）
pub fn physical() -> Option<u64> {
    static P: OnceLock<Option<u64>> = OnceLock::new();
    *P.get_or_init(physical_now)
}

#[cfg(target_os = "linux")]
fn physical_now() -> Option<u64> {
    // cgroup の上限（コンテナ）があればそちらも見る
    let mem = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| {
        s.lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
            .map(|k| k * 1024)
    });
    let cg = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());
    match (mem, cg) {
        (Some(m), Some(c)) => Some(m.min(c)),
        (m, c) => m.or(c),
    }
}

#[cfg(windows)]
fn physical_now() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: dwLength を入れた MEMORYSTATUSEX を渡す（GlobalMemoryStatusEx の約束）
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn physical_now() -> Option<u64> {
    None
}

/// バイト数を人に見せる形（`1.4 GB`・`512 MB`。1000 でなく 1024 の段）
pub fn show(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes >= GIB {
        format!("{:.1} GB", b / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.0} MB", b / MIB as f64)
    } else {
        format!("{:.0} KB", b / 1024.0)
    }
}

/// 予算の指定を読む: バイト数（`1073741824`）、単位つき（`512M`・`8G`・`8GB`・`1.5g`。1024 の段）、
/// 実メモリの割合（`50%`）。`auto`・空は None（実メモリから）
pub fn parse(s: &str) -> Result<Option<u64>, String> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let bad = || {
        format!("memory limit must be bytes, a size such as 8G or 512M, or a percentage such as 50% ({s})")
    };
    if let Some(p) = t.strip_suffix('%') {
        let p: f64 = p.trim().parse().map_err(|_| bad())?;
        if !(p > 0.0 && p <= 100.0) {
            return Err(bad());
        }
        let total = physical()
            .ok_or_else(|| format!("memory limit {s}: the physical memory is unknown"))?;
        return Ok(Some((total as f64 * p / 100.0) as u64));
    }
    let lower = t.to_ascii_lowercase();
    let num = lower
        .strip_suffix("ib")
        .or_else(|| lower.strip_suffix('b'))
        .unwrap_or(&lower);
    let (num, unit) = match num.chars().last() {
        Some('k') => (&num[..num.len() - 1], 1u64 << 10),
        Some('m') => (&num[..num.len() - 1], MIB),
        Some('g') => (&num[..num.len() - 1], GIB),
        Some('t') => (&num[..num.len() - 1], GIB << 10),
        _ => (num, 1),
    };
    let v: f64 = num.trim().parse().map_err(|_| bad())?;
    if !(v > 0.0 && v.is_finite()) {
        return Err(bad());
    }
    Ok(Some((v * unit as f64) as u64))
}

/// 既定の予算を環境変数 LENSBENCH_MAX_MEMORY（[`parse`] の形。`lensbench run --max-memory` がスクリプトに渡す）から
/// 決める。読めない値は標準エラーに注意を出して無視する。[`crate::init_from_env`] が呼ぶ
pub(crate) fn default_budget_from_env() {
    let Ok(v) = std::env::var("LENSBENCH_MAX_MEMORY") else {
        return;
    };
    match parse(&v) {
        Ok(b) => set_default_budget(b),
        Err(e) => eprintln!(
            "{}",
            crate::i18n::warning(format!("LENSBENCH_MAX_MEMORY: {e}"))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_budget_is_split_while_others_run() {
        with_budget(Some(GIB), || {
            assert_eq!(budget(), GIB);
            shared(|| {
                assert_eq!(budget(), GIB);
                // 2 つ目が回っている間は、先の計算の見積もりも半分
                shared(|| assert_eq!(budget(), GIB / 2));
                assert_eq!(budget(), GIB);
            });
        });
    }

    #[test]
    fn parse_sizes() {
        assert_eq!(parse("1024"), Ok(Some(1024)));
        assert_eq!(parse("512M"), Ok(Some(512 * MIB)));
        assert_eq!(parse("8G"), Ok(Some(8 * GIB)));
        assert_eq!(parse("8gb"), Ok(Some(8 * GIB)));
        assert_eq!(parse("1.5GiB"), Ok(Some(3 * GIB / 2)));
        assert_eq!(parse(" auto "), Ok(None));
        assert_eq!(parse(""), Ok(None));
        assert!(parse("x").is_err());
        assert!(parse("-1G").is_err());
        assert!(parse("0").is_err());
        assert!(parse("150%").is_err());
        if physical().is_some() {
            assert!(parse("50%").unwrap().unwrap() > 0);
        }
    }

    /// 文脈の予算は計算ごと: 並列の作業のスレッドにも引き継がれ、外では既定に戻る
    #[test]
    fn budget_is_per_computation() {
        let outer = budget();
        with_budget(Some(100 * MIB), || {
            assert_eq!(budget(), 100 * MIB);
            let v = par::with_threads(Some(3), || par::map(&[1, 2, 3, 4], |_| budget()));
            assert!(v.iter().all(|&b| b == 100 * MIB));
            // 下限より小さい指定は下限に
            with_budget(Some(1), || assert_eq!(budget(), MIN_BUDGET));
        });
        assert_eq!(budget(), outer);
    }

    #[test]
    fn need_fails_with_the_memory_code() {
        with_budget(Some(100 * MIB), || {
            assert!(need(100 * MIB, "x").is_ok());
            let e = need(2 * GIB, "PSF pupil grid 8192²").unwrap_err();
            assert_eq!(e.code(), crate::error::code::MEMORY);
            let m = e.english();
            assert!(
                m.contains("PSF pupil grid 8192²") && m.contains("2.0 GB") && m.contains("100 MB"),
                "{m}"
            );
        });
    }

    #[test]
    fn parallel_and_largest() {
        with_budget(Some(GIB), || {
            assert_eq!(parallel(300 * MIB), 3);
            assert_eq!(parallel(2 * GIB), 1);
            assert_eq!(parallel(0), usize::MAX);
            // n² × 16 バイト ≤ 1 GiB の n の最大は 8192
            assert_eq!(
                largest(64, 100_000, |n| (n * n) as u64 * size::C64),
                Some(8192)
            );
            assert_eq!(
                largest(64, 4096, |n| (n * n) as u64 * size::C64),
                Some(4096)
            );
            assert_eq!(largest(64, 4096, |_| 2 * GIB), None);
        });
    }

    /// 予算で抑えた並列: 同時に回る数が予算 / 1 つの見積もりを超えず、結果は入力の順
    #[test]
    fn map_within_limits_concurrency() {
        use std::sync::atomic::AtomicUsize;
        let items: Vec<usize> = (0..12).collect();
        for (per, k) in [(400 * MIB, 2usize), (2 * GIB, 1), (MIB, 12)] {
            let (now, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let v = with_budget(Some(GIB), || {
                par::with_threads(Some(4), || {
                    par::map_within(&items, per, |&i| {
                        let c = now.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(c, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        now.fetch_sub(1, Ordering::SeqCst);
                        i * 2
                    })
                })
            });
            assert_eq!(v, items.iter().map(|i| i * 2).collect::<Vec<_>>());
            assert!(
                peak.load(Ordering::SeqCst) <= k.min(4),
                "per {per}: peak {peak:?}"
            );
        }
    }

    #[test]
    fn show_bytes() {
        assert_eq!(show(3 * GIB / 2), "1.5 GB");
        assert_eq!(show(512 * MIB), "512 MB");
        assert_eq!(show(2048), "2 KB");
    }
}
