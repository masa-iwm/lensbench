//! 数の変え方と読み方の決まり（どこでも同じ）。表のセル・レンズデータの表・レイアウトの寸法・パネルの数の欄が使う
//!
//! - キー: Alt+↑↓ で [`key_step`] ずつ（素で 0.1、Shift で 1、Ctrl（⌘）で 0.01。整数は 1、Shift で 10）、
//!   PageUp/PageDown はその 10 倍（[`PAGE`]）
//! - ドラッグ: [`drag_value`]。1 点で今の値の桁の 1/100（0 は 0.01）、整数は 10 点で 1。Shift で 1/10
//! - 打った字: 全角は [`half_width`] で半角にし、[`parse_num`] で読む

use crate::i18n::trf;

/// キーの増減の値（d を足し、浮動小数の端数を丸める。整数は 0 以上）
pub fn nudge(x: f64, d: f64, int: bool) -> f64 {
    if int {
        return (x + d).round().max(0.0);
    }
    ((x + d) * 1e9).round() / 1e9
}

/// キーで数を増減する刻み（素で 0.1、Shift で 1、Ctrl（⌘）で 0.01。整数は 1、Shift で 10）
pub fn key_step(shift: bool, ctrl: bool, int: bool) -> f64 {
    match (int, shift, ctrl) {
        (true, true, _) => 10.0,
        (true, false, _) => 1.0,
        (false, true, _) => 1.0,
        (false, false, true) => 0.01,
        (false, false, false) => 0.1,
    }
}

/// PageUp/PageDown は矢印の何倍か
pub const PAGE: f64 = 10.0;

/// ドラッグした距離 dx [点] での値。1 点で今の値の桁の 1/100（0 は 0.01）、整数は 10 点で 1
pub fn drag_value(start: f64, dx: f32, int: bool) -> f64 {
    if int {
        return (start + (dx as f64) * 0.1).round().max(0.0);
    }
    let step = drag_speed(start);
    let v = start + dx as f64 * step;
    // 刻みの桁で丸める（浮動小数の端数を残さない）
    let d = (-step.log10().round()).max(0.0) as usize;
    format!("{v:.d$}").parse().unwrap_or(v)
}

/// ドラッグの 1 点あたりの量（今の値の桁の 1/100、0 は 0.01）
pub fn drag_speed(x: f64) -> f64 {
    let a = x.abs();
    if a > 0.0 && a.is_finite() {
        10f64.powf(a.log10().floor() - 2.0)
    } else {
        0.01
    }
}

/// 文字の欄の数。空は None、数でない・有限でない（inf・nan）は誤り（`what` は欄の名前）
pub fn parse_num(s: &str, what: &str) -> Result<Option<f64>, String> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(Some)
        .ok_or_else(|| trf("Value of {} is not a number: {}", &[&what, &t]))
}

/// 書いた数（空は def）。lo 未満・hi 超は誤り
pub fn num_in(t: &str, what: &str, def: f64, lo: f64, hi: f64) -> Result<f64, String> {
    let x = parse_num(t, what)?.unwrap_or(def);
    if x < lo || x > hi {
        return Err(trf(
            "{} must be from {} to {}",
            &[
                &what,
                &lensbench_core::text::fmt_num(lo),
                &lensbench_core::text::fmt_num(hi),
            ],
        ));
    }
    Ok(x)
}

/// 数の欄に打った全角の数字・英字・記号を半角に（IME を ON にしたまま打った数）
pub fn half_width(s: &str) -> String {
    let half = |c: char| match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        // 「-」「.」「,」のキーで入る字
        'ー' | '−' => '-',
        '。' => '.',
        '、' => ',',
        _ => c,
    };
    s.chars().map(half).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_steps() {
        assert_eq!(key_step(false, false, false), 0.1);
        assert_eq!(key_step(true, false, false), 1.0);
        assert_eq!(key_step(true, true, false), 1.0);
        assert_eq!(key_step(false, true, false), 0.01);
        assert_eq!(key_step(false, true, true), 1.0);
        assert_eq!(key_step(true, false, true), 10.0);
    }

    #[test]
    fn drag_steps() {
        assert_eq!(drag_value(25.4, 10.0, false), 26.4);
        assert_eq!(drag_value(0.0, 3.0, false), 0.03);
        assert_eq!(drag_value(3.0, 25.0, true), 6.0);
        assert_eq!(drag_value(1.0, -100.0, true), 0.0);
        assert_eq!(nudge(0.1, 0.2, false), 0.3);
    }

    #[test]
    fn parse_num_rejects_non_finite() {
        assert_eq!(parse_num(" 2.5 ", "x"), Ok(Some(2.5)));
        assert_eq!(parse_num("  ", "x"), Ok(None));
        for s in ["inf", "-inf", "nan", "NaN", "abc"] {
            assert!(parse_num(s, "x").is_err(), "{s}");
        }
    }

    #[test]
    fn numbers_typed_with_the_ime() {
        assert_eq!(half_width("ー１２。５"), "-12.5");
        assert_eq!(half_width("１．５ｅ－３"), "1.5e-3");
        assert_eq!(half_width("Infinity"), "Infinity");
    }
}
