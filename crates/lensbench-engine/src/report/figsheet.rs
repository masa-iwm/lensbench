//! 解析の図（[`Figure`]）を xlsx のシートに: 上にグラフ（Excel の本物のグラフ。散布図の線・点、棒）と色の図（PNG）を
//! 見方ごとの格子に並べ、その下にグラフごとの値の表を横に並べる。グラフは下の表のセルを参照する

use lensbench_analysis::figure::{Figure, Image, Panel, Stroke, Text};
use lensbench_core::i18n::tr;
use lensbench_export::xlsx::{
    Chart, ChartAxis, ChartKind, ChartSeries, Dash, Picture, Range, Sheet, Style, Val,
};

/// グラフ 1 枚の大きさ（点）と間
const CW: u32 = 480;
const CH: u32 = 300;
const GAP: u32 = 16;
/// グラフ 1 段に空ける行の数（行の高さは読み手で 17〜20 点）
const BAND: usize = 19;
/// 色の図の値を表に書く画素の数の上限（これより多い図は値を書かない）
const MAX_PIXELS: usize = 128 * 128;

fn txt(t: &Text) -> String {
    t.localize(&|k| k.to_string())
}

fn dash(s: Stroke) -> Dash {
    match s {
        Stroke::Solid => Dash::Solid,
        Stroke::Dashed => Dash::Dashed,
        Stroke::Dotted => Dash::Dotted,
        Stroke::DashDot => Dash::DashDot,
    }
}

fn val(x: f64) -> Val {
    if x.is_finite() {
        Val::Num(x)
    } else {
        Val::Empty
    }
}

fn rgb(c: lensbench_export::Rgb) -> [u8; 3] {
    [c.0, c.1, c.2]
}

/// 図のグラフ 1 枚: 見出し、見方の番号、凡例を出すか、置き場（段, 段の中の位置。表だけのグラフは None）
struct Slot<'a> {
    p: &'a Panel,
    head: String,
    view: usize,
    legend: bool,
    at: Option<(usize, usize)>,
}

/// 図をシートの下へ足す（図の上の文と注意、グラフの格子、値の表）
pub fn figure(sh: &mut Sheet, f: &Figure) {
    let f = f.localized(&|k| tr(k));
    for n in f.notes.iter().chain(&f.warnings) {
        sh.push(vec![(Val::from(txt(n)), Style::Plain)]);
    }
    // 1 段に並べる数: 見方の列の数の最大。どの見方もグラフ 1 枚なら見方を横に（3 まで）
    let cols = if f.views.iter().all(|v| v.panels.len() <= 1) {
        f.views.len()
    } else {
        f.views.iter().map(|v| v.columns).max().unwrap_or(1)
    }
    .clamp(1, 3);
    let mut slots = Vec::new();
    let mut k = 0;
    for (vi, v) in f.views.iter().enumerate() {
        for p in v.panels.iter().filter(|p| p.has_content()) {
            let mut head = [
                (f.views.len() > 1).then(|| txt(&v.label)),
                p.title.as_ref().map(txt),
            ]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            // 同じ見方の題の無い線のグラフは前のグラフの続き（光線の扇のサジタルなど。表・色の図・棒のグラフは継がない）
            if p.table.is_empty()
                && p.image.is_none()
                && p.bars.is_empty()
                && p.title.as_ref().is_none_or(|t| txt(t).is_empty())
            {
                if let Some(s) = slots.last().filter(|s: &&Slot| s.view == vi) {
                    head = s.head.clone();
                }
            }
            let at = if p.table.is_empty() {
                k += 1;
                Some(((k - 1) / cols, (k - 1) % cols))
            } else {
                None
            };
            // 図の外の凡例（見方の key）がある図は、Excel では各グラフに系列の凡例を出す
            let legend = p.legend || !v.key.is_empty();
            slots.push(Slot {
                p,
                head,
                view: vi,
                legend,
                at,
            });
        }
    }
    let band = k.div_ceil(cols);
    if f.notes.len() + f.warnings.len() > 0 {
        sh.gap();
    }
    let top = sh.rows();
    for _ in 0..band * BAND {
        sh.gap();
    }
    // 値の表は 1 列ずつ空けて横に並べ、グラフの数が多い図でも上の格子のすぐ下から
    let r0 = sh.rows();
    let mut col = 0;
    for s in &slots {
        let at = s.at.map(|(b, k)| (top + b * BAND, k as u32 * (CW + GAP)));
        col = block(sh, &f, s, r0, col, at) + 2;
    }
}

/// グラフ slot の値の表を (r0, c0) から書き、グラフか色の図を at（行, 左からの点）に置く。使った最後の列を返す
fn block(
    sh: &mut Sheet,
    f: &Figure,
    slot: &Slot,
    r0: usize,
    c0: usize,
    at: Option<(usize, u32)>,
) -> usize {
    let (p, head, legend) = (slot.p, slot.head.as_str(), slot.legend);
    sh.set(r0, c0, head, Style::Bold);
    if !p.table.is_empty() {
        return table_block(sh, p, r0 + 1, c0);
    }
    // Excel のグラフで重ねられないもの（色の図の上の線・棒、線と棒の混ざりの線）は落とした旨を見出しの右に
    let lines = p.series.iter().any(|s| !s.points.is_empty()) || !p.rules.is_empty();
    let image = p.image.as_ref().is_some_and(|i| i.has_values());
    if (image && (lines || !p.bars.is_empty())) || (!p.bars.is_empty() && lines) {
        sh.set(
            r0,
            c0 + 1,
            tr("The lines or bars over this figure are left out: Excel charts can't draw them here"),
            Style::Plain,
        );
    }
    if let Some(im) = p.image.as_ref().filter(|i| i.has_values()) {
        if let Some((row, dx)) = at {
            let caption = format!(
                "{head}{}{}: {} … {}",
                if head.is_empty() { "" } else { " · " },
                txt(&im.value),
                super::num(im.range[0], 4),
                super::num(im.range[1], 4)
            );
            if let Some(pic) = picture(im, p.equal, row, dx, caption) {
                sh.pictures.push(pic);
            }
        }
        return image_block(sh, p, im, r0 + 1, c0);
    }
    let (xl, yl) = (txt(&p.x.label), txt(&p.y.label));
    let mut ch = Chart {
        kind: if p.bars.is_empty() {
            ChartKind::Scatter
        } else {
            ChartKind::Bar
        },
        title: head.to_string(),
        x: ChartAxis {
            title: xl.clone(),
            range: p.x.range,
        },
        y: ChartAxis {
            title: yl.clone(),
            range: p.y.range,
        },
        legend,
        ..Default::default()
    };
    let d0 = r0 + 3;
    let mut c = c0;
    let names = r0 + 1;
    let labels = r0 + 2;
    let series: Vec<_> = p.series.iter().filter(|s| !s.points.is_empty()).collect();
    // 横の値がどの線も同じなら 1 列にまとめる
    let shared = series.len() > 1
        && series.iter().all(|s| {
            s.points.len() == series[0].points.len()
                && s.points
                    .iter()
                    .zip(&series[0].points)
                    .all(|(a, b)| a[0].to_bits() == b[0].to_bits())
        });
    if shared {
        sh.set(labels, c, xl.as_str(), Style::Head);
        for (i, q) in series[0].points.iter().enumerate() {
            sh.set(d0 + i, c, val(q[0]), Style::Plain);
        }
    }
    let xc = c;
    if shared {
        c += 1;
    }
    for s in &series {
        let name = txt(&s.name);
        let n = s.points.len();
        let rows = [d0, d0 + n - 1];
        let x = if shared {
            Range::Cells { col: xc, rows }
        } else {
            sh.set(names, c, name.as_str(), Style::Head);
            sh.set(labels, c, xl.as_str(), Style::Head);
            for (i, q) in s.points.iter().enumerate() {
                sh.set(d0 + i, c, val(q[0]), Style::Plain);
            }
            c += 1;
            Range::Cells { col: c - 1, rows }
        };
        sh.set(names, c, name.as_str(), Style::Head);
        sh.set(labels, c, yl.as_str(), Style::Head);
        for (i, q) in s.points.iter().enumerate() {
            sh.set(d0 + i, c, val(q[1]), Style::Plain);
        }
        if ch.kind == ChartKind::Scatter {
            ch.series.push(ChartSeries {
                name,
                x,
                y: Range::Cells { col: c, rows },
                color: rgb(super::plot::tone_rgb(s.tone, &f.wavelengths)),
                dash: dash(s.stroke),
                dots: s.dots,
                legend: s.legend,
            });
        }
        c += 1;
    }
    for b in p.bars.iter().filter(|b| !b.bars.is_empty()) {
        let name = txt(&b.name);
        let n = b.bars.len();
        let rows = [d0, d0 + n - 1];
        sh.set(names, c, name.as_str(), Style::Head);
        sh.set(labels, c, xl.as_str(), Style::Head);
        sh.set(names, c + 1, name.as_str(), Style::Head);
        sh.set(labels, c + 1, yl.as_str(), Style::Head);
        for (i, q) in b.bars.iter().enumerate() {
            match b.labels.get(i) {
                Some(l) => sh.set(d0 + i, c, txt(l), Style::Plain),
                None => sh.set(d0 + i, c, val(q[0]), Style::Plain),
            }
            sh.set(d0 + i, c + 1, val(q[1]), Style::Plain);
        }
        ch.series.push(ChartSeries {
            name,
            x: Range::Cells { col: c, rows },
            y: Range::Cells { col: c + 1, rows },
            color: rgb(super::plot::tone_rgb(b.tone, &f.wavelengths)),
            dash: Dash::Solid,
            dots: false,
            legend: true,
        });
        c += 2;
    }
    if ch.kind == ChartKind::Scatter {
        rules(&mut ch, p, f);
        if p.equal {
            equal_ranges(&mut ch, p);
        }
    }
    if let (Some((row, dx)), false) = (at, ch.series.is_empty()) {
        ch.row = row;
        ch.dx = dx;
        ch.width = CW;
        ch.height = CH;
        sh.charts.push(ch);
    }
    c.max(c0 + 1) - 1
}

/// 縦横の縮尺をそろえるグラフ（スポットなど）: 範囲の無い軸は点と include の範囲に 5 % の余白を足し、Excel の枠を 1:1 に
fn equal_ranges(ch: &mut Chart, p: &Panel) {
    let ext = |k: usize, a: &lensbench_analysis::figure::Axis| {
        a.range.or_else(|| {
            let v: Vec<f64> = p
                .series
                .iter()
                .flat_map(|s| s.points.iter().map(move |q| q[k]))
                .chain(a.include.iter().copied())
                .filter(|x| x.is_finite())
                .collect();
            let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let pad = if hi > lo { (hi - lo) * 0.05 } else { 1.0 };
            lo.is_finite().then_some([lo - pad, hi + pad])
        })
    };
    ch.x.range = ext(0, &p.x);
    ch.y.range = ext(1, &p.y);
    ch.equal = true;
}

/// 縦線・横線を 2 点の線に（長さは軸の範囲、無ければ線の点と include の範囲）。表には書かない
fn rules(ch: &mut Chart, p: &Panel, f: &Figure) {
    let extent = |k: usize, a: &lensbench_analysis::figure::Axis| {
        a.range.or_else(|| {
            let v: Vec<f64> = p
                .series
                .iter()
                .flat_map(|s| s.points.iter().map(move |q| q[k]))
                .chain(a.include.iter().copied())
                .filter(|x| x.is_finite())
                .collect();
            let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (lo < hi).then_some([lo, hi])
        })
    };
    for r in &p.rules {
        let (x, y) = if r.vertical {
            let Some([lo, hi]) = extent(1, &p.y) else {
                continue;
            };
            (vec![r.at, r.at], vec![lo, hi])
        } else {
            let Some([lo, hi]) = extent(0, &p.x) else {
                continue;
            };
            (vec![lo, hi], vec![r.at, r.at])
        };
        ch.series.push(ChartSeries {
            name: String::new(),
            x: Range::Lit(x),
            y: Range::Lit(y),
            color: rgb(super::plot::tone_rgb(r.tone, &f.wavelengths)),
            dash: dash(r.stroke),
            dots: false,
            legend: false,
        });
    }
}

/// 表のグラフ（名前と値の行）
fn table_block(sh: &mut Sheet, p: &Panel, r0: usize, c0: usize) -> usize {
    let mut r = r0;
    let mut last = c0 + 1;
    if !p.head.is_empty() {
        for (k, h) in p.head.iter().enumerate() {
            sh.set(r, c0 + k, txt(h), Style::Head);
            last = last.max(c0 + k);
        }
        r += 1;
    }
    for row in &p.table {
        sh.set(r, c0, txt(&row.label), Style::Bold);
        sh.set(r, c0 + 1, cell(&row.value), Style::Plain);
        for (k, m) in row.more.iter().enumerate() {
            sh.set(r, c0 + 2 + k, cell(m), Style::Plain);
            last = last.max(c0 + 2 + k);
        }
        r += 1;
    }
    last
}

/// 表の値: 数として読める字は数に（全桁は図の記述の字のまま）
fn cell(t: &Text) -> Val {
    let s = txt(t);
    match s.trim().parse::<f64>() {
        Ok(x) if x.is_finite() => Val::Num(x),
        _ => Val::from(s),
    }
}

/// 色の図の値の表: 左の列が y、上の行が x（画素の中心）。多すぎれば書かない旨を 1 行
fn image_block(sh: &mut Sheet, p: &Panel, im: &Image, r0: usize, c0: usize) -> usize {
    sh.set(r0, c0, txt(&im.value), Style::Head);
    if !im.rgb.is_empty() {
        return c0 + 1;
    }
    if im.w * im.h > MAX_PIXELS {
        let side = (MAX_PIXELS as f64).sqrt() as usize;
        sh.set(
            r0 + 1,
            c0,
            tr(&format!(
                "The values are not written: the grid of {} × {} is larger than {} × {}",
                im.w, im.h, side, side
            )),
            Style::Plain,
        );
        return c0 + 1;
    }
    let [x0, x1, y0, y1] = im.extent;
    let (dx, dy) = ((x1 - x0) / im.w as f64, (y1 - y0) / im.h as f64);
    sh.set(
        r0 + 1,
        c0,
        format!("{} \\ {}", txt(&p.y.label), txt(&p.x.label)),
        Style::Head,
    );
    for i in 0..im.w {
        sh.set(
            r0 + 1,
            c0 + 1 + i,
            val(x0 + (i as f64 + 0.5) * dx),
            Style::Head,
        );
    }
    for j in 0..im.h {
        let r = r0 + 2 + j;
        sh.set(r, c0, val(y1 - (j as f64 + 0.5) * dy), Style::Head);
        for i in 0..im.w {
            sh.set(r, c0 + 1 + i, val(im.values[j * im.w + i]), Style::Plain);
        }
    }
    c0 + im.w
}

/// 色の図の PNG（色の表で塗り、NaN は透明）と見出し（グラフの名前・値の名前と色の範囲）。グラフ 1 枚の枠に収め、
/// 縦横の比は equal なら座標、ほかは画素の数で
fn picture(im: &Image, equal: bool, row: usize, dx: u32, caption: String) -> Option<Picture> {
    let (w, h) = (im.w, im.h);
    if w == 0 || h == 0 {
        return None;
    }
    let [lo, hi] = im.range;
    let span = if hi > lo { hi - lo } else { 1.0 };
    let px: Vec<[u8; 4]> = (0..w * h)
        .map(|k| match im.rgb.get(k) {
            Some(c) => {
                let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                [b(c[0]), b(c[1]), b(c[2]), 255]
            }
            None => {
                let v = im.values.get(k).copied().unwrap_or(f64::NAN);
                if v.is_finite() {
                    let [r, g, b] = im.colors.rgb((v - lo) / span);
                    [r, g, b, 255]
                } else {
                    [0, 0, 0, 0]
                }
            }
        })
        .collect();
    let png = lensbench_export::image::png_rgba(w, h, &px).ok()?;
    let [x0, x1, y0, y1] = im.extent;
    let aspect = if equal && (x1 - x0).abs() > 0.0 {
        ((y1 - y0) / (x1 - x0)).abs()
    } else {
        h as f64 / w as f64
    };
    // 上に見出しの字の枠（CAPTION 点）を空ける
    let room = f64::from(CH - lensbench_export::xlsx::CAPTION);
    let (mut pw, mut ph) = (f64::from(CW), f64::from(CW) * aspect);
    if ph > room {
        ph = room;
        pw = ph / aspect;
    }
    Some(Picture {
        row,
        col: 0,
        dx,
        width: pw.round().max(1.0) as u32,
        height: ph.round().max(1.0) as u32,
        png,
        caption,
    })
}
