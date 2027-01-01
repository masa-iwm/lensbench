//! `lensbench_analysis::figure::overlay` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::overlay::Overlay;
use lensbench_analysis::figure::{Figure, Image, Layer, Row, Series, Stroke, Text};

use lensbench_analysis::figure::overlay::*;
use lensbench_analysis::figure::{Axis, Colormap, FigureCx, Key, Panel, Tick, Tone, View};

fn fig(curves: &[(&str, Stroke)]) -> Figure {
    let mut p = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
    for (n, s) in curves {
        p.series
            .push(Series::xy(Text::raw(*n), Tone::Field(1), &[0.0, 1.0], &[1.0, 0.5]).stroke(*s));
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
    assert_eq!(o.warnings.len(), 1, "{:?}", o.warnings);
    assert!(o.warnings[0].english().starts_with("1 curves of B"));
    // 前の結果は全部を点線で
    let p = a.overlay(&b, &Overlay::Prev);
    let s = &p.views[0].panels[0].series;
    assert_eq!(s.len(), 5);
    assert!(s[2..]
        .iter()
        .all(|x| x.layer == Layer::Prev && x.stroke == Stroke::Dotted));
    // 凡例には 1 つの名前で出す。見方が凡例を持つなら、そこに足す
    assert!(s[2..]
        .iter()
        .all(|x| x.legend && x.name.english() == "Before the change"));
    let mut keyed = a.clone();
    keyed.views[0].key = vec![Key::stroke(Stroke::Solid, Text::raw("T"))];
    let p = keyed.overlay(&b, &Overlay::Prev);
    let v = &p.views[0];
    assert!(!v.panels[0].series[2].legend);
    assert_eq!(v.key[1].label.english(), "Before the change");
    assert_eq!(v.key[1].stroke, Some(Stroke::Dotted));
    // 見方の数が違えば重ねない
    let mut c = b.clone();
    c.views.push(View::default());
    let o = a.overlay(&c, &Overlay::Other(Text::raw("B")));
    assert_eq!(o.views[0].panels[0].series.len(), 2);
    assert_eq!(o.warnings.len(), 1);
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
        o.warnings
            .iter()
            .any(|n| n.english().contains("different fields")),
        "{:?}",
        o.warnings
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
    // 格子が違えば、相手を今の格子に補間して引き、そう書く（z = x + 10 y は補間でもそのまま）
    let plane = |x: &[f64], y: &[f64]| {
        let rows: Vec<Vec<f64>> = (y.iter())
            .map(|y| x.iter().map(|x| x + 10.0 * y).collect())
            .collect();
        let im = Image::from_rows(x, y, &rows).unwrap();
        let im = im.auto(Colormap::CoolWarm, Text::raw("W"));
        let p = Panel::image(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")), im);
        Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)])
    };
    let now = plane(&[0.0, 1.0, 2.0, 3.0], &[0.0, 1.0]);
    let other = plane(&[-0.5, 0.25, 1.0, 1.75, 2.5], &[-0.5, 0.5, 1.5]);
    let o = now.overlay(&other, &Overlay::Other(Text::raw("B")));
    let d = o.views[2].panels[0].image.clone().unwrap();
    assert!(o.views[2].notes[0].english().contains("interpolated"));
    for (k, v) in d.values.iter().enumerate() {
        // x = 3 は相手の範囲の外
        assert!(
            if k % 4 == 3 {
                v.is_nan()
            } else {
                v.abs() < 1e-12
            },
            "{k}: {v}"
        );
    }
    // 重ならなければ理由を出す
    let far = plane(&[10.0, 11.0], &[0.0, 1.0]);
    let o = now.overlay(&far, &Overlay::Other(Text::raw("B")));
    assert!(o.views[2].panels[0].image.is_none());
    assert!(o.views[2].notes[0].english().contains("do not overlap"));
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

/// 軸の単位が違えば（長さと、アフォーカルに切り替えた後の角度など）重ねない。比べる相手なら理由を書く
#[test]
fn curves_in_other_units_are_not_overlaid() {
    let of = |unit: &str| {
        let mut f = fig(&[("F1", Stroke::Solid)]);
        f.views[0].panels[0].y.unit = unit.into();
        f
    };
    let (um, mrad) = (of("µm"), of("mrad"));
    for how in [Overlay::Prev, Overlay::Other(Text::raw("B"))] {
        let o = um.overlay(&mrad, &how);
        assert_eq!(o.views[0].panels[0].series.len(), 1);
        let said = (o.views[0].notes.iter()).any(|n| n.english().contains("different quantities"));
        assert_eq!(said, matches!(how, Overlay::Other(_)));
        assert_eq!(um.overlay(&um, &how).views[0].panels[0].series.len(), 2);
    }
}

/// 物体高と像高は単位が同じ mm でも重ねない。像高どうし（近軸・実光線）は重ねる
#[test]
fn object_heights_and_image_heights_are_not_overlaid() {
    use lensbench_core::system::FieldKind::*;
    let of = |k| {
        let mut f = fig(&[("F1", Stroke::Solid)]);
        f.views[0].panels[0].x = Axis::of_field(k, "mm");
        f
    };
    let n = |a, b| {
        let o = of(a).overlay(&of(b), &Overlay::Prev);
        o.views[0].panels[0].series.len()
    };
    assert_eq!(n(ObjectHeight, ParaxialImageHeight), 1);
    assert_eq!(n(RealImageHeight, ParaxialImageHeight), 2);
}

/// 見出しに書いた値は、比べる相手の値と差を並べた表になる（スポットの半径）
#[test]
fn readings_become_a_table_with_the_difference() {
    let one = |v: &str| {
        let mut f = fig(&[("F1", Stroke::Solid)]);
        f.views[0].panels[0].readings = vec![Row::new(Text::raw("RMS"), Text::raw(v))];
        f
    };
    let o = one("2.31 µm").overlay(&one("5.68 µm"), &Overlay::Other(Text::raw("B")));
    let t = o.views[0].panels.last().unwrap();
    let cells: Vec<String> = [&t.table[0].value]
        .into_iter()
        .chain(&t.table[0].more)
        .map(Text::english)
        .collect();
    assert_eq!(cells, ["2.31 µm", "5.68 µm", "-3.37 µm"]);
    assert_eq!(t.head[2].english(), "B");
    // 比べていなければ表は出ない
    assert_eq!(one("1 µm").views[0].panels.len(), 1);
}

/// 値の列が 2 つ以上ある表（状態の比較など）は、列ごとの差の行になる。列は見出しで合わせる
#[test]
fn a_table_with_several_columns_gets_a_difference_row() {
    let f = |head: &[&str], v: &[&str]| {
        let mut p = Panel::rows(vec![Row {
            more: v[1..].iter().map(|x| Text::raw(*x)).collect(),
            ..Row::new(Text::raw("EFL"), Text::raw(v[0]))
        }]);
        p.head = head.iter().map(|x| Text::raw(*x)).collect();
        Figure::new(Text::raw("t"), &FigureCx::default(), vec![View::single(p)])
    };
    let now = f(&["", "wide", "mid", "tele"], &["10.0", "20.0", "40.0"]);
    let then = f(&["", "wide", "tele"], &["9.5", "42.0"]);
    let o = now.overlay(&then, &Overlay::Other(Text::raw("B")));
    let p = &o.views[0].panels[0];
    assert_eq!((p.table.len(), p.head.len()), (2, 4));
    let r = &p.table[1];
    assert_eq!(r.label.english(), "Difference from B");
    let cells = std::iter::once(&r.value).chain(&r.more).map(Text::english);
    assert_eq!(cells.collect::<Vec<_>>(), ["+0.5", "—", "-2.0"]);
}

/// 何の線・目盛りかを書いた図は、並びの順でなく、同じ物どうしを重ねる（今の図に無い物は重ねない）
#[test]
fn named_curves_and_ticks_meet_their_own_kind() {
    let make = |ids: &[&str]| {
        let at: Vec<f64> = (0..ids.len()).map(|k| k as f64).collect();
        let ticks = at.iter().zip(ids).map(|(&at, id)| Tick {
            at,
            label: Text::raw(*id),
            id: id.to_string(),
        });
        let axis = Axis::new(Text::raw("F")).ticks(ticks.collect());
        let value = |id: &str| id.len() as f64;
        let mut a = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
        for (k, id) in ids.iter().enumerate() {
            let y = [value(id), value(id)];
            let s = Series::xy(Text::raw(*id), Tone::Index(k), &[0.0, 1.0], &y);
            a.series.push(s.id(id.to_string()));
        }
        let y: Vec<f64> = ids.iter().map(|id| value(id)).collect();
        let mut b = Panel::new(axis.clone(), Axis::new(Text::raw("y")));
        b.series = vec![Series::xy(Text::raw("best"), Tone::Index(0), &at, &y)];
        let im = Image::from_rows(&at, &[0.0, 1.0], &[y.clone(), y]).unwrap();
        let c = Panel::image(axis, Axis::new(Text::raw("y")), im);
        let views = [a, b, c].map(View::single).to_vec();
        Figure::new(Text::raw("t"), &FigureCx::default(), views)
    };
    let now = make(&["open", "F/16", "F/5.6"]);
    let old = make(&["open", "F/8", "F/16"]);
    let p = now.overlay(&old, &Overlay::Prev);
    let s = &p.views[0].panels[0].series[3..];
    let got: Vec<_> = s.iter().map(|s| (s.id.as_str(), s.tone)).collect();
    assert_eq!(got, [("open", Tone::Index(0)), ("F/16", Tone::Index(1))]);
    let s = &p.views[1].panels[0].series;
    assert_eq!(s[1].points, [[0.0, 4.0], [1.0, 4.0]]);
    // 比べる相手: 合わない線は数を言い、列の違う色の図は引かない
    let o = now.overlay(&old, &Overlay::Other(Text::raw("B")));
    assert_eq!(o.views[0].panels[0].series.len(), 5);
    assert!(o.warnings[0].english().starts_with("1 curves of B"));
    let last = o.views.last().unwrap();
    assert!(last.panels[0].image.is_none(), "{:?}", last.notes);
    let same = now.overlay(&now, &Overlay::Other(Text::raw("B")));
    assert!(same.views.last().unwrap().panels[0].image.is_some());
}
