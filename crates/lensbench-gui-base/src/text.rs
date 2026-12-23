//! 値の文字

/// 縮尺の長さの文字（1 mm 以上は mm、1 µm 以上は µm、それより短ければ nm）
pub fn length(mm: f64) -> String {
    let (v, unit) = if mm >= 1.0 {
        (mm, "mm")
    } else if mm >= 1e-3 {
        (mm * 1e3, "µm")
    } else {
        (mm * 1e6, "nm")
    };
    // 1・2・5×10^n なので桁は丸めるだけでよい（浮動小数の誤差を消す）
    let v = (v * 1e6).round() / 1e6;
    format!("{} {unit}", lensbench_core::text::fmt_sig(v, 3))
}

/// 書き換え用の数の字（丸めない。無限大は `Infinity`）
pub fn edit_num(x: f64) -> String {
    if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.into()
    } else {
        format!("{x}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert_eq!(length(20.0), "20 mm");
        assert_eq!(length(1.0), "1 mm");
        assert_eq!(length(0.5), "500 µm");
        assert_eq!(length(0.002), "2 µm");
        assert_eq!(length(0.0005), "500 nm");
        let mm = lensbench_draw::scale::nice_length(0.03).unwrap();
        assert_eq!(length(mm), "20 µm");
    }
}
