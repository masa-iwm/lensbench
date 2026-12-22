//! 塗る形の並び [`Prim`] を SVG に書く（レポート・CLI の図）。紙は白で、半透明の色は白の上に塗った色にする。
//! 字の幅は [`measure`] の見積り（SVG を開く側のフォントは分からない）

use std::fmt::Write as _;

use crate::color::Rgba;
use crate::geom::{v2, Align, Rect2, V2};
use crate::prim::{Font, Prim, Text};

/// 文字の XML の逃がし
pub fn esc(s: &str) -> String {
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

/// 字の大きさの見積り（sans-serif。字の大きさを 1 とした幅で、全角は 1、半角は字の形ごと）
pub fn measure(t: &str, f: Font) -> V2 {
    let (size, mono) = match f {
        Font::Prop(s) => (s, false),
        Font::Mono(s) => (s, true),
    };
    let width = |c: char| match c {
        _ if (c as u32) >= 0x2E80 => 1.0,
        _ if mono => 0.6,
        'i' | 'j' | 'l' | '\'' | '|' => 0.24,
        ' ' | 'f' | 't' | 'I' | '.' | ',' | ':' | ';' | '!' | '/' | '(' | ')' | '[' | ']' | '·' => {
            0.32
        }
        'r' | '-' | '"' => 0.38,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.88,
        '+' | '=' | '<' | '>' | '±' | '−' | '×' | '…' | 'A'..='Z' => 0.7,
        _ => 0.56,
    };
    v2(t.chars().map(width).sum::<f32>() * size, size * 1.25)
}

/// 白い紙の上の色
fn paper(c: Rgba) -> String {
    let [r, g, b, a] = c.0;
    let on = |x: u8| x.saturating_add(255 - a);
    format!("#{:02x}{:02x}{:02x}", on(r), on(g), on(b))
}

/// 座標の字（0.01 px まで。末尾の 0 は書かない）
fn num(x: f32) -> String {
    let t = format!("{x:.2}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0" } else { t }.to_owned()
}

fn line(d: &mut String, pts: &[V2]) {
    for (k, p) in pts.iter().enumerate() {
        let op = if k == 0 { 'M' } else { 'L' };
        let _ = write!(d, "{op}{} {}", num(p.x), num(p.y));
    }
}

fn rect(d: &mut String, r: &Rect2) {
    let (w, h) = (num(r.width()), num(r.height()));
    let _ = write!(d, "M{} {}h{w}v{h}h-{w}z", num(r.left()), num(r.top()));
}

fn stroked(c: Rgba, w: f32, more: &str) -> String {
    format!(
        r#"fill="none" stroke="{}" stroke-width="{}"{more}"#,
        paper(c),
        num(w)
    )
}

fn text(o: &mut String, t: &Text) {
    let (Font::Prop(size) | Font::Mono(size)) = t.font;
    let anchor = match t.align[0] {
        Align::Min => "",
        Align::Center => r#" text-anchor="middle""#,
        Align::Max => r#" text-anchor="end""#,
    };
    // 基線の位置（字の箱の高さは measure と同じ）
    let y = t.pos.y
        + size
            * match t.align[1] {
                Align::Min => 0.98,
                Align::Center => 0.36,
                Align::Max => -0.27,
            };
    let family = match t.font {
        Font::Mono(_) => r#" font-family="monospace""#,
        Font::Prop(_) => "",
    };
    let _ = write!(
        o,
        r#"<text x="{}" y="{}" font-size="{}" fill="{}"{anchor}{family}>{}</text>"#,
        num(t.pos.x),
        num(y),
        num(size),
        paper(t.color),
        esc(&t.text)
    );
}

/// 塗る形の並びの SVG の中身（順番どおり）。見せ方が同じ形の続きは 1 つの path にまとめる
pub fn write(prims: &[Prim]) -> String {
    let mut o = String::new();
    // 書きかけの path の見せ方と線
    let (mut look, mut d) = (String::new(), String::new());
    let flush = |o: &mut String, look: &str, d: &mut String| {
        if !d.is_empty() {
            let _ = write!(o, r#"<path d="{d}" {look}/>"#);
            d.clear();
        }
    };
    for p in prims {
        let mut part = String::new();
        let l = match p {
            Prim::Seg(s, c, w) => {
                line(&mut part, s);
                stroked(*c, *w, "")
            }
            Prim::Line(s, c, w) => {
                line(&mut part, s);
                stroked(*c, *w, "")
            }
            Prim::Dashed(s, c, w, on, off) => {
                line(&mut part, s);
                let dash = format!(r#" stroke-dasharray="{} {}""#, num(*on), num(*off));
                stroked(*c, *w, &dash)
            }
            Prim::Convex(s, fill, edge, w) | Prim::Body(s, _, fill, edge, w) => {
                line(&mut part, s);
                part.push('z');
                let edge = match *w > 0.0 {
                    true => format!(r#" stroke="{}" stroke-width="{}""#, paper(*edge), num(*w)),
                    false => String::new(),
                };
                format!(r#"fill="{}"{edge}"#, paper(*fill))
            }
            Prim::Ring(c, r, col, w) => {
                let (x, d) = (num(c.x - r), num(2.0 * r));
                let r = num(*r);
                let _ = write!(
                    part,
                    "M{x} {}a{r} {r} 0 1 0 {d} 0a{r} {r} 0 1 0 -{d} 0",
                    num(c.y)
                );
                stroked(*col, *w, "")
            }
            // 長さ 0 の線の丸い端
            Prim::Dot(c, r, col) => {
                let _ = write!(part, "M{} {}h0", num(c.x), num(c.y));
                stroked(*col, 2.0 * r, r#" stroke-linecap="round""#)
            }
            Prim::Fill(r, c) => {
                rect(&mut part, r);
                format!(r#"fill="{}""#, paper(*c))
            }
            Prim::Text(t) => {
                flush(&mut o, &look, &mut d);
                text(&mut o, t);
                continue;
            }
        };
        if l != look {
            flush(&mut o, &look, &mut d);
            look = l;
        }
        d.push_str(&part);
    }
    flush(&mut o, &look, &mut d);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_of_one_look_are_one_path() {
        let red = Rgba::rgb(255, 0, 0);
        let s = write(&[
            Prim::Seg([v2(0.0, 0.0), v2(10.0, 0.5)], red, 1.0),
            Prim::Seg([v2(0.0, 5.0), v2(10.0, 5.0)], red, 1.0),
            Prim::Fill(Rect2::from_min_size(v2(1.0, 2.0), v2(3.0, 4.0)), red),
        ]);
        assert_eq!(
            s,
            r##"<path d="M0 0L10 0.5M0 5L10 5" fill="none" stroke="#ff0000" stroke-width="1"/><path d="M1 2h3v4h-3z" fill="#ff0000"/>"##
        );
    }

    #[test]
    fn half_transparent_colors_are_mixed_with_the_paper() {
        assert_eq!(paper(Rgba::rgb(0, 0, 0).fade(0.5)), "#7f7f7f");
        assert_eq!(paper(Rgba::rgb(10, 20, 30)), "#0a141e");
    }

    #[test]
    fn text_is_escaped_and_aligned() {
        let s = write(&[Prim::Text(Text {
            pos: v2(5.0, 10.0),
            align: [Align::Max, Align::Center],
            text: "a<b & c".into(),
            font: Font::Prop(10.0),
            color: Rgba::rgb(0, 0, 0),
        })]);
        assert_eq!(
            s,
            r##"<text x="5" y="13.6" font-size="10" fill="#000000" text-anchor="end">a&lt;b &amp; c</text>"##
        );
        let w = |t| measure(t, Font::Prop(10.0)).x;
        assert!(w("視野") == 20.0 && w("ill") < w("mmm"));
    }
}
