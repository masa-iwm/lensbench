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
/// 列の多い見方の全体の幅の目安（文字が縮まないよう、グラフ 1 枚の幅を列の数で狭める）
const ROW_W: f64 = 960.0;

/// 列の数 cols の見方のグラフ 1 枚の幅と高さ（1 列は W × H、2 列は 480、3 列から 360 で下げ止め。高さは幅の 3/4 まで）
fn cell(cols: usize) -> (f64, f64) {
    let w = (ROW_W / cols.max(1) as f64).clamp(360.0, W);
    (w, H.min(w * 0.75))
}
const L: f64 = 64.0;
const R: f64 = 16.0;
const T: f64 = 30.0;
const B: f64 = 44.0;
/// 文の 1 行の高さ
const LINE: f64 = 16.0;
/// 枠の外に残す線の幅（枠に乗る線が半分に切れない）
const CLIP_PAD: f64 = 1.5;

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
        Tone::Ink => Rgb(0, 0, 0),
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
        Stroke::DashDot => r#" stroke-dasharray="7 3 1.5 3""#,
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

/// 目盛りの位置（区切り st の倍数で lo〜hi の中）
fn tick_values(lo: f64, hi: f64, st: f64) -> Vec<f64> {
    let first = (lo / st - 1e-9).ceil();
    let n = ((hi - lo) / st).floor() as i64 + 2;
    (0..n.clamp(0, 200))
        .map(|i| (first + i as f64) * st)
        .filter(|v| *v <= hi + st * 1e-9)
        .collect()
}

/// 色の図の範囲の帯の幅（色の帯と値の文字）
const BAR_W: f64 = 64.0;

/// base64（PNG を data URI に埋める）
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                o.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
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
    (cw, ch): (f64, f64),
) -> (String, f64) {
    if !p.table.is_empty() {
        return table_svg(p, tr, title_row, cw);
    }
    let pts = || p.series.iter().flat_map(|s| s.points.iter());
    let bar_x = || {
        p.bars.iter().flat_map(|b| {
            b.bars
                .iter()
                .flat_map(move |q| [q[0] - b.width / 2.0, q[0] + b.width / 2.0])
        })
    };
    let bar_y = || {
        p.bars
            .iter()
            .flat_map(|b| b.bars.iter().flat_map(|q| [0.0, q[1]]))
    };
    let vx = p.rules.iter().filter(|r| r.vertical).map(|r| r.at);
    let hy = p.rules.iter().filter(|r| !r.vertical).map(|r| r.at);
    let im = p.image.as_ref().filter(|i| i.has_values());
    let ((x0, x1, xs), (y0, y1, ys)) = match im {
        // 色の図は図の範囲そのもの（区切りに広げない）
        Some(i) => {
            let [a, b, c, d] = i.extent;
            ((a, b, tick_step(b - a, 5)), (c, d, tick_step(d - c, 5)))
        }
        None => (
            axis_range(&p.x, pts().map(|q| q[0]).chain(vx).chain(bar_x())),
            axis_range(&p.y, pts().map(|q| q[1]).chain(hy).chain(bar_y())),
        ),
    };
    let top = if title_row { T + LINE } else { T };
    let legend: Vec<(Tone, Stroke, bool, String)> = if legend && p.legend {
        p.series
            .iter()
            .filter(|s| s.legend && !s.segments().is_empty())
            .map(|s| (s.tone, s.stroke, s.dots, s.name.localize(tr)))
            .chain(
                p.bars
                    .iter()
                    .map(|b| (b.tone, Stroke::Solid, true, b.name.localize(tr))),
            )
            .collect()
    } else {
        Vec::new()
    };
    let per_row = 3;
    let rows = legend.len().div_ceil(per_row);
    let right = if im.is_some() { R + BAR_W } else { R };
    let (mut pw, mut ph) = (cw - L - right, ch - T - B);
    // 縦横の縮尺をそろえる: 枠を図の縦横比に縮める
    if p.equal && x1 > x0 && y1 > y0 {
        let k = (pw / (x1 - x0)).min(ph / (y1 - y0));
        pw = k * (x1 - x0);
        ph = k * (y1 - y0);
    }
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
    // 格子と目盛り（名前の目盛りがあればその位置だけ）
    let mut g = String::new();
    let xt: Vec<(f64, String)> = if p.x.ticks.is_empty() {
        tick_values(x0, x1, xs)
            .into_iter()
            .map(|v| (v, tick_text(v, xs)))
            .collect()
    } else {
        p.x.ticks
            .iter()
            .filter(|t| t.at >= x0 && t.at <= x1)
            .map(|t| (t.at, t.label.localize(tr)))
            .collect()
    };
    for (v, t) in xt {
        let x = px(v);
        let _ = write!(g, "M{x:.1} {top:.1}V{:.1}", top + ph);
        let _ = write!(
            o,
            r#"<text x="{x:.1}" y="{:.1}" text-anchor="middle">{}</text>"#,
            top + ph + 16.0,
            esc(&t)
        );
    }
    for v in tick_values(y0, y1, ys) {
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
    if im.is_none() {
        let _ = write!(o, r##"<path d="{g}" stroke="#ddd" fill="none"/>"##);
    }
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
    // 枠を先に描き、中身はその上に（軸の端にちょうど乗る線が枠に隠れない）。枠の外は線の太さの分だけ残して切る
    let frame = format!(
        r##"<rect x="{L}" y="{top}" width="{pw:.1}" height="{ph:.1}" fill="none" stroke="#333"/>"##
    );
    if im.is_none() {
        o.push_str(&frame);
    }
    let _ = write!(
        o,
        r#"<clipPath id="lbc{id}"><rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"/></clipPath><g clip-path="url(#lbc{id})">"#,
        L - CLIP_PAD,
        top - CLIP_PAD,
        pw + 2.0 * CLIP_PAD,
        ph + 2.0 * CLIP_PAD
    );
    if let Some(i) = im {
        let [lo, hi] = i.range;
        if let Ok(png) = lensbench_export::image::png_rgba(i.w, i.h, &i.pixels(lo, hi)) {
            let _ = write!(
                o,
                r#"<image x="{L}" y="{top}" width="{pw:.1}" height="{ph:.1}" preserveAspectRatio="none" style="image-rendering:pixelated" href="data:image/png;base64,{}"/>"#,
                base64(&png)
            );
        }
    }
    for b in &p.bars {
        let c = tone_rgb(b.tone, waves).hex();
        for q in b
            .bars
            .iter()
            .filter(|q| q[0].is_finite() && q[1].is_finite())
        {
            let (xa, xb) = (px(q[0] - b.width / 2.0), px(q[0] + b.width / 2.0));
            let (ya, yb) = (py(q[1].max(0.0)), py(q[1].min(0.0)));
            let _ = write!(
                o,
                r#"<rect x="{xa:.2}" y="{ya:.2}" width="{:.2}" height="{:.2}" fill="{c}"/>"#,
                (xb - xa).max(0.5),
                yb - ya
            );
        }
    }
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
        let c = tone_rgb(s.tone, waves).hex();
        if s.dots {
            let segs = s.segments();
            let n: usize = segs.iter().map(Vec::len).sum();
            // 点の雲（フットプリントなど）は小さく
            let r = if n > 50 { 1.2 } else { 3.5 };
            // 比べる相手の点は白抜き
            let paint = if s.layer == lensbench_analysis::figure::Layer::Other {
                format!(r#"fill="none" stroke="{c}" stroke-width="0.8""#)
            } else {
                format!(r#"fill="{c}""#)
            };
            for q in segs.iter().flatten() {
                let _ = write!(
                    o,
                    r#"<circle cx="{:.2}" cy="{:.2}" r="{r}" {paint}/>"#,
                    px(q[0]),
                    py(q[1])
                );
            }
            continue;
        }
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
            r#"<path d="{d}" stroke="{c}" stroke-width="1.6" fill="none"{}/>"#,
            dash(s.stroke)
        );
    }
    o.push_str("</g>");
    // 色の図は図の上に枠
    if im.is_some() {
        o.push_str(&frame);
    }
    // 色の帯と上下の値・値の名前
    if let Some(i) = im {
        let [lo, hi] = i.range;
        let bx = L + pw + 14.0;
        let n = 32;
        for k in 0..n {
            let t0 = k as f64 / n as f64;
            let [r, g, b] = i.colors.rgb(t0 + 0.5 / n as f64);
            let _ = write!(
                o,
                r#"<rect x="{bx:.1}" y="{:.2}" width="12" height="{:.2}" fill="{}"/>"#,
                top + ph * (1.0 - t0 - 1.0 / n as f64),
                ph / n as f64 + 0.3,
                Rgb(r, g, b).hex()
            );
        }
        let _ = write!(
            o,
            r##"<rect x="{bx:.1}" y="{top}" width="12" height="{ph:.1}" fill="none" stroke="#333" stroke-width="0.5"/><text x="{:.1}" y="{:.1}">{}</text><text x="{:.1}" y="{:.1}">{}</text><text transform="translate({:.1} {:.1}) rotate(-90)" text-anchor="middle">{}</text>"##,
            bx + 16.0,
            top + 9.0,
            esc(&sig_text(hi)),
            bx + 16.0,
            top + ph,
            esc(&sig_text(lo)),
            bx + 56.0,
            top + ph / 2.0,
            esc(&i.value.localize(tr))
        );
    }
    // 系列の凡例（グラフの下）
    for (i, (tone, stroke, swatch, name)) in legend.iter().enumerate() {
        let (col, row) = (i % per_row, i / per_row);
        let x = L + col as f64 * (pw.max(cw - L - R) / per_row as f64);
        let y = top + ph + B + 4.0 + 18.0 * row as f64;
        let c = tone_rgb(*tone, waves).hex();
        if *swatch {
            let _ = write!(
                o,
                r#"<rect x="{:.1}" y="{:.1}" width="10" height="10" rx="2" fill="{c}"/>"#,
                x + 7.0,
                y - 5.0
            );
        } else {
            let _ = write!(
                o,
                r#"<path d="M{x:.1} {y:.1}h24" stroke="{c}" stroke-width="2"{}/>"#,
                dash(*stroke)
            );
        }
        let _ = write!(
            o,
            r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
            x + 30.0,
            y + 4.0,
            esc(name)
        );
    }
    (o, h)
}

/// 色の帯の値の文字（有効数字 3 桁）
/// 表のパネル: 名前（左）と値（右寄せ）の行。縞で行を分ける
fn table_svg(p: &Panel, tr: &dyn Fn(&str) -> String, title_row: bool, cw: f64) -> (String, f64) {
    const ROW: f64 = 18.0;
    let mut o = String::new();
    let mut y = if title_row { T } else { 8.0 };
    if let Some(t) = &p.title {
        let _ = write!(
            o,
            r#"<text x="{L}" y="{:.1}" font-weight="bold">{}</text>"#,
            y - 10.0,
            esc(&t.localize(tr))
        );
    }
    // 値の列（値と、比べる相手の値・差など）は右の 6 割に等しく並べる（右寄せ）
    let ncol = 1 + p.table.iter().map(|r| r.more.len()).max().unwrap_or(0);
    let w = cw - L - R;
    let right = |j: usize| L + 0.4 * w + (j + 1) as f64 * 0.6 * w / ncol as f64 - 6.0;
    let row = |o: &mut String, y: f64, cells: Vec<String>, bold: bool| {
        let fw = if bold { r#" font-weight="bold""# } else { "" };
        for (j, c) in cells.iter().enumerate() {
            let (x, anchor) = if j == 0 {
                (L + 6.0, "")
            } else {
                (right(j - 1), r#" text-anchor="end""#)
            };
            let _ = write!(
                o,
                r#"<text x="{x:.1}" y="{:.1}"{anchor}{fw}>{}</text>"#,
                y + ROW - 5.0,
                esc(c)
            );
        }
    };
    if !p.head.is_empty() {
        row(
            &mut o,
            y,
            p.head.iter().map(|t| t.localize(tr)).collect(),
            true,
        );
        y += ROW;
    }
    for (i, r) in p.table.iter().enumerate() {
        if i % 2 == 0 {
            let _ = write!(
                o,
                r##"<rect x="{L}" y="{y:.1}" width="{:.1}" height="{ROW}" fill="#f2f4f7"/>"##,
                w
            );
        }
        let cells = [&r.label, &r.value]
            .into_iter()
            .chain(&r.more)
            .map(|t| t.localize(tr))
            .collect();
        row(&mut o, y, cells, false);
        y += ROW;
    }
    (o, y + 8.0)
}

fn sig_text(v: f64) -> String {
    if v != 0.0 && v.is_finite() && (v.abs() < 1e-3 || v.abs() >= 1e5) {
        format!("{v:.2e}")
    } else {
        lensbench_analysis::figure::sig(v, 3)
    }
}

/// 文を幅 w [px] で折り返す（全角は 1 字 12、半角は 6.5 の目安。空白で切れなければ字で切る）
fn wrap(s: &str, w: f64) -> Vec<String> {
    let cw = |c: char| if c.is_ascii() { 6.5 } else { 12.0 };
    let mut out = Vec::new();
    let (mut line, mut lw) = (String::new(), 0.0);
    for c in s.chars() {
        if lw + cw(c) > w && !line.is_empty() {
            // 空白の所まで戻して切る
            let cut = if c == ' ' {
                None
            } else {
                line.rfind(' ').filter(|&i| i > 0)
            };
            let rest = match cut {
                Some(i) => {
                    let r = line[i + 1..].to_string();
                    line.truncate(i);
                    r
                }
                None => String::new(),
            };
            out.push(std::mem::take(&mut line));
            lw = rest.chars().map(cw).sum();
            line = rest;
            if c == ' ' && line.is_empty() {
                continue;
            }
        }
        line.push(c);
        lw += cw(c);
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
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
    let w = f
        .views
        .iter()
        .map(|v| {
            let c = v.columns.max(1).min(v.panels.len().max(1));
            cell(c).0 * c as f64
        })
        .fold(W, f64::max);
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
            for l in wrap(l, w - L - R) {
                text(&mut o, &mut y, &l, false);
            }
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
            for l in wrap(&n.localize(tr), w - L - R) {
                text(&mut o, &mut y, &l, false);
            }
        }
        let cols = v.columns.max(1);
        let size = cell(cols.min(v.panels.len().max(1)));
        for row in v.panels.chunks(cols) {
            let mut rh: f64 = 0.0;
            let title_row = row.iter().any(|p| p.title.is_some());
            for (c, p) in row.iter().enumerate() {
                let (body, h) =
                    panel_svg(p, &f.wavelengths, tr, id, title_row, v.key.is_empty(), size);
                id += 1;
                let _ = write!(
                    o,
                    r#"<g transform="translate({:.1} {y:.1})">{body}</g>"#,
                    c as f64 * size.0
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
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h:.0}" viewBox="0 0 {w} {h:.1}" class="chart" font-family="sans-serif" font-size="12"><rect width="{w}" height="{h:.1}" fill="white"/>{o}</svg>"#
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
    fn columns_narrow_the_graphs_and_lines_sit_on_the_frame() {
        use lensbench_analysis::figure::{Series, Text, View};
        assert_eq!(cell(1), (W, H));
        assert_eq!(cell(2), (480.0, 360.0));
        assert_eq!(cell(4), (360.0, 270.0));
        // 値が軸の端にちょうど乗る線（けられの割合が全部 1）
        let mut p = Panel::new(
            Axis::new(Text::raw("x")),
            Axis::new(Text::raw("y")).range(0.0, 1.0),
        );
        p.series.push(Series::xy(
            Text::raw("a"),
            Tone::Index(1),
            &[0.0, 1.0],
            &[1.0, 1.0],
        ));
        let one = |cols: usize, n: usize| Figure {
            title: Text::raw("t"),
            notes: vec![],
            views: vec![View {
                columns: cols,
                panels: vec![p.clone(); n],
                ..Default::default()
            }],
            wavelengths: vec![],
            fields: vec![],
        };
        let s = figure_svg(&one(2, 4), &|k| k.to_string());
        assert!(s.contains(r#"width="960""#), "{s}");
        // 枠は線より先に描き（線が上）、切り抜きは枠より少し広い
        let frame = s.find(r##"fill="none" stroke="#333""##).unwrap();
        let line = s.find(r#"stroke-width="1.6""#).unwrap();
        assert!(frame < line);
        assert!(s.contains(&format!(r#"<rect x="{:.1}""#, L - CLIP_PAD)));
        // 1 列は 640
        let s = figure_svg(&one(1, 1), &|k| k.to_string());
        assert!(s.contains(r#"width="640""#), "{s}");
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

    #[test]
    fn images_bars_and_named_ticks() {
        use lensbench_analysis::figure::{Bars, Colormap, Image, Text, Tick, View};
        let im = Image::from_rows(&[0.0, 1.0], &[0.0, 1.0], &[vec![0.0, 1.0], vec![2.0, 3.0]])
            .unwrap()
            .auto(Colormap::Viridis, Text::raw("v"));
        let p = Panel::image(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")), im);
        let mut b = Panel::new(
            Axis::new(Text::raw("s")).ticks(vec![Tick {
                at: 1.0,
                label: Text::raw("Sum&"),
            }]),
            Axis::new(Text::raw("v")),
        );
        b.bars.push(Bars {
            name: Text::raw("A"),
            tone: Tone::Index(0),
            bars: vec![[1.0, -2.0]],
            width: 0.5,
            labels: vec![],
        });
        let f = Figure {
            title: Text::raw("t"),
            views: vec![View::single(p), View::single(b)],
            ..Default::default()
        };
        let s = figure_svg(&f, &|k| k.to_string());
        assert!(s.contains("data:image/png;base64,iVBORw0KGgo"), "{s}");
        // 縦横の縮尺をそろえた枠（正方形）
        assert!(s.contains(r#"width="286.0" height="286.0""#), "{s}");
        assert!(s.contains("Sum&amp;"));
        assert!(s.contains("<rect x=") && s.contains(r##"fill="#"##));
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(sig_text(2.38e-6), "2.38e-6");
        assert_eq!(wrap("aaaa bbbb cccc", 60.0), ["aaaa bbbb", "cccc"]);
        assert_eq!(wrap("aaaa bbbb cccc", 40.0), ["aaaa", "bbbb", "cccc"]);
    }
}
