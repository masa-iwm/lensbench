//! 拡張のクレートが SDK の名前だけで図の記述を作れる（`Analysis::figure` の返り値）

use lensbench_sdk::analysis::figure::{Axis, Figure, FigureCx, Panel, Series, Text, Tone, View};

#[test]
fn an_extension_builds_a_figure_from_the_sdk() {
    let mut p = Panel::new(Axis::new(Text::raw("x")), Axis::new(Text::raw("y")));
    p.series.push(Series::new(
        Text::raw("a"),
        Tone::Index(0),
        vec![[0.0, 1.0], [1.0, 2.0]],
    ));
    let f = Figure::new(
        Text::raw("Extension"),
        &FigureCx::default(),
        vec![View::single(p)],
    );
    assert!(f.has_content());
}
