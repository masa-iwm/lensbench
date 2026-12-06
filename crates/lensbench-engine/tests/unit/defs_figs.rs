//! `lensbench_engine::defs::figs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::{Colormap, FigureCx};

use lensbench_engine::defs::figs::*;
use serde_json::json;

#[test]
fn interference_grid_rows() {
    // 2×2、j = 0 が下（y の小さい側）
    let v = json!({
        "mode": "detector", "quantity": "intensity", "nx": 2, "ny": 2,
        "top_left_pixel_center_mm": [-0.5, 0.5], "pixel_mm": 1.0,
        "grid": [1.0, 2.0, 3.0, null],
    });
    let g = interference_image(&v, true).unwrap();
    assert_eq!(g.extent, [-1.0, 1.0, -1.0, 1.0]);
    assert_eq!(g.at(-0.5, 0.5), Some(3.0));
    assert_eq!(g.at(0.5, 0.5), None);
    assert_eq!(g.at(0.5, -0.5), Some(2.0));
    assert_eq!((g.colors, g.range), (Colormap::Gray, [0.0, 3.0]));
    let p = json!({
        "mode": "pupil", "quantity": "opd", "nx": 2, "ny": 2, "pupil_min": -0.5,
        "pupil_step": 1.0, "grid": [0.0, 0.0, 1.0, -2.0],
    });
    let g = interference_image(&p, true).unwrap();
    assert_eq!(g.values, vec![1.0, -2.0, 0.0, 0.0]);
    assert_eq!(g.range, [-2.0, 2.0]);
    assert!(interference(&p, &FigureCx::default()).is_some());
    assert!(interference_image(&json!({ "nx": 2, "ny": 2 }), true).is_none());
}

#[test]
fn pop_image_and_sections() {
    let v = json!({ "x": [-1.0, 0.0, 1.0], "y": [-0.5, 0.5],
        "irradiance_x": [0.0, 1.0, 0.0], "irradiance_y": [0.5, 0.5],
        "grid_irradiance": [1.0, 2.0, 3.0, 4.0, 5.0, 6.0], "output": {} });
    let f = pop(&v, &FigureCx::default()).unwrap();
    let p = &f.views[0].panels;
    assert_eq!(p.len(), 2);
    let im = p[0].image.as_ref().unwrap();
    assert_eq!(im.values, vec![4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
    assert_eq!(im.extent, [-1.5, 1.5, -1.0, 1.0]);
    assert_eq!(p[1].series.len(), 2);
}

#[test]
fn image_sim_rgb() {
    let f = image_sim(
        (1, 1),
        1.0,
        [0.0, 0.0],
        &[vec![1.0], vec![0.5], vec![0.0]],
        &[],
        &FigureCx::default(),
    )
    .unwrap();
    let im = f.views[0].panels[0].image.as_ref().unwrap();
    assert_eq!(im.pixels(0.0, 1.0), vec![[255, 128, 0, 255]]);
    assert!(f.has_content());
}
