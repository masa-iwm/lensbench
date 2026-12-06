//! `lensbench_engine::analyze` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::session::Session;
use serde_json::{json, Value};

#[test]
fn analyze_adds_the_figure_when_asked() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = Session::new();
    s.call(
        "load",
        &json!({
            "file": root.join("tests/refs/A0/system.zmx").display().to_string(),
            "glass_dirs": [root.join("tests/glass").display().to_string()],
        }),
        Some(1),
    )
    .unwrap();
    let plain = s
        .call("analyze", &json!({ "cmd": "mtf", "field": 1 }), Some(1))
        .unwrap();
    assert!(plain.get("figure").is_none());
    let r = s
        .call(
            "analyze",
            &json!({ "cmd": "wavefront", "field": 1, "figure": true }),
            Some(1),
        )
        .unwrap();
    // 波面の図に要る格子（map）は足す
    let im = &r["figure"]["views"][0]["panels"][0]["image"];
    assert!(im["w"].as_u64().unwrap() > 1, "{im}");
    let info = s
        .call(
            "analyze",
            &json!({ "cmd": "info", "figure": true }),
            Some(1),
        )
        .unwrap();
    assert_eq!(info["figure"], Value::Null);
    let e = s
        .call("analyze", &json!({ "cmd": "mtf", "figure": 1 }), Some(1))
        .unwrap_err();
    assert!(format!("{e:?}").contains("figure"), "{e:?}");
}
