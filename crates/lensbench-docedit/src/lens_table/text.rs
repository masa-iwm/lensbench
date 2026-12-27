//! 処方の表の文字の整え: 全角・特許の記号・指数の書き方をそろえ、行を欄に分け、数を読む

use super::Num;

/// 全角の英数字・記号、マイナスに見える横線、上付きの数字を半角に、指数の書き方（`×10^-5`・`E −05`）を `e-05` にそろえる
pub(super) fn clean(line: &str) -> String {
    let mut s = String::with_capacity(line.len());
    for c in line.chars() {
        match c {
            '\u{ff01}'..='\u{ff5e}' => {
                s.push(char::from_u32(c as u32 - 0xfee0).expect("full-width ASCII"));
            }
            '\u{3000}' | '\u{a0}' | '\u{2009}' | '\u{202f}' => s.push(' '),
            '\u{2212}' | '\u{2010}'..='\u{2015}' | '\u{207b}' | '\u{ff70}' | '\u{30fc}' => {
                s.push(match c {
                    // 長音は語の中（フレアカッター）では字のまま
                    '\u{30fc}' if s.chars().last().is_some_and(is_kana) => c,
                    _ => '-',
                });
            }
            '\u{2070}' => s.push('0'),
            '\u{b9}' => s.push('1'),
            '\u{b2}' => s.push('2'),
            '\u{b3}' => s.push('3'),
            '\u{2074}'..='\u{2079}' => {
                s.push(char::from(b'4' + (c as u32 - 0x2074) as u8));
            }
            '\u{d7}' => s.push('x'),
            '【' | '〔' => s.push('['),
            '】' | '〕' => s.push(']'),
            '\u{301c}' => s.push('~'),
            _ => s.push(c),
        }
    }
    exponents(&s)
}

fn is_kana(c: char) -> bool {
    ('\u{30a0}'..='\u{30ff}').contains(&c)
}

/// 数の後ろの `x10^-5`・`x 10-5`・`*10^-5`・`E -05` を `e-5` にする
fn exponents(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let skip = |mut i: usize| {
        while c.get(i) == Some(&' ') {
            i += 1;
        }
        i
    };
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        let after_digit = i > 0 && (c[i - 1].is_ascii_digit() || c[i - 1] == '.');
        if after_digit {
            let j = skip(i);
            // x10^-5: 10 の後に符号か ^ が要る（`3 x 100` は指数でない）
            let ten = matches!(c.get(j), Some('x' | 'X' | '*')).then(|| skip(j + 1));
            let power = match ten {
                Some(k) if c.get(k) == Some(&'1') && c.get(k + 1) == Some(&'0') => {
                    let caret = c.get(k + 2) == Some(&'^');
                    let k = skip(k + 2 + usize::from(caret));
                    (caret || matches!(c.get(k), Some('-' | '+'))).then_some(k)
                }
                _ if matches!(c.get(j), Some('e' | 'E')) => {
                    let k = skip(j + 1);
                    // 空白をはさむのは符号があるときだけ（`1.0 E 5` は別の欄かもしれない）
                    let signed = matches!(c.get(k), Some('-' | '+'));
                    (signed || k == i + 1).then_some(k)
                }
                _ => None,
            };
            if let Some(mut k) = power {
                let sign = matches!(c.get(k), Some('-' | '+')).then(|| c[k]);
                if sign.is_some() {
                    k = skip(k + 1);
                }
                let from = k;
                while c.get(k).is_some_and(char::is_ascii_digit) {
                    k += 1;
                }
                if k > from {
                    out.push('e');
                    out.extend(sign);
                    out.extend(&c[from..k]);
                    i = k;
                    continue;
                }
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// 行の欄。タブがあればタブ、無くてカンマが 2 つ以上あり `=` が無ければカンマで分け（空の欄を残す）、ほかは空白で分ける。
/// 2 つ目は空の欄を残した分け方か
pub(super) fn cells(line: &str) -> (Vec<String>, bool) {
    let sep = if line.contains('\t') {
        '\t'
    } else if line.matches(',').count() >= 2 && !line.contains('=') {
        ','
    } else {
        return (line.split_whitespace().map(str::to_string).collect(), false);
    };
    let v = line.split(sep);
    (
        v.map(|x| x.trim().trim_matches('"').trim().to_string())
            .collect(),
        true,
    )
}

/// 数（無限大の書き方も。符号の後の空白は許す）
pub(super) fn num(s: &str) -> Option<Num> {
    let s = s.trim();
    let low = s.to_lowercase();
    let body = low.trim_start_matches(['+', '-']);
    if [
        "∞",
        "inf",
        "inf.",
        "infinity",
        "infinite",
        "無限遠",
        "無限大",
    ]
    .contains(&body)
    {
        let v = if low.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        return Some(Num { v, unit: 0.0 });
    }
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let v: f64 = low.parse().ok().filter(|v: &f64| v.is_finite())?;
    let (mant, exp) = body.split_once('e').unwrap_or((body, "0"));
    let places = mant.split_once('.').map_or(0, |x| x.1.len()) as i32;
    let unit = 10f64.powi(exp.parse::<i32>().unwrap_or(0) - places);
    Some(Num { v, unit })
}

/// 値の無い欄の書き方か
pub(super) fn is_blank(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "" | "-" | "--" | "---" | "undefined" | "n/a" | "*"
    )
}

/// 比べるための題: 小文字、空白・記号を除く（`()` の中も残す）
pub(super) fn squash(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
