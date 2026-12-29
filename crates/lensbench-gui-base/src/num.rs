//! 数の変え方と読み方の決まり（どこでも同じ）。表のセル・レンズデータの表・レイアウトの寸法・パネルの数の欄が使う
//!
//! - 刻みは欄の種類（[`Step`]）で決まる。修飾キーはキーでもドラッグでも同じ向きで、Shift で 10 倍、Ctrl（⌘）で 1/10
//! - キー: Alt+↑↓ で [`key_step`] ずつ、PageUp/PageDown はその 10 倍（[`PAGE`]）
//! - ドラッグ: [`Pull`]。1 点の量は引き始めに決めて、途中で変えない
//! - 打った字: 全角は [`half_width`] で半角にし、[`parse_num`] で読む

use crate::i18n::{tr, trf};

/// キーの増減の値（d を足し、浮動小数の端数を丸める。整数は 0 以上）
pub fn nudge(x: f64, d: f64, int: bool) -> f64 {
    if int {
        return (x + d).round().max(0.0);
    }
    ((x + d) * 1e9).round() / 1e9
}

/// 欄の数の刻みの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    /// 整数（キーは 1、ドラッグは 10 点で 1）
    Int,
    /// 間隔・移動 [mm]: 値によらずキーは 0.1、ドラッグは 1 点で 0.01（要素が違っても同じ量だけ動く）
    Gap,
    /// 偏心 [mm]・チルト [°]: 0 の近くで使うので、値によらずキーもドラッグも 0.01
    Offset,
    /// 桁の幅が広い数（曲率半径・係数・物体距離など）: キーは 0.1、ドラッグは 1 点で引き始めの値の桁の 1/100
    #[default]
    Digits,
    /// 矢高の項の係数 [mm]（Zernike）: 光の波長より小さい量を 0 から書くので、キーは 1e-4、ドラッグは桁の 1/100（0 は 1e-5）
    Sag,
}

impl Step {
    /// 整数の欄か、桁の幅が広い数の欄
    pub fn of(int: bool) -> Step {
        if int {
            Step::Int
        } else {
            Step::Digits
        }
    }

    /// ドラッグの 1 点あたりの量（start は引き始めの値）
    pub fn drag(self, start: f64) -> f64 {
        match self {
            Step::Int => 0.1,
            Step::Gap | Step::Offset => 0.01,
            Step::Sag if start == 0.0 => 1e-5,
            Step::Digits | Step::Sag => hundredth(start),
        }
    }
}

/// 修飾キーの倍率（Shift で 10 倍、Ctrl（⌘）で 1/10。両方なら Shift）
fn scale(shift: bool, ctrl: bool) -> f64 {
    match (shift, ctrl) {
        (true, _) => 10.0,
        (false, true) => 0.1,
        (false, false) => 1.0,
    }
}

/// キーで数を増減する刻み（整数に Ctrl は効かない）
pub fn key_step(shift: bool, ctrl: bool, step: Step) -> f64 {
    match (step, scale(shift, ctrl)) {
        (Step::Int, k) => k.max(1.0),
        // 0.1 × 0.1 などの端数を出さない
        (Step::Offset, k) => (k * 10.0).round() / 1000.0,
        (Step::Sag, k) => (k * 10.0).round() / 1e5,
        (Step::Gap | Step::Digits, k) => (k * 10.0).round() / 100.0,
    }
}

/// PageUp/PageDown は矢印の何倍か
pub const PAGE: f64 = 10.0;

/// 数を引いている間の覚え（引き始めの値と、そこからの量）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    start: f64,
    int: bool,
    /// 1 点あたりの量
    unit: f64,
    /// 引いた量 [点]（修飾キーの倍率を掛けて足した）
    moved: f64,
    /// Ctrl で細かく引いた（値を 1 桁細かく丸める。離しても戻さない）
    fine: bool,
}

impl Pull {
    pub fn new(start: f64, step: Step) -> Pull {
        Pull {
            start,
            int: step == Step::Int,
            unit: step.drag(start),
            moved: 0.0,
            fine: false,
        }
    }

    /// 引き始めの値
    pub fn start(&self) -> f64 {
        self.start
    }

    /// 前から dx [点] 動いた（整数に Ctrl は効かない）
    pub fn by(&mut self, dx: f32, shift: bool, ctrl: bool) {
        let ctrl = ctrl && !self.int;
        self.moved += f64::from(dx) * scale(shift, ctrl);
        self.fine |= dx != 0.0 && ctrl && !shift;
    }

    /// 今の値。動いていなければ引き始めの値のまま、動いたら刻みの桁で丸める（整数の負は呼ぶ側が範囲で止める）
    pub fn value(&self) -> f64 {
        if self.moved == 0.0 {
            return self.start;
        }
        let v = self.start + self.moved * self.unit;
        if self.int {
            return v.round();
        }
        let d = (-self.unit.log10().round()) as i32 + i32::from(self.fine);
        let d = d.max(0) as usize;
        // 負の 0 を残さない
        format!("{v:.d$}").parse().unwrap_or(v) + 0.0
    }
}

/// x の桁の 1/100（0 は 0.01）
pub fn hundredth(x: f64) -> f64 {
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

/// 長さの欄に書ける大きさの上限 [mm]（OpticStudio が無限遠に使う 1e10 まで）
pub const MAX_LEN: f64 = 1e10;
/// 角度の欄に書ける大きさの上限 [°]
pub const MAX_ANGLE: f64 = 360.0;

/// 単位 unit の欄に書ける大きさの上限（長さと角度だけ。ほかは無し）
pub fn max_of(unit: &str) -> f64 {
    match unit.trim() {
        "mm" => MAX_LEN,
        "°" => MAX_ANGLE,
        _ => f64::INFINITY,
    }
}

/// 数の欄に打った字 text が読めた値 x（読めなければ None）を、そのまま入れてよいか。数でない・有限でない・範囲 lo〜hi の外・
/// （int なら）整数でない字は、別の数に直さずに断る。返すのは断る理由
pub fn accept(text: &str, x: Option<f64>, int: bool, lo: f64, hi: f64) -> Result<f64, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(tr("Enter a number").to_string());
    }
    let x = (x.filter(|x| x.is_finite())).ok_or_else(|| trf("{} is not a number", &[&t]))?;
    // 型の端（i64 の最大など）は、範囲が無いのと同じ
    let end = |x: f64| (x.abs() < 1e15).then(|| lensbench_core::text::fmt_num(x));
    if x < lo || x > hi {
        return Err(match (end(lo), end(hi)) {
            (Some(lo), Some(hi)) => trf("{} is out of range ({} to {})", &[&t, &lo, &hi]),
            (Some(lo), None) => trf("{} is out of range ({} or more)", &[&t, &lo]),
            (None, Some(hi)) => trf("{} is out of range ({} or less)", &[&t, &hi]),
            (None, None) => trf("{} is out of range", &[&t]),
        });
    }
    if int && x.fract() != 0.0 {
        return Err(trf("{} is not a whole number", &[&t]));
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
        let all = |s| {
            [(false, false), (true, false), (false, true), (true, true)]
                .map(|(shift, ctrl)| key_step(shift, ctrl, s))
        };
        assert_eq!(all(Step::Gap), [0.1, 1.0, 0.01, 1.0]);
        assert_eq!(all(Step::Digits), [0.1, 1.0, 0.01, 1.0]);
        assert_eq!(all(Step::Offset), [0.01, 0.1, 0.001, 0.1]);
        assert_eq!(all(Step::Sag), [1e-4, 1e-3, 1e-5, 1e-3]);
        assert_eq!(all(Step::Int), [1.0, 10.0, 1.0, 10.0]);
        assert_eq!(nudge(0.1, 0.2, false), 0.3);
    }

    fn pulled(start: f64, step: Step, moves: &[(f32, bool, bool)]) -> f64 {
        let mut p = Pull::new(start, step);
        for &(dx, shift, ctrl) in moves {
            p.by(dx, shift, ctrl);
        }
        p.value()
    }

    /// 整数に Ctrl は効かない（キーと同じ）
    #[test]
    fn ctrl_does_not_slow_an_integer() {
        let by = |shift, ctrl| pulled(5.0, Step::Int, &[(20.0, shift, ctrl)]);
        assert_eq!(by(false, false), 7.0);
        assert_eq!(by(false, true), 7.0);
        assert_eq!(by(true, false), 25.0);
    }

    /// 矢高の係数は、0 からでも細かく動く
    #[test]
    fn sag_terms_move_finely_from_zero() {
        let by = |x| pulled(x, Step::Sag, &[(30.0, false, false)]);
        assert_eq!(by(0.0), 3e-4);
        assert_eq!(by(2e-4), 2.3e-4);
        assert_eq!(by(0.02), 0.023);
    }

    /// 間隔・偏心は、値の桁によらず同じ量
    #[test]
    fn placing_moves_by_the_same_amount_from_any_value() {
        for step in [Step::Gap, Step::Offset] {
            for (x, want) in [(16.25, 16.55), (4.7, 5.0), (0.91, 1.21), (0.0, 0.3)] {
                assert_eq!(pulled(x, step, &[(30.0, false, false)]), want);
                assert_eq!(pulled(x, step, &[(3.0, true, false)]), want);
                assert_eq!(pulled(x, step, &[(300.0, false, true)]), want);
            }
        }
        // 0 から引いて桁が変わっても、1 点の量は変わらない
        let mut p = Pull::new(0.0, Step::Offset);
        for k in 1..=200 {
            p.by(1.0, false, false);
            assert!((p.value() - 0.01 * k as f64).abs() < 1e-9, "{k}");
        }
        assert_eq!(pulled(10.02, Step::Gap, &[(-5.0, false, false)]), 9.97);
    }

    #[test]
    fn other_numbers_keep_the_step_of_the_first_value() {
        assert_eq!(pulled(25.4, Step::Digits, &[(10.0, false, false)]), 26.4);
        // 10 を切っても 1 点 0.1 のまま
        assert_eq!(pulled(12.0, Step::Digits, &[(-50.0, false, false)]), 7.0);
        assert_eq!(pulled(0.0, Step::Digits, &[(3.0, false, false)]), 0.03);
        assert_eq!(pulled(3.0, Step::Int, &[(25.0, false, false)]), 6.0);
        assert_eq!(pulled(3.0, Step::Int, &[(2.0, true, false)]), 5.0);
    }

    /// Ctrl で引いた細かい桁は、Ctrl を先に離しても残る。動かさなければ端数も残る
    #[test]
    fn fine_digits_stay() {
        let moves = [(3.0, false, true), (0.0, false, false)];
        assert_eq!(pulled(1.25, Step::Gap, &moves), 1.253);
        assert_eq!(pulled(1.23456, Step::Gap, &[(0.0, false, false)]), 1.23456);
        assert_eq!(
            pulled(-0.01, Step::Offset, &[(1.0, false, false)]).to_bits(),
            0
        );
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
    fn only_the_typed_number_is_accepted() {
        let ok = |x: f64, int, lo, hi| accept("t", Some(x), int, lo, hi).is_ok();
        assert!(ok(2.5, false, 0.0, 10.0) && ok(3.0, true, 1.0, 9.0));
        assert!(ok(-1e30, false, f64::NEG_INFINITY, f64::INFINITY));
        assert!(!ok(2.5, true, 1.0, 9.0) && !ok(-0.1, false, 0.0, 10.0));
        for x in [None, Some(f64::NAN), Some(f64::INFINITY)] {
            let e = accept(" 1,5 ", x, false, f64::MIN, f64::MAX).unwrap_err();
            assert_eq!(e, "1,5 is not a number");
        }
        let e = |lo, hi| accept("-7", Some(-7.0), false, lo, hi).unwrap_err();
        assert_eq!(e(0.001, 1e4), "-7 is out of range (0.001 to 10000)");
        assert_eq!(e(0.0, f64::INFINITY), "-7 is out of range (0 or more)");
        assert_eq!(e(f64::MIN, -8.0), "-7 is out of range (-8 or less)");
    }

    #[test]
    fn numbers_typed_with_the_ime() {
        assert_eq!(half_width("ー１２。５"), "-12.5");
        assert_eq!(half_width("１．５ｅ－３"), "1.5e-3");
        assert_eq!(half_width("Infinity"), "Infinity");
    }
}
