//! `lensbench_engine::report::plot` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::{Axis, Figure, Panel, Stroke, Tone};

use lensbench_engine::report::plot::*;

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
