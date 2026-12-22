//! `lensbench_analysis::figure` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::*;

#[test]
fn numbers_without_trailing_zeros() {
    assert_eq!(num(1.27e-8), "1.27e-8");
    assert_eq!(num(5e-10), "5e-10");
    assert_eq!(num(-2.5e-7), "-2.5e-7");
    assert_eq!(num(2.5e7 + 0.5), "2.5e7");
    assert_eq!(num(1.234565e-4), "1.23457e-4");
    assert_eq!(sig(1.270000001e-8, 6), "1.27e-8");
    assert_eq!(sig(0.5, 6), "0.5");
    assert_eq!(sig(52.534123, 6), "52.5341");
}

#[test]
fn text_fills_and_translates() {
    let t = Text::with("Field {} {}", &[&2, &"(0, 1)"]);
    assert_eq!(t.english(), "Field 2 (0, 1)");
    let ja = t.localize(&|k| {
        assert_eq!(k, "Field {} {}");
        "視野 {} {}".to_string()
    });
    assert_eq!(ja, "視野 2 (0, 1)");
    // 訳さない文字は鍵を引かない
    assert_eq!(
        Text::raw("0.5 µm").localize(&|_| panic!("not translated")),
        "0.5 µm"
    );
    assert_eq!(fill("a {} b {}", &["1".into()]), "a 1 b {}");
    // 穴の訳す語も訳す
    let n = Text::of("{} [{}]", vec![Text::new("Sag").into(), "mm".into()]);
    assert_eq!(
        n.localize(&|k| if k == "Sag" {
            "サグ".into()
        } else {
            k.into()
        }),
        "サグ [mm]"
    );
}

#[test]
fn segments_split_at_nan() {
    let s = Series::xy(
        Text::raw("s"),
        Tone::Index(0),
        &[0.0, 1.0, 2.0, 3.0, 4.0],
        &[1.0, f64::NAN, 2.0, 3.0, f64::NAN],
    );
    assert_eq!(
        s.segments(),
        vec![vec![[0.0, 1.0]], vec![[2.0, 2.0], [3.0, 3.0]]]
    );
}

#[test]
fn image_rows_put_plus_y_on_top() {
    // y が増える行の並び → 行 0 が大きい y。x が減る並びは左右を返す
    let im = Image::from_rows(
        &[1.0, 0.0],
        &[0.0, 1.0],
        &[vec![1.0, 2.0], vec![3.0, f64::NAN]],
    )
    .unwrap();
    assert_eq!(im.extent, [-0.5, 1.5, -0.5, 1.5]);
    assert!(im.values[0].is_nan());
    assert_eq!(im.values[1..], [3.0, 2.0, 1.0]);
    assert_eq!(im.at(1.0, 0.0), Some(1.0));
    assert_eq!(im.at(0.0, 1.0), None);
    let c = im.clone().auto(Colormap::CoolWarm, Text::raw("v"));
    assert_eq!(c.range, [-3.0, 3.0]);
    assert_eq!(im.auto(Colormap::Viridis, Text::raw("v")).range, [1.0, 3.0]);
    assert!(Image::from_rows(&[0.0], &[0.0, 1.0], &[vec![1.0]]).is_none());
    // 中心がどれも同じ値でも幅を持つ（視野が軸上だけの系の視野の格子）
    let im = Image::from_rows(&[0.0; 3], &[2.0; 2], &[vec![1.0; 3], vec![1.0; 3]]).unwrap();
    assert_eq!(im.extent, [-0.5, 0.5, 1.5, 2.5]);
    assert_eq!(im.at(0.0, 2.0), Some(1.0));
}

#[test]
fn names() {
    let fx = FigureCx {
        wavelengths: vec![0.58756],
        fields: vec![[0.0, 14.0]],
    };
    assert_eq!(fx.field_name(1).english(), "Field 1 (0, 14)");
    assert_eq!(fx.field_name(3).english(), "Field 3");
    assert_eq!(fx.wave_name(1).english(), "0.5876 µm");
    assert_eq!(fx.wave_name(2).english(), "Wavelength 2");
    assert_eq!(sig(-1234.5, 2), "-1200");
}

/// 書いた図の記述は読み戻せる（スクリプトが作る図も同じ形で読む）
#[test]
fn written_figure_reads_back() {
    let mut p = Panel {
        title: Some(Text::of(
            "Field {}",
            vec!["1".into(), Text::raw("x").into()],
        )),
        x: Axis::new(Text::raw("x")).range(0.0, 1.0),
        y: Axis::new(Text::raw("y")),
        ..Default::default()
    };
    p.series.push(Series::new(
        Text::raw("a"),
        Tone::Wave(2),
        vec![[0.0, 1.0], [1.0, 2.0]],
    ));
    p.table.push(Row::new(Text::raw("k"), Text::raw("v")));
    let f = Figure {
        title: Text::raw("Script"),
        views: vec![View {
            panels: vec![p],
            ..Default::default()
        }],
        wavelengths: vec![0.55],
        ..Default::default()
    };
    let back: Figure = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
    assert_eq!(back, f);
}

/// 手で書く短い形: 文は文字だけ、省いた項目は既定、null は NaN
#[test]
fn short_form_reads() {
    let f: Figure = serde_json::from_str(
        r#"{"title": "Merit", "views": [{"panels": [{"x": {"label": "trial"},
            "series": [{"name": "rms", "points": [[0, 1], [1, null], [2, 3]]}]}]}]}"#,
    )
    .unwrap();
    assert_eq!(f.title.key, "Merit");
    let s = &f.views[0].panels[0].series[0];
    assert!(s.legend && s.tone == Tone::Index(0) && s.points[1][1].is_nan());
}

#[test]
fn colormap_colors() {
    // 色の表の端の色（GUI・SVG で同じ色）。NaN は下の端
    assert_eq!(Colormap::Gray.rgb(1.0), [255, 255, 255]);
    assert_eq!(Colormap::Viridis.rgb(0.0), [0x44, 0x01, 0x54]);
    assert_eq!(Colormap::CoolWarm.rgb(f64::NAN), [0x3B, 0x4C, 0xC0]);
}
