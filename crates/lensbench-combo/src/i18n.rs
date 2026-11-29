//! 組合せの文言の言語。英語の文字列を鍵に、GUI が渡す訳の関数（[`install`]）で今の言語の文字列にする。
//! 訳の表は GUI の `lang/ja.tsv`（GUI の試験が、このクレートの tr・trf の文字列も表にあるかを確かめる）

use std::sync::OnceLock;

/// 英語の文字列を今の言語の文字列にする関数
pub type Translate = fn(&'static str) -> &'static str;

static TR: OnceLock<Translate> = OnceLock::new();

/// 訳の関数を決める（GUI が言語を選ぶときに。2 回目からは何もしない）
pub fn install(f: Translate) {
    let _ = TR.set(f);
}

/// 今の言語の文字列（訳の関数が無ければ英語のまま）
pub fn tr(en: &'static str) -> &'static str {
    TR.get().map_or(en, |f| f(en))
}

/// 今の言語の文字列の穴を引数で埋める（英語は `{}` を順に、訳は `{}` か `{0}`・`{1}`…）
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    fill(tr(en), args)
}

/// 訳さない印（表に載せる英語の定数。訳すのは使う所）
pub const fn n_(en: &'static str) -> &'static str {
    en
}

/// t の `{}`（順に）と `{N}`（N 番目の引数）を args で埋める。引数の無い穴は空、穴でない `{` はそのまま
pub fn fill(t: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(t.len() + 16);
    let mut next = 0;
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let inner = &after[..close];
        let k = if inner.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            inner.parse::<usize>().ok()
        };
        match k {
            Some(k) => {
                if let Some(a) = args.get(k) {
                    out.push_str(&a.to_string());
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
