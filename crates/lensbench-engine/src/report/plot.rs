//! レポートの図（SVG）: 折れ線のグラフとスポットの点の図。印刷で PDF にできるよう、文字と線だけの素の SVG
//!
//! 座標は SVG の px（viewBox）。ページの幅に合わせて CSS で伸び縮みする

use std::fmt::Write as _;

use lensbench_export::Rgb;

/// 折れ線 1 本
pub(crate) struct Series {
    pub name: String,
    pub color: Rgb,
    /// 点線（球欠の向きなど）
    pub dash: bool,
    /// 点 (x, y)。NaN の点で線を切る
    pub pts: Vec<[f64; 2]>,
}

/// 折れ線のグラフ
pub(crate) struct Chart {
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub series: Vec<Series>,
    /// 軸の範囲（None なら点から）
    pub x_range: Option<(f64, f64)>,
    pub y_range: Option<(f64, f64)>,
}

/// 文字の XML の逃がし
pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// 区切りのよい目盛り（1・2・5 × 10^k）の間隔
pub(crate) fn tick_step(span: f64, target: usize) -> f64 {
    if span.is_nan() || span <= 0.0 || !span.is_finite() {
        return 1.0;
    }
    let raw = span / target.max(1) as f64;
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    let k = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    k * p
}

/// 目盛りの数の文字（間隔 step の桁まで）
pub(crate) fn tick_text(v: f64, step: f64) -> String {
    let d = (-step.log10().floor()).max(0.0) as usize;
    let s = format!("{v:.d$}");
    if s.trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        "0".into()
    } else {
        s
    }
}

/// 点の範囲（有限な値だけ。無ければ 0〜1、幅が無ければ ±0.5 広げる）
fn range_of(v: impl Iterator<Item = f64>) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in v.filter(|x| x.is_finite()) {
        lo = lo.min(x);
        hi = hi.max(x);
    }
    if !lo.is_finite() {
        return (0.0, 1.0);
    }
    if hi - lo < 1e-12 {
        let m = if lo.abs() > 1e-12 {
            lo.abs() * 0.1
        } else {
            0.5
        };
        return (lo - m, hi + m);
    }
    (lo, hi)
}

/// 範囲を目盛りの区切りに広げる
fn nice(r: (f64, f64)) -> (f64, f64, f64) {
    let st = tick_step(r.1 - r.0, 5);
    ((r.0 / st).floor() * st, (r.1 / st).ceil() * st, st)
}

const W: f64 = 640.0;
const H: f64 = 360.0;
const L: f64 = 64.0;
const R: f64 = 16.0;
const T: f64 = 30.0;
const B: f64 = 44.0;

/// 折れ線のグラフの SVG（凡例は下に並べる）
pub(crate) fn line_chart(c: &Chart) -> String {
    let xr = c
        .x_range
        .unwrap_or_else(|| range_of(c.series.iter().flat_map(|s| s.pts.iter().map(|p| p[0]))));
    let yr = c
        .y_range
        .unwrap_or_else(|| range_of(c.series.iter().flat_map(|s| s.pts.iter().map(|p| p[1]))));
    let (x0, x1, xs) = nice(xr);
    let (y0, y1, ys) = nice(yr);
    // 凡例の行
    let per_row = 3;
    let rows = c.series.len().div_ceil(per_row);
    let h = H + 18.0 * rows as f64;
    let (pw, ph) = (W - L - R, H - T - B);
    let px = |x: f64| L + (x - x0) / (x1 - x0) * pw;
    let py = |y: f64| T + (y1 - y) / (y1 - y0) * ph;
    let mut o = String::new();
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {h}" class="chart" font-family="sans-serif" font-size="12">"#
    );
    let _ = write!(o, r#"<rect width="{W}" height="{h}" fill="white"/>"#);
    let _ = write!(
        o,
        r#"<text x="{}" y="18" text-anchor="middle" font-size="14" font-weight="bold">{}</text>"#,
        W / 2.0,
        esc(&c.title)
    );
    // 格子と目盛り
    let mut g = String::new();
    let nx = ((x1 - x0) / xs).round() as i64;
    for i in 0..=nx {
        let v = x0 + i as f64 * xs;
        let x = px(v);
        let _ = write!(g, "M{x:.1} {T:.1}V{:.1}", T + ph);
        let _ = write!(
            o,
            r#"<text x="{x:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
            T + ph + 16.0,
            tick_text(v, xs)
        );
    }
    let ny = ((y1 - y0) / ys).round() as i64;
    for i in 0..=ny {
        let v = y0 + i as f64 * ys;
        let y = py(v);
        let _ = write!(g, "M{L:.1} {y:.1}H{:.1}", L + pw);
        let _ = write!(
            o,
            r#"<text x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
            L - 6.0,
            y + 4.0,
            tick_text(v, ys)
        );
    }
    let _ = write!(o, r##"<path d="{g}" stroke="#ddd" fill="none"/>"##);
    let _ = write!(
        o,
        r##"<rect x="{L}" y="{T}" width="{pw}" height="{ph}" fill="none" stroke="#333"/>"##
    );
    let _ = write!(
        o,
        r#"<text x="{:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
        L + pw / 2.0,
        T + ph + 34.0,
        esc(&c.x_label)
    );
    let _ = write!(
        o,
        r#"<text transform="translate(16 {:.1}) rotate(-90)" text-anchor="middle">{}</text>"#,
        T + ph / 2.0,
        esc(&c.y_label)
    );
    // 線（枠の外は切る）
    let _ = write!(
        o,
        r#"<clipPath id="c{}"><rect x="{L}" y="{T}" width="{pw}" height="{ph}"/></clipPath><g clip-path="url(#c{})">"#,
        clip_id(c),
        clip_id(c)
    );
    for s in &c.series {
        let mut d = String::new();
        let mut pen = false;
        for p in &s.pts {
            if !(p[0].is_finite() && p[1].is_finite()) {
                pen = false;
                continue;
            }
            let _ = write!(
                d,
                "{}{:.2} {:.2}",
                if pen { "L" } else { "M" },
                px(p[0]),
                py(p[1])
            );
            pen = true;
        }
        let dash = if s.dash {
            r#" stroke-dasharray="6 4""#
        } else {
            ""
        };
        let _ = write!(
            o,
            r#"<path d="{d}" stroke="{}" stroke-width="1.6" fill="none"{dash}/>"#,
            s.color.hex()
        );
    }
    o.push_str("</g>");
    // 凡例
    for (i, s) in c.series.iter().enumerate() {
        let (col, row) = (i % per_row, i / per_row);
        let x = L + col as f64 * (pw / per_row as f64);
        let y = H + 4.0 + 18.0 * row as f64;
        let dash = if s.dash {
            r#" stroke-dasharray="6 4""#
        } else {
            ""
        };
        let _ = write!(
            o,
            r#"<path d="M{x:.1} {y:.1}h24" stroke="{}" stroke-width="2"{dash}/><text x="{:.1}" y="{:.1}">{}</text>"#,
            s.color.hex(),
            x + 30.0,
            y + 4.0,
            esc(&s.name)
        );
    }
    o.push_str("</svg>");
    o
}

/// 図ごとの切り抜きの id（同じページに図が並ぶので題から作る）
fn clip_id(c: &Chart) -> String {
    c.title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
}

/// スポットの図の 1 枚（視野 1 つ）
pub(crate) struct SpotPanel {
    pub title: String,
    /// 波長ごとの点 (x, y)（主光線から、図の単位）と色
    pub waves: Vec<(Rgb, Vec<[f64; 2]>)>,
    /// 図の下の文（RMS 半径など）
    pub note: String,
}

/// スポットの図（視野を横に並べ、縦横同じ縮尺。scale は 1 枚の半幅）
pub(crate) fn spot_chart(title: &str, unit: &str, panels: &[SpotPanel], scale: f64) -> String {
    let n = panels.len().max(1);
    let per_row = n.min(4);
    let rows = n.div_ceil(per_row);
    let cell = 150.0;
    let gap = 14.0;
    let w = per_row as f64 * (cell + gap) + gap;
    let h = 30.0 + rows as f64 * (cell + 48.0) + 20.0;
    let mut o = String::new();
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" class="chart" font-family="sans-serif" font-size="11">"#
    );
    let _ = write!(o, r#"<rect width="{w}" height="{h}" fill="white"/>"#);
    let _ = write!(
        o,
        r#"<text x="{}" y="18" text-anchor="middle" font-size="14" font-weight="bold">{}</text>"#,
        w / 2.0,
        esc(title)
    );
    let s = if scale > 0.0 && scale.is_finite() {
        scale
    } else {
        1.0
    };
    for (i, p) in panels.iter().enumerate() {
        let (c, r) = (i % per_row, i / per_row);
        let x0 = gap + c as f64 * (cell + gap);
        let y0 = 30.0 + r as f64 * (cell + 48.0) + 14.0;
        let (cx, cy) = (x0 + cell / 2.0, y0 + cell / 2.0);
        let _ = write!(
            o,
            r##"<text x="{cx:.1}" y="{:.1}" text-anchor="middle">{}</text><rect x="{x0:.1}" y="{y0:.1}" width="{cell}" height="{cell}" fill="none" stroke="#333"/><path d="M{x0:.1} {cy:.1}h{cell}M{cx:.1} {y0:.1}v{cell}" stroke="#ddd"/>"##,
            y0 - 4.0,
            esc(&p.title)
        );
        for (col, pts) in &p.waves {
            let mut d = String::new();
            for q in pts {
                if !(q[0].is_finite() && q[1].is_finite()) || q[0].abs() > s || q[1].abs() > s {
                    continue;
                }
                let (x, y) = (cx + q[0] / s * cell / 2.0, cy - q[1] / s * cell / 2.0);
                let _ = write!(d, "M{x:.2} {y:.2}h0");
            }
            let _ = write!(
                o,
                r#"<path d="{d}" stroke="{}" stroke-width="2.2" stroke-linecap="round"/>"#,
                col.hex()
            );
        }
        let _ = write!(
            o,
            r#"<text x="{cx:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
            y0 + cell + 16.0,
            esc(&p.note)
        );
    }
    let _ = write!(
        o,
        r#"<text x="{}" y="{:.1}" text-anchor="middle">{}</text>"#,
        w / 2.0,
        h - 8.0,
        esc(&format!("±{} {unit}", tick_text(s, s / 100.0)))
    );
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round() {
        assert_eq!(tick_step(10.0, 5), 2.0);
        assert_eq!(tick_step(0.3, 5), 0.1);
        assert_eq!(tick_step(7.0, 5), 2.0);
        assert_eq!(tick_text(0.30000000000000004, 0.1), "0.3");
        assert_eq!(tick_text(-1e-17, 0.1), "0");
        assert_eq!(nice((0.03, 0.97)), (0.0, 1.0, 0.2));
    }

    #[test]
    fn chart_escapes_and_cuts_lines() {
        let c = Chart {
            title: "a<b".into(),
            x_label: "x".into(),
            y_label: "y".into(),
            series: vec![Series {
                name: "s&t".into(),
                color: Rgb(0, 0, 255),
                dash: true,
                pts: vec![[0.0, 0.0], [1.0, f64::NAN], [2.0, 1.0], [3.0, 2.0]],
            }],
            x_range: None,
            y_range: None,
        };
        let s = line_chart(&c);
        assert!(s.contains("a&lt;b") && s.contains("s&amp;t"));
        // NaN で線が切れて M が 2 つ
        let d = s.split("<path d=\"").nth(2).unwrap();
        let d = &d[..d.find('"').unwrap()];
        assert_eq!(d.matches('M').count(), 2, "{d}");
    }
}
