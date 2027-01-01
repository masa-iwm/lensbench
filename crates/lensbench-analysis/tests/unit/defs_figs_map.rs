//! `lensbench_analysis::defs::figs_map` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::defs::{PsfOut, SeidelOut, SurfDir, SurfQty, WavefrontOut};
use lensbench_analysis::figure::{Colormap, FigureCx, Image};
use serde_json::json;

use lensbench_analysis::defs::figs_map::*;

#[test]
fn psf_image_and_crop() {
    let mut pts = Vec::new();
    for (iy, y) in [-1e-3, 0.0, 1e-3].iter().enumerate() {
        for (ix, x) in [-1e-3, 0.0, 1e-3].iter().enumerate() {
            pts.push(json!({ "field": 1, "x": x, "y": y, "i": (iy * 3 + ix) as f64 }));
        }
    }
    let v = json!({ "unit": "lens", "method": "fft", "psf": pts, "axes": [], "sampling": [],
                    "warnings": [] });
    let o: PsfOut = serde_json::from_value(v).unwrap();
    let g = psf_images(&o);
    assert_eq!(g.len(), 1);
    let g = &g[0].1;
    assert_eq!((g.w, g.h), (3, 3));
    // 行 0 は +y（iy = 2）、座標は µm
    assert_eq!(g.values[0], 6.0);
    assert!((g.extent[1] - 1.5).abs() < 1e-9);
    let f = psf(&o, &FigureCx::default()).unwrap();
    let im = f.views[0].panels[0].image.as_ref().unwrap();
    assert!(im.log && im.range == [0.0, 8.0]);
    // 断面はピーク（右上の画素）を通る。座標は図と同じ µm
    let cut = f.views.last().unwrap();
    assert_eq!(cut.label.english(), "Cross sections");
    let near = |a: &[[f64; 2]], b: [[f64; 2]; 3]| {
        (a.iter().zip(&b)).all(|(a, b)| (a[0] - b[0]).abs() < 1e-9 && a[1] == b[1])
    };
    let s = &cut.panels[0].series;
    assert!(near(&s[0].points, [[-1.0, 6.0], [0.0, 7.0], [1.0, 8.0]]));
    assert!(near(&s[1].points, [[-1.0, 2.0], [0.0, 5.0], [1.0, 8.0]]));
    let mut v = vec![0.0; 100];
    v[5 * 10 + 5] = 1.0;
    let g = Image {
        w: 10,
        h: 10,
        values: v,
        extent: [0.0, 10.0, 0.0, 10.0],
        ..Default::default()
    };
    let c = crop_to_signal(&g, 1e-3);
    assert_eq!((c.w, c.h), (9, 9));
    // 値の位置は切り出しても同じ座標
    assert_eq!(c.at(5.5, 4.5), Some(1.0));
    assert_eq!(g.at(5.5, 4.5), Some(1.0));
}

#[test]
fn wavefront_views_per_field() {
    let v = json!({ "unit": "waves", "wavefront": [
        { "field": 1, "pv": 0.5, "rms": 0.1, "p": [-1.0, 0.0, 1.0],
          "map": [[null, 0.0, null], [0.0, 0.25, 0.0], [null, 0.5, null]] },
        { "field": 2, "pv": 0.0, "rms": 0.0 } ] });
    let o: WavefrontOut = serde_json::from_value(v).unwrap();
    let f = wavefront(&o, &FigureCx::default()).unwrap();
    // 格子の無い視野は見方を作らない
    assert_eq!(f.views.len(), 1);
    let im = f.views[0].panels[0].image.as_ref().unwrap();
    assert!(im.fringes && im.colors == Colormap::CoolWarm);
    assert_eq!(im.range, [-0.5, 0.5]);
    assert_eq!(im.at(0.0, 1.0), Some(0.5));
    assert_eq!(
        f.views[0].notes[0].localize(&|k| if k == "waves" { "波".into() } else { k.into() }),
        "P-V 0.5 · RMS 0.1 波"
    );
}

#[test]
fn seidel_bars_and_ticks() {
    let row = |s: usize, k: f64| {
        json!({ "surf": s, "spha": k, "coma": 0.0, "asti": 0.0, "fcur": 0.0, "dist": 0.0,
                "cla": 0.0, "ctr": 0.0 })
    };
    let v = json!({ "unit": "mm", "wave": 1, "surfaces": [row(1, 0.1), row(2, -0.2)],
        "sum": row(0, -0.1), "waves": [], "transverse": [], "longitudinal": [],
        "chief_slope": [0.0, 0.0], "marginal_slope": [0.0, 0.0], "petzval_radius": 1.0,
        "invariant": 1.0 });
    let o: SeidelOut = serde_json::from_value(v).unwrap();
    let f = seidel(&o, &FigureCx::default()).unwrap();
    let p = &f.views[0].panels[0];
    assert_eq!(p.bars.len(), 7);
    assert_eq!(p.bars[0].bars.len(), 3);
    assert_eq!(p.bars[0].labels[2].english(), "Sum");
    let ticks: Vec<String> = p.x.ticks.iter().map(|t| t.label.english()).collect();
    assert_eq!(ticks, ["1", "2", "Sum"]);
    assert!(f.has_content());
}

#[test]
fn surface_labels_translate_the_direction() {
    let t = qty_label(SurfQty::Curvature, SurfDir::Sagittal, "1/mm");
    let ja = t.localize(&|k| match k {
        "Curvature ({})" => "曲率（{}）".into(),
        "sagittal" => "サジタル".into(),
        _ => k.into(),
    });
    assert_eq!(ja, "曲率（サジタル） [1/mm]");
}

/// 丸めの誤差（1e-11 波）だけの波面は、色の差にしない（縞と読み違えない）
#[test]
fn a_flat_wavefront_has_one_color() {
    let map = |a: f64| {
        let v = json!({ "unit": "waves", "wavefront": [{ "field": 1, "wave": 1, "pv": 2.0 * a,
            "rms": a, "strehl": 1.0, "p": [-1.0, 1.0], "map": [[-a, a], [a, -a]] }] });
        let o: WavefrontOut = serde_json::from_value(v).unwrap();
        let f = wavefront(&o, &FigureCx::default()).unwrap();
        let im = f.views[0].panels[0].image.clone().unwrap();
        im.pixels(im.range[0], im.range[1])
    };
    let differ = |p: &[[u8; 4]]| p.iter().any(|c| c != &p[0]);
    assert!(!differ(&map(1e-11)));
    assert!(differ(&map(1e-3)));
}
