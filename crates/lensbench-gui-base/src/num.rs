//! 数の欄のキーの増減

/// キーの増減の値（d を足し、浮動小数の端数を丸める。整数は 0 以上）
pub fn nudge(x: f64, d: f64, int: bool) -> f64 {
    if int {
        return (x + d).round().max(0.0);
    }
    ((x + d) * 1e9).round() / 1e9
}
