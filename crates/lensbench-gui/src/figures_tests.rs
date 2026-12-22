//! figures の試験（figures.rs から分けた）
use super::*;
use serde_json::json;

#[test]
fn params_and_freqs() {
    let mut m = Map::new();
    figure_params("wavefront", &mut m, None, true);
    assert_eq!(m["map"], json!(true));
    let mut m = Map::new();
    figure_params("wavefront", &mut m, None, false);
    assert!(m.is_empty());
    figure_params("mtf-focus", &mut m, None, false);
    assert_eq!(m["freqs"], json!([10.0, 20.0, 40.0]));
    let mut m = Map::new();
    m.insert("freqs".into(), json!([5]));
    figure_params("mtf-field", &mut m, Some(300.0), true);
    assert_eq!(m["freqs"], json!([5]));
    assert!(has_figure("interference") && !has_figure("info"));
    let mut m = Map::new();
    figure_params("interference", &mut m, None, true);
    assert_eq!(m["grid"], json!(true));
    let mut m = Map::new();
    figure_params("wavefront", &mut m, None, true);
    assert_eq!(m["map"], json!(true));
}

#[test]
fn fringes_pass_the_settings() {
    // 格子の式は lensbench-draw の raster の試験。ここは FringeCfg の値が渡るかだけ
    let g = Grid {
        w: 1,
        h: 1,
        v: vec![0.25],
        extent: [-1.0, 1.0, -1.0, 1.0],
    };
    // 既定（scale 1、傾きなし）: W = 0.25 波 → 0.5
    let shown = |f: FringeCfg| {
        let [scale, x, y] = f.look().expect("fringes");
        g.interferogram(scale, x, y).v[0]
    };
    let on = FringeCfg {
        on: true,
        ..FringeCfg::default()
    };
    assert_eq!(FringeCfg::default().look(), None);
    assert!((shown(on) - 0.5).abs() < 1e-12);
    // scale 2（ダブルパス）: Δ = 0.5 → 0
    let f = FringeCfg { scale: 2.0, ..on };
    assert!(shown(f).abs() < 1e-12);
}

/// スクリプトの図は、結果が同じまま言語を替えても、描いた字が今の言語になる
#[test]
fn a_given_figure_follows_the_language() {
    use crate::i18n::{self, Lang};
    use lensbench_analysis::figure::{Axis, Figure, Panel, Series, Text, Tone, View};
    let _g = crate::serve_lock();
    let x = Axis {
        label: Text::new("Spatial frequency"),
        ..Axis::default()
    };
    let mut p = Panel::new(x, Axis::default());
    let line = vec![[0.0, 0.0], [1.0, 1.0]];
    p.series = vec![Series::new(Text::raw("a"), Tone::Field(1), line)];
    let v = View {
        columns: 1,
        panels: vec![p],
        ..View::default()
    };
    let f = Figure {
        views: vec![v],
        ..Figure::default()
    };
    let ctx = egui::Context::default();
    let mut st = FigState::default();
    let mut words = |lang| {
        i18n::set(lang);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 400.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            assert!(crate::figure_view::show_given(ui, (1, "a"), 7, &f, &mut st));
        });
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        };
        out.shapes.iter().filter_map(text).collect::<Vec<_>>()
    };
    let has = |l: &[String], t: &str| l.iter().any(|x| x == t);
    let (en, ja) = (words(Lang::En), words(Lang::Ja));
    i18n::set(Lang::En);
    assert!(has(&en, "Spatial frequency"), "{en:?}");
    assert!(
        has(&ja, "空間周波数") && !has(&ja, "Spatial frequency"),
        "{ja:?}"
    );
}
