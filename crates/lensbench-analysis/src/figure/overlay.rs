//! 2 つ目の結果を図に重ねる（[`Figure::overlay`]）。値を変える前の結果（GUI の前の結果）と、ほかの文書の同じ解析
//! （比べる相手）を同じ口で重ねる。解析ごとには書かない
//!
//! 比べる相手のとき: 折れ線は合う線を重ね、色の図は相手と差（今 − 相手）の見方を足し、表は相手の値と差の列を足す

use super::{Arg, Axis, Figure, Image, Key, Layer, Panel, Row, Series, Stroke, Text, View};

/// 値を変える前の結果の、凡例での名前
const BEFORE: &str = "Before the change";

/// 何を重ねるか
#[derive(Debug, Clone, PartialEq)]
pub enum Overlay {
    /// 値を変える前の結果（全部の線を点線で。描く側が薄くする）。凡例には線ごとの名前でなく「変更前」と 1 つ出す
    Prev,
    /// 比べる相手（名前は凡例に出す文書の名前）。合う線（同じ名前・色・線の種類）だけ重ね、合わない線は注意に出す
    Other(Text),
}

/// 線の見分けの鍵（名前・色・線の種類・点の印。何の線かを書いた線は、名前と色の代わりにそれ）と、同じ鍵の何本目か
fn keys(series: &[Series]) -> Vec<(String, usize)> {
    let mut seen: Vec<String> = Vec::new();
    series
        .iter()
        .map(|s| {
            let k = match s.id.as_str() {
                "" => format!("{:?}|{:?}|{:?}|{}", s.name, s.tone, s.stroke, s.dots),
                id => format!("#{id}|{:?}|{}", s.stroke, s.dots),
            };
            let n = seen.iter().filter(|x| **x == k).count();
            seen.push(k.clone());
            (k, n)
        })
        .collect()
}

/// 2 つ目の結果の線 theirs を、今の線 now に合わせる: 何の線かを書いた線は、同じ線の色にする。今の図に無ければ None
fn paired(theirs: &Series, now: &[Series]) -> Option<Series> {
    let mut s = theirs.clone();
    if !s.id.is_empty() {
        s.tone = now.iter().find(|n| n.id == s.id)?.tone;
    }
    Some(s)
}

/// 何の目盛りかを書いた 2 つの横軸で、相手の位置 → 今の位置（今の軸に無い目盛りは None）。書いていない軸なら None
fn tick_moves(now: &Axis, theirs: &Axis) -> Option<Vec<(f64, Option<f64>)>> {
    let named = |a: &Axis| !a.ticks.is_empty() && a.ticks.iter().all(|t| !t.id.is_empty());
    if !named(now) || !named(theirs) {
        return None;
    }
    let to = |id: &str| now.ticks.iter().find(|t| t.id == id).map(|t| t.at);
    Some(theirs.ticks.iter().map(|t| (t.at, to(&t.id))).collect())
}

/// 相手のグラフ op の線を、今のグラフ p の線の色と目盛りに合わせたもの（合う線・点の無いものは除く）と、除いた線の数
fn aligned(p: &Panel, op: &Panel) -> (Vec<Series>, usize) {
    let moves = tick_moves(&p.x, &op.x);
    let mut out = Vec::new();
    for s in &op.series {
        let Some(mut s) = paired(s, &p.series) else {
            continue;
        };
        if let Some(m) = &moves {
            s.points = (s.points.iter())
                .filter_map(|q| Some([m.iter().find(|x| x.0 == q[0])?.1?, q[1]]))
                .collect();
            s.points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        if s.points.is_empty() && moves.is_some() {
            continue;
        }
        out.push(s);
    }
    let lost = op.series.len() - out.len();
    (out, lost)
}

/// 比べる相手の線の種類（今の線と見分ける。実線は点線、破線・点線は一点鎖線）
fn other_stroke(s: Stroke) -> Stroke {
    match s {
        Stroke::Solid => Stroke::Dotted,
        _ => Stroke::DashDot,
    }
}

/// 決まった範囲のある軸を、相手の軸の範囲か相手の点（at で x か y を取る）まで広げる（相手の線が切れないように）
fn widen(a: &mut Axis, theirs: &Axis, series: &[Series], at: usize) {
    let Some([lo, hi]) = a.range else {
        return;
    };
    let span = theirs.range.or_else(|| {
        let mut r: Option<[f64; 2]> = None;
        for p in series.iter().flat_map(|s| &s.points) {
            let x = p[at];
            if x.is_finite() {
                r = Some(r.map_or([x, x], |[a, b]| [a.min(x), b.max(x)]));
            }
        }
        r
    });
    if let Some([l, h]) = span {
        a.range = Some([lo.min(l), hi.max(h)]);
    }
}

/// 文字の頭の数（数・小数点の後の桁数・指数を使ったか・残りの文字）
fn lead_num(s: &str) -> Option<(f64, usize, bool, &str)> {
    let s = s.trim();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let digits = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut dec = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            dec += 1;
        }
    }
    if i == digits || (i == digits + 1 && b[digits] == b'.') {
        return None;
    }
    let mut exp = false;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
            j += 1;
        }
        let k = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > k {
            i = j;
            exp = true;
        }
    }
    let x: f64 = s[..i].parse().ok()?;
    Some((x, dec, exp, s[i..].trim()))
}

/// 表の値の差（今 − 相手）。どちらも数で始まり残り（単位など）が同じときだけ
#[doc(hidden)]
pub fn text_diff(now: &str, theirs: &str) -> Option<String> {
    let (a, da, ea, ra) = lead_num(now)?;
    let (b, db, eb, rb) = lead_num(theirs)?;
    if ra != rb {
        return None;
    }
    let d = a - b;
    let n = if ea || eb {
        format!("{:+.*e}", da.max(db), d)
    } else {
        format!("{:+.*}", da.max(db), d)
    };
    Some(if ra.is_empty() {
        n
    } else {
        format!("{n} {ra}")
    })
}

/// 表に相手の値と差の列を足す（行は名前と同じ名前の何本目かで合わせる）
fn table_columns(p: &mut Panel, op: &Panel, name: &Text) {
    if p.table.iter().chain(&op.table).any(|r| !r.more.is_empty()) {
        return table_rows(p, op, name);
    }
    let label = |r: &Row| r.label.english();
    let mut seen: Vec<String> = Vec::new();
    for r in &mut p.table {
        let l = label(r);
        let n = seen.iter().filter(|x| **x == l).count();
        seen.push(l.clone());
        let theirs = op.table.iter().filter(|o| label(o) == l).nth(n);
        let (v, d) = match theirs {
            Some(o) => {
                let d = text_diff(&r.value.english(), &o.value.english());
                (o.value.clone(), d.map_or(Text::raw("—"), Text::raw))
            }
            None => (Text::raw("—"), Text::raw("—")),
        };
        r.more.push(v);
        r.more.push(d);
    }
    if p.head.is_empty() {
        p.head = vec![Text::raw(""), Text::new("This document")];
    }
    p.head.push(name.clone());
    p.head.push(Text::new("Difference"));
}

/// 値の列が 2 つ以上ある表に、差の行を足す（行は名前と同じ名前の何本目かで、列は見出しで合わせる。見出しが無ければ並びの順）
fn table_rows(p: &mut Panel, op: &Panel, name: &Text) {
    let label = |r: &Row| r.label.english();
    let head = |p: &Panel, k: usize| p.head.get(k + 1).map(Text::english);
    let cells = |r: &Row| -> Vec<String> {
        (std::iter::once(&r.value).chain(&r.more))
            .map(Text::english)
            .collect()
    };
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for r in std::mem::take(&mut p.table) {
        let l = label(&r);
        let n = seen.iter().filter(|x| **x == l).count();
        let theirs = op.table.iter().filter(|o| label(o) == l).nth(n);
        let theirs = theirs.map(cells).unwrap_or_default();
        let mut diffs = cells(&r).into_iter().enumerate().map(|(k, now)| {
            let j = match head(p, k) {
                None => Some(k),
                h => (0..theirs.len()).find(|&j| head(op, j) == h),
            };
            let d = j.and_then(|j| text_diff(&now, theirs.get(j)?));
            d.map_or(Text::raw("—"), Text::raw)
        });
        let first = diffs.next().unwrap_or_default();
        let diff = Row {
            more: diffs.collect(),
            ..Row::new(
                Text::of("Difference from {}", vec![Arg::Text(name.clone())]),
                first,
            )
        };
        seen.push(l);
        out.push(r);
        out.push(diff);
    }
    p.table = out;
}

/// 見出しに値のあるグラフ（[`Panel::readings`]）の、今・相手・差の表。値が無ければ None
fn readings_table(now: &[Panel], theirs: &[Panel], name: &Text) -> Option<Panel> {
    let rows = |v: &[Panel]| -> Vec<Row> { v.iter().flat_map(|p| p.readings.clone()).collect() };
    let mut t = Panel {
        table: rows(now),
        ..Default::default()
    };
    if t.table.is_empty() {
        return None;
    }
    let other = Panel {
        table: rows(theirs),
        ..Default::default()
    };
    table_columns(&mut t, &other, name);
    Some(t)
}

/// 同じ格子か（大きさと座標の範囲）
fn same_grid(a: &Image, b: &Image) -> bool {
    let span = (a.extent[1] - a.extent[0])
        .abs()
        .max((a.extent[3] - a.extent[2]).abs())
        .max(1e-300);
    a.w == b.w
        && a.h == b.h
        && a.extent
            .iter()
            .zip(&b.extent)
            .all(|(x, y)| (x - y).abs() <= 1e-6 * span)
}

/// b の値を a の画素の中心で読む（双線形の補間）。b の画素の中心の並びの外と、NaN の隣は NaN
fn resampled(a: &Image, b: &Image) -> Vec<f64> {
    let step = |lo: f64, hi: f64, n: usize| (hi - lo) / n as f64;
    // a の i 番目の画素の中心が、b の何番目の画素の所か（整数部と端数）
    let place = |i: usize, (a0, a1, n): (f64, f64, usize), (b0, b1, m): (f64, f64, usize)| {
        let x = a0 + (i as f64 + 0.5) * step(a0, a1, n);
        let u = (x - b0) / step(b0, b1, m) - 0.5;
        let near = u.round();
        // 同じ所の画素は、丸めの分で外に出さない
        let u = if (u - near).abs() < 1e-6 { near } else { u };
        (u >= 0.0 && u <= (m - 1) as f64).then(|| {
            let k = (u as usize).min(m.saturating_sub(2));
            (k, u - k as f64)
        })
    };
    let [ax0, ax1, ay0, ay1] = a.extent;
    let [bx0, bx1, by0, by1] = b.extent;
    let xs: Vec<_> = (0..a.w)
        .map(|i| place(i, (ax0, ax1, a.w), (bx0, bx1, b.w)))
        .collect();
    let mut out = Vec::with_capacity(a.w * a.h);
    for j in 0..a.h {
        // 行 0 が上（y1）
        let y = place(j, (ay1, ay0, a.h), (by1, by0, b.h));
        out.extend(xs.iter().map(|x| {
            let (Some((i, s)), Some((j, t))) = (*x, y) else {
                return f64::NAN;
            };
            let mut v = 0.0;
            for (dj, q) in [(0, 1.0 - t), (1, t)] {
                for (di, p) in [(0, 1.0 - s), (1, s)] {
                    // 重みの無い画素（端・NaN の隣）は読まない
                    if p * q > 0.0 {
                        v += p * q * b.values[(j + dj) * b.w + i + di];
                    }
                }
            }
            v
        }));
    }
    out
}

/// 差の色の図（今 − 相手、青→赤で 0 を中心に）と、相手を今の格子に補間したか。合わなければ理由
fn diff_image(a: &Image, b: &Image) -> Result<(Image, bool), Text> {
    if !a.rgb.is_empty() || !b.rgb.is_empty() {
        return Err(Text::new("Color images have no difference"));
    }
    let same = same_grid(a, b);
    let values: Vec<f64> = match same {
        true => a.values.iter().zip(&b.values).map(|(x, y)| x - y).collect(),
        false => (a.values.iter().zip(resampled(a, b)))
            .map(|(x, y)| x - y)
            .collect(),
    };
    if !same && !values.iter().any(|v| v.is_finite()) {
        return Err(Text::new("The maps do not overlap"));
    }
    let im = Image {
        values,
        log: false,
        fringes: false,
        limit: None,
        gamma: None,
        ..a.clone()
    };
    let name = Text::of("Δ {}", vec![a.value.clone().into()]);
    Ok((im.auto(super::Colormap::CoolWarm, name), !same))
}

/// 色の図を持つ見方 v（相手は ov）に、相手の見方と差の見方を作る。今と相手の色の範囲はそろえる
fn image_views(v: &mut View, ov: &View, name: &Text) -> [View; 2] {
    let mut theirs = ov.clone();
    let mut diff = v.clone();
    diff.notes.clear();
    for ((p, op), dp) in v
        .panels
        .iter_mut()
        .zip(&mut theirs.panels)
        .zip(&mut diff.panels)
    {
        let (Some(a), Some(b)) = (p.image.as_mut(), op.image.as_mut()) else {
            dp.image = None;
            continue;
        };
        // 同じ色の表なら範囲を合わせて同じ色が同じ値に
        if a.colors == b.colors && a.rgb.is_empty() && b.rgb.is_empty() {
            let r = [a.range[0].min(b.range[0]), a.range[1].max(b.range[1])];
            a.range = r;
            b.range = r;
        }
        dp.series.clear();
        dp.bars.clear();
        // 並びの違う列どうしは引かない
        let moved = tick_moves(&dp.x, &op.x)
            .is_some_and(|m| m.len() != dp.x.ticks.len() || m.iter().any(|x| Some(x.0) != x.1));
        let d = match moved {
            true => Err(Text::new("The columns differ")),
            false if dp.x.differs(&op.x) || dp.y.differs(&op.y) => {
                Err(Text::new("The axes are different quantities"))
            }
            false => diff_image(a, b),
        };
        match d {
            Ok((im, resampled)) => {
                dp.image = Some(im);
                if resampled {
                    diff.notes.push(Text::of(
                        "The grids differ, so the values of {} are interpolated",
                        vec![name.clone().into()],
                    ));
                }
            }
            Err(why) => {
                dp.image = None;
                diff.notes.push(Text::of(
                    "Can't take the difference with {}: {}",
                    vec![name.clone().into(), why.into()],
                ));
            }
        }
    }
    let label = |l: &Text, empty: Text, with: &str| {
        if l.english().is_empty() {
            empty
        } else {
            Text::of(with, vec![l.clone().into(), name.clone().into()])
        }
    };
    theirs.label = label(&v.label, name.clone(), "{} — {}");
    diff.label = label(
        &v.label,
        Text::of("Difference from {}", vec![name.clone().into()]),
        "{}: difference from {}",
    );
    if v.label.english().is_empty() {
        v.label = Text::new("This document");
    }
    [theirs, diff]
}

impl Figure {
    /// other（同じ解析の 2 つ目の結果の図）を重ねた図。折れ線を同じ見方・同じ位置のグラフに重ねる。比べる相手なら
    /// 色の図は相手と差の見方を足し、表は相手の値と差の列を足す（前の結果は折れ線だけ）。見方・グラフの数が違えば
    /// 重ねず、比べる相手なら注意に出す
    pub fn overlay(&self, other: &Figure, how: &Overlay) -> Figure {
        let mut f = self.clone();
        let name = match how {
            Overlay::Other(n) => Some(n),
            Overlay::Prev => None,
        };
        if other.views.len() != f.views.len() {
            if let Some(name) = name {
                f.warnings.push(Text::of(
                    "Can't overlay {}: the figures have different views",
                    vec![name.clone().into()],
                ));
            }
            return f;
        }
        if let Some(name) = name {
            // 線は視野・波長の番号で合わせるので、座標・波長が違えば知らせる
            let differ = |a: &[f64], b: &[f64]| {
                !a.is_empty()
                    && !b.is_empty()
                    && (a.len() != b.len()
                        || a.iter()
                            .zip(b)
                            .any(|(x, y)| (x - y).abs() > 1e-9 * x.abs().max(y.abs()).max(1.0)))
            };
            if differ(&self.wavelengths, &other.wavelengths) {
                f.warnings.push(Text::of(
                    "{} has different wavelengths; curves are matched by wavelength number",
                    vec![name.clone().into()],
                ));
            }
            let flat = |v: &[[f64; 2]]| v.iter().flatten().copied().collect::<Vec<f64>>();
            if differ(&flat(&self.fields), &flat(&other.fields))
                || (self.fields.len() != other.fields.len()
                    && !self.fields.is_empty()
                    && !other.fields.is_empty())
            {
                f.warnings.push(Text::of(
                    "{} has different fields; curves are matched by field number",
                    vec![name.clone().into()],
                ));
            }
        }
        let mut missing = 0;
        let mut added: Vec<(usize, [View; 2])> = Vec::new();
        for (i, (v, ov)) in f.views.iter_mut().zip(&other.views).enumerate() {
            if ov.panels.len() != v.panels.len() {
                if let Some(name) = name {
                    v.notes.push(Text::of(
                        "Can't overlay {}: the figures have different graphs",
                        vec![name.clone().into()],
                    ));
                }
                continue;
            }
            let keyed = !v.key.is_empty();
            let (mut any, mut lines, mut units) = (false, false, None);
            for (p, op) in v.panels.iter_mut().zip(&ov.panels) {
                if !p.table.is_empty() {
                    if let Some(name) = name {
                        table_columns(p, op, name);
                    }
                    continue;
                }
                if p.image.is_some() {
                    continue;
                }
                if p.x.differs(&op.x) || p.y.differs(&op.y) {
                    if let Some(name) = name {
                        units = Some(name);
                    }
                    continue;
                }
                let now = keys(&p.series);
                let (theirs, lost) = aligned(p, op);
                let add: Vec<Series> = match name {
                    None => theirs
                        .into_iter()
                        .map(|s| Series {
                            name: Text::new(BEFORE),
                            stroke: Stroke::Dotted,
                            legend: !keyed,
                            layer: Layer::Prev,
                            ..s
                        })
                        .collect(),
                    Some(name) => {
                        missing += lost;
                        let theirs_keys = keys(&theirs);
                        let mut out = Vec::new();
                        for (s, k) in theirs.iter().zip(&theirs_keys) {
                            if !now.contains(k) {
                                missing += 1;
                                continue;
                            }
                            out.push(Series {
                                name: Text::of(
                                    "{} — {}",
                                    vec![s.name.clone().into(), name.clone().into()],
                                ),
                                stroke: if s.dots {
                                    s.stroke
                                } else {
                                    other_stroke(s.stroke)
                                },
                                legend: s.legend && !keyed,
                                layer: Layer::Other,
                                ..s.clone()
                            });
                        }
                        out
                    }
                };
                if name.is_some() && !add.is_empty() {
                    widen(&mut p.x, &op.x, &add, 0);
                    widen(&mut p.y, &op.y, &add, 1);
                }
                any |= !add.is_empty();
                lines |= add.iter().any(|s| !s.dots);
                p.series.extend(add);
            }
            if let Some(name) = units {
                v.notes.push(Text::of(
                    "Can't overlay {}: the axes of the figures are different quantities",
                    vec![name.clone().into()],
                ));
            }
            if keyed && any {
                v.key.push(match name {
                    // 相手の点は × で描く
                    Some(name) if !lines => Key::cross(name.clone()),
                    _ => {
                        let before = || Text::new(BEFORE);
                        Key::stroke(Stroke::Dotted, name.cloned().unwrap_or_else(before))
                    }
                });
            }
            if let Some(name) = name {
                if let Some(t) = readings_table(&v.panels, &ov.panels, name) {
                    v.panels.push(t);
                }
                if v.panels.iter().any(|p| p.image.is_some()) {
                    added.push((i, image_views(v, ov, name)));
                }
            }
        }
        // 相手と差の見方は今の見方のすぐ後に
        for (i, vs) in added.into_iter().rev() {
            for (k, x) in vs.into_iter().enumerate() {
                f.views.insert(i + 1 + k, x);
            }
        }
        if let (Some(name), true) = (name, missing > 0) {
            f.warnings.push(Text::of(
                "{} curves of {} have no match here (different fields, wavelengths or settings)",
                vec![Arg::Raw(missing.to_string()), name.clone().into()],
            ));
        }
        f
    }
}
