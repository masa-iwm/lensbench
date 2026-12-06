//! `lensbench_analysis::defs::figs_pol` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::defs::FootprintOut;
use lensbench_analysis::figure::FigureCx;

use lensbench_analysis::defs::figs_pol::*;
use serde_json::json;

#[test]
fn footprint_dots_and_legend_once_per_field() {
    let row = |w: usize| {
        json!({ "field": 1, "wave": w, "points": [[0.0, 0.0], [1.0, 0.0]],
                "edge": [[1.0, 0.0], [null, null], [0.0, 1.0]], "x": [0.0, 1.0],
                "y": [0.0, 1.0], "max_radius": 1.0, "fill": 0.5, "through": 1.0,
                "clipped": 0.0 })
    };
    let v = json!({ "surface": 1, "unit": "mm", "semi": 2.0,
        "aperture": [[[2.0, 0.0], [0.0, 2.0]]], "rows": [row(1), row(2)],
        "max_radius": 1.0, "fill": 0.5, "warnings": [] });
    let o: FootprintOut = serde_json::from_value(v).unwrap();
    let f = footprint(&o, &FigureCx::default()).unwrap();
    let p = &f.views[0].panels[0];
    assert!(p.equal);
    let shown: Vec<_> = p.series.iter().filter(|s| s.legend).collect();
    assert_eq!(shown.len(), 2, "aperture + one per field");
    assert!(p.series.iter().any(|s| s.dots));
    // 開口の輪郭と行ごとの注意
    assert_eq!(f.notes.len(), 3);
}
