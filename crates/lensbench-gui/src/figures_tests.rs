//! figures の試験（figures.rs から分けた）
use super::*;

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
    assert_eq!(default_freqs(Some(325.4)), vec![33.0, 81.0, 160.0]);
    assert_eq!(default_freqs(None), vec![10.0, 20.0, 40.0]);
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
    assert!((interferogram(&g, &FringeCfg::default()).v[0] - 0.5).abs() < 1e-12);
    // scale 2（ダブルパス）: Δ = 0.5 → 0
    let f = FringeCfg {
        scale: 2.0,
        ..FringeCfg::default()
    };
    assert!(interferogram(&g, &f).v[0].abs() < 1e-12);
}
