//! 画面・文の数と穴埋めの書き方（GUI の部品と文書の編集で同じ形にする）

/// 数の表示（整数はそのまま、とても小さい・大きい値は指数、ほかは小数 6 桁まで末尾の 0 を落とす）
pub fn fmt_num(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else if x != 0.0 && (x.abs() < 1e-3 || x.abs() >= 1e6) {
        format!("{x:.5e}")
    } else {
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0');
        s.trim_end_matches('.').to_string()
    }
}

/// t の `{}`（順に）と `{N}`（N 番目の引数）を args で埋める。引数の無い穴は空、穴でない `{` はそのまま。
/// 誤りの文の表の項目（名前つきの穴）を埋めるのは [`crate::i18n::fill`]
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

/// 有効数字 n 桁（[`fmt_num`] の形。指数で書くときも n 桁までで、足りない桁を 0 で埋めない）
pub fn fmt_sig(x: f64, n: i32) -> String {
    if x == 0.0 || !x.is_finite() {
        return fmt_num(x);
    }
    let e = x.abs().log10().floor() as i32;
    let k = crate::jet::powi(10f64, n - 1 - e);
    let t = fmt_num((x * k).round() / k);
    if t.contains('e') {
        return format!("{x:.*e}", (n - 1).max(0) as usize);
    }
    t
}
