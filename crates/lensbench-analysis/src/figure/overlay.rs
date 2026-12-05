//! 2 つ目の結果を図に重ねる（[`Figure::overlay`]）。値を変える前の結果（GUI の前の結果）と、ほかの文書の同じ解析
//! （比べる相手）を同じ口で重ねる。解析ごとには書かない
//!
//! 比べる相手のとき: 折れ線は合う線を重ね、色の図は相手と差（今 − 相手）の見方を足し、表は相手の値と差の列を足す

use super::{Arg, Axis, Figure, Image, Key, Layer, Panel, Row, Series, Stroke, Text, View};

/// 何を重ねるか
#[derive(Debug, Clone, PartialEq)]
pub enum Overlay {
    /// 値を変える前の結果（全部の線を点線で。描く側が薄くする）
    Prev,
    /// 比べる相手（名前は凡例に出す文書の名前）。合う線（同じ名前・色・線の種類）だけ重ね、合わない線は注意に出す
    Other(Text),
}

/// 線の見分けの鍵（名前・色・線の種類・点の印）と、同じ鍵の何本目か
fn keys(series: &[Series]) -> Vec<(String, usize)> {
    let mut seen: Vec<String> = Vec::new();
    series
        .iter()
        .map(|s| {
            let k = format!("{:?}|{:?}|{:?}|{}", s.name, s.tone, s.stroke, s.dots);
            let n = seen.iter().filter(|x| **x == k).count();
            seen.push(k.clone());
            (k, n)
        })
        .collect()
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
pub(crate) fn text_diff(now: &str, theirs: &str) -> Option<String> {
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

/// 差の色の図（今 − 相手、青→赤で 0 を中心に）。合わなければ理由
fn diff_image(a: &Image, b: &Image) -> Result<Image, Text> {
    if !a.rgb.is_empty() || !b.rgb.is_empty() {
        return Err(Text::new("Color images have no difference"));
    }
    if !same_grid(a, b) {
        return Err(Text::of(
            "The grids differ ({} × {} and {} × {}, or a different extent)",
            vec![
                Arg::Raw(a.w.to_string()),
                Arg::Raw(a.h.to_string()),
                Arg::Raw(b.w.to_string()),
                Arg::Raw(b.h.to_string()),
            ],
        ));
    }
    let values = a.values.iter().zip(&b.values).map(|(x, y)| x - y).collect();
    Ok(Image {
        values,
        log: false,
        fringes: false,
        ..a.clone()
    }
    .auto(
        super::Colormap::CoolWarm,
        Text::of("Δ {}", vec![a.value.clone().into()]),
    ))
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
        match diff_image(a, b) {
            Ok(im) => dp.image = Some(im),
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
                f.notes.push(Text::of(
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
                f.notes.push(Text::of(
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
                f.notes.push(Text::of(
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
            let mut any = false;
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
                let now = keys(&p.series);
                let add: Vec<Series> = match name {
                    None => op
                        .series
                        .iter()
                        .map(|s| Series {
                            stroke: Stroke::Dotted,
                            legend: false,
                            layer: Layer::Prev,
                            ..s.clone()
                        })
                        .collect(),
                    Some(name) => {
                        let theirs = keys(&op.series);
                        let mut out = Vec::new();
                        for (s, k) in op.series.iter().zip(&theirs) {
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
                p.series.extend(add);
            }
            if let (Some(name), true, true) = (name, keyed, any) {
                v.key.push(Key::stroke(Stroke::Dotted, name.clone()));
            }
            if let Some(name) = name {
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
            f.notes.push(Text::of(
                "{} curves of {} have no match here (different fields, wavelengths or settings)",
                vec![Arg::Raw(missing.to_string()), name.clone().into()],
            ));
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::{Axis, Colormap, FigureCx, Panel, Tone, View};

    fn fig(curves: &[(&str, Stroke)]) -> Figure {
        let mut p = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
        for (n, s) in curves {
            p.series.push(
                Series::xy(Text::raw(*n), Tone::Field(1), &[0.0, 1.0], &[1.0, 0.5]).stroke(*s),
            );
        }
        Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)])
    }

    #[test]
    fn other_overlays_matching_curves_only() {
        let a = fig(&[("F1", Stroke::Solid), ("F1", Stroke::Dashed)]);
        let b = fig(&[
            ("F1", Stroke::Solid),
            ("F1", Stroke::Dashed),
            ("F2", Stroke::Solid),
        ]);
        let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
        let s = &o.views[0].panels[0].series;
        assert_eq!(s.len(), 4);
        assert_eq!(s[2].layer, Layer::Other);
        assert_eq!(s[2].stroke, Stroke::Dotted);
        assert_eq!(s[3].stroke, Stroke::DashDot);
        assert_eq!(s[2].name.english(), "F1 — B");
        assert_eq!(o.notes.len(), 1, "{:?}", o.notes);
        assert!(o.notes[0].english().starts_with("1 curves of B"));
        // 前の結果は全部を点線で
        let p = a.overlay(&b, &Overlay::Prev);
        let s = &p.views[0].panels[0].series;
        assert_eq!(s.len(), 5);
        assert!(s[2..]
            .iter()
            .all(|x| x.layer == Layer::Prev && x.stroke == Stroke::Dotted && !x.legend));
        // 見方の数が違えば重ねない
        let mut c = b.clone();
        c.views.push(View::default());
        let o = a.overlay(&c, &Overlay::Other(Text::raw("B")));
        assert_eq!(o.views[0].panels[0].series.len(), 2);
        assert_eq!(o.notes.len(), 1);
    }

    #[test]
    fn other_widens_fixed_axes_and_notes_different_fields() {
        let mut a = fig(&[("F1", Stroke::Solid)]);
        a.views[0].panels[0].y.range = Some([0.0, 1.0]);
        a.fields = vec![[0.0, 0.0], [0.0, 10.0]];
        let mut b = fig(&[("F1", Stroke::Solid)]);
        b.views[0].panels[0].series[0].points[0][1] = 1.5;
        b.fields = vec![[0.0, 0.0], [0.0, 12.0]];
        let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
        assert_eq!(o.views[0].panels[0].y.range, Some([0.0, 1.5]));
        assert!(
            o.notes
                .iter()
                .any(|n| n.english().contains("different fields")),
            "{:?}",
            o.notes
        );
        // 前の結果は軸を変えない（範囲の外は切る）
        let p = a.overlay(&b, &Overlay::Prev);
        assert_eq!(p.views[0].panels[0].y.range, Some([0.0, 1.0]));
    }

    fn map(values: Vec<f64>, w: usize) -> Figure {
        let h = values.len() / w;
        let x: Vec<f64> = (0..w).map(|i| i as f64).collect();
        let y: Vec<f64> = (0..h).map(|i| i as f64).collect();
        let rows: Vec<Vec<f64>> = values.chunks(w).map(|r| r.to_vec()).collect();
        let im = Image::from_rows(&x, &y, &rows)
            .unwrap()
            .auto(Colormap::CoolWarm, Text::raw("W"));
        let p = Panel::image(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")), im);
        Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)])
    }

    #[test]
    fn other_adds_partner_and_difference_maps() {
        let a = map(vec![0.0, 0.5, 1.0, f64::NAN], 2);
        let b = map(vec![0.25, 0.5, -1.0, 2.0], 2);
        let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
        assert_eq!(o.views.len(), 3);
        assert_eq!(o.views[0].label.english(), "This document");
        assert_eq!(o.views[1].label.english(), "B");
        assert_eq!(o.views[2].label.english(), "Difference from B");
        let im = |k: usize| o.views[k].panels[0].image.clone().unwrap();
        // 今と相手は同じ色の範囲
        assert_eq!(im(0).range, im(1).range);
        assert_eq!(im(0).range, [-2.0, 2.0]);
        // 差は今 − 相手（同じ画素の並び）
        let d = im(2);
        let (ia, ib) = (im(0), im(1));
        for k in 0..4 {
            let want = ia.values[k] - ib.values[k];
            assert!(
                (d.values[k] - want).abs() < 1e-15 || (want.is_nan() && d.values[k].is_nan()),
                "{k}"
            );
        }
        assert_eq!(d.value.english(), "Δ W");
        // 格子が違えば差は出さず理由を出す
        let c = map(vec![0.0; 6], 3);
        let o = a.overlay(&c, &Overlay::Other(Text::raw("B")));
        assert!(o.views[2].panels[0].image.is_none());
        assert!(o.views[2].notes[0].english().contains("grids differ"));
        // 前の結果は色の図に何もしない
        assert_eq!(a.overlay(&b, &Overlay::Prev).views.len(), 1);
    }

    #[test]
    fn other_adds_table_columns() {
        let rows = |v: &[(&str, &str)]| {
            Panel::rows(
                v.iter()
                    .map(|(l, x)| Row::new(Text::raw(*l), Text::raw(*x)))
                    .collect(),
            )
        };
        let f = |p: Panel| Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)]);
        let a = f(rows(&[
            ("EFL", "50.000 mm"),
            ("F/#", "2.8"),
            ("Glass", "N-BK7"),
        ]));
        let b = f(rows(&[("EFL", "49.250 mm"), ("Glass", "N-SF6")]));
        let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
        let p = &o.views[0].panels[0];
        let more = |k: usize| {
            p.table[k]
                .more
                .iter()
                .map(Text::english)
                .collect::<Vec<_>>()
        };
        assert_eq!(more(0), ["49.250 mm", "+0.750 mm"]);
        assert_eq!(more(1), ["—", "—"]);
        assert_eq!(more(2), ["N-SF6", "—"]);
        assert_eq!(p.head.len(), 4);
        assert_eq!(text_diff("1.5e-3", "1.0e-3").as_deref(), Some("+5.0e-4"));
        assert_eq!(text_diff("1 mm", "2 µm"), None);
    }
}
