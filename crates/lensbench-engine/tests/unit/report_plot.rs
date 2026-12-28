//! `lensbench_engine::report::plot` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::{Axis, Figure, Panel, Stroke, Tone};

use lensbench_engine::report::plot::*;

/// 見方 1 つで、凡例つきの線 2 本ずつのグラフ n 枚・cols 列
fn graphs(cols: usize, n: usize) -> Figure {
    use lensbench_analysis::figure::{Series, Text, View};
    let mut p = Panel::new(
        Axis::new(Text::raw("x")),
        Axis::new(Text::raw("y")).range(0.0, 1.0),
    );
    for (k, name) in ["a", "b"].into_iter().enumerate() {
        let s = Series::xy(Text::raw(name), Tone::Index(k), &[0.0, 1.0], &[1.0, 1.0]);
        p.series.push(s);
    }
    Figure {
        title: Text::raw("t"),
        views: vec![View {
            columns: cols,
            panels: vec![p; n],
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn many_columns_narrow_the_graphs() {
    // 幅はグラフと左右の余白 12
    let width = |cols, n| {
        let s = figure_svg(&graphs(cols, n), &|k| k.to_string());
        let t = s.split("width=\"").nth(1).unwrap();
        t[..t.find('"').unwrap()].parse::<f64>().unwrap()
    };
    assert_eq!(width(1, 1), 664.0);
    assert_eq!(width(2, 4), 984.0);
    assert_eq!(width(4, 4), 1464.0);
}

/// レポートは 1 つの HTML に図を何枚も入れる。図どうしで重なる id があると、ほかの図の枠で切れる
#[test]
fn figures_on_one_page_do_not_share_ids() {
    let s = figure_svg(&graphs(2, 4), &|k| k.to_string());
    assert!(!s.contains(" id=") && !s.contains("url(#"), "{s}");
}

/// 見方は全部を並べ、凡例は見方ごとに 1 つ。長い凡例も紙では省かない
#[test]
fn every_view_and_the_whole_legend_are_drawn() {
    use lensbench_analysis::figure::{Series, Text};
    let mut f = graphs(1, 2);
    f.views.push(f.views[0].clone());
    for (k, v) in f.views.iter_mut().enumerate() {
        v.label = Text::raw(format!("view {k}"));
        v.notes = vec![Text::raw(format!("note {k}"))];
    }
    f.notes = (0..5)
        .map(|k| Text::raw(format!("figure note {k}")))
        .collect();
    for k in 0..60 {
        let name = Text::raw(format!("a rather long name of the configuration {k:02}"));
        let s = Series::xy(name, Tone::Index(k), &[0.0, 1.0], &[0.0, 1.0]);
        f.views[1].panels[0].series.push(s);
    }
    let s = figure_svg(&f, &|k| k.to_string());
    let count = |t: &str| s.matches(&format!(">{t}</text>")).count();
    for t in [
        "view 0",
        "view 1",
        "note 0",
        "note 1",
        "figure note 0",
        "figure note 4",
    ] {
        assert_eq!(count(t), 1, "{t}");
    }
    assert_eq!(count("a"), 2);
    for k in 0..60 {
        assert_eq!(
            count(&format!("a rather long name of the configuration {k:02}")),
            1
        );
    }
}

#[test]
fn figure_escapes_and_cuts_lines() {
    use lensbench_analysis::figure::{Series, Text, View};
    let mut p = Panel::new(Axis::new(Text::raw("s&t")), Axis::new(Text::raw("y")));
    p.series.push(
        Series::xy(
            Text::raw("p&q"),
            Tone::Field(1),
            &[0.0, 1.0, 2.0, 3.0, 4.0],
            &[0.0, 0.5, f64::NAN, 1.0, 2.0],
        )
        .stroke(Stroke::Dashed),
    );
    let f = Figure {
        title: Text::raw("a<b"),
        views: vec![View::single(p)],
        ..Default::default()
    };
    let s = figure_svg(&f, &|k| k.to_string());
    assert!(
        s.contains("a&lt;b") && s.contains("s&amp;t") && s.contains("p&amp;q"),
        "{s}"
    );
    // NaN で線が切れて M が 2 つ（破線は、凡例の見本とこの線）
    let dashed = s.split("<path d=\"").filter(|p| {
        let look = &p[..p.find("/>").unwrap_or(p.len())];
        look.contains("stroke-dasharray=\"6 4\"")
    });
    let cuts: Vec<usize> = dashed
        .map(|p| p[..p.find('"').unwrap()].matches('M').count())
        .collect();
    assert_eq!(cuts, [1, 2], "{s}");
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
            ..Tick::default()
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
    // 縦横の縮尺をそろえた図の画素は正方形に置く
    let t = &s[s.find("<image").unwrap()..];
    let of = |k: &str| {
        let t = &t[t.find(k).unwrap() + k.len()..];
        t[..t.find('"').unwrap()].parse::<f64>().unwrap()
    };
    let (w, h) = (of(" width=\""), of(" height=\""));
    assert!(w == h && w > 250.0, "{w} {h}");
    assert!(s.contains("Sum&amp;"));
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
}

/// 視野が軸上 1 つの系の地図（座標がどれも同じ値）も描く。前は幅 0 の枠で NaN の座標が並んだ
#[test]
fn a_map_of_one_place_is_drawn() {
    use lensbench_analysis::figure::{Colormap, Image, Text, View};
    let im = Image::from_rows(&[0.0; 3], &[0.0; 3], &vec![vec![-5.6; 3]; 3])
        .unwrap()
        .auto(Colormap::CoolWarm, Text::raw("v"));
    let p = Panel::image(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")), im);
    let f = Figure {
        views: vec![View::single(p)],
        ..Default::default()
    };
    let s = figure_svg(&f, &|k| k.to_string());
    // 画素（base64）を除いた字
    let (head, rest) = s.split_once("href=\"").expect("an image");
    let tail = rest.split_once('"').unwrap().1;
    assert!(
        !head.contains("NaN") && !tail.contains("NaN"),
        "{head}{tail}"
    );
}
