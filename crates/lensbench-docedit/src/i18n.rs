//! 組合せの文言の言語。英語の文字列を鍵に、GUI が渡す訳の関数（[`install`]）で今の言語の文字列にする。
//! 訳の表は `lensbench-gui-base/lang/ja.tsv`（GUI の試験が、このクレートの tr・trf の文字列も表にあるかを確かめる）

use lensbench_core::text::fill;
use std::sync::OnceLock;

/// 英語の文字列を今の言語の文字列にする関数
pub type Translate = fn(&'static str) -> &'static str;

/// 英語の文字列を全部の言語の文字列にする関数
pub type Each = fn(&'static str) -> [&'static str; 2];

static TR: OnceLock<(Translate, Each)> = OnceLock::new();

/// 訳の関数を決める（GUI が言語を選ぶときに。2 回目からは何もしない）
pub fn install(f: Translate, each: Each) {
    let _ = TR.set((f, each));
}

/// 今の言語の文字列（訳の関数が無ければ英語のまま）
pub fn tr(en: &'static str) -> &'static str {
    TR.get().map_or(en, |f| f.0(en))
}

/// 全部の言語の文字列（言語を替える前に文書へ書いた、決まった名前を見分ける）
pub fn each(en: &'static str) -> [&'static str; 2] {
    TR.get().map_or([en; 2], |f| f.1(en))
}

/// 今の言語の文字列の穴を引数で埋める（英語は `{}` を順に、訳は `{}` か `{0}`・`{1}`…）
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(en), args)
}

/// 訳さない印（表に載せる英語の定数。訳すのは使う所）
pub const fn n_(en: &'static str) -> &'static str {
    en
}
