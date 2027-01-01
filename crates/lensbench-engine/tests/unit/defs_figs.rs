//! `lensbench_engine::defs::figs` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::{Colormap, FigureCx, Image};

use lensbench_engine::defs::figs::*;
use serde_json::{json, Value};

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
        (&[vec![1.0], vec![0.5], vec![0.0]], None),
        (json!(null), json!(null)),
        &[],
        &FigureCx::default(),
    )
    .unwrap();
    let im = f.views[0].panels[0].image.as_ref().unwrap();
    assert_eq!(im.pixels(0.0, 1.0), vec![[255, 128, 0, 255]]);
    assert!(f.has_content());
}

/// 補正した画像があれば、補正の前と後の 2 枚を並べる
#[test]
fn image_sim_draws_before_and_after_the_correction() {
    let (before, after) = (vec![vec![0.25, 0.5]], vec![vec![0.5, 0.75]]);
    let f = image_sim(
        (2, 1),
        1.0,
        [0.0, 0.0],
        (&before, Some(&after)),
        (json!({ "white": 1.0, "gamma": 1.0 }), json!({})),
        &[],
        &FigureCx::default(),
    )
    .unwrap();
    let p: Vec<_> = f.views.iter().flat_map(|v| &v.panels).collect();
    let values = |i: usize| p[i].image.as_ref().unwrap().values.clone();
    assert_eq!((p.len(), values(0)), (2, before[0].clone()));
    assert_eq!(values(1), after[0]);
}

/// 図のいちばん細かい線が元の画像の画素より細かいとき、要る高さを図の上の文に出す
#[test]
fn image_sim_says_how_high_a_chart_the_finest_lines_need() {
    let note = |height: usize| {
        let source = json!({ "width": 2, "height": height, "pixel": 0.001, "limit_lp_mm": 500.0,
            "finest_lw_ph": 2000.0, "finest_lp_mm": 100.0 });
        let show = json!({ "white": 1.0, "gamma": 1.0 });
        let f = image_sim(
            (2, 1),
            1.0,
            [0.0; 2],
            (&[vec![0.0, 1.0]], None),
            (show, source),
            &[],
            &FigureCx::default(),
        );
        format!("{:?}", f.unwrap())
    };
    let need = "they need a chart {} pixels high";
    assert!(note(1080).contains(need) && !note(2000).contains(need));
}

/// 白にする値とガンマは色だけを変え、カーソルの値と色の帯の上下は元の値のまま
#[test]
fn image_sim_display_changes_only_the_colors() {
    let show = json!({ "white": 0.04, "gamma": 2.0 });
    let one = |ch: &[Vec<f64>]| {
        let fx = FigureCx::default();
        let f = image_sim(
            (2, 1),
            1.0,
            [0.0; 2],
            (ch, None),
            (show.clone(), json!({})),
            &[],
            &fx,
        )
        .unwrap();
        f.views[0].panels[0].image.clone().unwrap()
    };
    let gray = one(&[vec![0.01, 0.04]]);
    assert_eq!(
        (gray.values.clone(), gray.range),
        (vec![0.01, 0.04], [0.0, 0.04])
    );
    assert_eq!(gray.at(-0.5, 0.0), Some(0.01));
    let want = vec![[128, 128, 128, 255], [255; 4]];
    assert_eq!(gray.pixels(0.0, 0.04), want);
    let rgb = one(&[vec![0.01, 0.04], vec![0.0, 0.04], vec![0.09, 0.04]]);
    assert_eq!(rgb.pixels(0.0, 1.0), vec![[128, 0, 255, 255], [255; 4]]);
}

/// 飽和した検出器は、図の上の注意（電子数と飽和電子数との比）、電子数の図の上限、断面の線で分かる
#[test]
fn irradiance_says_that_the_detector_saturates() {
    let v = |t: f64| {
        json!({ "x": [-1.0, 0.0, 1.0], "y": [0.0], "size_mm": [3.0, 1.0], "center_mm": [0.0, 0.0],
            "grid_irradiance": [1.0, 2.0, 1.0], "irradiance_x": [1.0, 2.0, 1.0],
            "irradiance_y": [2.0], "electrons_unit": "e⁻", "grid_electrons": [50.0 * t, 200.0 * t, 50.0 * t],
            "electrons_x": [50.0 * t, 200.0 * t, 50.0 * t], "electrons_y": [200.0 * t],
            "detector": { "peak_pixel_e": 200.0 * t, "exposure_s": t, "saturation_s": 0.5,
                "bin_pixels": [4.0, 4.0], "saturated": t >= 0.5 }, "cell_pixels": [10.0, 4.0] })
    };
    let f = irradiance(&v(1.0), &FigureCx::default()).unwrap();
    let first = f.notes[0].english();
    assert!(
        first.contains("Saturated") && first.contains("200 %"),
        "{first}"
    );
    assert_eq!(f.views[0].panels[0].image.as_ref().unwrap().limit, None);
    let p = &f.views[1].panels;
    let im = p[0].image.as_ref().unwrap();
    assert_eq!(im.limit, Some(100.0));
    let px = im.pixels(im.range[0], im.range[1]);
    let over: Vec<bool> = px.iter().map(|c| c[..3] == Image::OVER).collect();
    assert_eq!(over, [false, true, false]);
    assert_eq!(p[1].series.last().unwrap().name.english(), "Full well");
    // 飽和しなければ値だけ。上限から遠ければ断面に線を引かない
    let f = irradiance(&v(0.05), &FigureCx::default()).unwrap();
    assert!(f
        .notes
        .iter()
        .any(|t| t.english().contains("10 % of its full well")));
    assert_eq!(f.views[1].panels[1].series.len(), 2);
    // 図と最も明るい画素の値は平均する広さが違うので、最大が合わないわけを書く（広さが同じなら書かない）
    let why = |v: &Value| {
        let f = irradiance(v, &FigureCx::default()).unwrap();
        let t = "cells of 10 × 4 pixels and the brightest pixel over boxes of 4 × 4 pixels";
        f.notes.iter().any(|n| n.english().contains(t))
    };
    let mut x = v(0.05);
    assert!(why(&x));
    x["detector"]["bin_pixels"] = x["cell_pixels"].clone();
    assert!(!why(&x));
}

/// 機構のケラレの図: 視野・波長の行の表と、視野・波長ごとの瞳の図（点の色は最初に切った物）。収まりは注意に
#[test]
fn mech_check_is_a_table_and_pupils() {
    let v = serde_json::json!({
        "mech_clip": true,
        "pupil": {"px": [0.0, 0.5, -0.5], "py": [0.0, 0.0, 0.0]},
        "parts": [{"name": "tube"}, {"name": "cage"}],
        "results": [
            {"field": 1, "wave": 1, "failed_pct": 0.0, "optical_pct": 0.0, "passed_pct": 100.0, "state": [0, 0, 0],
             "parts": [{"first_pct": 0.0}, {"first_pct": 0.0}]},
            {"field": 2, "wave": 1, "failed_pct": 0.0, "optical_pct": 33.3, "passed_pct": 33.3, "state": [0, 2, -1],
             "parts": [{"first_pct": 0.0}, {"first_pct": 33.3}]},
        ],
        "fit": [{"message": "tube and cage overlap"}],
    });
    let fx = FigureCx {
        wavelengths: vec![0.5876],
        fields: vec![[0.0, 0.0], [0.0, 5.0]],
    };
    let d = lensbench_engine::analyses();
    let a = d.get("mech-check").unwrap();
    assert!(a.has_figure());
    let out = lensbench_analysis::Typed::new("mech-check", v);
    let f = a.figure(&out, &fx).unwrap();
    let english = |t: &[lensbench_analysis::figure::Text]| -> Vec<String> {
        t.iter().map(|t| t.english()).collect()
    };
    let [table, pupil] = &f.views[..] else {
        panic!("{:?}", f.views)
    };
    let p = &table.panels[0];
    assert_eq!(
        english(&p.head),
        [
            "Field, wavelength",
            "Passes [%]",
            "Aperture [%]",
            "tube [%]",
            "cage [%]"
        ]
    );
    let row = &p.table[1];
    assert_eq!(row.label.english(), "Field 2 (0, 5) · 0.5876 µm");
    assert_eq!(row.value.english(), "33.3");
    assert_eq!(english(&row.more), ["33.3", "0.0", "33.3"]);
    assert_eq!(pupil.panels.len(), 2);
    let names = |k: usize| -> Vec<String> {
        let s = &pupil.panels[k].series;
        s.iter().map(|s| s.name.english()).collect()
    };
    assert_eq!(names(0), ["Reaches the image"]);
    assert_eq!(
        names(1),
        ["Reaches the image", "Vignetted by an aperture", "cage"]
    );
    // 凡例は、出てくる物だけ
    assert_eq!(pupil.key.len(), 3);
    assert_eq!(english(&f.warnings), ["tube and cage overlap"]);
}

/// 検出器の上の縞: 量の名前は英字の鍵のままにせず、差と縞の本数を注意の先頭に
#[test]
fn interference_tells_the_number_of_fringes_first() {
    let v = json!({
        "mode": "detector", "quantity": "intensity", "nx": 2, "ny": 2,
        "top_left_pixel_center_mm": [-0.5, 0.5], "pixel_mm": 1.0, "grid": [1.0, 2.0, 3.0, 4.0],
        "wavelength_um": 0.5, "visibility_mean": 0.9, "path_difference_mm": 0.25,
        "tilt_difference_deg": [0.0286478897565, 0.0], "beam1": "a", "beam2": "b",
    });
    let f = interference(&v, &FigureCx::default()).unwrap();
    let notes: Vec<_> = f.notes.iter().map(|t| t.english()).collect();
    // 傾き 0.5 mrad・幅 2 mm・波長 0.5 µm なら 2 本
    let at = |s: &str| notes.iter().position(|t| t.starts_with(s));
    let n = at("Tilt fringes: 2 across the width, 0 across the height");
    let head = at("Intensity · detector");
    assert!(n.is_some() && n < head, "{notes:?}");
    let im = f.views[0].panels[0].image.as_ref().unwrap();
    assert_eq!(im.value.english(), "Intensity");
}

/// 照度の図の先頭に、光源・状態・経路・検出器（検出器の飽和の注意があればその次）
#[test]
fn irradiance_tells_where_the_light_came_from() {
    let v = json!({ "x": [-1.0, 0.0, 1.0], "y": [0.0], "size_mm": [3.0, 1.0], "center_mm": [0.0, 0.0],
        "grid_irradiance": [1.0, 2.0, 1.0], "irradiance_x": [1.0, 2.0, 1.0], "irradiance_y": [2.0],
        "source": { "id": "src" }, "state": "Wide", "path": "reference", "detector": { "id": "cam2" } });
    let f = irradiance(&v, &FigureCx::default()).unwrap();
    assert_eq!(f.notes[0].english(), "src → Wide → reference → cam2");
}
