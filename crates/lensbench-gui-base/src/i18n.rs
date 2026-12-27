//! 画面の文字列の言語（国際化）。
//!
//! コードには英語の文字列を書き、[`tr`]・[`trf`] で今の言語の文字列にする。英語の文字列が鍵で、
//! ほかの言語は表（1 行 1 つ、`English<TAB>訳`）。表はこのクレートの `lang/` に置き、アプリが読んで起動時に [`set_table`] で渡す
//! （表の行を足すたびにこのクレートを組み直さない）。言語を足すときは表を 1 つ足し、[`Lang`] に並べる。
//! 表に無い文字列は英語のまま出す（GUI の試験 `all_keys_translated` が、コードの tr・trf の文字列がすべて
//! 表にあるかを確かめる）。数の書式は言語によらず同じ（小数点は「.」）。
//! 日本語の訳語は OpticStudio の日本語版で広く使われる言い回し（カタカナ語を含む）に合わせる。

// 穴を埋めるのは lensbench-docedit と同じ lensbench_core::text::fill（`{}` は順に、`{N}` は N 番目の引数）
use lensbench_core::text::fill;
use lensbench_core::RwLockExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Lang {
    /// OS の言語に合わせる
    #[default]
    Auto,
    Ja,
    En,
}

impl Lang {
    /// メニューに出す名前（その言語で書く）
    pub fn label(self) -> &'static str {
        match self {
            Lang::Auto => "Auto / 自動",
            Lang::Ja => "日本語",
            Lang::En => "English",
        }
    }
    pub const ALL: [Lang; 3] = [Lang::Auto, Lang::Ja, Lang::En];
}

/// 表の言語（Auto を解いた後）。0 日本語、1 英語（既定。テストも英語で動く）
static CURRENT: AtomicU8 = AtomicU8::new(1);

/// 言語を選ぶ（Auto は OS の言語。日本語でなければ英語）
pub fn set(l: Lang) {
    let l = match l {
        Lang::Auto => {
            let os = sys_locale::get_locale().unwrap_or_default();
            if os.to_lowercase().starts_with("ja") {
                Lang::Ja
            } else {
                Lang::En
            }
        }
        x => x,
    };
    CURRENT.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
    // 計算側の誤りの文も同じ言語に（訳の表は lensbench-lang）
    lensbench_lang::register();
    lensbench_core::i18n::set_lang(if l == Lang::En {
        lensbench_core::i18n::Lang::En
    } else {
        lensbench_core::i18n::Lang::Ja
    });
}

/// 今の言語は日本語か
pub fn is_ja() -> bool {
    CURRENT.load(Ordering::Relaxed) == 0
}

/// 日本語の表の元（[`set_table`] で渡したもの）
static JA: OnceLock<&'static str> = OnceLock::new();

/// 日本語の表（`English<TAB>訳` の行）を渡す。初めの 1 回だけ効く
pub fn set_table(src: &'static str) {
    let _ = JA.set(src);
}

/// 表の行を読む（`#` で始まる行と TAB の無い行は読み飛ばす）
pub fn table(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .collect()
}

fn ja() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(JA.get().copied().unwrap_or_default()))
}

/// 拡張が足した日本語の訳（GUI の拡張の `gui_translations`）
static EXTRA: std::sync::RwLock<Option<HashMap<&'static str, &'static str>>> =
    std::sync::RwLock::new(None);

/// 日本語の訳を足す（`(English, 日本語)`。同梱の表にあるものは同梱の方を使う）
pub fn add(pairs: &'static [(&'static str, &'static str)]) {
    let mut g = EXTRA.write_ok();
    let m = g.get_or_insert_with(HashMap::new);
    for (en, ja) in pairs {
        m.insert(en, ja);
    }
}

/// 訳す文字列の印（表の鍵の英語。表示するときに `tr` で引く）。何もしないで返す。
/// 網羅の試験は `tr("…")`・`trf("…")` と同じくこの中の文字列も拾う
pub const fn n_(en: &'static str) -> &'static str {
    en
}

/// 番地を混ぜるだけのハッシュ（鍵は文字列の番地と長さ）
#[derive(Default)]
struct AddrHasher(u64);

impl std::hash::Hasher for AddrHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for &x in b {
            self.write_u64(u64::from(x));
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

thread_local! {
    /// 同梱の表で引けた訳を英語の番地で（拡張の訳は後から足せるので入れない）
    static BY_ADDR: std::cell::RefCell<
        HashMap<(usize, usize), &'static str, std::hash::BuildHasherDefault<AddrHasher>>,
    > = Default::default();
}

/// 今の言語の文字列
pub fn tr(en: &'static str) -> &'static str {
    if !is_ja() {
        return en;
    }
    // 同じ文字列の定数は同じ番地なので、番地で先に引く（毎フレーム何百回も呼ぶ。文字列をハッシュしない）
    let key = (en.as_ptr() as usize, en.len());
    if let Some(j) = BY_ADDR.with(|m| m.borrow().get(&key).copied()) {
        return j;
    }
    if let Some(j) = ja().get(en) {
        BY_ADDR.with(|m| m.borrow_mut().insert(key, *j));
        return j;
    }
    EXTRA
        .read()
        .ok()
        .and_then(|g| g.as_ref().and_then(|m| m.get(en).copied()))
        .unwrap_or(en)
}

/// 英語と日本語の文字列（同梱の表）
pub fn each(en: &'static str) -> [&'static str; 2] {
    [en, ja().get(en).copied().unwrap_or(en)]
}

/// 今の言語の文字列の穴を引数で埋める。英語（鍵）は `{}` を順に、訳は `{}`（順に）か `{0}`・`{1}`…（引数の位置。
/// 語順の違う言語で入れ替える）で書く
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(en), args)
}
