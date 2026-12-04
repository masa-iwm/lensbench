//! レポートの図（SVG）: 折れ線のグラフとスポットの点の図。印刷で PDF にできるよう、文字と線だけの素の SVG
//!
//! 座標は SVG の px（viewBox）。ページの幅に合わせて CSS で伸び縮みする

use std::fmt::Write as _;

use lensbench_analysis::figure::{Axis, Figure, Key, Panel, Stroke, Tone};
use lensbench_export::{palette, Rgb};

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
    // 区切りちょうどの値（1.0000000001 など）で一区切り広げない
    (
        ((r.0 / st) + 1e-9).floor() * st,
        ((r.1 / st) - 1e-9).ceil() * st,
        st,
    )
}

const W: f64 = 640.0;
const H: f64 = 360.0;
const L: f64 = 64.0;
const R: f64 = 16.0;
const T: f64 = 30.0;
const B: f64 = 44.0;
/// 文の 1 行の高さ
const LINE: f64 = 16.0;

/// 色の意味（[`Tone`]）の色。白い紙の上で見える濃さ
fn tone_rgb(t: Tone, waves: &[f64]) -> Rgb {
    match t {
        Tone::Field(n) => palette(n.saturating_sub(1)),
        Tone::Wave(n) => match n.checked_sub(1).and_then(|i| waves.get(i)) {
            Some(&u) => wave_rgb(u),
            None => palette(n.saturating_sub(1)),
        },
        Tone::Index(i) => palette(i),
        Tone::Ref => Rgb(140, 140, 140),
    }
}

/// 波長 [µm] の色（青 0.45 → 赤 0.68、範囲の外は端の色。GUI と同じ並びで紙の上の濃さ）
fn wave_rgb(um: f64) -> Rgb {
    let t = ((um - 0.45) / (0.68 - 0.45)).clamp(0.0, 1.0);
    let st = [
        (30.0, 80.0, 220.0),
        (20.0, 150.0, 60.0),
        (215.0, 150.0, 0.0),
        (215.0, 30.0, 30.0),
    ];
    let x = t * 3.0;
    let i = (x.floor() as usize).min(2);
    let f = x - i as f64;
    let m = |a: f64, b: f64| (a + (b - a) * f).round() as u8;
    let (a, b) = (st[i], st[i + 1]);
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// 線の種類の SVG の属性
fn dash(s: Stroke) -> &'static str {
    match s {
        Stroke::Solid => "",
        Stroke::Dashed => r#" stroke-dasharray="6 4""#,
        Stroke::Dotted => r#" stroke-dasharray="1.5 3""#,
    }
}

/// 軸の範囲（決まった範囲、なければ点と include から、目盛りの区切りに広げる）
fn axis_range(a: &Axis, v: impl Iterator<Item = f64>) -> (f64, f64, f64) {
    if let Some([lo, hi]) = a.range {
        if hi > lo {
            return (lo, hi, tick_step(hi - lo, 5));
        }
    }
    nice(range_of(v.chain(a.include.iter().copied())))
}

/// グラフ 1 枚の SVG の中身（左上が原点、幅 W）と高さ。id は切り抜きの名前（同じ SVG の中で重ならないもの）
/// title_row は見出しの行を空けるか（同じ行のグラフのどれかに見出しがあればそろえる）、legend は系列の凡例を出すか
fn panel_svg(
    p: &Panel,
    waves: &[f64],
    tr: &dyn Fn(&str) -> String,
    id: usize,
    title_row: bool,
    legend: bool,
) -> (String, f64) {
    let pts = || p.series.iter().flat_map(|s| s.points.iter());
    let vx = p.rules.iter().filter(|r| r.vertical).map(|r| r.at);
    let hy = p.rules.iter().filter(|r| !r.vertical).map(|r| r.at);
    let (x0, x1, xs) = axis_range(&p.x, pts().map(|q| q[0]).chain(vx));
    let (y0, y1, ys) = axis_range(&p.y, pts().map(|q| q[1]).chain(hy));
    let top = if title_row { T + LINE } else { T };
    let legend: Vec<_> = if legend && p.legend {
        p.series
            .iter()
            .filter(|s| s.legend && !s.segments().is_empty())
            .collect()
    } else {
        Vec::new()
    };
    let per_row = 3;
    let rows = legend.len().div_ceil(per_row);
    let (pw, ph) = (W - L - R, H - T - B);
    let h = top + ph + B + 18.0 * rows as f64;
    let px = |x: f64| L + (x - x0) / (x1 - x0) * pw;
    let py = |y: f64| top + (y1 - y) / (y1 - y0) * ph;
    let mut o = String::new();
    if let Some(t) = &p.title {
        let _ = write!(
            o,
            r#"<text x="{L}" y="{:.1}" font-weight="bold">{}</text>"#,
            top - 10.0,
            esc(&t.localize(tr))
        );
    }
    // 格子と目盛り
    let mut g = String::new();
    let nx = ((x1 - x0) / xs).round() as i64;
    for i in 0..=nx {
        let v = x0 + i as f64 * xs;
        let x = px(v);
        let _ = write!(g, "M{x:.1} {top:.1}V{:.1}", top + ph);
        let _ = write!(
            o,
            r#"<text x="{x:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
            top + ph + 16.0,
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
        r##"<rect x="{L}" y="{top}" width="{pw}" height="{ph}" fill="none" stroke="#333"/>"##
    );
    let _ = write!(
        o,
        r#"<text x="{:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
        L + pw / 2.0,
        top + ph + 34.0,
        esc(&p.x.label.localize(tr))
    );
    let _ = write!(
        o,
        r#"<text transform="translate(16 {:.1}) rotate(-90)" text-anchor="middle">{}</text>"#,
        top + ph / 2.0,
        esc(&p.y.label.localize(tr))
    );
    // 線（枠の外は切る）
    let _ = write!(
        o,
        r#"<clipPath id="lbc{id}"><rect x="{L}" y="{top}" width="{pw}" height="{ph}"/></clipPath><g clip-path="url(#lbc{id})">"#
    );
    for r in &p.rules {
        let d = if r.vertical {
            format!("M{:.2} {top:.1}V{:.1}", px(r.at), top + ph)
        } else {
            format!("M{L:.1} {:.2}H{:.1}", py(r.at), L + pw)
        };
        let _ = write!(
            o,
            r#"<path d="{d}" stroke="{}" stroke-width="0.8" fill="none"{}/>"#,
            tone_rgb(r.tone, waves).hex(),
            dash(r.stroke)
        );
    }
    for s in &p.series {
        let mut d = String::new();
        for seg in s.segments() {
            for (k, q) in seg.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{:.2} {:.2}",
                    if k == 0 { "M" } else { "L" },
                    px(q[0]),
                    py(q[1])
                );
            }
        }
        if d.is_empty() {
            continue;
        }
        let _ = write!(
            o,
            r#"<path d="{d}" stroke="{}" stroke-width="1.6" fill="none"{}/>"#,
            tone_rgb(s.tone, waves).hex(),
            dash(s.stroke)
        );
    }
    o.push_str("</g>");
    // 系列の凡例（グラフの下）
    for (i, s) in legend.iter().enumerate() {
        let (col, row) = (i % per_row, i / per_row);
        let x = L + col as f64 * (pw / per_row as f64);
        let y = top + ph + B + 4.0 + 18.0 * row as f64;
        let _ = write!(
            o,
            r#"<path d="M{x:.1} {y:.1}h24" stroke="{}" stroke-width="2"{}/><text x="{:.1}" y="{:.1}">{}</text>"#,
            tone_rgb(s.tone, waves).hex(),
            dash(s.stroke),
            x + 30.0,
            y + 4.0,
            esc(&s.name.localize(tr))
        );
    }
    (o, h)
}

/// 図の外の凡例（[`View::key`]）の SVG の中身と高さ。幅 w に折り返して並べる
fn key_svg(key: &[Key], waves: &[f64], tr: &dyn Fn(&str) -> String, w: f64) -> (String, f64) {
    let mut o = String::new();
    let (mut x, mut y) = (L, 12.0);
    for k in key {
        let label = k.label.localize(tr);
        // 文字の幅の目安（全角は 1 字 12、半角は 7）
        let tw: f64 = label
            .chars()
            .map(|c| if c.is_ascii() { 7.0 } else { 12.0 })
            .sum();
        let iw = 30.0 + tw + 18.0;
        if x + iw > w - R && x > L {
            x = L;
            y += 18.0;
        }
        let col = k
            .tone
            .map(|t| tone_rgb(t, waves).hex())
            .unwrap_or_else(|| "#666".into());
        match k.stroke {
            Some(s) => {
                let _ = write!(
                    o,
                    r#"<path d="M{x:.1} {y:.1}h24" stroke="{col}" stroke-width="2"{}/>"#,
                    dash(s)
                );
            }
            None => {
                let _ = write!(
                    o,
                    r#"<rect x="{:.1}" y="{:.1}" width="10" height="10" rx="2" fill="{col}"/>"#,
                    x + 7.0,
                    y - 5.0
                );
            }
        }
        let _ = write!(
            o,
            r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
            x + 30.0,
            y + 4.0,
            esc(&label)
        );
        x += iw;
    }
    (o, if key.is_empty() { 0.0 } else { y + 12.0 })
}

/// 図の記述（[`Figure`]）の SVG。見方は全部を縦に並べ、グラフは見方の列の数で並べる。文字は tr で訳す
pub fn figure_svg(f: &Figure, tr: &dyn Fn(&str) -> String) -> String {
    let cols_max = f.views.iter().map(|v| v.columns.max(1)).max().unwrap_or(1);
    let w = W * cols_max as f64;
    let mut o = String::new();
    let mut y = 0.0;
    let text = |o: &mut String, y: &mut f64, s: &str, bold: bool| {
        *y += LINE + if bold { 4.0 } else { 0.0 };
        let _ = write!(
            o,
            r#"<text x="{}" y="{:.1}"{}>{}</text>"#,
            if bold { w / 2.0 } else { L },
            *y - 4.0,
            if bold {
                r#" text-anchor="middle" font-size="14" font-weight="bold""#
            } else {
                ""
            },
            esc(s)
        );
    };
    text(&mut o, &mut y, &f.title.localize(tr), true);
    for n in &f.notes {
        for l in n.localize(tr).lines() {
            text(&mut o, &mut y, l, false);
        }
    }
    let mut id = 0;
    for v in &f.views {
        if f.views.len() > 1 {
            y += 6.0;
            let _ = write!(
                o,
                r#"<text x="{L}" y="{:.1}" font-size="13" font-weight="bold">{}</text>"#,
                y + LINE - 4.0,
                esc(&v.label.localize(tr))
            );
            y += LINE;
        }
        for n in &v.notes {
            text(&mut o, &mut y, &n.localize(tr), false);
        }
        let cols = v.columns.max(1);
        for row in v.panels.chunks(cols) {
            let mut rh: f64 = 0.0;
            let title_row = row.iter().any(|p| p.title.is_some());
            for (c, p) in row.iter().enumerate() {
                let (body, h) = panel_svg(p, &f.wavelengths, tr, id, title_row, v.key.is_empty());
                id += 1;
                let _ = write!(
                    o,
                    r#"<g transform="translate({:.1} {y:.1})">{body}</g>"#,
                    c as f64 * W
                );
                rh = rh.max(h);
            }
            y += rh;
        }
        let (body, h) = key_svg(&v.key, &f.wavelengths, tr, w);
        if h > 0.0 {
            let _ = write!(o, r#"<g transform="translate(0 {y:.1})">{body}</g>"#);
            y += h + 4.0;
        }
    }
    let h = y + 8.0;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h:.1}" class="chart" font-family="sans-serif" font-size="12"><rect width="{w}" height="{h:.1}" fill="white"/>{o}</svg>"#
    )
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
    fn figure_escapes_and_cuts_lines() {
        use lensbench_analysis::figure::{Series, Text, View};
        let mut p = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
        p.series.push(
            Series::xy(
                Text::raw("s&t"),
                Tone::Field(1),
                &[0.0, 1.0, 2.0, 3.0],
                &[0.0, f64::NAN, 1.0, 2.0],
            )
            .stroke(Stroke::Dashed),
        );
        let f = Figure {
            title: Text::raw("a<b"),
            views: vec![View::single(p)],
            ..Default::default()
        };
        let s = figure_svg(&f, &|k| k.to_string());
        assert!(s.contains("a&lt;b") && s.contains("s&amp;t"), "{s}");
        // NaN で線が切れて M が 2 つ（線は破線）
        let line = s
            .split("<path d=\"")
            .find(|p| p.contains("stroke-dasharray=\"6 4\"") && p.contains('L'))
            .unwrap();
        let d = &line[..line.find('"').unwrap()];
        assert_eq!(d.matches('M').count(), 2, "{d}");
    }
}
