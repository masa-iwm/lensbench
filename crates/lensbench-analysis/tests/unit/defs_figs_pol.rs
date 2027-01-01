//! `lensbench_analysis::defs::figs_pol` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::defs::FootprintOut;
use lensbench_analysis::figure::{FigureCx, Stroke, Tone};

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
    let v = json!({ "surface": 1, "unit": "mm", "semi": 2.0, "rim": true,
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
    // 開口の無い面の円は、開口と読まれないように破線で別の名前。はみ出していれば、切らないことを書く
    for (fill, notes) in [(0.5, 3), (2.78, 4)] {
        let o = FootprintOut {
            rim: false,
            fill,
            ..o.clone()
        };
        let f = footprint(&o, &FigureCx::default()).unwrap();
        let s = &f.views[0].panels[0].series;
        assert_eq!(s[0].name.english(), "Semi-diameter (does not clip)");
        assert_eq!(s[0].stroke, Stroke::Dashed);
        assert!(s.iter().all(|s| s.name.english() != "Aperture"));
        assert_eq!(f.notes.len(), notes, "{fill}");
    }
    // 遮蔽の面は、半直径の円だけを破線にし、遮蔽の輪郭は開口の線のまま
    let mut o = FootprintOut {
        rim: false,
        ..o.clone()
    };
    o.aperture.push(vec![[0.5, 0.0], [0.0, 0.5], [0.5, 0.0]]);
    let f = footprint(&o, &FigureCx::default()).unwrap();
    let s = &f.views[0].panels[0].series;
    let lines: Vec<_> = (s.iter().filter(|s| s.tone == Tone::Ref))
        .map(|s| (s.name.english(), s.stroke))
        .collect();
    let want = [
        ("Semi-diameter (does not clip)".into(), Stroke::Dashed),
        ("Aperture".into(), Stroke::Solid),
    ];
    assert_eq!(lines, want);
}
