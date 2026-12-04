//! 結果の JSON の文字の出力（`--json` なし）

use serde_json::Value;

/// 1 行を表示の言語で出す（先頭の字下げはそのまま、残りを訳す）
pub(crate) fn say(s: &str) {
    let body = s.trim_start();
    let pad = &s[..s.len() - body.len()];
    println!("{pad}{}", lensbench_core::i18n::tr(body));
}

/// JSON をそのまま読める形で出す（GUI ができるまでの簡易表示）
pub(crate) fn print_text(w: &mut dyn std::io::Write, v: &Value, ind: usize) -> std::io::Result<()> {
    let pad = "  ".repeat(ind);
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                match x {
                    Value::Object(_) | Value::Array(_) if !is_flat(x) => {
                        writeln!(w, "{pad}{k}:")?;
                        print_text(w, x, ind + 1)?;
                    }
                    _ => writeln!(w, "{pad}{k}: {}", fmt(x))?,
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                writeln!(w, "{pad}-")?;
                print_text(w, x, ind + 1)?;
            }
        }
        _ => writeln!(w, "{pad}{}", fmt(v))?,
    }
    Ok(())
}

fn is_flat(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().all(|x| x.is_number() || is_flat_pair(x)),
        _ => false,
    }
}

fn is_flat_pair(v: &Value) -> bool {
    matches!(v, Value::Array(a) if a.iter().all(Value::is_number))
}

/// 数の表示: 有効 6 桁。ふつうの大きさ（1e-4 〜 1e6）は小数で、ほかは指数で
fn fmt_f64(f: f64) -> String {
    if f == 0.0 || !f.is_finite() {
        return format!("{f}");
    }
    let a = f.abs();
    if (1e-4..1e6).contains(&a) {
        let digits = (5 - a.log10().floor() as i32).max(0) as usize;
        let t = format!("{f:.digits$}");
        if t.contains('.') {
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            t
        }
    } else {
        // 仮数の末尾の 0 は落とす（5.9952e-15）
        let s = format!("{f:.5e}");
        match s.split_once('e') {
            Some((m, e)) => format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.')),
            None => s,
        }
    }
}

fn fmt(v: &Value) -> String {
    match v {
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                n.to_string()
            } else {
                fmt_f64(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::Array(a) => format!("[{}]", a.iter().map(fmt).collect::<Vec<_>>().join(", ")),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

/// 結果の JSON を整えて書く（文字列にまとめずに書き、大きな結果を写さない）
pub(crate) fn print_json(w: &mut impl std::io::Write, out: &Value) -> std::io::Result<()> {
    serde_json::to_writer_pretty(&mut *w, out)?;
    writeln!(w)
}

/// 公差の結果（`merit_values` を持つ）を画面用に要点だけにする。--save・serve・GUI には全体を渡す。
/// 公差の結果でなければ写さずに返す（大きな結果を写さない）
pub(crate) fn tolerance_brief(out: &Value) -> std::borrow::Cow<'_, Value> {
    if out.get("merit_values").is_none() {
        return std::borrow::Cow::Borrowed(out);
    }
    let mut out = out.clone();
    let Some(o) = out.as_object_mut() else {
        return std::borrow::Cow::Owned(out);
    };
    o.remove("cdf");
    o.remove("tolerances");
    o.remove("merit_values");
    for k in ["compensators", "tilt_magnitudes"] {
        if let Some(Value::Array(a)) = o.get_mut(k) {
            for t in a {
                if let Some(t) = t.as_object_mut() {
                    t.remove("values");
                }
            }
        }
    }
    for k in ["sensitivity", "correlation"] {
        if let Some(Value::Array(a)) = o.get_mut(k) {
            a.truncate(10);
            // 項目名は英語が元（JSON はそのまま）。文字の出力では表示の言語で
            for t in a.iter_mut() {
                if let Some(l) = t.get_mut("label") {
                    if let Some(x) = l.as_str() {
                        *l = Value::String(lensbench_core::i18n::tr_item(x));
                    }
                }
            }
        }
    }
    if let Some(Value::Array(a)) = o.get_mut("terms") {
        for t in a {
            if let Some(t) = t.as_object_mut() {
                t.remove("cdf");
            }
        }
    }
    std::borrow::Cow::Owned(out)
}

/// .zmx に書けなかったもの（[`lensbench_formats::zmx_write::write_notes`]）を標準エラーに出す
pub(crate) fn warn_notes(notes: Vec<String>) {
    for n in notes {
        eprintln!("{}", lensbench_core::i18n::warning(n));
    }
}

/// catalog-search の表（メーカー・型番・種類・焦点距離・径・仕様・リンク）
pub(crate) fn print_catalog_table(v: &Value) {
    let rows = v["lenses"].as_array().cloned().unwrap_or_default();
    let f = |x: &Value| {
        x.as_f64()
            .map(|x| format!("{x:.4}"))
            .unwrap_or_else(|| "-".into())
    };
    say(&format!("{} item(s)", rows.len()));
    for r in &rows {
        let specs = r["specs"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| match v {
                        Value::String(t) => format!("{k}={t}"),
                        o => format!("{k}={o}"),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        println!(
            "{:<14} {:<16} {:<9} efl={:<10} d={:<8} {}{}{}",
            r["vendor"].as_str().unwrap_or(""),
            r["part"].as_str().unwrap_or(""),
            lensbench_catalog::spec::row_category(r),
            f(&r["efl"]),
            f(&r["diameter"]),
            specs,
            r["url"]
                .as_str()
                .map(|u| format!(" {u}"))
                .unwrap_or_default(),
            r["error"]
                .as_str()
                .map(|e| lensbench_core::i18n::tr(&format!(" error: {e}")))
                .unwrap_or_default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_f64;

    #[test]
    fn exponents_without_trailing_zeros() {
        assert_eq!(fmt_f64(5.9952e-15), "5.9952e-15");
        assert_eq!(fmt_f64(1e-9), "1e-9");
        assert_eq!(fmt_f64(1.234567e7), "1.23457e7");
        assert_eq!(fmt_f64(0.0012500), "0.00125");
    }
}
