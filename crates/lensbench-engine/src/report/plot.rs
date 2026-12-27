//! レポートと CLI の `--plot` の図（SVG）。画面の図と同じ描き手（[`lensbench_draw::plot`]）で描き、見方を全部並べる。
//! 印刷で PDF にできるよう、文字と線だけの素の SVG（色の図の画素だけ PNG）
//!
//! 座標は SVG の px（viewBox）。ページの幅に合わせて CSS で伸び縮みする

use std::fmt::Write as _;

use lensbench_analysis::figure::{Figure, Tone, View};
use lensbench_draw::color::Rgba;
use lensbench_draw::geom::{v2, Align};
use lensbench_draw::plot::{wrap, Img, Look, Plot, Style, Zoom};
use lensbench_draw::prim::{Font, Prim, Text};
use lensbench_draw::svg;
pub(crate) use lensbench_draw::svg::esc;
use lensbench_export::{palette, Rgb};

/// 1 列の見方の幅と、グラフ 1 枚の高さの上限
const W: f32 = 640.0;
const H: f32 = 360.0;
/// 図のまわりの余白
const PAD: f32 = 12.0;

/// 見方 v の幅と、グラフ 1 枚の高さ（文字が縮まないよう、列が多ければグラフの幅を狭める。縦横の縮尺をそろえた図は
/// 枠が正方形に近いので、もっと狭くてよい）
fn page_size(v: &View) -> (f32, f32) {
    let cols = v.columns.clamp(1, v.panels.len().max(1)) as f32;
    let (w, h) = if v.panels.iter().all(|p| p.equal) {
        let w = (720.0 / cols).clamp(180.0, W);
        (w, w)
    } else {
        let w = (960.0 / cols).clamp(360.0, W);
        (w, w * 0.75)
    };
    (cols * w, h.min(H))
}

/// 色の意味（[`Tone`]）の色。白い紙の上で見える濃さ
pub(super) fn tone_rgb(t: Tone, waves: &[f64]) -> Rgb {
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

/// base64（PNG を data URI に埋める）
#[doc(hidden)]
pub fn base64(b: &[u8]) -> String {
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

/// 図 1 つ（選んだ見方・拡大・隠した系列のまま）だけの SVG。画面の図を紙に刷るのに使う。白い紙に、凡例と表は全部
pub fn plot_svg(plot: &Plot, zoom: &Zoom) -> String {
    let Some(v) = plot.view() else {
        return String::new();
    };
    let (w, graph) = page_size(v);
    let (o, h) = drawn(plot, zoom, w, graph);
    let (page, h) = (w + 2.0 * PAD, h + 2.0 * PAD);
    sheet(
        page,
        h,
        &format!(r#"<g transform="translate({PAD} {PAD})">{o}</g>"#),
    )
}

/// 幅 w の図の中身と高さ（グラフ 1 枚の高さは graph まで）
fn drawn(plot: &Plot, zoom: &Zoom, w: f32, graph: f32) -> (String, f32) {
    let h = plot.page_height(w, graph, &mut svg::measure);
    let d = plot.draw(zoom, v2(w, h), &mut svg::measure);
    let mut o = String::new();
    for i in &d.images {
        image(&mut o, plot, i);
    }
    o.push_str(&svg::write(&d.prims));
    (o, h)
}

/// 白い紙 1 枚の SVG
fn sheet(page: f32, h: f32, o: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{page}" height="{h:.0}" viewBox="0 0 {page} {h:.1}" class="chart" font-family="sans-serif"><rect width="{page}" height="{h:.1}" fill="white"/>{o}</svg>"#
    )
}

/// 図の記述（[`Figure`]）の SVG。見方は全部を縦に並べ、それぞれを画面と同じ描き手（[`Plot`]）で描く。文字は tr で訳す
pub fn figure_svg(f: &Figure, tr: &dyn Fn(&str) -> String) -> String {
    let mut f = f.localized(tr);
    let ink = Rgba::rgb(0, 0, 0);
    let w = f.views.iter().map(|v| page_size(v).0).fold(W, f32::max);
    let page = w + 2.0 * PAD;
    let mut o = String::new();
    let mut y = PAD;
    let text = |o: &mut String, y: &mut f32, s: &str, size: f32| {
        for l in wrap(s, w, usize::MAX, &mut svg::measure) {
            o.push_str(&svg::write(&[Prim::Text(Text {
                pos: v2(PAD, *y),
                align: [Align::Min, Align::Min],
                text: l.into(),
                font: Font::Prop(size),
                color: ink,
            })]));
            *y += size + 4.0;
        }
    };
    text(&mut o, &mut y, &f.title.english(), 14.0);
    // 図の上の文と注意は、画面のように図の下や印へ送らずに題の下に全部
    let notes = std::mem::take(&mut f.notes);
    for n in notes.into_iter().chain(std::mem::take(&mut f.warnings)) {
        for l in n.english().lines() {
            text(&mut o, &mut y, l, 11.0);
        }
    }
    let notes: Vec<_> = (f.views.iter_mut())
        .map(|v| std::mem::take(&mut v.notes))
        .collect();
    for (k, (v, notes)) in f.views.iter().zip(notes).enumerate() {
        y += 6.0;
        if f.views.len() > 1 {
            text(&mut o, &mut y, &v.label.english(), 13.0);
        }
        for n in notes {
            text(&mut o, &mut y, &n.english(), 11.0);
        }
        let look = Look {
            view: k,
            full_legend: true,
            ..Default::default()
        };
        let plot = Plot {
            fig: &f,
            look: &look,
            style: Style {
                ink,
                weak: Rgba::rgb(85, 85, 85),
                back: Rgba::rgb(255, 255, 255),
                series: &|i| rgba(palette(i)),
                wave: &|um| rgba(wave_rgb(um)),
                intensity: "",
            },
        };
        let (g, h) = drawn(&plot, &Zoom::default(), w, page_size(v).1);
        let _ = write!(o, r#"<g transform="translate({PAD} {y:.1})">{g}</g>"#);
        y += h;
    }
    sheet(page, y + PAD, &o)
}

/// 色の図の画素を PNG にして置く
fn image(o: &mut String, plot: &Plot, at: &Img) {
    let im = plot
        .view()
        .and_then(|v| v.panels.get(at.panel)?.image.as_ref());
    let Some((nx, ny, px)) = im.map(|i| plot.pixels(i)) else {
        return;
    };
    if let Ok(png) = lensbench_export::image::png_rgba(nx, ny, &px) {
        let r = at.rect;
        let _ = write!(
            o,
            r#"<image x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" preserveAspectRatio="none" style="image-rendering:pixelated" href="data:image/png;base64,{}"/>"#,
            r.left(),
            r.top(),
            r.width(),
            r.height(),
            base64(&png)
        );
    }
}

fn rgba(Rgb(r, g, b): Rgb) -> Rgba {
    Rgba::rgb(r, g, b)
}
