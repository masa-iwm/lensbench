//! `lensbench_engine::defs::summary` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::figure::FigureCx;
use lensbench_analysis::{Analysis, Cx};
use lensbench_core::System;
use serde_json::json;

use lensbench_engine::defs::summary::*;

fn a0() -> System {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
}

#[test]
fn numbers_and_layout_in_one_figure() {
    let s = a0();
    let o = Summary.run(&Cx::new(&s), &SummaryParams {}).unwrap();
    let efl = o
        .rows
        .iter()
        .find(|r| r.label == "Effective focal length")
        .unwrap();
    let info = lensbench_engine::analyses()
        .get("info")
        .unwrap()
        .run_json(&Cx::new(&s), &json!({}))
        .unwrap();
    let want = info["effl"].as_f64().unwrap();
    let got: f64 = efl.value.parse().unwrap();
    assert!((got - want).abs() < 1e-5 * want.abs(), "{got} {want}");
    assert!(!o.outlines.is_empty() && !o.rays.is_empty());
    assert!(o
        .rays
        .iter()
        .all(|r| (1..=s.fields.len()).contains(&r.field)));
    let f = Summary.figure(&o, &FigureCx::of(&s)).unwrap();
    let v = &f.views[0];
    assert_eq!(v.panels.len(), 2);
    assert!(v.panels[0].equal && v.panels[1].table.len() == o.rows.len());
    // JSON を通しても同じ図
    let back = Summary
        .read_output(&serde_json::to_value(&o).unwrap())
        .unwrap();
    assert_eq!(Summary.figure(&back, &FigureCx::of(&s)), Some(f));
}
